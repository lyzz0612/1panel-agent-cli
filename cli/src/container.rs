//! 容器实例的检测与 force 升级。
//!
//! 语义对齐面板 UI「容器列表 → 升级」那个弹窗:
//! - 检测:`/containers/search` 返回的每个容器带 `hasUpdate` / `latestVersion` / `targetImage`
//! - 提交:`/containers/upgrade {taskID, names[], image, forcePull}`,taskID 由本地生成
//! - 跟踪:`/logs/tasks/search {taskID}` 轮询到终态
//!
//! 关于 `latest` 的两种情形,务必区分:
//! - **tag 不变、内容变了**(典型的 `latest` 漂移)→ forcePull 升级即可,compose 文件无需改动
//! - **tag 本身要变**(latest → 1.2.3)→ 只做容器级升级会让容器与 compose 文件不一致,
//!   下次 `docker compose up` 会把 tag 拉回文件里的值。这种必须先改 compose 文件。

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::Write;

use crate::client::{PanelClient, LONG_TIMEOUT_SECS};
use crate::commands::{call_json, page_body, request, uuid4};
use crate::output::{emit_json, human_bytes};
use crate::session::resolve;
use crate::task;

#[derive(Debug, Clone, serde::Serialize)]
pub struct ContainerItem {
    pub name: String,
    pub image: String,
    pub state: String,
    pub has_update: bool,
    pub latest_version: String,
    pub is_from_app: bool,
    pub is_from_compose: bool,
}

fn parse_item(v: &Value) -> ContainerItem {
    ContainerItem {
        name: v["name"].as_str().unwrap_or("").to_string(),
        image: v["imageName"].as_str().unwrap_or("").to_string(),
        state: v["state"].as_str().unwrap_or("").to_string(),
        has_update: v["hasUpdate"].as_bool().unwrap_or(false),
        latest_version: v["latestVersion"].as_str().unwrap_or("").to_string(),
        is_from_app: v["isFromApp"].as_bool().unwrap_or(false),
        is_from_compose: v["isFromCompose"].as_bool().unwrap_or(false),
    }
}

/// 列出容器。面板要求 state/orderBy/order 必填。
pub fn search(client: &PanelClient, name: &str) -> Result<Vec<ContainerItem>> {
    let mut body = page_body(1, 200);
    body["name"] = Value::String(name.to_string());
    body["state"] = Value::String("all".to_string());
    body["orderBy"] = Value::String("createdAt".to_string());
    body["order"] = Value::String("null".to_string());
    body["filters"] = Value::String(String::new());
    body["excludeAppStore"] = Value::Bool(false);
    let data = call_json(
        client,
        "POST",
        "api/v2/containers/search",
        Some(&body),
        None,
    )?;
    Ok(data["items"]
        .as_array()
        .map(|items| items.iter().map(parse_item).collect())
        .unwrap_or_default())
}

pub fn list(profile: &str, name: &str, only_updates: bool) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let mut items = search(&client, name)?;
    if only_updates {
        items.retain(|i| i.has_update);
    }
    if items.is_empty() {
        if only_updates {
            println!("(没有检测到可升级的容器)");
            println!("提示: 面板的更新检测可能尚未跑过,可用 `1panel-agent-cli container check` 触发一次。");
        } else {
            println!("(没有容器)");
        }
        return Ok(());
    }
    let show_update = !only_updates;
    if show_update {
        println!(
            "{:<28} {:<10} {:<42} {}",
            "容器", "状态", "镜像", "更新"
        );
    } else {
        println!("{:<28} {:<20} {:<42} {}", "容器", "最新版本", "当前镜像", "来源");
    }
    for i in &items {
        if show_update {
            let update = if i.has_update {
                format!("有 → {}", i.latest_version)
            } else {
                "-".to_string()
            };
            println!(
                "{:<28} {:<10} {:<42} {}",
                i.name,
                i.state,
                truncate(&i.image, 42),
                update
            );
        } else {
            println!(
                "{:<28} {:<20} {:<42} {}",
                i.name,
                if i.latest_version.is_empty() {
                    "(未知)"
                } else {
                    &i.latest_version
                },
                truncate(&i.image, 42),
                if i.is_from_app {
                    "应用商店"
                } else if i.is_from_compose {
                    "compose"
                } else {
                    "手动创建"
                }
            );
        }
    }
    if only_updates {
        println!("\n共 {} 个容器有新版本", items.len());
    }
    Ok(())
}

/// 触发一次面板的镜像更新检测(异步任务)。旧版面板没有该接口,失败仅提示不中断。
pub fn check(profile: &str) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    match call_json(
        &client,
        "POST",
        "api/v2/containers/image-updates/check",
        Some(&json!({})),
        Some(120),
    ) {
        Ok(_) => {
            println!("已触发镜像更新检测。");
            println!("它由面板异步执行,稍后用 `1panel-agent-cli container updates` 查看结果。");
            Ok(())
        }
        Err(e) => Err(anyhow!(
            "触发更新检测失败: {e}\n该接口在较旧的面板版本上可能不存在,可到面板 容器 页面手动检查更新。"
        )),
    }
}

pub struct UpgradeOptions {
    pub names: Vec<String>,
    pub image: Option<String>,
    pub force_pull: bool,
    pub wait: bool,
    pub timeout_secs: u64,
    pub dry_run: bool,
}

struct Plan {
    image: String,
    names: Vec<String>,
    previous: String,
    has_update: bool,
}

pub fn upgrade(profile: &str, opts: &UpgradeOptions) -> Result<()> {
    if opts.names.is_empty() {
        return Err(anyhow!("请至少指定一个容器名"));
    }
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;

    let all = search(&client, "")?;
    if all.is_empty() {
        return Err(anyhow!("面板上没有查询到任何容器"));
    }

    // 1. 校验目标容器存在
    let mut selected = Vec::new();
    for name in &opts.names {
        match all.iter().find(|c| &c.name == name) {
            Some(c) => selected.push(c.clone()),
            None => {
                return Err(anyhow!(
                    "未找到容器 {name}。可用 `1panel-agent-cli container list` 查看现有容器"
                ))
            }
        }
    }

    // 2. 按目标镜像分组(与 UI 一致:同一镜像的容器一次提交)
    let mut plans: Vec<Plan> = Vec::new();
    for c in &selected {
        let target = match &opts.image {
            Some(img) => img.trim().to_string(),
            None => {
                if c.image.contains("sha256:") {
                    return Err(anyhow!(
                        "容器 {} 当前镜像是以 sha256 摘要形式记录的({}),无法沿用;\
                         请用 --image 明确指定目标镜像(如 repo/name:tag)",
                        c.name,
                        c.image
                    ));
                }
                c.image.clone()
            }
        };
        if target.is_empty() {
            return Err(anyhow!("容器 {} 的目标镜像为空,请用 --image 指定", c.name));
        }
        match plans.iter_mut().find(|p| p.image == target) {
            Some(p) => {
                p.names.push(c.name.clone());
                p.has_update = p.has_update || c.has_update;
            }
            None => plans.push(Plan {
                image: target,
                names: vec![c.name.clone()],
                previous: c.image.clone(),
                has_update: c.has_update,
            }),
        }
    }

    // 3. 打印计划(--dry-run 到此为止,便于审批前先看影响面)
    println!("升级计划(forcePull={}):", opts.force_pull);
    for p in &plans {
        println!(
            "  镜像 {}\n    容器 {}\n    原镜像 {}",
            p.image,
            p.names.join(", "),
            p.previous
        );
        if p.has_update {
            println!("    面板检测到有新版本");
        }
        for n in &p.names {
            if let Some(c) = selected.iter().find(|c| &c.name == n) {
                if c.is_from_app {
                    println!(
                        "    注意: {n} 由应用商店创建,容器级升级后它将脱离应用管理(面板 UI 也会提示这一点)"
                    );
                }
            }
        }
    }
    if opts.dry_run {
        println!("\n(--dry-run: 未提交任何变更)");
        return Ok(());
    }

    // 4. 逐组提交,单组失败不中断其余组
    let mut failures: Vec<String> = Vec::new();
    for p in &plans {
        let task_id = uuid4();
        let body = json!({
            "taskID": task_id,
            "names": p.names,
            "image": p.image,
            "forcePull": opts.force_pull,
        });
        println!("\n提交升级: {} → {}", p.names.join(", "), p.image);
        println!("  任务 ID: {task_id}");
        record_history(p, &task_id, opts.force_pull);
        match call_json(
            &client,
            "POST",
            "api/v2/containers/upgrade",
            Some(&body),
            Some(LONG_TIMEOUT_SECS),
        ) {
            Ok(_) => {
                println!("  已提交。");
                if opts.wait {
                    match task::wait_with(&client, &task_id, opts.timeout_secs, 3) {
                        Ok(()) => {}
                        Err(e) => failures.push(format!("{}: {e}", p.names.join(", "))),
                    }
                } else {
                    println!("  跟踪: 1panel-agent-cli task wait {task_id}");
                }
            }
            Err(e) => {
                println!("  提交失败: {e}");
                // 提交响应丢失时仍可能已进入队列,尝试按 taskID 捞回
                if let Ok(Some(_)) = task::fetch(&client, &task_id) {
                    println!("  该任务其实已创建,继续跟踪: 1panel-agent-cli task wait {task_id}");
                } else {
                    failures.push(format!("{}: {e}", p.names.join(", ")));
                }
            }
        }
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(anyhow!(
            "有 {} 组升级失败:\n  - {}",
            failures.len(),
            failures.join("\n  - ")
        ))
    }
}

/// 记录升级前状态,便于事后追查(不做自动回滚:浮动 tag 的旧镜像无法凭 yaml 复原)。
fn record_history(plan: &Plan, task_id: &str, force_pull: bool) {
    let Ok(dir) = crate::session::config_root() else {
        return;
    };
    let path = dir.join("upgrade-history.jsonl");
    let record = json!({
        "at": crate::config::now_string(),
        "taskID": task_id,
        "names": plan.names,
        "targetImage": plan.image,
        "previousImage": plan.previous,
        "forcePull": force_pull,
    });
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{record}");
    }
}

// ===================== MCP 复用入口 =====================

/// 校验容器并给出升级计划(同镜像合并成一次提交),不提交任何变更。
pub(crate) fn plan_upgrade(
    client: &PanelClient,
    names: &[String],
    image: Option<&str>,
) -> Result<Vec<Value>> {
    if names.is_empty() {
        return Err(anyhow!("请至少指定一个容器名"));
    }
    let all = search(client, "")?;
    if all.is_empty() {
        return Err(anyhow!("面板上没有查询到任何容器"));
    }

    let mut selected = Vec::new();
    for name in names {
        match all.iter().find(|c| &c.name == name) {
            Some(c) => selected.push(c.clone()),
            None => return Err(anyhow!("未找到容器 {name}")),
        }
    }

    let mut plans: Vec<Plan> = Vec::new();
    for c in &selected {
        let target = match image {
            Some(img) => img.trim().to_string(),
            None => {
                if c.image.contains("sha256:") {
                    return Err(anyhow!(
                        "容器 {} 当前镜像是 sha256 摘要({}),无法沿用;请显式指定 image",
                        c.name,
                        c.image
                    ));
                }
                c.image.clone()
            }
        };
        if target.is_empty() {
            return Err(anyhow!("容器 {} 的目标镜像为空,请指定 image", c.name));
        }
        match plans.iter_mut().find(|p| p.image == target) {
            Some(p) => {
                p.names.push(c.name.clone());
                p.has_update = p.has_update || c.has_update;
            }
            None => plans.push(Plan {
                image: target,
                names: vec![c.name.clone()],
                previous: c.image.clone(),
                has_update: c.has_update,
            }),
        }
    }

    Ok(plans
        .iter()
        .map(|p| {
            let from_app: Vec<&str> = selected
                .iter()
                .filter(|c| p.names.contains(&c.name) && c.is_from_app)
                .map(|c| c.name.as_str())
                .collect();
            json!({
                "image": p.image,
                "names": p.names,
                "previousImage": p.previous,
                "hasUpdate": p.has_update,
                "fromAppStore": from_app,
            })
        })
        .collect())
}

/// 记录升级前状态,便于事后追查;目录不可写时静默跳过。
pub(crate) fn record_upgrade(plan: &Value, task_id: &str, force_pull: bool) {
    let Ok(dir) = crate::session::config_root() else {
        return;
    };
    let path = dir.join("upgrade-history.jsonl");
    let record = json!({
        "at": crate::config::now_string(),
        "taskID": task_id,
        "names": plan["names"],
        "targetImage": plan["image"],
        "previousImage": plan["previousImage"],
        "forcePull": force_pull,
    });
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{record}");
    }
}

// ===================== 观测:状态与日志 =====================

/// Docker 服务状态 + 容器数量统计 + 可分配资源上限。
pub fn status(profile: &str, json_out: bool) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let docker = request(&client, "GET", "api/v2/containers/docker/status", None)?;
    let counts = request(&client, "GET", "api/v2/containers/status", None)?;
    let limit = request(&client, "GET", "api/v2/containers/limit", None)?;

    if json_out {
        return emit_json(&json!({ "docker": docker, "counts": counts, "limit": limit }));
    }

    let state = match (docker["isExist"].as_bool(), docker["isActive"].as_bool()) {
        (Some(false), _) => "未安装",
        (_, Some(true)) => "运行中",
        (_, Some(false)) => "已停止",
        _ => "未知",
    };
    let n = |k: &str| counts[k].as_i64().unwrap_or(0);
    println!("Docker    {state}");
    println!(
        "容器      共 {}:运行 {} / 退出 {} / 重启中 {} / 暂停 {} / 已创建 {} / dead {}",
        n("containerCount"),
        n("running"),
        n("exited"),
        n("restarting"),
        n("paused"),
        n("created"),
        n("dead")
    );
    println!(
        "其他      编排 {} / 镜像 {} / 网络 {} / 卷 {} / 仓库 {}",
        n("composeCount"),
        n("imageCount"),
        n("networkCount"),
        n("volumeCount"),
        n("repoCount")
    );
    println!(
        "资源上限  CPU {} 核 / 内存 {}",
        limit["cpu"].as_i64().unwrap_or(0),
        human_bytes(limit["memory"].as_f64().unwrap_or(0.0))
    );
    if state != "运行中" {
        println!("\n提示: Docker 不在运行,容器问题先排查 Docker 服务本身。");
    }
    Ok(())
}

pub struct LogsOptions {
    pub tail: u32,
    pub since: Option<String>,
    pub timestamps: bool,
    pub json: bool,
}

/// 面板日志接口对不存在的容器也回 200,只在流里给一行 Docker 报错。
fn daemon_error(lines: &[String]) -> Option<&str> {
    let first = lines.first()?;
    let is_err = lines.len() == 1 && first.starts_with("Error response from daemon:");
    is_err.then_some(first.as_str())
}

pub fn logs(profile: &str, name: &str, opts: &LogsOptions) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let mut query = vec![
        ("container", name.to_string()),
        ("tail", opts.tail.to_string()),
        ("follow", "false".to_string()),
        ("timestamp", opts.timestamps.to_string()),
    ];
    if let Some(since) = &opts.since {
        query.push(("since", crate::output::parse_instant(since, crate::output::now_unix())?));
    }

    let lines = client.stream_lines("api/v2/containers/search/log", &query, 60)?;
    if let Some(err) = daemon_error(&lines) {
        let hint = if err.contains("No such container") {
            format!("未找到容器 {name}。可用 `1panel-agent-cli container list` 查看现有容器")
        } else {
            format!("读取容器 {name} 的日志失败")
        };
        return Err(anyhow!("{hint}\n{err}"));
    }

    if opts.json {
        let total = lines.len() as i64;
        let mut doc = crate::output::list_doc(lines.into_iter().map(Value::String).collect(), total);
        doc["container"] = json!(name);
        return emit_json(&doc);
    }

    if lines.is_empty() {
        eprintln!("(没有日志{})", if opts.since.is_some() { ",可放宽 --since" } else { "" });
    }
    for line in &lines {
        println!("{line}");
    }
    Ok(())
}

fn truncate(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let mut out: String = chars[..max.saturating_sub(1)].iter().collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_missing_container_from_stream() {
        let missing = vec!["Error response from daemon: No such container: x".to_string()];
        assert!(daemon_error(&missing).is_some());

        // 正常日志里出现同样的字样不算错误
        let normal = vec!["a".to_string(), "Error response from daemon: blah".to_string()];
        assert!(daemon_error(&normal).is_none());
        assert!(daemon_error(&[]).is_none());
    }
}
