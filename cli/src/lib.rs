//! 1Panel 面板的领域逻辑库。
//!
//! 这里只放「调用面板 API、组装请求、解析响应」的实现，不做任何输出渲染。
//! 两个前端共用同一份逻辑：
//! - `1panel-agent-cli`（`src/main.rs`）：clap 解析参数，渲染成人读表格或 JSON。
//! - `1panel-mcp`（`src/mcp/`）：MCP over HTTP，参数来自 JSON，直接返回结构化数据。
//!
//! 各域模块的分层约定：
//! - `pub fn xxx(client: &PanelClient, …) -> Result<T>`：取数，返回结构化数据，可被任意前端复用。
//! - `pub fn xxx(profile: &str, …) -> Result<()>`：CLI 专用入口，resolve 凭据并打印结果。

pub mod apikey;
pub mod apps;
pub mod catalog;
pub mod client;
pub mod commands;
pub mod compose;
pub mod config;
pub mod configcmd;
pub mod container;
pub mod cronjob;
pub mod dashboard;
pub mod db;
pub mod doctor;
pub mod files;
pub mod firewall;
pub mod keycmd;
pub mod logs;
pub mod mcp;
pub mod output;
pub mod payload;
pub mod redis;
pub mod session;
pub mod skillcmd;
pub mod task;
pub mod web;
