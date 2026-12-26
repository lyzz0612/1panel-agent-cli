//! 工具定义与共用小工具。

use anyhow::Result;
use serde_json::{json, Map, Value};

use crate::client::PanelClient;
use crate::mcp::schema::Param;
use crate::session::Session;

/// 一个可被 `call_tool` 调用的工具。
pub struct ToolSpec {
    /// `domain.action`,如 `container.updates`
    pub name: &'static str,
    /// 所属域,`list_tools(type=...)` 按它切片
    pub domain: &'static str,
    pub summary: &'static str,
    /// 会改变面板状态
    pub write: bool,
    /// 面板侧是异步长任务(返回 taskID,需配合 task.wait)
    pub long_running: bool,
    pub params: &'static [Param],
    pub run: fn(&Session, &Map<String, Value>) -> Result<Value>,
}

/// 从会话构造面板客户端(每个工具一次,签名头按请求现算)。
pub fn client(session: &Session) -> Result<PanelClient> {
    PanelClient::from_session(session)
}

/// 写操作的统一成功体。
pub fn ok() -> Value {
    json!({ "ok": true })
}
