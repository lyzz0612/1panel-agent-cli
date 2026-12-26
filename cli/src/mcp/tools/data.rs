//! 数据域:MySQL / MariaDB 数据库与用户、Redis 实例。

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Map, Value};

use crate::apps;
use crate::commands::request;
use crate::mcp::schema::{boolean, key_values, require, string, strings};
use crate::mcp::tool::{client, ok};
use crate::session::Session;

fn instance(args: &Map<String, Value>, fallback: &str) -> String {
    string(args, "instance").unwrap_or_else(|| fallback.to_string())
}

/// 按名称查数据库 ID(面板要求先搜索再按 id 操作)。
fn find_db_id(c: &crate::client::PanelClient, instance: &str, name: &str) -> Result<u64> {
    let body = json!({
        "info": name,
        "database": instance,
        "page": 1,
        "pageSize": 100,
        "orderBy": "name",
        "order": "ascending",
    });
    let data = request(c, "POST", "api/v2/databases/search", Some(&body))?;
    for item in data["items"].as_array().cloned().unwrap_or_default() {
        if item["name"].as_str() == Some(name) {
            if let Some(id) = item["id"].as_u64() {
                return Ok(id);
            }
        }
    }
    Err(anyhow!("在实例 {instance} 上未找到数据库 {name}"))
}

pub fn list(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let db_type = string(args, "type").unwrap_or_else(|| "mysql".into());
    let instance = instance(args, &db_type);
    if !matches!(db_type.as_str(), "mysql" | "mariadb") {
        return Err(anyhow!(
            "不支持的数据库类型: {db_type}(Redis 请用 redis.list)"
        ));
    }
    let body = json!({
        "info": "",
        "database": instance,
        "page": 1,
        "pageSize": 100,
        "orderBy": "name",
        "order": "ascending",
    });
    let data = request(&c, "POST", "api/v2/databases/search", Some(&body))?;
    Ok(json!({
        "items": data["items"],
        "total": data["total"],
        "instance": instance,
    }))
}

pub fn create(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let password = string(args, "password")
        .map(|p| BASE64.encode(p.as_bytes()))
        .unwrap_or_default();
    let body = json!({
        "name": name,
        "from": "local",
        "database": instance(args, "mysql"),
        "format": string(args, "format").unwrap_or_else(|| "utf8mb4".into()),
        "username": string(args, "user").unwrap_or_default(),
        "password": password,
        "permission": string(args, "permission").unwrap_or_else(|| "%".into()),
        "description": string(args, "remark").unwrap_or_default(),
    });
    request(&c, "POST", "api/v2/databases", Some(&body))?;
    Ok(json!({ "ok": true, "name": name }))
}

pub fn delete(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let db_type = string(args, "type").unwrap_or_else(|| "mysql".into());
    let inst = instance(args, &db_type);
    let force = boolean(args, "force", false);
    let id = find_db_id(&c, &inst, &name)?;

    let check = request(
        &c,
        "POST",
        "api/v2/databases/del/check",
        Some(&json!({ "id": id, "type": db_type, "database": inst })),
    )?;
    let resources = check.as_array().cloned().unwrap_or_default();
    if !resources.is_empty() && !force {
        let names: Vec<String> = resources
            .iter()
            .map(|r| {
                format!(
                    "{}[{}]",
                    r["name"].as_str().unwrap_or(""),
                    r["type"].as_str().unwrap_or("")
                )
            })
            .collect();
        return Err(anyhow!(
            "数据库 {name} 正被以下资源使用: {};确认删除请传 force=true",
            names.join(", ")
        ));
    }

    request(
        &c,
        "POST",
        "api/v2/databases/del",
        Some(&json!({
            "id": id,
            "type": db_type,
            "database": inst,
            "forceDelete": force,
            "deleteBackup": false,
        })),
    )?;
    Ok(json!({ "ok": true, "name": name }))
}

pub fn users(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let inst = instance(args, "mysql");
    let data = request(
        &c,
        "POST",
        "api/v2/databases/users/search",
        Some(&json!({ "database": inst })),
    )?;
    let items = if data["items"].is_array() {
        data["items"].clone()
    } else {
        data.clone()
    };
    let n = items.as_array().map(|a| a.len()).unwrap_or(0);
    Ok(json!({ "items": items, "total": n, "instance": inst }))
}

pub fn user_add(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let username = require(args, "username")?;
    let password = require(args, "password")?;
    let host = string(args, "host").unwrap_or_else(|| "%".into());
    let dbs = strings(args, "dbs");
    let body = json!({
        "database": instance(args, "mysql"),
        "username": username,
        "password": BASE64.encode(password.as_bytes()),
        "host": host,
        "description": string(args, "remark").unwrap_or_default(),
        "dbs": dbs,
    });
    request(&c, "POST", "api/v2/databases/users", Some(&body))?;
    Ok(json!({ "ok": true, "username": username, "host": host }))
}

pub fn user_delete(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let username = require(args, "username")?;
    let host = string(args, "host").unwrap_or_else(|| "%".into());
    let body = json!({
        "database": instance(args, "mysql"),
        "username": username,
        "host": host,
    });
    request(&c, "POST", "api/v2/databases/users/del", Some(&body))?;
    Ok(json!({ "ok": true, "username": username, "host": host }))
}

pub fn user_password(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let username = require(args, "username")?;
    let password = require(args, "password")?;
    let host = string(args, "host").unwrap_or_else(|| "%".into());
    let body = json!({
        "database": instance(args, "mysql"),
        "username": username,
        "host": host,
        "password": BASE64.encode(password.as_bytes()),
    });
    request(&c, "POST", "api/v2/databases/users/password", Some(&body))?;
    Ok(json!({ "ok": true, "username": username, "host": host }))
}

pub fn root_password(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let password = require(args, "password")?;
    let name = instance(args, "mysql");
    let (_, app_key) = apps::installed_ref(&c, &name)?;
    if !matches!(app_key.as_str(), "mysql" | "mariadb") {
        return Err(anyhow!("实例 {name} 不是 MySQL/MariaDB({app_key})"));
    }
    let body = json!({
        "id": 0,
        "from": "local",
        "type": app_key,
        "database": name,
        "value": BASE64.encode(password.as_bytes()),
    });
    request(&c, "POST", "api/v2/databases/change/password", Some(&body))?;
    let _ = ok();
    Ok(json!({ "ok": true, "instance": name }))
}

// ===================== Redis =====================

pub fn redis_list(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let body = json!({"page": 1, "pageSize": 100, "name": "", "type": "", "tags": []});
    let data = request(&c, "POST", "api/v2/apps/installed/search", Some(&body))?;
    let items: Vec<Value> = data["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|it| it["appKey"].as_str() == Some("redis"))
        .collect();
    let n = items.len();
    Ok(json!({ "items": items, "total": n }))
}

pub fn redis_info(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = string(args, "name").unwrap_or_else(|| "redis".into());
    let body = json!({ "type": "redis", "name": name });
    let status = request(&c, "POST", "api/v2/databases/redis/status", Some(&body))?;
    let conf = request(&c, "POST", "api/v2/databases/redis/conf", Some(&body))?;
    Ok(json!({ "name": name, "status": status, "config": conf }))
}

pub fn redis_config(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = string(args, "name").unwrap_or_else(|| "redis".into());
    let body = json!({ "type": "redis", "name": name });
    let conf = request(&c, "POST", "api/v2/databases/redis/conf", Some(&body))?;
    Ok(json!({ "name": name, "config": conf }))
}

pub fn redis_set_config(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = string(args, "name").unwrap_or_else(|| "redis".into());
    let updates = key_values(args, "params");
    if updates.is_empty() {
        return Err(anyhow!(
            "缺少必填参数 params(对象,支持 timeout / maxclients / maxmemory)"
        ));
    }
    let body = json!({ "type": "redis", "name": name });
    let conf = request(&c, "POST", "api/v2/databases/redis/conf", Some(&body))?;

    let mut update = json!({
        "database": name,
        "dbType": "redis",
        "timeout": conf["timeout"].as_str().unwrap_or(""),
        "maxclients": conf["maxclients"].as_str().unwrap_or(""),
        "maxmemory": conf["maxmemory"].as_str().unwrap_or(""),
    });
    for (k, v) in &updates {
        match k.as_str() {
            "timeout" | "maxclients" | "maxmemory" => update[k] = json!(v),
            _ => {
                return Err(anyhow!(
                    "不支持的配置项 {k},仅支持 timeout / maxclients / maxmemory"
                ))
            }
        }
    }
    request(
        &c,
        "POST",
        "api/v2/databases/redis/conf/update",
        Some(&update),
    )?;
    Ok(json!({ "ok": true, "name": name, "updated": updates.len() }))
}

pub fn redis_password(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = string(args, "name").unwrap_or_else(|| "redis".into());
    let password = require(args, "password")?;
    let body = json!({
        "database": name,
        "value": BASE64.encode(password.as_bytes()),
    });
    request(&c, "POST", "api/v2/databases/redis/password", Some(&body))?;
    Ok(json!({ "ok": true, "name": name }))
}
