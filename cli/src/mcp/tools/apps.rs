//! 应用商店域:列表、标签、详情、配置、密码、安装。

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Map, Value};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::apps;
use crate::client::LONG_TIMEOUT_SECS;
use crate::commands::request;
use crate::mcp::schema::{boolean, int, key_values, require, string};
use crate::mcp::tool::client;
use crate::session::Session;

pub fn list(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let tags = string(args, "tag").map(|t| vec![t]).unwrap_or_default();
    let name = string(args, "name").unwrap_or_default();
    let app_type = string(args, "type").unwrap_or_default();
    let installed_only = boolean(args, "installed", false);
    let fetch_all = boolean(args, "all", false) || installed_only;

    let page_size = int(args, "page_size", 50).clamp(1, 1000);
    let mut page = int(args, "page", 1).max(1);
    let mut items: Vec<Value> = Vec::new();
    let total = loop {
        let body = json!({
            "page": page,
            "pageSize": page_size,
            "name": name,
            "tags": tags,
            "type": app_type,
            "recommend": false,
            "resource": "",
            "showCurrentArch": true,
        });
        let data = request(&c, "POST", "api/v2/apps/search", Some(&body))?;
        let fetched_total = data["total"].as_i64().unwrap_or(0);
        let batch = data["items"].as_array().cloned().unwrap_or_default();
        let got = batch.len() as i64;
        items.extend(batch);
        if !fetch_all || got == 0 || items.len() as i64 >= fetched_total || page * page_size >= fetched_total {
            break fetched_total;
        }
        page += 1;
    };

    if installed_only {
        items.retain(|i| i["installed"].as_bool().unwrap_or(false));
    }
    let n = items.len() as i64;
    Ok(json!({ "items": items, "total": if installed_only { n } else { total } }))
}

pub fn tags(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let data = request(&c, "GET", "api/v2/apps/tags", None)?;
    let items = data.as_array().cloned().unwrap_or_default();
    Ok(json!({ "items": items, "total": items.len() }))
}

pub fn info(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    apps::info_doc(&c, &name)
}

pub fn config(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let (id, app_key) = apps::installed_ref(&c, &name)?;
    let mut doc = request(
        &c,
        "GET",
        &format!("api/v2/apps/installed/params/{id}"),
        None,
    )?;
    doc["name"] = json!(name);
    doc["key"] = json!(app_key);
    Ok(doc)
}

pub fn set_config(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let params = key_values(args, "params");
    if params.is_empty() {
        return Err(anyhow!("缺少必填参数 params(对象,如 {{\"KEY\":\"VALUE\"}})"));
    }
    let (id, _) = apps::installed_ref(&c, &name)?;
    let mut merged = Map::new();
    for (k, v) in params {
        merged.insert(k, json!(parse_scalar(&v)));
    }
    let body = json!({ "installId": id, "params": merged, "advanced": false });
    request(&c, "POST", "api/v2/apps/installed/params/update", Some(&body))?;
    Ok(json!({ "ok": true, "hint": "容器正在重建以应用新配置" }))
}

fn parse_scalar(raw: &str) -> Value {
    if let Ok(i) = raw.parse::<i64>() {
        return json!(i);
    }
    if let Ok(f) = raw.parse::<f64>() {
        return json!(f);
    }
    if let Ok(b) = raw.parse::<bool>() {
        return json!(b);
    }
    json!(raw)
}

pub fn password(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let value = require(args, "password")?;
    let (_, app_key) = apps::installed_ref(&c, &name)?;
    let encoded = BASE64.encode(value.as_bytes());

    match app_key.as_str() {
        "mysql" | "mariadb" => {
            let body = json!({
                "id": 0,
                "from": "local",
                "type": app_key,
                "database": name,
                "value": encoded,
            });
            request(&c, "POST", "api/v2/databases/change/password", Some(&body))?;
        }
        "redis" => {
            let body = json!({ "database": name, "value": encoded });
            request(&c, "POST", "api/v2/databases/redis/password", Some(&body))?;
        }
        other => {
            return Err(anyhow!(
                "暂不支持修改 {other} 的密码,仅支持 mysql / mariadb / redis"
            ))
        }
    }
    Ok(json!({ "ok": true, "name": name, "key": app_key }))
}

pub fn install(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let version = string(args, "version");
    let params = key_values(args, "params");

    let (task_id, version, body) = apps::install_plan(&c, &name, version.as_deref(), &params)?;
    let resp = c.post_json_t("api/v2/apps/install", &body, Some(LONG_TIMEOUT_SECS))?;
    let status = resp.status().as_u16();
    let text = resp.text().unwrap_or_default();
    if serde_json::from_str::<Value>(&text).ok().and_then(|v| v["code"].as_i64()) != Some(200) {
        return Err(crate::commands::panel_error(status, &text, "api/v2/apps/install"));
    }

    let mut doc = json!({
        "ok": true,
        "taskID": task_id,
        "name": name,
        "version": version,
        "hint": "安装是异步任务;用 task.wait 跟踪进度",
    });

    if boolean(args, "wait", false) {
        let timeout = int(args, "timeout", 120).max(1) as u64;
        let started = Instant::now();
        loop {
            if started.elapsed() > Duration::from_secs(timeout) {
                doc["state"] = json!("timeout");
                break;
            }
            if let Some(task) = crate::task::fetch(&c, &task_id)? {
                let state = task["status"].as_str().unwrap_or("");
                if matches!(state, "Success" | "Failed" | "Canceled") {
                    doc["state"] = json!(state);
                    doc["errorMsg"] = task["errorMsg"].clone();
                    break;
                }
            }
            sleep(Duration::from_secs(2));
        }
    }
    Ok(doc)
}
