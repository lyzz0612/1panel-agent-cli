use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::client::PanelClient;
use crate::session::resolve;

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

/// 把一次失败的面板响应翻成可读错误,带上请求路径(openspec panel-observability
/// 「能力不可用时的明确提示」)。HTTP 404 / 面板路由不存在 → 版本不支持;403 → 无权访问。
pub fn panel_error(http_status: u16, body: &str, path: &str) -> anyhow::Error {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let code = value["code"].as_i64().unwrap_or(http_status as i64);
    let message = value["message"].as_str().unwrap_or("").trim().to_string();
    let route = format!("/{}", path.trim_start_matches('/'));

    // gin 对不存在的路由回纯文本 "404 page not found"
    if http_status == 404 || code == 404 {
        return anyhow!(
            "当前面板版本不提供该能力(请求 {route} 返回 404)。\n可用 `1panel-agent-cli api list --filter <关键词>` 查看本面板支持的接口。"
        );
    }

    if http_status == 403 || code == 403 {
        let detail = if message.is_empty() { String::new() } else { format!("\n面板原文: {message}") };
        return anyhow!("当前 API Key 无权访问 {route}(403)。{detail}");
    }

    if let Some(hint) = crate::apikey::explain_auth_error(code, &message) {
        return anyhow!("{hint}\n请求: {route}");
    }

    if value.is_null() {
        let snippet: String = body.chars().take(300).collect();
        return anyhow!("面板返回非 JSON 响应 (HTTP {http_status}, 请求 {route}): {snippet}");
    }

    anyhow!("面板返回错误 (code={code}, 请求 {route}): {message}")
}

/// 与 [`call_json`] 相同的解包,但错误一律经 [`panel_error`] 带上路径与能力提示。
/// 新增的观测/文件类命令统一走这里。
pub fn request(client: &PanelClient, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
    let resp = match method {
        "GET" => client.get(path)?,
        "POST" => client.post_json(path, body.unwrap_or(&json!({})))?,
        other => return Err(anyhow!("不支持的 HTTP 方法: {other}")),
    };
    let status = resp.status().as_u16();
    let text = resp.text().unwrap_or_default();
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if value["code"].as_i64() == Some(200) {
        return Ok(value["data"].clone());
    }

    Err(panel_error(status, &text, path))
}

/// 验证 API Key 是否被面板接受,成功返回面板版本描述。
///
/// 不用 `core/auth/current`:部分面板版本(如 v2.4.x)该接口只认登录会话,
/// 有效的 key 也会被判「用户未登录」。`settings/search/base` 对 key 开放。
pub fn check_current(profile: &str) -> Result<String> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let data = call_json(&client, "POST", "api/v2/core/settings/search/base", None, None)?;
    Ok(format!(
        "面板 {} ({})",
        data["systemVersion"].as_str().unwrap_or("未知"),
        data["edition"].as_str().unwrap_or("未知")
    ))
}

pub fn status(profile: &str) -> Result<()> {
    let session = resolve(profile)?;
    match check_current(profile) {
        Ok(name) => {
            println!("已连接: {} ({name})", session.panel_url);
            println!("API Key: {}", session.auth.masked());
        }
        Err(e) => {
            println!("凭据不可用: {e:#}");
            println!("请用 `1panel-agent-cli config show` 核对配置,或运行 doctor 排查。");
        }
    }
    Ok(())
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

/// `api post/put` 的请求体来源:`--body` 字面值或 `--body-file` 文件(二选一)。
pub enum Body<'a> {
    None,
    Literal(&'a str),
    File(&'a str),
}

impl Body<'_> {
    fn resolve(&self) -> Result<Value> {
        match self {
            Body::Literal(b) if !b.trim().is_empty() => crate::payload::parse_body_literal(b),
            Body::File(path) => crate::payload::read_json(path),
            _ => Ok(Value::Null),
        }
    }
}

pub fn api_call(profile: &str, method: ApiMethod, path: &str, body: Body) -> Result<()> {
    // 先在本地校验请求体,坏 JSON 不发给面板
    let json_body = body.resolve()?;
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let full = normalize_api_path(path);

    let resp = match method {
        ApiMethod::Get => client.get(&full)?,
        ApiMethod::Post => client.post_json(&full, &json_body)?,
        ApiMethod::Put => client.put_json(&full, &json_body)?,
        ApiMethod::Delete => client.delete(&full)?,
    };
    let status = resp.status();
    if std::env::var("PANEL_AGENT_CLI_DEBUG").is_ok() {
        eprintln!("[debug] {method:?} {full} -> {status}");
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

pub(crate) fn normalize_api_path(path: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_error_maps_capability_and_auth() {
        let e = panel_error(404, "404 page not found", "api/v2/files/read").to_string();
        assert!(e.contains("不提供该能力") && e.contains("/api/v2/files/read"), "{e}");

        let e = panel_error(200, r#"{"code":403,"message":"forbidden"}"#, "api/v2/x").to_string();
        assert!(e.contains("无权访问") && e.contains("forbidden"), "{e}");

        let e = panel_error(200, r#"{"code":500,"message":"服务错误: open : no such file"}"#, "api/v2/y").to_string();
        assert!(e.contains("code=500") && e.contains("no such file") && e.contains("/api/v2/y"), "{e}");

        let e = panel_error(502, "<html>bad gateway</html>", "api/v2/z").to_string();
        assert!(e.contains("非 JSON") && e.contains("502"), "{e}");
    }
}
