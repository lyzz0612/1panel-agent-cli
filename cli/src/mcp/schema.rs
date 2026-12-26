//! 工具参数描述与 JSON Schema 生成。
//!
//! 每个工具的参数用 `&'static [Param]` 声明,既能生成 MCP 的 `inputSchema`,
//! 也能在 `call_tool` 里做取值与校验,两处共用一份定义。

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    Str,
    Int,
    Bool,
    StrList,
    Obj,
}

impl Ty {
    fn json_type(self) -> &'static str {
        match self {
            Ty::Str => "string",
            Ty::Int => "integer",
            Ty::Bool => "boolean",
            Ty::StrList => "array",
            Ty::Obj => "object",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Param {
    pub name: &'static str,
    pub ty: Ty,
    pub desc: &'static str,
    pub required: bool,
    /// 取值范围说明(枚举),写进 schema 的 description
    pub choices: &'static [&'static str],
}

pub const fn req_str(name: &'static str, desc: &'static str) -> Param {
    Param { name, ty: Ty::Str, desc, required: true, choices: &[] }
}

pub const fn opt_str(name: &'static str, desc: &'static str) -> Param {
    Param { name, ty: Ty::Str, desc, required: false, choices: &[] }
}

pub const fn choice(name: &'static str, desc: &'static str, choices: &'static [&'static str]) -> Param {
    Param { name, ty: Ty::Str, desc, required: false, choices }
}

pub const fn opt_int(name: &'static str, desc: &'static str) -> Param {
    Param { name, ty: Ty::Int, desc, required: false, choices: &[] }
}

pub const fn req_int(name: &'static str, desc: &'static str) -> Param {
    Param { name, ty: Ty::Int, desc, required: true, choices: &[] }
}

pub const fn opt_bool(name: &'static str, desc: &'static str) -> Param {
    Param { name, ty: Ty::Bool, desc, required: false, choices: &[] }
}

pub const fn opt_strs(name: &'static str, desc: &'static str) -> Param {
    Param { name, ty: Ty::StrList, desc, required: false, choices: &[] }
}

pub const fn req_strs(name: &'static str, desc: &'static str) -> Param {
    Param { name, ty: Ty::StrList, desc, required: true, choices: &[] }
}

pub const fn opt_obj(name: &'static str, desc: &'static str) -> Param {
    Param { name, ty: Ty::Obj, desc, required: false, choices: &[] }
}

/// 把参数声明渲染成 JSON Schema。
pub fn schema(params: &[Param]) -> Value {
    let mut props = Map::new();
    let mut required = Vec::new();
    for p in params {
        let mut desc = p.desc.to_string();
        if !p.choices.is_empty() {
            desc.push_str(&format!("(可选 {})", p.choices.join(" / ")));
        }
        let mut prop = json!({ "type": p.ty.json_type(), "description": desc });
        if p.ty == Ty::StrList {
            prop["items"] = json!({ "type": "string" });
        }
        if p.ty == Ty::Obj {
            prop["additionalProperties"] = json!({ "type": "string" });
        }
        props.insert(p.name.to_string(), prop);
        if p.required {
            required.push(json!(p.name));
        }
    }
    json!({
        "type": "object",
        "properties": props,
        "required": required,
        "additionalProperties": false,
    })
}

// ===================== 取值 =====================

pub fn require(args: &Map<String, Value>, name: &str) -> Result<String> {
    match args.get(name).and_then(Value::as_str) {
        Some(v) if !v.trim().is_empty() => Ok(v.trim().to_string()),
        _ => Err(anyhow!(
            "缺少必填参数 {name}。可用 `list_tools` 查看该工具的参数定义"
        )),
    }
}

pub fn string(args: &Map<String, Value>, name: &str) -> Option<String> {
    args.get(name)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|v| !v.is_empty())
}

pub fn int(args: &Map<String, Value>, name: &str, default: i64) -> i64 {
    args.get(name)
        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
        .unwrap_or(default)
}

pub fn get_int(args: &Map<String, Value>, name: &str) -> Option<i64> {
    args.get(name)
        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
}

pub fn boolean(args: &Map<String, Value>, name: &str, default: bool) -> bool {
    match args.get(name) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => matches!(s.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "y" | "on"),
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => default,
    }
}

pub fn strings(args: &Map<String, Value>, name: &str) -> Vec<String> {
    match args.get(name) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .filter(|v| !v.is_empty())
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// `{"KEY": "VALUE"}` 形式的参数,转成 CLI 里的 `KEY=VALUE` 序列。
pub fn key_values(args: &Map<String, Value>, name: &str) -> Vec<(String, String)> {
    match args.get(name) {
        Some(Value::Object(map)) => map
            .iter()
            .map(|(k, v)| {
                let text = match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                (k.clone(), text)
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub fn object(args: &Map<String, Value>, name: &str) -> Option<Value> {
    args.get(name).cloned().filter(|v| !v.is_null())
}
