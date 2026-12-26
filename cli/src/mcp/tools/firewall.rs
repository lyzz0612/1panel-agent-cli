//! 防火墙域:系统防火墙规则与 Docker 端口守护。
//!
//! 面板有新(统一规则)/旧(hosts/firewall 稳定接口)两套 API,
//! 这里复用 `firewall` 模块的自适应逻辑,只在需要结构化输出时自己取数。

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};

use crate::firewall::{self, address_eq, field, ip_rules, port_rules, protocol_eq, validate_strategy, BASE};
use crate::mcp::schema::{require, string, strings};
use crate::mcp::tool::client;
use crate::session::Session;

pub fn status(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let base = firewall::firewall_base(&c)?;
    let mut doc = json!({ "base": base["data"] });
    if firewall::supports_unified_api(&c) {
        let resp = firewall::response_json(
            c.get(&format!("{BASE}/settings"))?,
            "查询防火墙后端设置失败",
        )?;
        doc["settings"] = resp["data"].clone();
    }
    Ok(doc)
}

pub fn operate(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let op = require(args, "operation")?;
    let mapped = match op.as_str() {
        "start" => "start",
        "stop" => "stop",
        "restart" => "restart",
        "allow-ping" => "disableBanPing",
        "ban-ping" => "enableBanPing",
        other => return Err(anyhow!("不支持的操作 {other}(可选 start / stop / restart / allow-ping / ban-ping)")),
    };
    firewall::post_json(
        &c,
        &format!("{BASE}/operate"),
        &json!({ "operation": mapped, "withDockerRestart": false }),
        "操作防火墙失败",
    )?;
    Ok(json!({ "ok": true, "operation": op }))
}

pub fn list(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let kind = string(args, "type")
        .unwrap_or_else(|| "port".into())
        .to_ascii_lowercase();
    let info = string(args, "info").unwrap_or_default();
    let strategy = string(args, "strategy").unwrap_or_default();

    if firewall::supports_unified_api(&c) {
        if kind == "forward" {
            let data = firewall::post_json(
                &c,
                &format!("{BASE}/forward/search"),
                &json!({ "page": 1, "pageSize": 500, "info": info, "status": "", "strategy": strategy }),
                "查询端口转发失败",
            )?;
            return Ok(json!({
                "type": kind,
                "items": data["data"]["items"],
                "total": data["data"]["total"],
                "api": "unified",
            }));
        }
        let provider = firewall::firewall_provider(&c)?;
        let items = firewall::unified_inventory(&c, &provider, &info)?;
        let n = items.len();
        return Ok(json!({
            "type": kind,
            "items": items,
            "total": n,
            "provider": provider,
            "api": "unified",
        }));
    }

    let data = firewall::post_json(
        &c,
        &format!("{BASE}/search"),
        &json!({ "page": 1, "pageSize": 500, "strategy": strategy, "info": info, "type": kind }),
        "查询防火墙规则失败",
    )?;
    Ok(json!({
        "type": kind,
        "items": data["data"]["items"],
        "total": data["data"]["total"],
        "api": "stable",
    }))
}

fn port_options(args: &Map<String, Value>) -> firewall::PortOptions {
    firewall::PortOptions {
        protocol: string(args, "protocol").unwrap_or_else(|| "tcp".into()),
        strategy: string(args, "strategy").unwrap_or_else(|| "accept".into()),
        source: string(args, "source").unwrap_or_default(),
        desc: string(args, "desc").unwrap_or_default(),
    }
}

pub fn port_add(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let port = require(args, "port")?;
    let opts = port_options(args);
    if firewall::supports_unified_api(&c) {
        let provider = firewall::firewall_provider(&c)?;
        firewall::unified_create(
            &c,
            port_rules(&provider, &port, &opts)?,
            &format!("端口规则 {port}/{}", opts.protocol),
        )?;
    } else {
        firewall::stable_port(&c, "add", &port, &opts)?;
    }
    Ok(json!({ "ok": true, "port": port, "protocol": opts.protocol, "strategy": opts.strategy }))
}

pub fn port_delete(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let port = require(args, "port")?;
    let opts = port_options(args);
    if !firewall::supports_unified_api(&c) {
        firewall::stable_port(&c, "remove", &port, &opts)?;
        return Ok(json!({ "ok": true, "port": port }));
    }

    let provider = firewall::firewall_provider(&c)?;
    let items = firewall::unified_inventory(&c, &provider, &port)?;
    let wanted = validate_strategy(&opts.strategy)?;
    let uuids: Vec<String> = items
        .iter()
        .filter(|item| {
            let rule = &item["rule"];
            field(rule, "destinationPort") == port
                && protocol_eq(field(rule, "protocol"), &opts.protocol)
                && address_eq(field(rule, "sourceAddress"), &opts.source)
                && field(rule, "action") == wanted
        })
        .filter_map(|item| item["desired"]["uuid"].as_str().map(str::to_string))
        .collect();
    firewall::unified_delete(&c, uuids, &format!("端口规则 {port}/{}", opts.protocol))?;
    Ok(json!({ "ok": true, "port": port }))
}

fn ip_options(args: &Map<String, Value>, default_strategy: &str) -> firewall::IpOptions {
    firewall::IpOptions {
        strategy: string(args, "strategy").unwrap_or_else(|| default_strategy.to_string()),
        desc: string(args, "desc").unwrap_or_default(),
    }
}

pub fn ip_add(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let address = require(args, "address")?;
    let opts = ip_options(args, "drop");
    if firewall::supports_unified_api(&c) {
        let provider = firewall::firewall_provider(&c)?;
        firewall::unified_create(
            &c,
            ip_rules(&provider, &address, &opts)?,
            &format!("IP 规则 {address}"),
        )?;
    } else {
        firewall::stable_ip(&c, "add", &address, &opts)?;
    }
    Ok(json!({ "ok": true, "address": address, "strategy": opts.strategy }))
}

pub fn ip_delete(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let address = require(args, "address")?;
    let opts = ip_options(args, "drop");
    if !firewall::supports_unified_api(&c) {
        firewall::stable_ip(&c, "remove", &address, &opts)?;
        return Ok(json!({ "ok": true, "address": address }));
    }

    let provider = firewall::firewall_provider(&c)?;
    let items = firewall::unified_inventory(&c, &provider, &address)?;
    let wanted = validate_strategy(&opts.strategy)?;
    let uuids: Vec<String> = items
        .iter()
        .filter(|item| {
            let rule = &item["rule"];
            field(rule, "destinationPort").is_empty()
                && address_eq(field(rule, "sourceAddress"), &address)
                && field(rule, "action") == wanted
        })
        .filter_map(|item| item["desired"]["uuid"].as_str().map(str::to_string))
        .collect();
    firewall::unified_delete(&c, uuids, &format!("IP 规则 {address}"))?;
    Ok(json!({ "ok": true, "address": address }))
}

fn forward_options(args: &Map<String, Value>) -> Result<firewall::ForwardOptions> {
    let target = require(args, "to")?;
    if !target.contains(':') {
        return Err(anyhow!("to 的格式应为 IP:端口,如 10.0.0.2:8080"));
    }
    Ok(firewall::ForwardOptions {
        protocol: string(args, "protocol").unwrap_or_else(|| "tcp".into()),
        target,
        interface: string(args, "interface").unwrap_or_default(),
        num: string(args, "num").unwrap_or_default(),
    })
}

pub fn forward_add(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let port = require(args, "port")?;
    let opts = forward_options(args)?;
    let unified = firewall::supports_unified_api(&c);
    firewall::operate_forward(&c, unified, "add", &port, &opts)?;
    Ok(json!({ "ok": true, "port": port, "to": opts.target }))
}

pub fn forward_delete(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let port = require(args, "port")?;
    let opts = forward_options(args)?;
    let unified = firewall::supports_unified_api(&c);
    firewall::operate_forward(&c, unified, "remove", &port, &opts)?;
    Ok(json!({ "ok": true, "port": port, "to": opts.target }))
}

pub fn batch_add(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let ports = strings(args, "ports");
    if ports.is_empty() {
        return Err(anyhow!("缺少必填参数 ports(端口数组,如 [\"8080\",\"9090\"])"));
    }
    let opts = port_options(args);
    if firewall::supports_unified_api(&c) {
        let provider = firewall::firewall_provider(&c)?;
        let mut rules = Vec::new();
        for port in &ports {
            rules.extend(port_rules(&provider, port, &opts)?);
        }
        firewall::unified_create(&c, rules, &format!("批量端口规则 {}", ports.join(",")))?;
    } else {
        firewall::post_json(
            &c,
            &format!("{BASE}/batch"),
            &json!({
                "protocol": opts.protocol,
                "strategy": opts.strategy,
                "source": opts.source,
                "description": opts.desc,
                "ports": ports,
            }),
            "批量添加端口失败",
        )?;
    }
    Ok(json!({ "ok": true, "ports": ports, "strategy": opts.strategy }))
}

// ===================== Docker 端口守护 =====================

pub fn docker_status(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    firewall::unified_api_required(&c)?;
    let resp = firewall::docker_base(&c)?;
    Ok(json!({ "docker": resp["data"] }))
}

pub fn docker_ports(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    firewall::unified_api_required(&c)?;
    let resp = firewall::response_json(
        c.get(&format!("{BASE}/docker/endpoints"))?,
        "查询 Docker 已发布端口失败",
    )?;
    Ok(json!({ "items": resp["data"] }))
}

pub fn docker_sync(session: &Session, _args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    firewall::unified_api_required(&c)?;
    firewall::post_json(&c, &format!("{BASE}/docker/sync"), &json!({}), "同步 Docker 端口失败")?;
    Ok(json!({ "ok": true }))
}

pub fn docker_operate(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let op = require(args, "operation")?;
    let mapped = match op.as_str() {
        "init" | "initialize" => "initialize",
        "bind" => "bind",
        "unbind" => "unbind",
        other => return Err(anyhow!("不支持的操作 {other}(可选 init / bind / unbind)")),
    };
    firewall::unified_api_required(&c)?;
    firewall::post_json(
        &c,
        &format!("{BASE}/docker/operate"),
        &json!({ "operation": mapped, "taskID": "" }),
        "操作 Docker 端口守护失败",
    )?;
    Ok(json!({ "ok": true, "operation": op }))
}

pub fn docker_apply(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let port = require(args, "port")?;
    let protocol = string(args, "protocol").unwrap_or_else(|| "tcp".into());
    let sources = strings(args, "sources");
    let mode = string(args, "mode").unwrap_or_else(|| {
        if sources.is_empty() {
            "deny_all".to_string()
        } else {
            "deny_sources".to_string()
        }
    });

    firewall::unified_api_required(&c)?;
    let endpoints = firewall::docker_published_endpoints(&c, &port, &protocol)?;
    let real_mode = match mode.as_str() {
        "allow_sources" | "deny_sources" => {
            if sources.is_empty() {
                return Err(anyhow!("{mode} 需要 sources 指定来源 IP"));
            }
            mode.as_str()
        }
        "deny_all" => "deny_all",
        other => return Err(anyhow!("不支持的 mode {other}(可选 allow_sources / deny_sources / deny_all)")),
    };
    let body = json!({
        "endpoints": endpoints,
        "mode": real_mode,
        "sources": sources,
        "description": string(args, "desc").unwrap_or_default(),
    });
    firewall::post_json(
        &c,
        &format!("{BASE}/docker/policies/batch"),
        &body,
        "更新 Docker 端口防护策略失败",
    )?;
    Ok(json!({
        "ok": true,
        "port": port,
        "mode": real_mode,
        "endpoints": endpoints.len(),
    }))
}

pub fn docker_policy_delete(session: &Session, args: &Map<String, Value>) -> Result<Value> {
    let c = client(session)?;
    let uuid = require(args, "uuid")?;
    firewall::unified_api_required(&c)?;
    firewall::post_json(
        &c,
        &format!("{BASE}/docker/policies/delete/batch"),
        &json!({ "uuids": [uuid] }),
        "删除 Docker 端口防护策略失败",
    )?;
    Ok(json!({ "ok": true, "uuid": uuid }))
}
