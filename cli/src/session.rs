//! profile 配置文件与运行时凭据解析。
//!
//! 本工具只支持 API Key 凭据。每个 profile 是配置目录下的一个
//! `<profile>.json`(0600),由 `init` / `config` 写入。
//! 各项生效值的优先级:环境变量(含 .env、--node)> profile 文件 > 内置默认值。

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::apikey::ApiKeyAuth;

/// 落盘的 profile 配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    /// 面板地址(已去掉安全入口路径)
    #[serde(default)]
    pub url: String,
    /// API Key 明文
    #[serde(default)]
    pub key: String,
    /// 面板 key ID,可选
    #[serde(default)]
    pub key_id: String,
    /// auto / md5 / hmac-sha256,空等同 auto
    #[serde(default)]
    pub sign: String,
    /// 信任自签名证书
    #[serde(default)]
    pub insecure: bool,
    /// 多节点面板的目标节点,空等同 local
    #[serde(default)]
    pub node: String,
    /// 请求语言,空等同 zh
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub updated_at: String,

    // ---- 旧版文件(login / key use 写入)的字段,只读不写 ----
    #[serde(default, skip_serializing)]
    panel_url: String,
    #[serde(default, skip_serializing)]
    auth: Option<ApiKeyAuth>,
}

impl Profile {
    /// 把旧版 `{panel_url, auth:{...}}` 结构折算到新字段。
    /// 旧版仅有 cookie 会话的文件会得到一个没有 key 的 profile,需重新 init。
    fn migrate_legacy(&mut self) {
        if self.url.is_empty() && !self.panel_url.is_empty() {
            self.url = std::mem::take(&mut self.panel_url);
        }
        if let Some(auth) = self.auth.take() {
            if self.key.is_empty() {
                self.key = auth.secret;
                self.key_id = auth.key_id;
                self.sign = auth.sign;
            }
        }
    }
}

/// 运行时生效的凭据上下文,业务命令统一通过 [`resolve`] 获取。
#[derive(Debug, Clone)]
pub struct Session {
    pub panel_url: String,
    pub insecure: bool,
    pub node: String,
    pub language: String,
    pub auth: ApiKeyAuth,
}

fn config_dir() -> Result<PathBuf> {
    let dir = match dirs::config_dir() {
        Some(d) => d.join("1panel-agent-cli"),
        None => {
            let home = std::env::var("HOME").map_err(|_| anyhow!("无法确定主目录"))?;
            PathBuf::from(home).join(".config").join("1panel-agent-cli")
        }
    };
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn config_root() -> Result<PathBuf> {
    config_dir()
}

pub fn profile_path(profile: &str) -> Result<PathBuf> {
    if profile.is_empty() || profile.contains(['/', '\\']) {
        return Err(anyhow!("非法的 profile 名称: {profile:?}"));
    }
    Ok(config_dir()?.join(format!("{profile}.json")))
}

pub fn save_profile(profile: &str, data: &Profile) -> Result<PathBuf> {
    let path = profile_path(profile)?;
    let json = serde_json::to_string_pretty(data)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, json)?;
    // 文件里有 API Key 明文,权限必须收紧
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// 读取 profile 文件;文件不存在返回 `Ok(None)`。
pub fn load_profile(profile: &str) -> Result<Option<Profile>> {
    let path = profile_path(profile)?;
    if !path.exists() {
        return Ok(None);
    }
    let data = fs::read_to_string(&path)
        .with_context(|| format!("读取配置文件失败: {}", path.display()))?;
    // 记事本 / PowerShell 5 写出的文件可能带 UTF-8 BOM
    let mut p: Profile = serde_json::from_str(data.trim_start_matches('\u{feff}'))
        .with_context(|| format!("配置文件损坏: {}", path.display()))?;
    p.migrate_legacy();
    Ok(Some(p))
}

/// 某一项的生效值及其来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Env,
    Profile,
    Default,
}

impl Source {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Env => "环境变量",
            Self::Profile => "profile",
            Self::Default => "默认值",
        }
    }
}

/// 按「环境变量 > profile > 默认值」取某个配置项。
pub fn effective(field: &crate::configcmd::Field, profile: Option<&Profile>) -> (String, Source) {
    if let Some(v) = crate::config::env_get(field.env) {
        return (v, Source::Env);
    }
    if let Some(p) = profile {
        let v = crate::configcmd::get_field(p, field.key);
        if !v.is_empty() {
            return (v, Source::Profile);
        }
    }
    (field.default.to_string(), Source::Default)
}

/// 解析当前 profile 生效的凭据上下文。缺少面板地址或 API Key 时给出可照做的报错。
pub fn resolve(profile: &str) -> Result<Session> {
    use crate::configcmd::field;
    let stored = load_profile(profile)?;
    let p = stored.as_ref();

    let (raw_url, _) = effective(field("url"), p);
    let (key, _) = effective(field("key"), p);
    if raw_url.is_empty() || key.is_empty() {
        let missing = match (raw_url.is_empty(), key.is_empty()) {
            (true, true) => "面板地址与 API Key",
            (true, false) => "面板地址",
            _ => "API Key",
        };
        return Err(anyhow!(
            "profile {profile:?} 缺少{missing}。\n\
             请运行 `1panel-agent-cli init` 逐项配置(非交互可用 `init --url ... --key -`),\n\
             或通过环境变量 PANEL_URL / PANEL_API_KEY 提供。"
        ));
    }
    let (panel_url, _) = crate::config::split_url(&raw_url)?;
    let (key_id, _) = effective(field("key-id"), p);
    let (sign, _) = effective(field("sign"), p);
    let (insecure, _) = effective(field("insecure"), p);
    let (node, _) = effective(field("node"), p);
    let (language, _) = effective(field("language"), p);

    Ok(Session {
        panel_url,
        insecure: crate::config::parse_bool(&insecure).unwrap_or(false),
        node,
        language,
        auth: ApiKeyAuth::new(key.trim().to_string(), key_id, sign),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_api_key_file_is_migrated() {
        let raw = r#"{"profile":"default","panel_url":"https://p:1","entrance":"",
            "username":"(api-key)","panel_name":"","logged_in_at":"x","insecure":true,
            "cookies":[],"auth":{"key_id":"7","secret":"s3","sign":"md5"}}"#;
        let mut p: Profile = serde_json::from_str(raw).unwrap();
        p.migrate_legacy();
        assert_eq!(p.url, "https://p:1");
        assert_eq!(p.key, "s3");
        assert_eq!(p.key_id, "7");
        assert_eq!(p.sign, "md5");
        assert!(p.insecure);
        let out = serde_json::to_string(&p).unwrap();
        assert!(!out.contains("panel_url") && !out.contains("\"auth\""));
    }

    #[test]
    fn legacy_cookie_file_has_no_key() {
        let raw = r#"{"panel_url":"http://p","cookies":[{"name":"a","value":"b"}]}"#;
        let mut p: Profile = serde_json::from_str(raw).unwrap();
        p.migrate_legacy();
        assert_eq!(p.url, "http://p");
        assert!(p.key.is_empty());
    }
}
