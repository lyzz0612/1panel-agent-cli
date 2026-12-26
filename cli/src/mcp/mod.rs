//! MCP 服务:对外只暴露 `list_tools` 与 `call_tool` 两个工具。
//!
//! 为什么只暴露两个:MCP 客户端会把每个工具的定义塞进上下文,70+ 个工具的
//! schema 会显著挤占预算。这里改成「先查目录、再调用」的两步收敛,
//! 目录本身也支持按域切片与 detail=summary,进一步省上下文。

pub mod registry;
pub mod schema;
pub mod tool;
pub mod tools;

use std::sync::Arc;

use anyhow::{anyhow, Result};
use axum::{
    extract::{Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use rmcp::{
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, InitializeResult,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, Tool,
    },
    service::RequestContext,
    transport::{StreamableHttpServerConfig, StreamableHttpService},
    transport::streamable_http_server::session::local::LocalSessionManager,
    ErrorData as McpError, RoleServer, ServerHandler,
};
use serde_json::{json, Map, Value};

use crate::mcp::registry::TOOLS;
use crate::mcp::schema::schema;

/// 服务配置,全部来自环境变量。
pub struct Config {
    pub token: String,
    pub readonly: bool,
    pub bind: String,
    pub allowed_hosts: Vec<String>,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let token = std::env::var("MCP_TOKEN").unwrap_or_default();
        if token.trim().is_empty() {
            return Err(anyhow!(
                "缺少 MCP_TOKEN:HTTP 入口必须鉴权,请设置一个随机串作为 Bearer token"
            ));
        }
        let host = std::env::var("MCP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
        let port = std::env::var("MCP_PORT").unwrap_or_else(|_| "8787".into());
        let readonly = matches!(
            std::env::var("MCP_READONLY").unwrap_or_default().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );

        // 容器里 Host 头由客户端决定(可能是容器名也可能是反代域名),
        // 空列表表示不做 DNS rebinding 校验,鉴权由 Bearer token 兜底。
        // 需要收紧时用 MCP_ALLOWED_HOSTS 指定,逗号分隔,如 "mcp.example.com,localhost"。
        let allowed_hosts = std::env::var("MCP_ALLOWED_HOSTS")
            .ok()
            .map(|raw| raw.trim().to_string())
            .filter(|raw| !raw.is_empty() && raw != "*")
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        Ok(Config {
            token: token.trim().to_string(),
            readonly,
            bind: format!("{host}:{port}"),
            allowed_hosts,
        })
    }
}

#[derive(Clone)]
struct PanelServer {
    cfg: Arc<Config>,
}

impl ServerHandler for PanelServer {
    fn get_info(&self) -> InitializeResult {
        InitializeResult::new(
            ServerCapabilities::builder().enable_tools().build(),
        )
        .with_server_info(Implementation::new("1panel-mcp", env!("CARGO_PKG_VERSION")))
        .with_instructions(
            "1Panel 面板的 MCP 入口。先用 list_tools(type=all 或某个域) 查目录,\
             再用 call_tool(name, arguments) 调用。长任务会返回 taskID,用 task.wait 跟踪。"
                .to_string(),
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let tools = vec![
            Tool::new(
                "list_tools",
                "列出可调用的 1panel 工具。type 传 all / 域名(system、container、apps、db、redis、web、compose、firewall、key、api) / read / write;detail=summary 只给名字、摘要与读写标记,detail=full 附带参数 JSON Schema。",
                object_schema(json!({
                    "type": "object",
                    "properties": {
                        "type": {
                            "type": "string",
                            "description": "all | 域名 | read | write,默认 all"
                        },
                        "detail": {
                            "type": "string",
                            "description": "summary(默认)只列名字与摘要,full 附带参数 schema",
                            "enum": ["summary", "full"]
                        }
                    },
                    "additionalProperties": false
                })),
            ),
            Tool::new(
                "call_tool",
                "调用 list_tools 返回的某个工具。name 形如 container.updates,arguments 按该工具的参数定义传。",
                object_schema(serde_json::json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "工具名,如 container.updates" },
                        "arguments": { "type": "object", "description": "工具参数" }
                    },
                    "required": ["name"],
                    "additionalProperties": false
                })),
            ),
        ];
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let cfg = self.cfg.clone();
        let name = request.name.to_string();
        let args = request.arguments.unwrap_or_default();

        let outcome = tokio::task::spawn_blocking(move || run(&cfg, &name, &args))
            .await
            .map_err(|e| McpError::internal_error(format!("工具执行线程异常: {e}"), None))?;

        Ok(match outcome {
            Ok(value) => CallToolResult::structured(value).into(),
            Err(e) => CallToolResult::structured_error(json!({
                "ok": false,
                "error": format!("{e:#}"),
            }))
            .into(),
        })
    }
}

fn object_schema(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// 同步执行(面板客户端是阻塞的,统一在 spawn_blocking 里跑)。
fn run(cfg: &Config, name: &str, args: &Map<String, Value>) -> Result<Value> {
    match name {
        "list_tools" => {
            let kind = args
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("all")
                .trim()
                .to_ascii_lowercase();
            let detail = args
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or("summary")
                .trim()
                .to_ascii_lowercase();
            Ok(list_catalog(&kind, &detail, cfg.readonly))
        }
        "call_tool" => {
            let inner = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("call_tool 缺少 name 参数"))?;
            let inner_args = args
                .get("arguments")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            dispatch(cfg, inner, &inner_args)
        }
        // 容错:允许直接以真实工具名调用(等价于 call_tool 的简写)。
        other => dispatch(cfg, other, args),
    }
}

fn dispatch(cfg: &Config, name: &str, args: &Map<String, Value>) -> Result<Value> {
    let tool = registry::find(name).ok_or_else(|| {
        let hints = registry::suggestions(name);
        if hints.is_empty() {
            anyhow!("未知工具 {name}。先用 list_tools 查看可用工具")
        } else {
            anyhow!(
                "未知工具 {name}。相近的有: {};先用 list_tools 确认",
                hints.join(", ")
            )
        }
    })?;

    if tool.write && cfg.readonly {
        return Err(anyhow!(
            "服务运行在只读模式(MCP_READONLY),拒绝执行写操作 {}",
            tool.name
        ));
    }

    let session = crate::session::from_env()?;
    let mut value = (tool.run)(&session, args)?;
    if let Value::Object(map) = &mut value {
        map.entry("tool").or_insert_with(|| json!(tool.name));
    }
    Ok(value)
}

/// 生成工具目录。`detail=summary` 时不带 schema,避免一次吐几十 KB。
fn list_catalog(kind: &str, detail: &str, readonly: bool) -> Value {
    let full = detail == "full";
    let mut items = Vec::new();
    for tool in TOOLS {
        if tool.write && readonly {
            continue;
        }
        let keep = match kind {
            "all" | "" => true,
            "read" => !tool.write,
            "write" => tool.write,
            domain => tool.domain == domain,
        };
        if !keep {
            continue;
        }
        let mut entry = json!({
            "name": tool.name,
            "domain": tool.domain,
            "summary": tool.summary,
            "write": tool.write,
            "long_running": tool.long_running,
        });
        if full {
            entry["params"] = schema(tool.params);
        }
        items.push(entry);
    }

    json!({
        "tools": items,
        "count": items.len(),
        "domains": registry::domains(),
        "detail": if full { "full" } else { "summary" },
        "type": kind,
        "readonly": readonly,
        "usage": "call_tool(name, arguments)",
    })
}

/// Bearer 鉴权中间件。
async fn require_token(
    State(cfg): State<Arc<Config>>,
    request: Request,
    next: Next,
) -> Response {
    let provided = request
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or_default();

    if !constant_time_eq(provided.as_bytes(), cfg.token.as_bytes()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid or missing Bearer token" })),
        )
            .into_response();
    }
    next.run(request).await
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn healthz() -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "name": "1panel-mcp",
        "version": env!("CARGO_PKG_VERSION"),
        "tools": TOOLS.len(),
    }))
}

/// 启动 HTTP 服务(阻塞到进程退出)。
pub async fn serve(cfg: Config) -> Result<()> {
    // 启动即校验凭据齐全(只查环境变量,不探测面板),避免带着错配置上线。
    crate::session::from_env()?;

    let cfg = Arc::new(cfg);
    let allowed = cfg.allowed_hosts.clone();

    let service = StreamableHttpService::new(
        {
            let cfg = cfg.clone();
            move || Ok(PanelServer { cfg: cfg.clone() })
        },
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(allowed),
    );

    let protected = Router::new()
        .nest_service("/mcp", service)
        .layer(middleware::from_fn_with_state(cfg.clone(), require_token));

    let app = Router::new()
        .route("/healthz", get(healthz))
        .merge(protected)
        .with_state(cfg.clone());

    let listener = tokio::net::TcpListener::bind(&cfg.bind).await?;
    eprintln!(
        "1panel-mcp 已启动: http://{}  ({} 个工具, 只读={})",
        cfg.bind,
        TOOLS.len(),
        cfg.readonly
    );
    axum::serve(listener, app).await?;
    Ok(())
}

/// 供 bin 打印的一行帮助。
pub fn endpoints(cfg: &Config) -> String {
    format!("POST {}/mcp (Bearer) | GET /healthz", cfg.bind)
}
