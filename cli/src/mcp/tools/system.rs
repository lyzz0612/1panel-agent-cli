//! 兜底域:面板侧 API Key 管理与任意 API 调用。

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};

use crate::apikey::mask_secret;
use crate::catalog;
use crate::commands::{call_json, normalize_api_path, redact, uuid4};
use crate::mcp::schema::{boolean, int, object, require, string};
use crate::mcp::tool::client;
use crate::session::Session;

pub fn key_list(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let body = json!({
        "page": int(args, "page", 1).max(1),
        "pageSize": int(args, "page_size", 50).max(1),
        "excludeRevoked": !boolean(args, "include_revoked", false),
    });
    let data = call_json(&c, "POST", "api/v2/core/auth/api/keys/search", Some(&body), None)?;
    Ok(json!({ "items": data["items"], "total": data["total"] }))
}

pub fn key_create(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let name = require(args, "name")?;
    let ip_whitelist = require(args, "ip_whitelist")?;
    let validity = int(args, "validity_minutes", 0);
    if !(0..=1440).contains(&validity) {
        return Err(anyhow!("validity_minutes 需在 0..=1440 之间(0 表示不校验时间戳)"));
    }

    let expires_at = match string(args, "expires_at") {
        Some(v) => json!(v),
        None => Value::Null,
    };
    let mut body = json!({
        "name": name,
        "description": string(args, "description").unwrap_or_default(),
        "ipWhiteList": ip_whitelist,
        "apiTrustedProxies": string(args, "trusted_proxies").unwrap_or_default(),
        "apiKeyValidityTime": validity,
        "expiresAt": expires_at,
        "allowAppBinding": boolean(args, "allow_app_binding", false),
    });
    body["requestID"] = json!(uuid4());

    let data = call_json(
        &c,
        "POST",
        "api/v2/core/auth/api/keys/create",
        Some(&body),
        None,
    )?;
    let secret = data["apiKey"].as_str().unwrap_or("");
    let mut doc = json!({
        "ok": true,
        "item": data["item"],
        "secretReturned": !secret.is_empty(),
    });
    if !secret.is_empty() {
        doc["secret"] = if boolean(args, "show_secret", false) {
            json!(secret)
        } else {
            json!(format!("{} (明文只在创建时返回一次,传 show_secret=true 获取)", mask_secret(secret)))
        };
    }
    Ok(doc)
}

pub fn key_revoke(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let id = require(args, "id")?;
    let revision = match crate::mcp::schema::get_int(args, "revision") {
        Some(r) => r as u64,
        None => {
            let body = json!({ "page": 1, "pageSize": 500, "excludeRevoked": false });
            let data = call_json(
                &c,
                "POST",
                "api/v2/core/auth/api/keys/search",
                Some(&body),
                None,
            )?;
            data["items"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .find(|item| item["id"].as_str() == Some(id.as_str()))
                .and_then(|item| item["revision"].as_u64())
                .ok_or_else(|| anyhow!("未找到 id 为 {id} 的 API Key"))?
        }
    };
    call_json(
        &c,
        "POST",
        "api/v2/core/auth/api/keys/revoke",
        Some(&json!({ "id": id, "revision": revision })),
        None,
    )?;
    Ok(json!({ "ok": true, "id": id, "revision": revision }))
}

pub fn api_routes(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    catalog::routes_doc(&c, &string(args, "filter").unwrap_or_default())
}

pub fn api_describe(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let method = require(args, "method")?;
    let path = require(args, "path")?;
    catalog::describe_doc(&c, &method, &path)
}

pub fn api_request(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let method = require(args, "method")?.to_ascii_uppercase();
    let path = normalize_api_path(&require(args, "path")?);
    let body = object(args, "body").unwrap_or(Value::Null);

    let resp = match method.as_str() {
        "GET" => c.get(&path)?,
        "POST" => c.post_json(&path, &body)?,
        "PUT" => c.put_json(&path, &body)?,
        "DELETE" => c.delete(&path)?,
        other => return Err(anyhow!("不支持的 method {other}(可选 GET / POST / PUT / DELETE)")),
    };
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    let value: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
    Ok(json!({
        "httpStatus": status.as_u16(),
        "response": redact(&value),
    }))
}
