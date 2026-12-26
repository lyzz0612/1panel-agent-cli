//! 网站域:列表、创建、nginx 配置、HTTPS、SSL 申请。

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};

use crate::commands::request;
use crate::mcp::schema::{boolean, require, string};
use crate::mcp::tool::client;
use crate::session::Session;
use crate::web;

pub fn list(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let mut items: Vec<Value> = Vec::new();
    let mut total = 0i64;
    for page in 1..=20 {
        let body = json!({
            "page": page,
            "pageSize": 100,
            "name": "",
            "orderBy": "primary_domain",
            "order": "ascending",
            "type": "",
        });
        let data = request(&c, "POST", "api/v2/websites/search", Some(&body))?;
        total = data["total"].as_i64().unwrap_or(0);
        let batch = data["items"].as_array().cloned().unwrap_or_default();
        let got = batch.len() as i64;
        items.extend(batch);
        if got == 0 || (total as usize) <= page * 100 {
            break;
        }
    }
    Ok(json!({ "items": items, "total": total }))
}

pub fn create(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let domain = require(args, "domain")?;
    let site_type = string(args, "type").unwrap_or_else(|| "static".into());
    let alias = string(args, "alias")
        .unwrap_or_else(|| domain.split('.').next().unwrap_or("site").to_string());

    let openresty_id = web::find_openresty_install(&c)?;
    let group_id = web::find_default_website_group(&c)?;
    let body = json!({
        "primaryDomain": domain,
        "type": site_type,
        "alias": alias,
        "remark": string(args, "remark").unwrap_or_default(),
        "appType": "installed",
        "appInstallID": openresty_id,
        "webSiteGroupID": group_id,
        "domains": [{"domain": domain, "port": 80, "ssl": false}],
        "taskID": web::new_uuid(),
        "IPV6": false,
    });
    request(&c, "POST", "api/v2/websites", Some(&body))?;
    Ok(json!({ "ok": true, "domain": domain, "alias": alias, "type": site_type }))
}

pub fn config(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let domain = require(args, "domain")?;
    let id = web::website_id(&c, &domain)?;
    let data = request(
        &c,
        "GET",
        &format!("api/v2/websites/{id}/config/openresty"),
        None,
    )?;
    Ok(json!({ "domain": domain, "websiteID": id, "content": data["content"] }))
}

pub fn update_config(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let domain = require(args, "domain")?;
    let content = require(args, "content")?;
    let id = web::website_id(&c, &domain)?;
    request(
        &c,
        "POST",
        "api/v2/websites/nginx/update",
        Some(&json!({ "id": id, "content": content })),
    )?;
    Ok(json!({ "ok": true, "domain": domain, "hint": "配置已保存并 reload" }))
}

pub fn https(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let domain = require(args, "domain")?;
    let id = web::website_id(&c, &domain)?;
    let data = request(&c, "GET", &format!("api/v2/websites/{id}/https"), None)?;
    Ok(json!({ "domain": domain, "websiteID": id, "https": data }))
}

pub fn set_https(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let domain = require(args, "domain")?;
    let enable = boolean(args, "enable", true);
    let http_config = string(args, "http_config").unwrap_or_else(|| "HTTPToHTTPS".into());
    let id = web::website_id(&c, &domain)?;

    let mut body = json!({
        "websiteId": id,
        "enable": enable,
        "httpConfig": http_config,
        "type": "existed",
    });
    if enable {
        let ssl_id = match crate::mcp::schema::get_int(args, "ssl_id") {
            Some(v) => v as u64,
            None => {
                return Err(anyhow!(
                    "启用 HTTPS 需要 ssl_id(可先用 web.ssl 申请证书)"
                ))
            }
        };
        body["websiteSSLId"] = json!(ssl_id);
    }
    request(&c, "POST", &format!("api/v2/websites/{id}/https"), Some(&body))?;
    Ok(json!({ "ok": true, "domain": domain, "enable": enable }))
}

pub fn ssl(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let domain = require(args, "domain")?;
    let email = require(args, "email")?;
    let provider = string(args, "provider").unwrap_or_else(|| "http".into());
    let key_type = string(args, "key_type").unwrap_or_else(|| "RSA2048".into());
    let auto_renew = boolean(args, "auto_renew", true);

    let acme_account_id = web::find_or_create_acme(&c, &email)?;
    let body = json!({
        "primaryDomain": domain,
        "provider": provider,
        "acmeAccountId": acme_account_id,
        "keyType": key_type,
        "autoRenew": auto_renew,
    });
    let created = request(&c, "POST", "api/v2/websites/ssl", Some(&body))?;
    let ssl_id = created["id"].as_u64().unwrap_or(0);
    if ssl_id == 0 {
        return Err(anyhow!("创建证书失败: 未返回证书 ID"));
    }

    request(
        &c,
        "POST",
        "api/v2/websites/ssl/obtain",
        Some(&json!({ "ID": ssl_id, "skipDNSCheck": false })),
    )?;
    Ok(json!({
        "ok": true,
        "domain": domain,
        "sslID": ssl_id,
        "provider": provider,
        "hint": "证书申请是异步的,拿到证书后用 web.set_https 启用",
    }))
}
