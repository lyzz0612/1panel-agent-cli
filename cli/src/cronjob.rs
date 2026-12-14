//! 计划任务列表与执行记录(openspec panel-observability)。只读。

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::client::PanelClient;
use crate::commands::request;
use crate::logs::{fetch_pages, PageOptions};
use crate::output::{self, emit_json, short_time, str_of};
use crate::session::resolve;

/// v2.4.2 `PageCronjob`:orderBy oneof=name status createdAt;order oneof=null ascending descending
const ORDER_BY: [&str; 3] = ["createdAt", "name", "status"];
const ORDER: [&str; 3] = ["descending", "ascending", "null"];

fn client(profile: &str) -> Result<PanelClient> {
    let session = resolve(profile)?;
    PanelClient::from_session(&session)
}

pub struct ListOptions {
    pub info: String,
    pub order_by: String,
    pub order: String,
    pub page: PageOptions,
    pub json: bool,
}

fn check_enum(name: &str, value: &str, allowed: &[&str]) -> Result<()> {
    if allowed.contains(&value) {
        return Ok(());
    }

    Err(anyhow!("{name} 只能是 {},收到 {value:?}", allowed.join(" / ")))
}

pub fn list(profile: &str, opts: &ListOptions) -> Result<()> {
    check_enum("--order-by", &opts.order_by, &ORDER_BY)?;
    check_enum("--order", &opts.order, &ORDER)?;

    let client = client(profile)?;
    let base = json!({
        "info": opts.info,
        "groupIDs": [],
        "orderBy": opts.order_by,
        "order": opts.order,
    });
    let (items, total, pages) = fetch_pages(&client, "api/v2/cronjobs/search", &base, &opts.page)?;

    if opts.json {
        return emit_json(&output::list_doc(items, total));
    }

    if items.is_empty() {
        println!("(没有计划任务{})", if opts.info.is_empty() { "" } else { "匹配该名称" });
        return Ok(());
    }

    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|it| {
            vec![
                it["id"].as_i64().unwrap_or(0).to_string(),
                output::truncate(str_of(it, "name"), 30),
                str_of(it, "type").to_string(),
                str_of(it, "status").to_string(),
                str_of(it, "spec").to_string(),
                last_run(it),
            ]
        })
        .collect();
    output::table(&["ID", "名称", "类型", "状态", "周期", "上次执行"], &rows);
    if opts.page.all {
        println!("\n共 {total} 个计划任务(已翻 {pages} 页)");
    } else {
        println!("\n第 {} 页,共 {total} 个计划任务", opts.page.page);
    }
    Ok(())
}

fn last_run(it: &Value) -> String {
    let time = str_of(it, "lastRecordTime");
    if time.is_empty() {
        return "-".to_string();
    }

    format!("{} {}", short_time(time), str_of(it, "lastRecordStatus"))
}

pub struct RecordsOptions {
    pub status: String,
    pub range: String,
    pub with_log: bool,
    pub page: PageOptions,
    pub json: bool,
}

pub fn records(profile: &str, id: i64, opts: &RecordsOptions) -> Result<()> {
    let (start, end) = output::parse_range(&opts.range, output::now_unix())?;
    let client = client(profile)?;
    let base = json!({
        "cronjobID": id,
        "startTime": start,
        "endTime": end,
        "status": opts.status,
    });
    let (items, total, pages) = fetch_pages(&client, "api/v2/cronjobs/search/records", &base, &opts.page)?;

    // --log:附最近一次记录的日志(列表按时间倒序,取第一条)
    let latest_log = match (opts.with_log, items.first()) {
        (true, Some(rec)) => {
            let rid = rec["id"].as_i64().unwrap_or(0);
            let log = request(&client, "POST", "api/v2/cronjobs/records/log", Some(&json!({ "id": rid })))?;
            Some((rid, log.as_str().unwrap_or("").to_string()))
        }
        _ => None,
    };

    if opts.json {
        let mut doc = output::list_doc(items, total);
        if let Some((rid, log)) = latest_log {
            doc["latestLog"] = json!({ "recordID": rid, "content": log });
        }
        return emit_json(&doc);
    }

    if items.is_empty() {
        println!("(计划任务 {id} 在 {start} ~ {end} 没有执行记录;可用 --range 放宽时间范围)");
        return Ok(());
    }

    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|r| {
            vec![
                r["id"].as_i64().unwrap_or(0).to_string(),
                short_time(str_of(r, "startTime")),
                str_of(r, "status").to_string(),
                format!("{}s", r["interval"].as_i64().unwrap_or(0)),
                output::truncate(str_of(r, "message"), 60),
            ]
        })
        .collect();
    output::table(&["记录 ID", "开始时间", "状态", "耗时", "信息"], &rows);
    if opts.page.all {
        println!("\n共 {total} 条记录(已翻 {pages} 页)");
    } else {
        println!("\n第 {} 页,共 {total} 条记录", opts.page.page);
    }

    if let Some((rid, log)) = latest_log {
        println!("\n== 记录 {rid} 的日志 ==");
        if log.trim().is_empty() {
            println!("(日志为空)");
        } else {
            println!("{}", log.trim_end());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_values_follow_panel_enum() {
        assert!(check_enum("--order-by", "createdAt", &ORDER_BY).is_ok());
        assert!(check_enum("--order-by", "created_at", &ORDER_BY).is_err());
        assert!(check_enum("--order", "descending", &ORDER).is_ok());
        assert!(check_enum("--order", "desc", &ORDER).is_err());
    }

    #[test]
    fn last_run_formats() {
        assert_eq!(last_run(&json!({})), "-");
        assert_eq!(
            last_run(&json!({"lastRecordTime": "2026-12-14T03:00:00+08:00", "lastRecordStatus": "Success"})),
            "2026-12-14 03:00:00 Success"
        );
    }
}
