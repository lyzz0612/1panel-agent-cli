use anyhow::{anyhow, Context, Result};
use std::env;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const ENV_URL: &str = "PANEL_URL";
pub const ENV_LANGUAGE: &str = "PANEL_LANGUAGE";
pub const ENV_INSECURE: &str = "PANEL_INSECURE";
pub const ENV_NODE: &str = "PANEL_NODE";
/// API Key 明文
pub const ENV_API_KEY: &str = "PANEL_API_KEY";
/// API Key 的 ID,便于面板直达定位
pub const ENV_KEY_ID: &str = "PANEL_KEY_ID";
/// 签名版本: auto / md5 / hmac-sha256
pub const ENV_KEY_SIGN: &str = "PANEL_KEY_SIGN";

/// `--node` 全局参数按环境变量处理,优先级与 PANEL_NODE 相同。
pub fn set_node_override(node: Option<&str>) {
    if let Some(node) = node.filter(|v| !v.trim().is_empty()) {
        env::set_var(ENV_NODE, node);
    }
}

pub(crate) fn env_get(key: &str) -> Option<String> {
    env::var(key).ok().filter(|v| !v.trim().is_empty())
}

pub(crate) fn parse_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_lowercase().as_str() {
        "1" | "true" | "yes" | "y" | "on" => Some(true),
        "0" | "false" | "no" | "n" | "off" | "" => Some(false),
        _ => None,
    }
}

/// Load .env file into the process environment (does not override existing vars).
pub fn load_env_file(env_path: Option<&Path>) -> Result<Option<PathBuf>> {
    if let Some(p) = env_path {
        if !p.exists() {
            return Err(anyhow!("指定的 .env 文件不存在: {}", p.display()));
        }
        dotenvy::from_path(p).with_context(|| format!("解析 .env 文件失败: {}", p.display()))?;
        return Ok(Some(p.to_path_buf()));
    }
    if let Some(c) = find_env_file() {
        dotenvy::from_path(&c).with_context(|| format!("解析 .env 文件失败: {}", c.display()))?;
        return Ok(Some(c));
    }
    Ok(None)
}

/// 默认查找位置:当前目录与可执行文件所在目录下的 .env。
pub fn find_env_file() -> Option<PathBuf> {
    let mut candidates = vec![PathBuf::from(".env")];
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(".env"));
        }
    }
    candidates.into_iter().find(|p| p.exists())
}

/// Split `http://host:port/entrance` into (base_url, entrance).
/// API Key 鉴权不经过安全入口,入口部分只用于提示。
pub(crate) fn split_url(raw: &str) -> Result<(String, String)> {
    let raw = raw.trim().trim_end_matches('/');
    if raw.is_empty() {
        return Err(anyhow!("面板地址不能为空"));
    }
    let mut url = raw.to_string();
    let mut entrance = String::new();
    let scheme_end = raw.find("://");
    let after_scheme = match scheme_end {
        Some(pos) => &raw[pos + 3..],
        None => raw,
    };
    if let Some(slash) = after_scheme.find('/') {
        let path = after_scheme[slash..].trim_matches('/');
        if !path.is_empty() {
            entrance = path.to_string();
        }
        let base = match scheme_end {
            Some(pos) => format!("{}{}", &raw[..pos + 3], &after_scheme[..slash]),
            None => after_scheme[..slash].to_string(),
        };
        url = base;
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        Ok((url, entrance))
    } else {
        Ok((format!("http://{url}"), entrance))
    }
}

pub fn now_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let (y, mo, d) = civil_from_days(secs.div_euclid(86400));
    let h = secs.rem_euclid(86400) / 3600;
    let mi = secs.rem_euclid(3600) / 60;
    let s = secs.rem_euclid(60);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02} (UTC)")
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as i64;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as i64, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_url_strips_entrance_and_adds_scheme() {
        assert_eq!(
            split_url("https://p.example.com:41394/abc/").unwrap(),
            ("https://p.example.com:41394".to_string(), "abc".to_string())
        );
        assert_eq!(
            split_url("10.0.0.1:8080").unwrap(),
            ("http://10.0.0.1:8080".to_string(), String::new())
        );
    }

    #[test]
    fn parse_bool_accepts_common_forms() {
        assert_eq!(parse_bool("Yes"), Some(true));
        assert_eq!(parse_bool("off"), Some(false));
        assert_eq!(parse_bool("maybe"), None);
    }
}
