use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::client::PanelClient;
use crate::session::{delete_session, resolve};

#[derive(Debug)]
pub enum ApiMethod {
    Get,
    Post,
    Put,
    Delete,
}

/// 统一调用并解包面板响应 `{code, message, data}`:
/// - code == 200 → 返回 data
/// - 否则把鉴权类错误翻成可照做的中文,其余打印原始 message
pub fn call_json(
    client: &PanelClient,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout_secs: Option<u64>,
) -> Result<Value> {
    let resp = match method.to_uppercase().as_str() {
        "GET" => client.get_t(path, timeout_secs)?,
        "POST" => {
            let empty = Value::Null;
            client.post_json_t(path, body.unwrap_or(&empty), timeout_secs)?
        }
        "PUT" => {
            let empty = Value::Null;
            client.put_json(path, body.unwrap_or(&empty))?
        }
        "DELETE" => client.delete(path)?,
        other => return Err(anyhow!("不支持的 HTTP 方法: {other}")),
    };
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let code = value["code"].as_i64().unwrap_or(-1);
    if code == 200 {
        return Ok(value["data"].clone());
    }
    let message = value["message"].as_str().unwrap_or("").to_string();
    if let Some(hint) = crate::apikey::explain_auth_error(code, &message) {
        return Err(anyhow!("{hint}"));
    }
    if value.is_null() {
        return Err(anyhow!(
            "面板返回非 JSON 响应 (HTTP {status}): {}",
            text.chars().take(300).collect::<String>()
        ));
    }
    Err(anyhow!(
        "面板返回错误 (HTTP {status}, code={code}): {message}"
    ))
}

pub fn status(profile: &str) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let resp: Value = client
        .get("api/v2/core/auth/current")?
        .json()
        .map_err(|e| anyhow!("解析面板响应失败: {e}"))?;
    let code = resp["code"].as_i64().unwrap_or(-1);
    if code == 200 {
        let name = resp["data"]["name"].as_str().unwrap_or(&session.username);
        let role = resp["data"]["role"].as_str().unwrap_or("");
        let panel = if session.panel_name.is_empty() {
            session.panel_url.clone()
        } else {
            format!("{} ({})", session.panel_name, session.panel_url)
        };
        println!("已连接: {name} 角色: {role} 面板: {panel}");
        println!("凭据模式: {}", session.auth_mode_label());
        if let Ok((version, edition)) = panel_version(profile) {
            println!("面板版本: {version} ({edition})");
        }
        Ok(())
    } else {
        let message = resp["message"].as_str().unwrap_or("");
        if let Some(hint) = crate::apikey::explain_auth_error(code, message) {
            println!("凭据不可用: {hint}");
        } else {
            println!("会话已失效 (code={code}, message={message})");
        }
        if session.is_api_key() {
            println!("请检查 PANEL_API_KEY / PANEL_KEY_ID / PANEL_KEY_SIGN,或运行 doctor 排查。");
        } else {
            println!("请重新运行 login 命令登录。");
        }
        Ok(())
    }
}

pub fn panel_version(profile: &str) -> Result<(String, String)> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let resp: Value = client
        .post("api/v2/core/settings/search/base")?
        .json()
        .map_err(|e| anyhow!("解析面板版本响应失败: {e}"))?;
    if resp["code"].as_i64() != Some(200) {
        return Err(anyhow!(
            "查询面板版本失败 (code={}): {}",
            resp["code"].as_i64().unwrap_or(-1),
            resp["message"].as_str().unwrap_or("")
        ));
    }
    Ok((
        resp["data"]["systemVersion"]
            .as_str()
            .unwrap_or("未知")
            .to_string(),
        resp["data"]["edition"]
            .as_str()
            .unwrap_or("未知")
            .to_string(),
    ))
}

pub fn info(profile: &str) -> Result<()> {
    let session = resolve(profile)?;
    println!("profile     : {}", session.profile);
    println!("面板地址    : {}", session.panel_url);
    println!(
        "安全入口    : {}",
        if session.entrance.is_empty() {
            "(未启用)".to_string()
        } else {
            session.entrance.clone()
        }
    );
    println!("凭据模式    : {}", session.auth_mode_label());
    if let Some(auth) = &session.auth {
        println!(
            "API Key     : {} (签名 {}, key id {})",
            auth.masked(),
            auth.sign_version().as_str(),
            if auth.key_id.is_empty() {
                "(未指定)"
            } else {
                &auth.key_id
            }
        );
    } else {
        println!("用户名      : {}", session.username);
        let names: Vec<&str> = session.cookies.iter().map(|c| c.name.as_str()).collect();
        println!("凭据 cookies: {} (值已隐藏)", names.join(", "));
    }
    println!("面板名称    : {}", session.panel_name);
    println!("时间        : {}", session.logged_in_at);
    let path = crate::session::session_path(profile)?;
    if path.exists() {
        println!("凭据文件    : {}", path.display());
    } else if session.is_api_key() {
        println!("凭据来源    : 环境变量 PANEL_API_KEY(尚未写入 profile 文件)");
    } else {
        println!("凭据文件    : {} (不存在)", path.display());
    }
    Ok(())
}

pub fn logout(profile: &str) -> Result<()> {
    // API Key 模式下不发起服务器登出(会话可能本来就不存在),只清本地凭据
    if let Ok(session) = resolve(profile) {
        if !session.is_api_key() {
            if let Ok(client) = PanelClient::from_session(&session) {
                let _ = client.post("api/v2/core/auth/logout");
            }
        }
    }
    delete_session(profile)?;
    println!("已退出登录,本地保存的凭据已清除。");
    Ok(())
}

pub fn api_call(profile: &str, method: ApiMethod, path: &str, body: Option<&str>) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let full = normalize_api_path(path);

    let json_body = match body {
        Some(b) if !b.trim().is_empty() => {
            serde_json::from_str::<Value>(b).map_err(|e| anyhow!("--body 不是合法的 JSON: {e}"))?
        }
        _ => Value::Null,
    };

    let resp = match method {
        ApiMethod::Get => client.get(&full)?,
        ApiMethod::Post => client.post_json(&full, &json_body)?,
        ApiMethod::Put => client.put_json(&full, &json_body)?,
        ApiMethod::Delete => client.delete(&full)?,
    };
    let status = resp.status();
    if std::env::var("PANEL_AGENT_CLI_DEBUG").is_ok() {
        eprintln!("[debug] {method:?} {full} -> {status}");
        eprintln!("[debug] 凭据模式: {}", session.auth_mode_label());
    }
    let text = resp.text().unwrap_or_default();

    if let Ok(v) = serde_json::from_str::<Value>(&text) {
        // 默认脱敏:面板部分接口会原样返回密码/密钥/私钥
        println!("{}", serde_json::to_string_pretty(&redact(&v))?);
        let code = v["code"].as_i64().unwrap_or(200);
        let message = v["message"].as_str().unwrap_or("");
        if let Some(hint) = crate::apikey::explain_auth_error(code, message) {
            eprintln!("\n提示: {hint}");
        }
    } else {
        println!("{text}");
    }
    if !status.is_success() {
        eprintln!("HTTP 状态码: {status}");
    }
    Ok(())
}

/// 敏感字段脱敏:命中这些键名时替换为 ***REDACTED***;任意层级的 PEM 私钥块也替换。
pub fn redact(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                let lower = k.to_lowercase();
                let sensitive = matches!(
                    lower.as_str(),
                    "password"
                        | "passwd"
                        | "apikey"
                        | "api_key"
                        | "secret"
                        | "token"
                        | "privatekey"
                        | "private_key"
                        | "accesskey"
                        | "access_key"
                        | "secretkey"
                        | "secret_key"
                );
                if sensitive && v.is_string() {
                    out.insert(k.clone(), Value::String("***REDACTED***".to_string()));
                } else {
                    out.insert(k.clone(), redact(v));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(redact).collect()),
        Value::String(s) if s.contains("-----BEGIN") && s.contains("PRIVATE KEY-----") => {
            Value::String("***REDACTED PEM PRIVATE KEY***".to_string())
        }
        other => other.clone(),
    }
}

fn normalize_api_path(path: &str) -> String {
    let p = path.trim_start_matches('/');
    if p.starts_with("api/v2/") {
        p.to_string()
    } else {
        format!("api/v2/{p}")
    }
}

/// 供各业务模块复用的分页请求体
pub fn page_body(page: i64, page_size: i64) -> Value {
    json!({ "page": page, "pageSize": page_size })
}

/// 生成 UUIDv4。面板的长任务接口要求由调用方提供 taskID,
/// 这样即使提交响应丢失,也能凭它把任务捞回来。
pub fn uuid4() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let h = hex::encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}