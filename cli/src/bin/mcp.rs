//! `1panel-mcp`:把 1Panel 面板能力以 MCP over HTTP 暴露出去。
//!
//! 凭据与监听配置全部来自环境变量,见 `.env.mcp.example`。

use anyhow::Result;
use panel_agent_cli::mcp::{self, Config};

#[tokio::main]
async fn main() -> Result<()> {
    let cfg = Config::from_env()?;
    eprintln!("监听方式: {}", mcp::endpoints(&cfg));

    // 允许容器编排直接 `docker stop` 优雅退出
    tokio::select! {
        result = mcp::serve(cfg) => result,
        _ = tokio::signal::ctrl_c() => {
            eprintln!("收到退出信号,正在关闭");
            Ok(())
        }
    }
}
