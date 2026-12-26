//! 编排域:Docker Compose 列表、详情、预检、创建、更新与启停。
//!
//! yaml 以字符串传入(MCP 没有宿主机文件概念),`.env` 同理。

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};

use crate::commands::{request, uuid4};
use crate::compose;
use crate::mcp::schema::{boolean, require, string};
use crate::mcp::tool::client;
use crate::output::str_of;
use crate::session::Session;

pub fn list(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let show_secret = boolean(args, "show_secret", false);
    let items = compose::search(&c, &string(args, "name").unwrap_or_default())?;
    let items: Vec<Value> = items
        .iter()
        .map(|item| compose::redact_item(item, show_secret))
        .collect();
    let total = items.len() as i64;
    Ok(json!({ "items": items, "total": total }))
}

pub fn info(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let show_secret = boolean(args, "show_secret", false);
    let item = compose::find(&c, &name)?;
    Ok(compose::redact_item(&item, show_secret))
}

pub fn test(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let yaml = require(args, "yaml")?;
    let name = compose::project_name(string(args, "name").as_deref(), &yaml)?;
    let body = json!({ "from": "edit", "name": name, "dirName": name, "file": yaml, "env": "" });
    match request(&c, "POST", "api/v2/containers/compose/test", Some(&body)) {
        Ok(_) => Ok(json!({ "ok": true, "name": name })),
        Err(e) => {
            let text = format!("{e:#}");
            if text.contains("记录已存在") || text.contains("ErrRecordExist") {
                return Err(anyhow!("编排名 {name} 已存在,修改请用 compose.update"));
            }
            Err(anyhow!("预检未通过: {text}"))
        }
    }
}

pub fn create(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let yaml = require(args, "yaml")?;
    let name = compose::project_name(string(args, "name").as_deref(), &yaml)?;
    let task_id = uuid4();
    let body = json!({
        "taskID": task_id,
        "from": "edit",
        "name": name,
        "dirName": name,
        "file": yaml,
        "env": string(args, "env").unwrap_or_default(),
        "forcePull": boolean(args, "force_pull", true),
    });
    compose::submit(&c, "api/v2/containers/compose", &body)?;
    Ok(json!({
        "ok": true,
        "name": name,
        "taskID": task_id,
        "hint": "异步任务;用 task.wait 跟踪",
    }))
}

pub fn update(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let yaml = require(args, "yaml")?;
    if yaml.trim().is_empty() {
        return Err(anyhow!("yaml 为空,拒绝用空内容覆盖编排"));
    }
    let item = compose::find(&c, &name)?;
    if !item["composeFileExists"].as_bool().unwrap_or(true) {
        return Err(anyhow!(
            "编排 {name} 的配置文件 {} 已不存在,无法更新",
            str_of(&item, "configFile")
        ));
    }
    let task_id = uuid4();
    let body = compose::update_body(
        &item,
        &yaml,
        string(args, "env"),
        boolean(args, "force_pull", true),
        &task_id,
    )?;
    compose::submit(&c, "api/v2/containers/compose/update", &body)?;
    Ok(json!({
        "ok": true,
        "name": name,
        "taskID": task_id,
        "hint": "面板在重建失败时会自动写回旧 yaml;用 task.wait 跟踪",
    }))
}

pub fn operate(session: &Session, args: &Map<String, Value>, operation: &str) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let item = compose::find(&c, &name)?;
    let path = match str_of(&item, "path") {
        "" => str_of(&item, "configFile").to_string(),
        p => p.to_string(),
    };
    let body = json!({ "name": name, "path": path, "operation": operation });
    request(&c, "POST", "api/v2/containers/compose/operate", Some(&body))?;
    Ok(json!({ "ok": true, "name": name, "operation": operation }))
}

pub fn up(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    operate(session, args, "up")
}

pub fn down(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    operate(session, args, "down")
}

pub fn restart(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    operate(session, args, "restart")
}

pub fn stop(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    operate(session, args, "stop")
}
