use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::cookie::CookieStore;
use reqwest::cookie::Jar;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT_LANGUAGE, CONTENT_TYPE};
use std::sync::Arc;
use std::time::Duration;

use crate::apikey::ApiKeyAuth;
use crate::crypto::url_decode;
use crate::session::{CookieData, Session};

/// 普通请求超时(秒)
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
/// 长耗时请求超时(秒):容器升级、镜像拉取等由服务端长时间执行的操作。
/// 面板前端对 `/containers/upgrade` 用的是 10 分钟超时,这里对齐。
pub const LONG_TIMEOUT_SECS: u64 = 600;

/// 面板凭据形态:会话 cookie 或 API Key(签名头)。
#[derive(Debug, Clone)]
pub enum Credential {
    Session,
    ApiKey(ApiKeyAuth),
}

pub struct PanelClient {
    pub base_url: String,
    pub http: Client,
    pub jar: Arc<Jar>,
    pub credential: Credential,
}

impl PanelClient {
    /// 传统构造:显式 base_url + 可选 cookies(会话模式)。
    /// 登录前的匿名请求(获取设置、公钥、验证码)也用它。
    pub fn new(base_url: &str, cookies: Option<&[CookieData]>, insecure: bool) -> Result<Self> {
        let base_url = base_url.trim_end_matches('/').to_string();
        let url = base_url
            .parse()
            .map_err(|e| anyhow!("非法的面板地址 {base_url}: {e}"))?;
        let jar = Arc::new(Jar::default());
        if let Some(cookies) = cookies {
            for c in cookies {
                jar.add_cookie_str(&format!("{}={}", c.name, c.value), &url);
            }
        }
        let mut builder = Client::builder()
            .cookie_store(true)
            .cookie_provider(jar.clone())
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .user_agent("1panel-agent-cli");
        let mut headers = HeaderMap::new();
        let language = std::env::var(crate::config::ENV_LANGUAGE).unwrap_or_else(|_| "zh".into());
        headers.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_str(&language).map_err(|e| anyhow!("非法的 PANEL_LANGUAGE: {e}"))?,
        );
        let node = std::env::var(crate::config::ENV_NODE).unwrap_or_else(|_| "local".into());
        let encoded_node = utf8_percent_encode(&node, NON_ALPHANUMERIC).to_string();
        headers.insert(
            HeaderName::from_static("currentnode"),
            HeaderValue::from_str(&encoded_node).map_err(|e| anyhow!("非法的 PANEL_NODE: {e}"))?,
        );
        builder = builder.default_headers(headers);
        if insecure {
            builder = builder.danger_accept_invalid_certs(true);
        }
        let http = builder.build()?;
        Ok(Self {
            base_url,
            http,
            jar,
            credential: Credential::Session,
        })
    }

    /// 由已解析的凭据上下文构造:带 auth 块走 API Key 签名,否则走会话 cookie。
    /// 这是业务命令统一入口,保证 key 模式对全部子命令生效。
    pub fn from_session(session: &Session) -> Result<Self> {
        let mut client = Self::new(
            &session.panel_url,
            Some(&session.cookies),
            session.insecure,
        )?;
        if let Some(auth) = &session.auth {
            client.credential = Credential::ApiKey(auth.clone());
        }
        Ok(client)
    }

    pub fn is_api_key(&self) -> bool {
        matches!(self.credential, Credential::ApiKey(_))
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}/{}", self.base_url, path.trim_start_matches('/'))
    }

    pub fn cookies(&self) -> Vec<CookieData> {
        let Ok(url) = self.base_url.parse() else {
            return vec![];
        };
        let Some(header) = self.jar.cookies(&url) else {
            return vec![];
        };
        let Ok(value) = header.to_str() else {
            return vec![];
        };
        value
            .split(';')
            .filter_map(|kv| {
                let (name, val) = kv.trim().split_once('=')?;
                Some(CookieData {
                    name: name.to_string(),
                    value: val.to_string(),
                })
            })
            .collect()
    }

    pub fn cookie(&self, name: &str) -> Option<String> {
        self.cookies()
            .into_iter()
            .find(|c| c.name == name)
            .map(|c| c.value)
    }

    /// The RSA public key is served as the `panel_public_key` cookie, whose
    /// value is a URL-encoded base64 PEM block.
    pub fn public_key_pem(&self) -> Result<String> {
        let raw = self
            .cookie("panel_public_key")
            .ok_or_else(|| anyhow!("未能从面板获取 RSA 公钥 (panel_public_key cookie)"))?;
        let decoded = url_decode(&raw)?;
        let pem = BASE64
            .decode(decoded.as_bytes())
            .map_err(|e| anyhow!("解码面板公钥失败: {e}"))?;
        Ok(String::from_utf8(pem)?)
    }

    pub fn csrf_header(&self) -> Option<HeaderValue> {
        self.cookie("pcsrftoken")
            .and_then(|v| HeaderValue::from_str(&v).ok())
    }

    /// 统一出口:按凭据形态注入请求头,再按需覆盖超时。
    fn finish(&self, rb: RequestBuilder, timeout: Option<Duration>) -> Result<Response> {
        let mut rb = rb;
        if let Credential::ApiKey(auth) = &self.credential {
            // API Key 模式:面板侧 API_AUTH=true 时 CSRF 检查被豁免,
            // 因此只需要签名三/四件套。
            for (name, value) in crate::apikey::headers(auth) {
                rb = rb.header(name, value);
            }
        }
        if let Some(t) = timeout {
            rb = rb.timeout(t);
        }
        Ok(rb.send()?)
    }

    pub fn get(&self, path: &str) -> Result<Response> {
        self.get_t(path, None)
    }

    pub fn get_t(&self, path: &str, timeout_secs: Option<u64>) -> Result<Response> {
        let rb = self.http.get(self.url(path));
        self.finish(rb, timeout_secs.map(Duration::from_secs))
    }

    pub fn post_json(&self, path: &str, body: &serde_json::Value) -> Result<Response> {
        self.post_json_t(path, body, None)
    }

    pub fn post_json_t(
        &self,
        path: &str,
        body: &serde_json::Value,
        timeout_secs: Option<u64>,
    ) -> Result<Response> {
        let mut req = self.http.post(self.url(path));
        req = req.header(CONTENT_TYPE, "application/json");
        if !self.is_api_key() {
            if let Some(csrf) = self.csrf_header() {
                req = req.header("X-CSRF-Token", csrf);
            }
        }
        self.finish(req.json(body), timeout_secs.map(Duration::from_secs))
    }

    /// Build a POST request without the CSRF header (used by the anonymous
    /// login endpoints).
    pub fn post_json_no_csrf(&self, path: &str) -> RequestBuilder {
        self.http
            .post(self.url(path))
            .header(CONTENT_TYPE, "application/json")
    }

    pub fn post(&self, path: &str) -> Result<Response> {
        self.post_t(path, None)
    }

    pub fn post_t(&self, path: &str, timeout_secs: Option<u64>) -> Result<Response> {
        let mut req = self.http.post(self.url(path));
        if !self.is_api_key() {
            if let Some(csrf) = self.csrf_header() {
                req = req.header("X-CSRF-Token", csrf);
            }
        }
        self.finish(req, timeout_secs.map(Duration::from_secs))
    }

    pub fn put_json(&self, path: &str, body: &serde_json::Value) -> Result<Response> {
        let mut req = self.http.put(self.url(path));
        req = req.header(CONTENT_TYPE, "application/json");
        if !self.is_api_key() {
            if let Some(csrf) = self.csrf_header() {
                req = req.header("X-CSRF-Token", csrf);
            }
        }
        self.finish(req.json(body), None)
    }

    pub fn delete(&self, path: &str) -> Result<Response> {
        let mut req = self.http.delete(self.url(path));
        if !self.is_api_key() {
            if let Some(csrf) = self.csrf_header() {
                req = req.header("X-CSRF-Token", csrf);
            }
        }
        self.finish(req, None)
    }

    /// Multipart 上传文件到面板指定目录(files/upload)
    pub fn upload_file(
        &self,
        dest_dir: &str,
        file_path: &std::path::Path,
        overwrite: bool,
    ) -> Result<Response> {
        let form = reqwest::blocking::multipart::Form::new()
            .file("file", file_path)
            .map_err(|e| anyhow!("读取本地文件失败: {e}"))?
            .text("path", dest_dir.to_string())
            .text("overwrite", overwrite.to_string());
        let mut req = self.http.post(self.url("api/v2/files/upload"));
        if !self.is_api_key() {
            if let Some(csrf) = self.csrf_header() {
                req = req.header("X-CSRF-Token", csrf);
            }
        }
        self.finish(req.multipart(form), Some(Duration::from_secs(LONG_TIMEOUT_SECS)))
    }
}