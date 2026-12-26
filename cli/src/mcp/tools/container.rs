//! 容器域:列表、更新检测、状态、日志、force 升级。

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};

use crate::client::LONG_TIMEOUT_SECS;
use crate::commands::{call_json, request, uuid4};
use crate::container;
use crate::mcp::schema::{boolean, int, require, string, strings};
use crate::mcp::tool::client;
use crate::output::parse_instant;
use crate::session::Session;

pub fn list(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let mut items = container::search(&c, &string(args, "name").unwrap_or_default())?;
    if boolean(args, "updates_only", false) {
        items.retain(|i| i.has_update);
    }
    let total = items.len() as i64;
    Ok(json!({ "items": serde_json::to_value(&items)?, "total": total }))
}

pub fn updates(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let mut args = args.clone();
    args.insert("updates_only".into(), json!(true));
    list(session, &args)
}

pub fn check(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    call_json(
        &c,
        "POST",
        "api/v2/containers/image-updates/check",
        Some(&json!({})),
        Some(120),
    )?;
    Ok(json!({
        "ok": true,
        "hint": "面板异步执行更新检测,稍后用 container.updates 查看结果",
    }))
}

pub fn status(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    Ok(json!({
        "docker": request(&c, "GET", "api/v2/containers/docker/status", None)?,
        "counts": request(&c, "GET", "api/v2/containers/status", None)?,
        "limit": request(&c, "GET", "api/v2/containers/limit", None)?,
    }))
}

pub fn logs(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let mut query = vec![
        ("container", name.clone()),
        ("tail", int(args, "tail", 200).to_string()),
        ("follow", "false".to_string()),
        ("timestamp", boolean(args, "timestamps", false).to_string()),
    ];
    if let Some(since) = string(args, "since") {
        query.push(("since", parse_instant(&since, crate::output::now_unix())?));
    }

    let lines = c.stream_lines("api/v2/containers/search/log", &query, 60)?;
    if lines.len() == 1 && lines[0].starts_with("Error response from daemon:") {
        return Err(anyhow!("读取容器 {name} 的日志失败: {}", lines[0]));
    }
    Ok(json!({
        "container": name,
        "lines": lines,
        "total": lines.len(),
    }))
}

pub fn upgrade(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let names = strings(args, "names");
    if names.is_empty() {
        return Err(anyhow!("缺少必填参数 names(容器名数组)"));
    }
    let image = string(args, "image");
    let force_pull = boolean(args, "force_pull", true);
    let dry_run = boolean(args, "dry_run", false);

    let plans = container::plan_upgrade(&c, &names, image.as_deref())?;
    if dry_run {
        return Ok(json!({
            "dryRun": true,
            "forcePull": force_pull,
            "plans": plans,
        }));
    }

    let mut submitted = Vec::new();
    let mut failures = Vec::new();
    for plan in &plans {
        let task_id = uuid4();
        let body = json!({
            "taskID": task_id,
            "names": plan["names"],
            "image": plan["image"],
            "forcePull": force_pull,
        });
        container::record_upgrade(plan, &task_id, force_pull);
        match call_json(
            &c,
            "POST",
            "api/v2/containers/upgrade",
            Some(&body),
            Some(LONG_TIMEOUT_SECS),
        ) {
            Ok(_) => submitted.push(json!({
                "taskID": task_id,
                "names": plan["names"],
                "image": plan["image"],
            })),
            Err(e) => failures.push(json!({
                "names": plan["names"],
                "error": format!("{e:#}"),
            })),
        }
    }

    let mut doc = json!({ "ok": failures.is_empty(), "plans": plans, "submitted": submitted });
    if !failures.is_empty() {
        doc["failures"] = json!(failures);
    }
    if failures.is_empty() {
        doc["hint"] = json!(format!(
            "任务已提交;用 task.wait 跟踪,或稍后 container.list 复查(共 {} 组)",
            submitted.len()
        ));
    }
    Ok(doc)
}
