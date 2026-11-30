use anyhow::{anyhow, Result};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT_LANGUAGE, CONTENT_TYPE};
use std::time::Duration;

use crate::apikey::ApiKeyAuth;
use crate::session::Session;

/// 普通请求超时(秒)
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
/// 长耗时请求超时(秒):容器升级、镜像拉取等由服务端长时间执行的操作。
/// 面板前端对 `/containers/upgrade` 用的是 10 分钟超时,这里对齐。
pub const LONG_TIMEOUT_SECS: u64 = 600;

pub struct PanelClient {
    pub base_url: String,
    pub http: Client,
    /// None 表示匿名探测(doctor 连通性检查),不带签名头。
    auth: Option<ApiKeyAuth>,
}

impl PanelClient {
    /// 匿名客户端:只用于连通性探测。
    pub fn anonymous(base_url: &str, insecure: bool, node: &str, language: &str) -> Result<Self> {
        Self::build(base_url, insecure, node, language, None)
    }

    /// 业务命令统一入口:每个请求都带 API Key 签名头。
    pub fn from_session(session: &Session) -> Result<Self> {
        Self::build(
            &session.panel_url,
            session.insecure,
            &session.node,
            &session.language,
            Some(session.auth.clone()),
        )
    }

    fn build(
        base_url: &str,
        insecure: bool,
        node: &str,
        language: &str,
        auth: Option<ApiKeyAuth>,
    ) -> Result<Self> {
        let base_url = base_url.trim_end_matches('/').to_string();
        let _: reqwest::Url = base_url
            .parse()
            .map_err(|e| anyhow!("非法的面板地址 {base_url}: {e}"))?;
        let mut headers = HeaderMap::new();
        let language = if language.trim().is_empty() { "zh" } else { language.trim() };
        headers.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_str(language).map_err(|e| anyhow!("非法的 language: {e}"))?,
        );
        let node = if node.trim().is_empty() { "local" } else { node.trim() };
        let encoded_node = utf8_percent_encode(node, NON_ALPHANUMERIC).to_string();
        headers.insert(
            HeaderName::from_static("currentnode"),
            HeaderValue::from_str(&encoded_node).map_err(|e| anyhow!("非法的 node: {e}"))?,
        );
        let mut builder = Client::builder()
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .user_agent("1panel-agent-cli")
            .default_headers(headers);
        if insecure {
            builder = builder.danger_accept_invalid_certs(true);
        }
        Ok(Self {
            base_url,
            http: builder.build()?,
            auth,
        })
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}/{}", self.base_url, path.trim_start_matches('/'))
    }

    /// 统一出口:注入签名头(面板侧 API_AUTH=true 时豁免 CSRF),再按需覆盖超时。
    fn finish(&self, rb: RequestBuilder, timeout: Option<Duration>) -> Result<Response> {
        let mut rb = rb;
        if let Some(auth) = &self.auth {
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
        let req = self
            .http
            .post(self.url(path))
            .header(CONTENT_TYPE, "application/json");
        self.finish(req.json(body), timeout_secs.map(Duration::from_secs))
    }

    pub fn post(&self, path: &str) -> Result<Response> {
        self.post_t(path, None)
    }

    pub fn post_t(&self, path: &str, timeout_secs: Option<u64>) -> Result<Response> {
        let req = self.http.post(self.url(path));
        self.finish(req, timeout_secs.map(Duration::from_secs))
    }

    pub fn put_json(&self, path: &str, body: &serde_json::Value) -> Result<Response> {
        let req = self
            .http
            .put(self.url(path))
            .header(CONTENT_TYPE, "application/json");
        self.finish(req.json(body), None)
    }

    pub fn delete(&self, path: &str) -> Result<Response> {
        let req = self.http.delete(self.url(path));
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
        let req = self.http.post(self.url("api/v2/files/upload"));
        self.finish(req.multipart(form), Some(Duration::from_secs(LONG_TIMEOUT_SECS)))
    }
}
