use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::apikey::ApiKeyAuth;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookieData {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub profile: String,
    pub panel_url: String,
    pub entrance: String,
    pub username: String,
    pub panel_name: String,
    pub logged_in_at: String,
    #[serde(default)]
    pub insecure: bool,
    #[serde(default)]
    pub cookies: Vec<CookieData>,
    /// 非空则表示本 profile 使用 API Key 凭据(不再依赖 cookie 会话)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<ApiKeyAuth>,
}

impl Session {
    pub fn is_api_key(&self) -> bool {
        self.auth.is_some()
    }

    /// 凭据模式的中文名,用于 status/info 输出。
    pub fn auth_mode_label(&self) -> &'static str {
        if self.is_api_key() {
            "API Key"
        } else {
            "会话 Cookie"
        }
    }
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

pub fn session_path(profile: &str) -> Result<PathBuf> {
    if profile.is_empty() || profile.contains(['/', '\\']) {
        return Err(anyhow!("非法的 profile 名称: {profile:?}"));
    }
    Ok(config_dir()?.join(format!("{profile}.json")))
}

pub fn save_session(session: &Session) -> Result<PathBuf> {
    let path = session_path(&session.profile)?;
    let json = serde_json::to_string_pretty(session)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, json)?;
    // 文件里可能有 API Key 明文,权限必须收紧
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp, &path)?;
    Ok(path)
}

pub fn load_session(profile: &str) -> Result<Session> {
    let path = session_path(profile)?;
    let data = fs::read_to_string(&path)
        .with_context(|| format!("未找到已保存的会话: {}", path.display()))?;
    let session: Session =
        serde_json::from_str(&data).with_context(|| format!("会话文件损坏: {}", path.display()))?;
    Ok(session)
}

pub fn delete_session(profile: &str) -> Result<bool> {
    let path = session_path(profile)?;
    if path.exists() {
        fs::remove_file(&path)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// 解析当前 profile 生效的凭据上下文。
///
/// 优先级:
/// 1. 环境变量 `PANEL_API_KEY`(配合 `PANEL_URL`)—— 适合 CI / 容器内一次性使用,不落盘
/// 2. profile 文件里的 `auth` 块 —— 由 `1panel-agent-cli key use` 写入
/// 3. profile 文件里的 cookie 会话 —— 由 `1panel-agent-cli login` 写入
pub fn resolve(profile: &str) -> Result<Session> {
    if let Some(secret) = crate::config::env_api_key() {
        let raw_url = crate::config::env_url().ok_or_else(|| {
            anyhow!("设置了 PANEL_API_KEY,但缺少面板地址: 请同时提供 PANEL_URL")
        })?;
        let (panel_url, url_entrance) = crate::config::split_url(&raw_url)?;
        let entrance = crate::config::env_entrance()
            .or((!url_entrance.is_empty()).then_some(url_entrance))
            .unwrap_or_default();
        return Ok(Session {
            profile: profile.to_string(),
            panel_url,
            entrance,
            username: "(api-key)".to_string(),
            panel_name: String::new(),
            logged_in_at: crate::auth::now_string(),
            insecure: crate::config::env_insecure().unwrap_or(false),
            cookies: vec![],
            auth: Some(ApiKeyAuth::new(
                secret,
                crate::config::env_key_id().unwrap_or_default(),
                crate::config::env_key_sign().unwrap_or_default(),
            )),
        });
    }
    load_session(profile)
}