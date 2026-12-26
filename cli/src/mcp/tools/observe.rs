//! 观测域:凭据自检、概览、监控历史、日志、计划任务、长任务。

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::commands::{call_json, request};
use crate::dashboard;
use crate::logs::{fetch_pages, tail_doc, PageOptions};
use crate::mcp::schema::{require, string};
use crate::mcp::tool::client;
use crate::output;
use crate::session::Session;
use crate::task;

fn page(args: &Map<String, Value>) -> PageOptions {
    use crate::mcp::schema::{boolean, int};
    PageOptions {
        page: int(args, "page", 1).max(1),
        page_size: int(args, "page_size", 50).max(1),
        all: boolean(args, "all", false),
    }
}

/// 确认凭据可用并回报面板版本。
pub fn health(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let data = call_json(&c, "POST", "api/v2/core/settings/search/base", None, None)?;
    Ok(json!({
        "ok": true,
        "url": session.panel_url,
        "version": data["systemVersion"],
        "edition": data["edition"],
        "node": session.node,
    }))
}

pub fn dashboard_overview(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let io = string(args, "io").unwrap_or_else(|| "all".into());
    let net = string(args, "net").unwrap_or_else(|| "all".into());
    dashboard::overview_doc(&c, &io, &net)
}

pub fn dashboard_history(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    dashboard::history_doc(
        &c,
        &string(args, "range").unwrap_or_else(|| "1h".into()),
        &string(args, "param").unwrap_or_else(|| "all".into()),
        &string(args, "io").unwrap_or_else(|| "all".into()),
        &string(args, "net").unwrap_or_else(|| "all".into()),
    )
}

pub fn logs_operation(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let base = json!({
        "status": crate::logs::normalize_status(&string(args, "status").unwrap_or_default())?,
        "source": string(args, "source").unwrap_or_default(),
        "operation": "",
    });
    let (items, total, pages) = fetch_pages(&c, "api/v2/core/logs/operation", &base, &page(args))?;
    let mut doc = output::list_doc(items, total);
    doc["pages"] = json!(pages);
    Ok(doc)
}

pub fn logs_login(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let base = json!({
        "status": crate::logs::normalize_status(&string(args, "status").unwrap_or_default())?,
        "ip": string(args, "ip").unwrap_or_default(),
    });
    let (items, total, pages) = fetch_pages(&c, "api/v2/core/logs/login", &base, &page(args))?;
    let mut doc = output::list_doc(items, total);
    doc["pages"] = json!(pages);
    Ok(doc)
}

pub fn logs_tail(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    use crate::mcp::schema::int;
    let c = client(session)?;
    let target = require(args, "target")?;
    tail_doc(&c, &target, int(args, "lines", 200))
}

pub fn cronjob_list(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let base = json!({
        "info": string(args, "info").unwrap_or_default(),
        "groupIDs": [],
        "orderBy": string(args, "order_by").unwrap_or_else(|| "createdAt".into()),
        "order": string(args, "order").unwrap_or_else(|| "descending".into()),
    });
    let (items, total, pages) = fetch_pages(&c, "api/v2/cronjobs/search", &base, &page(args))?;
    let mut doc = output::list_doc(items, total);
    doc["pages"] = json!(pages);
    Ok(doc)
}

pub fn cronjob_records(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    use crate::mcp::schema::{boolean, int};
    let c = client(session)?;
    let id = int(args, "id", 0);
    if id <= 0 {
        return Err(anyhow!("缺少必填参数 id(计划任务 ID,见 cronjob.list)"));
    }
    let range = string(args, "range").unwrap_or_else(|| "7d".into());
    let (start, end) = output::parse_range(&range, output::now_unix())?;
    let base = json!({
        "cronjobID": id,
        "startTime": start,
        "endTime": end,
        "status": string(args, "status").unwrap_or_default(),
    });
    let (items, total, pages) =
        fetch_pages(&c, "api/v2/cronjobs/search/records", &base, &page(args))?;

    let mut doc = output::list_doc(items, total);
    doc["pages"] = json!(pages);
    doc["startTime"] = json!(start);
    doc["endTime"] = json!(end);
    if boolean(args, "log", false) {
        if let Some(rid) = doc["items"][0]["id"].as_i64() {
            let log = request(
                &c,
                "POST",
                "api/v2/cronjobs/records/log",
                Some(&json!({ "id": rid })),
            )?;
            doc["latestLog"] = json!({ "recordID": rid, "content": log });
        }
    }
    Ok(doc)
}

pub fn task_list(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    use crate::mcp::schema::int;
    let c = client(session)?;
    let body = json!({
        "page": int(args, "page", 1).max(1),
        "pageSize": int(args, "page_size", 20).max(1),
        "status": string(args, "status").unwrap_or_default(),
        "type": string(args, "type").unwrap_or_default(),
        "taskID": string(args, "task_id").unwrap_or_default(),
    });
    let data = call_json(&c, "POST", "api/v2/logs/tasks/search", Some(&body), None)?;
    Ok(json!({ "items": data["items"], "total": data["total"] }))
}

pub fn task_wait(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    use crate::mcp::schema::int;
    let c = client(session)?;
    let id = require(args, "id")?;
    let timeout = int(args, "timeout", 120).max(1) as u64;
    let interval = int(args, "interval", 3).max(1) as u64;

    let started = Instant::now();
    loop {
        if started.elapsed() > Duration::from_secs(timeout) {
            return Ok(json!({
                "state": "timeout",
                "taskID": id,
                "elapsed": started.elapsed().as_secs(),
                "hint": "任务可能仍在执行,稍后再用 task.wait 或 task.list 复查",
            }));
        }
        if let Some(task) = task::fetch(&c, &id)? {
            let state = task["status"].as_str().unwrap_or("");
            if matches!(state, "Success" | "Failed" | "Canceled") {
                return Ok(json!({
                    "state": state,
                    "taskID": id,
                    "name": task["name"],
                    "errorMsg": task["errorMsg"],
                    "elapsed": started.elapsed().as_secs(),
                }));
            }
        }
        sleep(Duration::from_secs(interval));
    }
}
