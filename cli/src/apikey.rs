//! 1Panel API Key 鉴权与 key 管理。
//!
//! 面板侧实现见 `core/app/auth/api_auth.go`(dev-v2):
//! - 请求头:`1Panel-Timestamp`、`1Panel-Token`,可选 `1Panel-Key-ID`、
//!   `1Panel-Signature-Version`
//! - md5 形态:`md5("1panel" + secret + timestamp)`
//! - HMAC 形态:`HMAC-SHA256(secret, "1panel:" + timestamp)`
//! - 时间戳窗口:`ApiKeyValidityTime`(分钟),0 表示不校验;允许 +60s 时钟偏差
//! - IP 白名单为空时**一律拒绝**,必须包含调用方出口 IP

use anyhow::{anyhow, Result};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// 签名版本。Auto 走面板默认分支(等价 md5 且不发版本头),兼容最老的 v2.2.x。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignVersion {
    Auto,
    Md5,
    Hmac,
}

impl SignVersion {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "md5" | "v1" => Ok(Self::Md5),
            "hmac" | "hmac-sha256" | "sha256" => Ok(Self::Hmac),
            other => Err(anyhow!(
                "不支持的签名版本 {other:?}(可选 auto / md5 / hmac-sha256)"
            )),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Md5 => "md5",
            Self::Hmac => "hmac-sha256",
        }
    }

    /// 需要发给面板的 `1Panel-Signature-Version` 值;Auto 不发。
    fn header_value(&self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Md5 => Some("md5"),
            Self::Hmac => Some("hmac-sha256"),
        }
    }
}

/// 保存在 profile 文件或环境变量里的 API Key 凭据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyAuth {
    /// 面板 key ID。给了就能直达,省掉面板遍历所有 key 逐个试。
    #[serde(default)]
    pub key_id: String,
    /// 明文 secret。仅存于 0600 的 profile 文件或环境变量。
    pub secret: String,
    /// auto / md5 / hmac-sha256,空等同 auto。
    #[serde(default)]
    pub sign: String,
}

impl ApiKeyAuth {
    pub fn new(secret: impl Into<String>, key_id: impl Into<String>, sign: impl Into<String>) -> Self {
        Self {
            key_id: key_id.into(),
            secret: secret.into(),
            sign: sign.into(),
        }
    }

    pub fn sign_version(&self) -> SignVersion {
        SignVersion::parse(&self.sign).unwrap_or(SignVersion::Auto)
    }

    /// 脱敏展示:保留首尾各 4 位。
    pub fn masked(&self) -> String {
        mask_secret(&self.secret)
    }
}

pub fn mask_secret(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 8 {
        return "*".repeat(chars.len());
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}{}{tail}", "*".repeat(chars.len() - 8))
}

pub fn now_ts() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn md5_token(secret: &str, ts: i64) -> String {
    let digest = md5::compute(format!("1panel{secret}{ts}").as_bytes());
    format!("{digest:x}")
}

fn hmac_token(secret: &str, ts: i64) -> Result<String> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes())
        .map_err(|e| anyhow!("初始化 HMAC 失败: {e}"))?;
    mac.update(format!("1panel:{ts}").as_bytes());
    Ok(hex::encode(mac.finalize().into_bytes()))
}

/// 计算某个时间戳下的 token。
pub fn token(secret: &str, ts: i64, sign: SignVersion) -> Result<String> {
    match sign {
        // Auto 与 Md5 都用 md5 算法;区别只在是否显式声明版本头
        SignVersion::Auto | SignVersion::Md5 => Ok(md5_token(secret, ts)),
        SignVersion::Hmac => hmac_token(secret, ts),
    }
}

/// 生成一次请求需要的鉴权头。时间戳在调用瞬间取,避免长任务里窗口过期。
pub fn headers(auth: &ApiKeyAuth) -> Vec<(&'static str, String)> {
    let sign = auth.sign_version();
    let ts = now_ts();
    let token = token(&auth.secret, ts, sign).unwrap_or_default();
    let mut out = vec![
        ("1Panel-Timestamp", ts.to_string()),
        ("1Panel-Token", token),
    ];
    if !auth.key_id.trim().is_empty() {
        out.push(("1Panel-Key-ID", auth.key_id.trim().to_string()));
    }
    if let Some(v) = sign.header_value() {
        out.push(("1Panel-Signature-Version", v.to_string()));
    }
    out
}

/// 把面板的鉴权错误翻成能直接照做的中文说明。
///
/// 注意:面板返回的 `message` 是 **i18n 本地化文本**(`i18n.GetMsgWithDetail`),
/// 并非键名。因此这里同时兼容两种形态:直接命中键名,或命中中英文关键词。
/// 无论如何都会把面板原文附在末尾,便于对方自查。
pub fn explain_auth_error(code: i64, message: &str) -> Option<String> {
    let raw = message.trim();
    let lower = raw.to_lowercase();
    let hit = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));

    let hint: &str = if raw == "ErrApiConfigIPInvalid"
        || hit(&["ip 白名单", "ip白名单", "ip whitelist", "whitelist", "trustedproxies"])
    {
        "本机出口 IP 不在该 key 的 IP 白名单内。这是面板侧配置(CLI 不探测也不自动改写),\
         请到 面板 → 设置 → API 接口 补齐,注意 NAT/反向代理后的真实出口 IP"
    } else if raw == "ErrApiConfigKeyTimeInvalid"
        || hit(&["时间戳", "timestamp", "有效期"])
    {
        "签名时间戳超出面板允许窗口。1) 本机时钟是否准确(允许偏差 < 60s);\
         2) 该 key 的「API 密钥有效期」是否过短(0 表示不校验时间戳)"
    } else if raw == "ErrNotLogin" || hit(&["未登录", "not login"]) {
        "该接口不接受 API Key 鉴权(面板对部分接口强制要求登录会话),本工具无法调用,请在面板网页上操作"    } else if raw == "ErrApiConfigKeyExpired" || hit(&["已过期", "expired"]) {
        "该 key 已过期,请在面板重新创建或延长有效期"
    } else if raw == "ErrApiConfigStatusInvalid"
        || hit(&["已吊销", "被禁用", "已禁用", "revoked", "disabled"])
    {
        "该 key 状态不可用(被禁用/吊销,或所属账号失效),或面板未启用 API 接口"
    } else if raw == "ErrApiConfigKeyInvalid" || hit(&["密钥无效", "key invalid", "签名错误"]) {
        "key 校验未通过:secret 是否完整(不要带空格/换行)、--key-id 是否指向同一把 key"

    } else if code == 401 || code == 403 {
        // 兜底:鉴权失败但拿不到具体原因时,给出三分支清单
        "凭据被拒绝。依次排查:1) key 的 IP 白名单是否包含本机出口 IP;\
         2) 本机与面板的时钟偏差是否超过 60s(或该 key 的有效期设置为 0 以外的小值);\
         3) secret / key-id 是否正确、key 是否被吊销或过期"
    } else {
        return None;
    };

    Some(format!("{hint}\n面板原文 (code={code}): {raw}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_token_matches_panel_formula() {
        // 面板侧:  md5("1panel" + apiKey + timestamp)
        let expected = format!("{:x}", md5::compute("1panel".to_string() + "s3cret" + "1700000000"));
        assert_eq!(token("s3cret", 1700000000, SignVersion::Md5).unwrap(), expected);
        // auto 与 md5 用同一算法(区别只在是否发送版本头)
        assert_eq!(token("s3cret", 1700000000, SignVersion::Auto).unwrap(), expected);
    }

    #[test]
    fn hmac_token_differs_from_md5_and_is_stable() {
        let md5_t = token("s3cret", 1700000000, SignVersion::Md5).unwrap();
        let hmac_t = token("s3cret", 1700000000, SignVersion::Hmac).unwrap();
        assert_ne!(md5_t, hmac_t);
        assert_eq!(hmac_t.len(), 64, "HMAC-SHA256 十六进制应为 64 字符");
        assert_eq!(hmac_t, token("s3cret", 1700000000, SignVersion::Hmac).unwrap());
        // 时间戳变化必须导致 token 变化(否则重放窗口失效)
        assert_ne!(hmac_t, token("s3cret", 1700000001, SignVersion::Hmac).unwrap());
    }

    #[test]
    fn headers_include_key_id_and_version_only_when_set() {
        let auto = ApiKeyAuth::new("s", "", "");
        let names: Vec<&str> = headers(&auto).iter().map(|(k, _)| *k).collect();
        assert!(names.contains(&"1Panel-Token"));
        assert!(names.contains(&"1Panel-Timestamp"));
        assert!(!names.contains(&"1Panel-Key-ID"));
        assert!(!names.contains(&"1Panel-Signature-Version"));

        let explicit = ApiKeyAuth::new("s", "7", "hmac-sha256");
        let h = headers(&explicit);
        let get = |n: &str| h.iter().find(|(k, _)| *k == n).map(|(_, v)| v.clone());
        assert_eq!(get("1Panel-Key-ID").as_deref(), Some("7"));
        assert_eq!(get("1Panel-Signature-Version").as_deref(), Some("hmac-sha256"));
    }

    #[test]
    fn sign_version_parsing_accepts_aliases_and_rejects_junk() {
        assert_eq!(SignVersion::parse("").unwrap(), SignVersion::Auto);
        assert_eq!(SignVersion::parse("v1").unwrap(), SignVersion::Md5);
        assert_eq!(SignVersion::parse("HMAC").unwrap(), SignVersion::Hmac);
        assert!(SignVersion::parse("sha1").is_err());
    }

    #[test]
    fn auth_error_hints_work_for_keys_and_localized_text() {
        // 键名形态
        let by_key = explain_auth_error(401, "ErrApiConfigIPInvalid").unwrap();
        assert!(by_key.contains("IP 白名单"));
        // 本地化文本形态(面板真正返回的样子)
        let by_text = explain_auth_error(401, "API 密钥的 IP 白名单不包含当前 IP").unwrap();
        assert!(by_text.contains("IP 白名单"));
        assert!(by_text.contains("面板原文"));
        // 时间戳
        let ts = explain_auth_error(401, "签名时间戳已失效").unwrap();
        assert!(ts.contains("时间戳"));
        // 401 兜底必须给出三条排查方向
        let fallback = explain_auth_error(401, "some unexpected text").unwrap();
        assert!(fallback.contains("IP 白名单"));
        assert!(fallback.contains("时钟"));
        // 「用户未登录: 当前会话已过期」是会话类错误,不能被当成 key 过期
        let session = explain_auth_error(401, "用户未登录: 当前会话已过期！").unwrap();
        assert!(session.contains("不接受 API Key"), "{session}");
        // 非鉴权类错误不该被解释
        assert!(explain_auth_error(500, "数据库连接失败").is_none());
    }
}