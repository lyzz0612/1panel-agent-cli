use anyhow::{anyhow, Result};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, CONTENT_TYPE};
use std::io::{BufRead, BufReader, Read};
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

    /// 下载面板主机上的文件到本地(files/download),按块写入,返回字节数。
    ///
    /// 面板出错时仍回 HTTP 200 + JSON 错误体,靠 `Content-Disposition: attachment`
    /// 区分;失败时删掉半成品,不留截断文件。
    pub fn download_to(&self, remote: &str, local: &std::path::Path) -> Result<u64> {
        let rb = self.http.get(self.url("api/v2/files/download")).query(&[("path", remote)]);
        let mut resp = self.finish(rb, Some(Duration::from_secs(LONG_TIMEOUT_SECS)))?;
        let status = resp.status();
        let is_file = resp
            .headers()
            .get(reqwest::header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("attachment"));
        if !status.is_success() || !is_file {
            let text = resp.text().unwrap_or_default();
            return Err(crate::commands::panel_error(status.as_u16(), &text, "api/v2/files/download"));
        }

        crate::payload::ensure_parent(local)?;
        let tmp = crate::payload::tmp_path(local);
        let result = (|| -> Result<u64> {
            let mut out = std::fs::File::create(&tmp).map_err(|e| anyhow!("创建 {} 失败: {e}", tmp.display()))?;
            let n = std::io::copy(&mut resp, &mut out).map_err(|e| anyhow!("下载中断: {e}"))?;
            out.sync_all().ok();
            drop(out);
            std::fs::rename(&tmp, local).map_err(|e| anyhow!("写入 {} 失败: {e}", local.display()))?;
            Ok(n)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }

    /// 以事件流方式 GET,逐行返回 `data:` 内容(容器日志等)。
    ///
    /// 面板对出错的请求仍回 JSON(`{code,message}`),此时直接报错而不是当日志行吐出。
    pub fn stream_lines(
        &self,
        path: &str,
        query: &[(&str, String)],
        timeout_secs: u64,
    ) -> Result<Vec<String>> {
        let rb = self
            .http
            .get(self.url(path))
            .query(query)
            .header(ACCEPT, "text/event-stream");
        let resp = self.finish(rb, Some(Duration::from_secs(timeout_secs)))?;
        let status = resp.status();
        let is_stream = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("text/event-stream") || v.contains("text/plain"));

        // 非流式响应:面板的 JSON 错误体
        if !is_stream {
            let text = resp.text().unwrap_or_default();
            return Err(crate::commands::panel_error(status.as_u16(), &text, path));
        }

        Ok(parse_event_stream(BufReader::new(resp)))
    }
}

/// 解析事件流:`data: xxx` 取冒号后内容(去掉一个前导空格),空行与注释行跳过;
/// 没有 `data:` 前缀的非空行按原样当作一行(兼容纯文本流)。
pub fn parse_event_stream<R: Read>(reader: BufReader<R>) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in reader.split(b'\n') {
        let Ok(raw) = raw else {
            break;
        };
        let line = String::from_utf8_lossy(&raw);
        let line = line.trim_end_matches('\r');

        // SSE 事件之间的空行、以冒号开头的注释
        if line.is_empty() || line.starts_with(':') {
            continue;
        }

        if let Some(rest) = line.strip_prefix("data:") {
            lines.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        } else if !line.starts_with("event:") && !line.starts_with("id:") && !line.starts_with("retry:") {
            lines.push(line.to_string());
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Vec<String> {
        parse_event_stream(BufReader::new(s.as_bytes()))
    }

    #[test]
    fn parses_sse_frames() {
        assert_eq!(parse("data: a\n\ndata: b\n\n"), vec!["a", "b"]);
        // 日志行本身的缩进要保留(只去掉 data: 后的一个空格)
        assert_eq!(parse("data:     at foo\r\n\r\n"), vec!["    at foo"]);
        assert_eq!(parse("data:x\n"), vec!["x"]);
        assert_eq!(parse(": keepalive\nevent: msg\ndata: y\n\n"), vec!["y"]);
    }

    #[test]
    fn accepts_plain_text_stream() {
        assert_eq!(parse("line1\nline2\n"), vec!["line1", "line2"]);
        assert!(parse("").is_empty());
    }

    /// 本地假端点:回一段固定响应;`hold` 为真时发完不关连接。
    fn fake_server(content_type: &'static str, body: &'static str, hold: bool) -> String {
        use std::io::Write;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = std::io::Read::read(&mut sock, &mut buf);
            let head = if hold {
                format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nTransfer-Encoding: chunked\r\n\r\n")
            } else {
                format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
            };
            sock.write_all(head.as_bytes()).unwrap();
            if hold {
                // 只发一个分块,不发结束块,模拟不会自行结束的流
                write!(sock, "{:x}\r\n{body}\r\n", body.len()).unwrap();
                sock.flush().unwrap();
                std::thread::sleep(Duration::from_secs(10));
            } else {
                sock.write_all(body.as_bytes()).unwrap();
            }
        });
        format!("http://{addr}")
    }

    /// 带自定义响应头的假端点(一次性)。
    fn fake_raw(head_extra: &'static str, body: &'static [u8]) -> String {
        use std::io::Write;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = std::io::Read::read(&mut sock, &mut buf);
            let head = format!(
                "HTTP/1.1 200 OK\r\n{head_extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            sock.write_all(head.as_bytes()).unwrap();
            sock.write_all(body).unwrap();
        });
        format!("http://{addr}")
    }

    #[test]
    fn download_writes_exact_bytes() {
        const BODY: &[u8] = b"\x00\x01\xFFbinary\r\n";
        let base = fake_raw(
            "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=x.bin\r\n",
            BODY,
        );
        let client = PanelClient::anonymous(&base, false, "", "").unwrap();
        let local = std::env::temp_dir().join(format!("pac-dl-{}.bin", std::process::id()));
        let n = client.download_to("/opt/x.bin", &local).unwrap();
        assert_eq!(n, BODY.len() as u64);
        assert_eq!(std::fs::read(&local).unwrap(), BODY);
        let _ = std::fs::remove_file(&local);
    }

    #[test]
    fn download_json_error_leaves_no_file() {
        let base = fake_raw(
            "Content-Type: application/json\r\n",
            br#"{"code":500,"message":"open /x: no such file or directory"}"#,
        );
        let client = PanelClient::anonymous(&base, false, "", "").unwrap();
        let local = std::env::temp_dir().join(format!("pac-dl-err-{}.bin", std::process::id()));
        let e = client.download_to("/x", &local).unwrap_err().to_string();
        assert!(e.contains("no such file"), "{e}");
        assert!(!local.exists());
        assert!(!crate::payload::tmp_path(&local).exists());
    }

    #[test]
    fn stream_lines_reads_sse_endpoint() {
        let base = fake_server("text/event-stream", "data: a\n\ndata: b\n\n", false);
        let client = PanelClient::anonymous(&base, false, "", "").unwrap();
        let lines = client.stream_lines("api/v2/x", &[], 5).unwrap();
        assert_eq!(lines, vec!["a", "b"]);
    }

    #[test]
    fn stream_lines_reports_json_error_body() {
        let base = fake_server("application/json", r#"{"code":500,"message":"boom"}"#, false);
        let client = PanelClient::anonymous(&base, false, "", "").unwrap();
        let err = client.stream_lines("api/v2/x", &[], 5).unwrap_err().to_string();
        assert!(err.contains("boom"), "{err}");
    }

    #[test]
    fn stream_lines_stops_on_idle_stream() {
        let base = fake_server("text/event-stream", "data: only\n\n", true);
        let client = PanelClient::anonymous(&base, false, "", "").unwrap();
        let started = std::time::Instant::now();
        let lines = client.stream_lines("api/v2/x", &[], 2).unwrap();
        assert_eq!(lines, vec!["only"]);
        assert!(started.elapsed() < Duration::from_secs(8), "{:?}", started.elapsed());
    }
}
