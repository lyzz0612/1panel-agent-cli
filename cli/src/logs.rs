//! 面板审计日志与按类别读日志行(openspec panel-observability)。

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::client::PanelClient;
use crate::commands::request;
use crate::output::{self, emit_json, short_time, str_of};
use crate::session::resolve;

/// `--all` 时的翻页上限,防止误操作把上万条日志拉下来
const MAX_PAGES: i64 = 100;

fn client(profile: &str) -> Result<PanelClient> {
    let session = resolve(profile)?;
    PanelClient::from_session(&session)
}

pub struct PageOptions {
    pub page: i64,
    pub page_size: i64,
    pub all: bool,
}

/// 取一页或全部页。返回 (条目, 总数, 实际翻页数)。
pub fn fetch_pages(
    client: &PanelClient,
    path: &str,
    base: &Value,
    opts: &PageOptions,
) -> Result<(Vec<Value>, i64, i64)> {
    if opts.page < 1 || opts.page_size < 1 {
        return Err(anyhow!("--page 与 --page-size 必须是正整数"));
    }

    let mut items = Vec::new();
    let mut page = if opts.all { 1 } else { opts.page };
    let mut pages = 0;
    let total = loop {
        let mut body = base.clone();
        body["page"] = json!(page);
        body["pageSize"] = json!(opts.page_size);
        let data = request(client, "POST", path, Some(&body))?;
        let total = data["total"].as_i64().unwrap_or(0);
        let batch = data["items"].as_array().cloned().unwrap_or_default();
        let got = batch.len() as i64;
        items.extend(batch);
        pages += 1;

        let done = !opts.all || got == 0 || items.len() as i64 >= total;
        if done {
            break total;
        }

        // 翻页上限:剩余的不拉,stderr 说明
        if pages >= MAX_PAGES {
            eprintln!(
                "提示: 已翻 {pages} 页({} 条),达到上限,剩余 {} 条未取;可缩小过滤条件",
                items.len(),
                total - items.len() as i64
            );
            break total;
        }

        page += 1;
    };
    Ok((items, total, pages))
}

fn print_page_footer(shown: usize, total: i64, opts: &PageOptions, pages: i64) {
    if opts.all {
        println!("\n共 {total} 条(已翻 {pages} 页)");
        return;
    }

    let last = (total + opts.page_size - 1) / opts.page_size.max(1);
    println!("\n第 {}/{} 页,本页 {shown} 条,共 {total} 条", opts.page, last.max(1));
}

// ===================== 操作日志 =====================

/// 面板操作日志 status 取值为 Success / Failed;接受小写输入。
pub(crate) fn normalize_status(raw: &str) -> Result<String> {
    match raw.trim().to_lowercase().as_str() {
        "" => Ok(String::new()),
        "success" => Ok("Success".to_string()),
        "failed" | "fail" => Ok("Failed".to_string()),
        other => Err(anyhow!("--status 只能是 success / failed,收到 {other:?}")),
    }
}

pub fn operation(profile: &str, status: &str, source: &str, opts: &PageOptions, json_out: bool) -> Result<()> {
    let client = client(profile)?;
    let base = json!({
        "status": normalize_status(status)?,
        "source": source,
        "operation": "",
    });
    let (items, total, pages) = fetch_pages(&client, "api/v2/core/logs/operation", &base, opts)?;

    if json_out {
        return emit_json(&output::list_doc(items, total));
    }

    if items.is_empty() {
        println!("(没有匹配的操作日志)");
        return Ok(());
    }

    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|it| {
            let who = match str_of(it, "authMethod") {
                "api_key" => format!("key:{}", str_of(it, "apiKeyName")),
                _ => str_of(it, "user").to_string(),
            };
            let detail = if str_of(it, "status") == "Failed" && !str_of(it, "message").is_empty() {
                format!("{} — {}", str_of(it, "detailZH"), str_of(it, "message"))
            } else {
                str_of(it, "detailZH").to_string()
            };
            vec![
                short_time(str_of(it, "createdAt")),
                str_of(it, "status").to_string(),
                who,
                str_of(it, "ip").to_string(),
                format!("{} {}", str_of(it, "method").to_uppercase(), str_of(it, "path")),
                output::truncate(&detail, 70),
            ]
        })
        .collect();
    output::table(&["时间", "状态", "来源", "IP", "请求", "说明"], &rows);
    print_page_footer(items.len(), total, opts, pages);
    Ok(())
}

// ===================== 登录日志 =====================

pub fn login(profile: &str, status: &str, ip: &str, opts: &PageOptions, json_out: bool) -> Result<()> {
    let client = client(profile)?;
    let base = json!({ "status": normalize_status(status)?, "ip": ip });
    let (items, total, pages) = fetch_pages(&client, "api/v2/core/logs/login", &base, opts)?;

    if json_out {
        return emit_json(&output::list_doc(items, total));
    }

    if items.is_empty() {
        println!("(没有匹配的登录日志)");
        return Ok(());
    }

    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|it| {
            vec![
                short_time(str_of(it, "createdAt")),
                str_of(it, "status").to_string(),
                str_of(it, "user").to_string(),
                str_of(it, "ip").to_string(),
                str_of(it, "address").to_string(),
                output::truncate(
                    if str_of(it, "message").is_empty() { str_of(it, "agent") } else { str_of(it, "message") },
                    60,
                ),
            ]
        })
        .collect();
    output::table(&["时间", "状态", "用户", "IP", "归属地", "客户端/原因"], &rows);
    print_page_footer(items.len(), total, opts, pages);
    Ok(())
}

// ===================== 按类别读日志行 =====================

#[derive(Debug, PartialEq, Eq)]
enum Target {
    /// 面板系统日志,按日期
    System(String),
    /// 网站日志:域名 + 文件名(access.log / error.log)
    Website(String, String),
}

fn parse_target(raw: &str) -> Result<Target> {
    let raw = raw.trim();
    let usage = "目标格式: system:<YYYY-MM-DD> 或 website:<域名>/<access.log|error.log>";
    let (kind, rest) = raw.split_once(':').ok_or_else(|| anyhow!("{usage}"))?;
    match kind {
        "system" if !rest.is_empty() => Ok(Target::System(rest.to_string())),
        "website" => {
            let (domain, file) = rest.rsplit_once('/').ok_or_else(|| anyhow!("{usage}"))?;
            if domain.is_empty() || file.is_empty() {
                return Err(anyhow!("{usage}"));
            }
            Ok(Target::Website(domain.to_string(), file.to_string()))
        }
        _ => Err(anyhow!("{usage}")),
    }
}

/// 网站 primaryDomain 形如 `alist.skyup.top:443`;按去掉端口后的域名或别名匹配。
fn find_website_id(client: &PanelClient, domain: &str) -> Result<i64> {
    let sites = request(client, "GET", "api/v2/websites/list", None)?;
    let sites = sites.as_array().cloned().unwrap_or_default();
    let host = |s: &str| s.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or_else(|| s.to_string());
    let hit = sites.iter().find(|s| {
        let primary = str_of(s, "primaryDomain");
        primary == domain || host(primary) == domain || str_of(s, "alias") == domain
    });
    if let Some(site) = hit {
        return Ok(site["id"].as_i64().unwrap_or(0));
    }

    let names: Vec<String> = sites.iter().map(|s| host(str_of(s, "primaryDomain"))).collect();
    Err(anyhow!("未找到网站 {domain}。可用网站: {}", names.join(", ")))
}

/// 一次分页读取;`files/read/:type` 的分页是从文件头往后翻。
fn read_page(client: &PanelClient, kind: &str, body: &Value, page: i64, size: i64) -> Result<Value> {
    let mut body = body.clone();
    body["page"] = json!(page);
    body["pageSize"] = json!(size);
    request(client, "POST", &format!("api/v2/files/read/{kind}"), Some(&body))
}

/// 取尾部 `lines` 行:先读第 1 页拿总页数,再读最后一页,不足时补倒数第二页。
fn read_tail(client: &PanelClient, kind: &str, body: &Value, lines: i64) -> Result<(Vec<String>, Value)> {
    let as_lines = |v: &Value| -> Vec<String> {
        v["lines"]
            .as_array()
            .map(|a| a.iter().filter_map(|l| l.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };

    let first = read_page(client, kind, body, 1, lines)?;
    let pages = first["total"].as_i64().unwrap_or(1).max(1);
    if pages == 1 {
        return Ok((as_lines(&first), first));
    }

    let last = read_page(client, kind, body, pages, lines)?;
    let mut out = as_lines(&last);
    if (out.len() as i64) < lines {
        let prev = if pages - 1 == 1 { first.clone() } else { read_page(client, kind, body, pages - 1, lines)? };
        let mut prev_lines = as_lines(&prev);
        let need = (lines as usize).saturating_sub(out.len());
        let start = prev_lines.len().saturating_sub(need);
        prev_lines.drain(..start);
        prev_lines.extend(out);
        out = prev_lines;
    }
    Ok((out, last))
}

/// 读日志尾部并返回结构化结果(与 `logs tail --json` 同一份结构)。
pub(crate) fn tail_doc(client: &PanelClient, target: &str, lines: i64) -> Result<Value> {
    if lines < 1 {
        return Err(anyhow!("lines 必须是正整数"));
    }

    let target = parse_target(target)?;
    let (kind, body, label) = match &target {
        Target::System(date) => ("system", json!({ "name": date }), format!("system:{date}")),
        Target::Website(domain, file) => {
            let id = find_website_id(client, domain)?;
            (
                "website",
                json!({ "id": id, "name": file }),
                format!("website:{domain}/{file}"),
            )
        }
    };

    let (out, meta) = match read_tail(client, kind, &body, lines) {
        Ok(r) => r,
        Err(e) => return Err(explain_tail_error(client, &target, e)),
    };

    Ok(json!({
        "target": label,
        "path": meta["path"],
        "totalLines": meta["totalLines"],
        "lines": out,
    }))
}

pub fn tail(profile: &str, target: &str, lines: i64, json_out: bool) -> Result<()> {
    if lines < 1 {
        return Err(anyhow!("--lines 必须是正整数"));
    }

    let target = parse_target(target)?;
    let client = client(profile)?;
    let (kind, body, label) = match &target {
        Target::System(date) => ("system", json!({ "name": date }), format!("system:{date}")),
        Target::Website(domain, file) => {
            let id = find_website_id(&client, domain)?;
            ("website", json!({ "id": id, "name": file }), format!("website:{domain}/{file}"))
        }
    };

    let (out, meta) = match read_tail(&client, kind, &body, lines) {
        Ok(r) => r,
        Err(e) => return Err(explain_tail_error(&client, &target, e)),
    };

    if json_out {
        return emit_json(&json!({
            "target": label,
            "path": meta["path"],
            "totalLines": meta["totalLines"],
            "lines": out,
        }));
    }

    for line in &out {
        println!("{line}");
    }
    eprintln!(
        "({} 共 {} 行,显示末尾 {} 行)",
        str_of(&meta, "path"),
        meta["totalLines"].as_i64().unwrap_or(0),
        out.len()
    );
    Ok(())
}

/// 日期或日志文件不存在时面板返回 500,补上可用值。
fn explain_tail_error(client: &PanelClient, target: &Target, e: anyhow::Error) -> anyhow::Error {
    match target {
        Target::System(date) => {
            let dates = request(client, "GET", "api/v2/logs/system/files", None)
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default();
            let known: Vec<&str> = dates.iter().filter_map(Value::as_str).collect();
            if !known.is_empty() && !known.contains(&date.as_str()) {
                let shown: Vec<&str> = known.iter().take(10).copied().collect();
                return anyhow!("没有 {date} 的系统日志。可用日期(最近 {} 个): {}", shown.len(), shown.join(", "));
            }
            e
        }
        Target::Website(domain, file) => {
            if format!("{e:#}").contains("no such file") {
                return anyhow!("网站 {domain} 没有日志文件 {file}(常用 access.log / error.log;该网站可能未开启对应日志)");
            }
            e
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tail_targets() {
        assert_eq!(parse_target("system:2026-12-14").unwrap(), Target::System("2026-12-14".into()));
        assert_eq!(
            parse_target("website:alist.skyup.top/access.log").unwrap(),
            Target::Website("alist.skyup.top".into(), "access.log".into())
        );
        assert!(parse_target("system:").is_err());
        assert!(parse_target("website:alist.skyup.top").is_err());
        assert!(parse_target("nginx:/var/log").is_err());
        assert!(parse_target("2026-12-14").is_err());
    }

    #[test]
    fn status_normalization() {
        assert_eq!(normalize_status("FAILED").unwrap(), "Failed");
        assert_eq!(normalize_status("success").unwrap(), "Success");
        assert_eq!(normalize_status("").unwrap(), "");
        assert!(normalize_status("ok").is_err());
    }
}
