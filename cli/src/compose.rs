//! Docker Compose 编排(openspec panel-compose)。
//!
//! 只做编排层面的操作;yaml 内容用 `files read` 取出、本地修改、再 `compose update --file`。

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::client::{PanelClient, LONG_TIMEOUT_SECS};
use crate::commands::{request, uuid4};
use crate::output::{self, emit_json, str_of};
use crate::session::resolve;

const REDACTED: &str = "***REDACTED***";

fn client(profile: &str) -> Result<PanelClient> {
    let session = resolve(profile)?;
    PanelClient::from_session(&session)
}

// ===================== env 脱敏 =====================

fn sensitive_key(key: &str) -> bool {
    let k = key.to_lowercase();
    ["pass", "secret", "token", "key", "pwd", "credential", "auth"]
        .iter()
        .any(|n| k.contains(n))
}

/// `.env` 风格的 `K=V\n` 文本按行脱敏:键名疑似敏感时只保留键名。
pub fn redact_env(env: &str) -> String {
    env.lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                return line.to_string();
            }

            match line.split_once('=') {
                Some((k, v)) if sensitive_key(k) && !v.is_empty() => format!("{k}={REDACTED}"),
                _ => line.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn redact_item(item: &Value, show_secret: bool) -> Value {
    let mut item = item.clone();
    if !show_secret {
        if let Some(env) = item["env"].as_str() {
            item["env"] = json!(redact_env(env));
        }
    }
    item
}

// ===================== 查询 =====================

pub(crate) fn search(client: &PanelClient, info: &str) -> Result<Vec<Value>> {
    let mut all = Vec::new();
    for page in 1..=20 {
        let body = json!({ "page": page, "pageSize": 100, "info": info, "excludeAppStore": false });
        let data = request(client, "POST", "api/v2/containers/compose/search", Some(&body))?;
        let items = data["items"].as_array().cloned().unwrap_or_default();
        let total = data["total"].as_i64().unwrap_or(0);
        let got = items.len();
        all.extend(items);
        if got == 0 || all.len() as i64 >= total {
            break;
        }
    }
    Ok(all)
}

/// 按名称精确查找;找不到时列出可用名称。
pub(crate) fn find(client: &PanelClient, name: &str) -> Result<Value> {
    let hits = search(client, name)?;
    if let Some(hit) = hits.iter().find(|c| str_of(c, "name") == name) {
        return Ok(hit.clone());
    }

    let names: Vec<String> = search(client, "")?.iter().map(|c| str_of(c, "name").to_string()).collect();
    Err(anyhow!("未找到编排 {name}。可用编排: {}", names.join(", ")))
}

pub fn list(profile: &str, filter: &str, show_secret: bool, json_out: bool) -> Result<()> {
    let client = client(profile)?;
    let items = search(&client, filter)?;

    if json_out {
        let total = items.len() as i64;
        let items = items.iter().map(|c| redact_item(c, show_secret)).collect();
        return emit_json(&output::list_doc(items, total));
    }

    if items.is_empty() {
        println!("(没有编排)");
        return Ok(());
    }

    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|c| {
            vec![
                str_of(c, "name").to_string(),
                format!("{}/{}", c["runningCount"].as_i64().unwrap_or(0), c["containerCount"].as_i64().unwrap_or(0)),
                str_of(c, "createdBy").to_string(),
                str_of(c, "createdAt").to_string(),
                if c["composeFileExists"].as_bool().unwrap_or(true) {
                    str_of(c, "configFile").to_string()
                } else {
                    format!("{}(文件缺失)", str_of(c, "configFile"))
                },
            ]
        })
        .collect();
    output::table(&["名称", "运行/总数", "来源", "创建时间", "配置文件"], &rows);
    println!("\n共 {} 个编排", items.len());
    Ok(())
}

pub fn info(profile: &str, name: &str, show_secret: bool, json_out: bool) -> Result<()> {
    let client = client(profile)?;
    let item = redact_item(&find(&client, name)?, show_secret);

    if json_out {
        return emit_json(&item);
    }

    println!("名称      {}", str_of(&item, "name"));
    println!("来源      {}", str_of(&item, "createdBy"));
    println!("配置文件  {}", str_of(&item, "configFile"));
    if str_of(&item, "path") != str_of(&item, "configFile") {
        println!("全部文件  {}", str_of(&item, "path"));
    }
    println!("工作目录  {}", str_of(&item, "workdir"));
    println!(
        "容器      运行 {} / 共 {}",
        item["runningCount"].as_i64().unwrap_or(0),
        item["containerCount"].as_i64().unwrap_or(0)
    );

    let rows: Vec<Vec<String>> = item["containers"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| {
                    let ports: Vec<&str> = c["ports"].as_array().map(|p| p.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                    vec![format!("  {}", str_of(c, "name")), str_of(c, "state").to_string(), str_of(c, "createTime").to_string(), ports.join(", ")]
                })
                .collect()
        })
        .unwrap_or_default();
    if !rows.is_empty() {
        println!();
        output::table(&["  容器", "状态", "创建时间", "端口"], &rows);
    }

    let env = str_of(&item, "env").trim_end();
    if !env.is_empty() {
        println!("\n环境变量 (.env){}", if show_secret { "" } else { ",敏感值已脱敏" });
        for line in env.lines() {
            println!("  {line}");
        }
    }
    Ok(())
}

// ===================== 新建前预检 =====================

/// 新建用的目录名/项目名:优先 `--name`,否则取 yaml 的顶层 `name:`。
pub(crate) fn project_name(name: Option<&str>, yaml: &str) -> Result<String> {
    if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
        return Ok(n.to_string());
    }

    let top = yaml.lines().find_map(|l| {
        let rest = l.strip_prefix("name:")?;
        let v = rest.trim().trim_matches(|c| c == '"' || c == '\'');
        (!v.is_empty()).then(|| v.to_string())
    });
    top.ok_or_else(|| anyhow!("请用 --name 指定编排名(yaml 里也没有顶层 name:)"))
}

pub fn test(profile: &str, file: &str, name: Option<&str>) -> Result<()> {
    let yaml = crate::payload::read_text(file)?;
    let name = project_name(name, &yaml)?;
    let client = client(profile)?;
    let body = json!({ "from": "edit", "name": name, "dirName": name, "file": yaml, "env": "" });
    match request(&client, "POST", "api/v2/containers/compose/test", Some(&body)) {
        Ok(_) => {
            println!("预检通过: 可以用该文件创建编排 {name}");
            Ok(())
        }
        Err(e) => {
            let text = format!("{e:#}");
            if text.contains("记录已存在") || text.contains("ErrRecordExist") {
                return Err(anyhow!("编排名 {name} 已存在。修改已有编排请用 `compose update {name} --file {file}`"));
            }
            Err(anyhow!("预检未通过: {text}"))
        }
    }
}

// ===================== 写:创建 / 更新 / 生命周期 =====================

fn read_env_file(path: Option<&str>) -> Result<Option<String>> {
    path.map(crate::payload::read_text).transpose()
}

/// 提交异步任务并确认面板接受(不等待、不打印),供 MCP 复用。
pub(crate) fn submit(client: &PanelClient, path: &str, body: &Value) -> Result<()> {
    let resp = client.post_json_t(path, body, Some(LONG_TIMEOUT_SECS))?;
    let status = resp.status().as_u16();
    let text = resp.text().unwrap_or_default();
    let ok = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["code"].as_i64()) == Some(200);
    if !ok {
        return Err(crate::commands::panel_error(status, &text, path));
    }
    Ok(())
}

fn submit_and_wait(client: &PanelClient, path: &str, body: &Value, task_id: &str, wait: bool, timeout: u64) -> Result<()> {
    submit(client, path, body)?;

    println!("已提交,任务 ID: {task_id}");
    if !wait {
        println!("跟踪: 1panel-agent-cli task wait {task_id}");
        return Ok(());
    }

    crate::task::wait_with(client, task_id, timeout, 3)
}

pub struct CreateOptions {
    pub name: Option<String>,
    pub env_file: Option<String>,
    pub force_pull: bool,
    pub wait: bool,
    pub timeout: u64,
}

pub fn create(profile: &str, file: &str, opts: &CreateOptions) -> Result<()> {
    let yaml = crate::payload::read_text(file)?;
    let env = read_env_file(opts.env_file.as_deref())?.unwrap_or_default();
    let name = project_name(opts.name.as_deref(), &yaml)?;
    let client = client(profile)?;
    let task_id = uuid4();
    let body = json!({
        "taskID": task_id,
        "from": "edit",
        "name": name,
        "dirName": name,
        "file": yaml,
        "env": env,
        "forcePull": opts.force_pull,
    });
    println!("创建编排 {name}");
    submit_and_wait(&client, "api/v2/containers/compose", &body, &task_id, opts.wait, opts.timeout)?;
    if opts.wait {
        if let Ok(item) = find(&client, &name) {
            println!("配置文件: {}", str_of(&item, "configFile"));
        }
    }
    Ok(())
}

pub struct UpdateOptions {
    pub env_file: Option<String>,
    pub force_pull: bool,
    pub wait: bool,
    pub timeout: u64,
}

/// 组装 compose/update 请求体:写入主文件,保留原 env(除非显式给了 env 文件)。
pub(crate) fn update_body(item: &Value, yaml: &str, env: Option<String>, force_pull: bool, task_id: &str) -> Result<Value> {
    let name = str_of(item, "name");
    let config = str_of(item, "configFile");
    if config.is_empty() {
        return Err(anyhow!("编排 {name} 没有记录配置文件路径,无法更新"));
    }

    let path = match str_of(item, "path") {
        "" => config,
        p => p,
    };
    Ok(json!({
        "taskID": task_id,
        "name": name,
        "path": path,
        "detailPath": config,
        "content": yaml,
        // 面板会用 env 覆盖 .env;不传等于清空,所以原样回传
        "env": env.unwrap_or_else(|| str_of(item, "env").to_string()),
        "forcePull": force_pull,
    }))
}

pub fn update(profile: &str, name: &str, file: &str, opts: &UpdateOptions) -> Result<()> {
    let yaml = crate::payload::read_text(file)?;
    if yaml.trim().is_empty() {
        return Err(anyhow!("{file} 是空文件,拒绝用空内容覆盖编排"));
    }

    let env = read_env_file(opts.env_file.as_deref())?;
    let client = client(profile)?;
    let item = find(&client, name)?;
    if !item["composeFileExists"].as_bool().unwrap_or(true) {
        return Err(anyhow!("编排 {name} 的配置文件 {} 已不存在,无法更新", str_of(&item, "configFile")));
    }

    let task_id = uuid4();
    let body = update_body(&item, &yaml, env, opts.force_pull, &task_id)?;
    println!("更新编排 {name}: 用 {file} 覆盖 {}", str_of(&item, "configFile"));
    if body["path"] != body["detailPath"] {
        println!("  该编排由多个文件组成,只替换主文件;其余文件不变");
    }
    if opts.env_file.is_some() {
        println!("  同时替换 .env");
    }

    let result = submit_and_wait(&client, "api/v2/containers/compose/update", &body, &task_id, opts.wait, opts.timeout);
    if result.is_err() && opts.wait {
        eprintln!("面板在重建失败时会自动写回旧的 yaml;可用 `compose info {name}` 确认当前状态");
    }
    result
}

/// 面板 `ComposeOperation.operation` 中本命令暴露的部分。
pub const OPERATIONS: [&str; 4] = ["up", "down", "restart", "stop"];

pub fn operate(profile: &str, name: &str, operation: &str) -> Result<()> {
    if !OPERATIONS.contains(&operation) {
        return Err(anyhow!("不支持的操作 {operation}"));
    }

    let client = client(profile)?;
    let item = find(&client, name)?;
    let path = match str_of(&item, "path") {
        "" => str_of(&item, "configFile"),
        p => p,
    };
    let body = json!({ "name": name, "path": path, "operation": operation });
    let resp = client.post_json_t("api/v2/containers/compose/operate", &body, Some(LONG_TIMEOUT_SECS))?;
    let status = resp.status().as_u16();
    let text = resp.text().unwrap_or_default();
    let ok = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["code"].as_i64()) == Some(200);
    if !ok {
        return Err(crate::commands::panel_error(status, &text, "api/v2/containers/compose/operate"));
    }

    println!("编排 {name}: {operation} 完成");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_redaction_keeps_structure() {
        let env = "NEXT_PUBLIC_APP_URL=https://story.example\nADMIN_PASSWORD=hunter2\nAPI_KEY=abc\n# TOKEN=note\nEMPTY_SECRET=\nPORT=3000";
        let out = redact_env(env);
        assert_eq!(
            out,
            "NEXT_PUBLIC_APP_URL=https://story.example\nADMIN_PASSWORD=***REDACTED***\nAPI_KEY=***REDACTED***\n# TOKEN=note\nEMPTY_SECRET=\nPORT=3000"
        );
        assert!(!out.contains("hunter2"));
    }

    #[test]
    fn item_redaction_respects_flag() {
        let item = json!({"name": "x", "env": "STORYBLOOM_MASTER_KEY=zzz"});
        assert_eq!(redact_item(&item, false)["env"], "STORYBLOOM_MASTER_KEY=***REDACTED***");
        assert_eq!(redact_item(&item, true)["env"], "STORYBLOOM_MASTER_KEY=zzz");
    }

    #[test]
    fn update_body_preserves_env_and_uses_config_file() {
        let item = json!({
            "name": "app",
            "configFile": "/opt/c/app/docker-compose.yml",
            "path": "/opt/c/app/docker-compose.yml,/opt/c/app/override.yml",
            "env": "A=1\nSECRET=s",
        });
        let b = update_body(&item, "services: {}\n", None, true, "t1").unwrap();
        assert_eq!(b["detailPath"], "/opt/c/app/docker-compose.yml");
        assert_eq!(b["path"], "/opt/c/app/docker-compose.yml,/opt/c/app/override.yml");
        // 未给 env 文件时原样回传,面板就不会清空 .env
        assert_eq!(b["env"], "A=1\nSECRET=s");
        assert_eq!(b["taskID"], "t1");

        let b = update_body(&item, "x", Some("B=2".into()), false, "t2").unwrap();
        assert_eq!(b["env"], "B=2");

        assert!(update_body(&json!({"name": "x"}), "x", None, true, "t").is_err());
    }

    #[test]
    fn project_name_resolution() {
        assert_eq!(project_name(Some("demo"), "").unwrap(), "demo");
        assert_eq!(project_name(None, "name: 'web'\nservices: {}").unwrap(), "web");
        assert!(project_name(None, "services: {}").is_err());
        // 缩进里的 name: 不是顶层名称
        assert!(project_name(None, "services:\n  a:\n    name: x").is_err());
    }
}
