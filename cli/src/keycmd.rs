//! API Key 的本地使用与面板侧管理。
//!
//! 命令分工:
//! - `key use`   把已有 key 写进 profile(本地操作,不需要面板可达)
//! - `key create/list/revoke` 调 `/api/v2/core/auth/api/keys/*`
//! - `key reveal` 取回明文,面板侧仅允许会话鉴权(API Key 身份会被拒)

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::apikey::ApiKeyAuth;
use crate::client::PanelClient;
use crate::commands::call_json;
use crate::session::{resolve, save_session, Session};

pub struct CreateOptions {
    pub name: String,
    pub ip_whitelist: String,
    pub description: String,
    /// 时间戳校验窗口(分钟)。0 = 不校验时间戳。面板上限 1440。
    pub validity_minutes: i64,
    /// RFC3339 过期时间;空表示不过期
    pub expires_at: String,
    pub allow_app_binding: bool,
    pub trusted_proxies: String,
}

pub struct UseOptions {
    pub url: Option<String>,
    pub key: String,
    pub key_id: Option<String>,
    pub sign: String,
    pub insecure: bool,
}

/// 把 API Key 写入 profile 文件(0600),之后所有子命令都以 key 身份工作。
pub fn use_key(profile: &str, opts: &UseOptions) -> Result<()> {
    // 校验签名版本拼写,避免写进去一个跑起来才报错的值
    crate::apikey::SignVersion::parse(&opts.sign)?;

    let existing = crate::session::load_session(profile).ok();
    let raw_url = match &opts.url {
        Some(u) => u.clone(),
        None => existing
            .as_ref()
            .map(|s| s.panel_url.clone())
            .ok_or_else(|| anyhow!("未提供面板地址: 请用 --url 指定(或先 login 一次以记录地址)"))?,
    };
    let (panel_url, url_entrance) = crate::config::split_url(&raw_url)?;
    let entrance = if !url_entrance.is_empty() {
        url_entrance
    } else {
        existing.as_ref().map(|s| s.entrance.clone()).unwrap_or_default()
    };
    let insecure = opts.insecure
        || existing.as_ref().map(|s| s.insecure).unwrap_or(false)
        || crate::config::env_insecure().unwrap_or(false);

    let auth = ApiKeyAuth::new(
        opts.key.trim().to_string(),
        opts.key_id.clone().unwrap_or_default(),
        opts.sign.clone(),
    );

    let session = Session {
        profile: profile.to_string(),
        panel_url,
        entrance,
        username: "(api-key)".to_string(),
        panel_name: existing.map(|s| s.panel_name).unwrap_or_default(),
        logged_in_at: crate::auth::now_string(),
        insecure,
        cookies: vec![],
        auth: Some(auth.clone()),
    };
    let path = save_session(&session)?;
    println!("已切换为 API Key 凭据(profile: {profile})");
    println!("  key       : {}", auth.masked());
    println!(
        "  key id    : {}",
        if auth.key_id.is_empty() {
            "(未指定,面板会遍历匹配)"
        } else {
            &auth.key_id
        }
    );
    println!("  签名版本  : {}", auth.sign_version().as_str());
    println!("  凭据文件  : {}", path.display());
    println!("\n建议先跑一次自检: 1panel-agent-cli doctor");
    Ok(())
}

pub fn create(profile: &str, opts: &CreateOptions, show_secret: bool) -> Result<()> {
    if opts.name.trim().is_empty() {
        return Err(anyhow!("--name 不能为空"));
    }
    if opts.ip_whitelist.trim().is_empty() {
        // 面板侧空白名单等于一律拒绝,这里直接拦下来免得生成一把用不了的 key
        return Err(anyhow!(
            "必须显式提供 --ip-whitelist:面板对空 IP 白名单的 key 一律拒绝。\n\
             常用取值: 0.0.0.0/0(放行全部 IPv4)、::/0(放行全部 IPv6)、或具体 IP/CIDR 如 203.0.113.7"
        ));
    }
    if opts.validity_minutes < 0 || opts.validity_minutes > 1440 {
        return Err(anyhow!("--validity-minutes 需在 0..=1440 之间(0 表示不校验时间戳)"));
    }

    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;

    let expires_at: Value = if opts.expires_at.trim().is_empty() {
        Value::Null
    } else {
        Value::String(opts.expires_at.trim().to_string())
    };
    let body = json!({
        "name": opts.name.trim(),
        "description": opts.description,
        "ipWhiteList": opts.ip_whitelist.trim(),
        "apiTrustedProxies": opts.trusted_proxies,
        "apiKeyValidityTime": opts.validity_minutes,
        "expiresAt": expires_at,
        "allowAppBinding": opts.allow_app_binding,
    });
    // requestID 由本地生成,重试幂等
    let mut body = body;
    body["requestID"] = Value::String(crate::commands::uuid4());

    let data = call_json(
        &client,
        "POST",
        "api/v2/core/auth/api/keys/create",
        Some(&body),
        None,
    )?;
    let item = &data["item"];
    let secret = data["apiKey"].as_str().unwrap_or("");
    println!("已创建 API Key:");
    println!("  id        : {}", item["id"].as_str().unwrap_or(""));
    println!("  name      : {}", item["name"].as_str().unwrap_or(""));
    println!("  status    : {}", item["status"].as_str().unwrap_or(""));
    println!("  ip 白名单 : {}", item["ipWhiteList"].as_str().unwrap_or(""));
    if secret.is_empty() {
        println!("  secret    : (面板未返回明文,可用 1panel-agent-cli key reveal <id> --revision <n> 取回)");
    } else if show_secret {
        println!("  secret    : {secret}");
    } else {
        println!(
            "  secret    : {} (已脱敏;加 --show-secret 显示明文,或用 key reveal 取回)",
            crate::apikey::mask_secret(secret)
        );
    }
    let id = item["id"].as_str().unwrap_or("");
    if !id.is_empty() {
        println!(
            "\n接入本机: 1panel-agent-cli key use --url <面板地址> --key '<secret>' --key-id {id}"
        );
    }
    Ok(())
}

pub fn list(profile: &str, page: i64, page_size: i64, include_revoked: bool) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let body = json!({
        "page": page,
        "pageSize": page_size,
        "excludeRevoked": !include_revoked,
    });
    let data = call_json(
        &client,
        "POST",
        "api/v2/core/auth/api/keys/search",
        Some(&body),
        None,
    )?;
    let items = data["items"].as_array().cloned().unwrap_or_default();
    let total = data["total"].as_i64().unwrap_or(items.len() as i64);
    if items.is_empty() {
        println!("(没有 API Key)");
        return Ok(());
    }
    println!(
        "{:<38} {:<24} {:<9} {:<4} {:<20} {}",
        "ID", "名称", "状态", "REV", "IP 白名单", "过期时间"
    );
    for item in &items {
        println!(
            "{:<38} {:<24} {:<9} {:<4} {:<20} {}",
            item["id"].as_str().unwrap_or(""),
            truncate(item["name"].as_str().unwrap_or(""), 24),
            item["status"].as_str().unwrap_or(""),
            item["revision"].as_u64().unwrap_or(0),
            truncate(item["ipWhiteList"].as_str().unwrap_or(""), 20),
            item["expiresAt"].as_str().unwrap_or("(不过期)"),
        );
    }
    println!("\n共 {total} 条(第 {page} 页,每页 {page_size})");
    Ok(())
}

pub fn reveal(profile: &str, id: &str, revision: Option<u64>, show_secret: bool) -> Result<()> {
    let session = resolve(profile)?;
    if session.is_api_key() {
        eprintln!(
            "提示: 面板只允许会话身份取回明文 key(API Key 身份会被拒)。\n\
             若失败,请先 login 一次再执行本命令。"
        );
    }
    let client = PanelClient::from_session(&session)?;
    let revision = match revision {
        Some(r) => r,
        None => find_revision(&client, id)?,
    };
    let body = json!({ "id": id, "revision": revision });
    let data = call_json(
        &client,
        "POST",
        "api/v2/core/auth/api/keys/reveal",
        Some(&body),
        None,
    )?;
    let secret = data["apiKey"].as_str().unwrap_or("");
    if secret.is_empty() {
        return Err(anyhow!("面板未返回明文 key"));
    }
    if show_secret {
        println!("{secret}");
    } else {
        println!(
            "{} (已脱敏;加 --show-secret 显示明文)",
            crate::apikey::mask_secret(secret)
        );
    }
    Ok(())
}

pub fn revoke(profile: &str, id: &str, revision: Option<u64>) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let revision = match revision {
        Some(r) => r,
        None => find_revision(&client, id)?,
    };
    let body = json!({ "id": id, "revision": revision });
    call_json(
        &client,
        "POST",
        "api/v2/core/auth/api/keys/revoke",
        Some(&body),
        None,
    )?;
    println!("已吊销 API Key {id}(revision {revision})");
    Ok(())
}

fn find_revision(client: &PanelClient, id: &str) -> Result<u64> {
    let body = json!({ "page": 1, "pageSize": 500, "excludeRevoked": false });
    let data = call_json(
        client,
        "POST",
        "api/v2/core/auth/api/keys/search",
        Some(&body),
        None,
    )?;
    for item in data["items"].as_array().cloned().unwrap_or_default() {
        if item["id"].as_str() == Some(id) {
            return Ok(item["revision"].as_u64().unwrap_or(1));
        }
    }
    Err(anyhow!("未找到 id 为 {id} 的 API Key"))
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