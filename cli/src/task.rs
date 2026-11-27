//! 面板长任务跟踪。
//!
//! 面板的写操作大多是异步任务:接口返回的是「已提交」,真正结果要看任务记录。
//! `task wait` 用于把这种「提交即返回」变成可判定的成功/失败。

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::client::PanelClient;
use crate::commands::call_json;
use crate::session::resolve;

/// 面板任务终态
fn is_terminal(status: &str) -> bool {
    matches!(status, "Success" | "Failed" | "Canceled")
}

fn status_label(status: &str) -> &str {
    match status {
        "Success" => "成功",
        "Failed" => "失败",
        "Canceled" => "已取消",
        "Executing" => "执行中",
        "Waiting" => "等待中",
        other => other,
    }
}

/// 按 taskID 查任务;任务尚未写入时返回 None。
pub fn fetch(client: &PanelClient, task_id: &str) -> Result<Option<Value>> {
    let body = json!({
        "page": 1,
        "pageSize": 1,
        "status": "",
        "type": "",
        "taskID": task_id,
    });
    let data = call_json(
        client,
        "POST",
        "api/v2/logs/tasks/search",
        Some(&body),
        None,
    )?;
    Ok(data["items"]
        .as_array()
        .and_then(|items| items.first().cloned()))
}

pub fn list(profile: &str, status: &str, task_type: &str, page: i64, page_size: i64) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    let body = json!({
        "page": page,
        "pageSize": page_size,
        "status": status,
        "type": task_type,
        "taskID": "",
    });
    let data = call_json(
        &client,
        "POST",
        "api/v2/logs/tasks/search",
        Some(&body),
        None,
    )?;
    let items = data["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        println!("(没有匹配的任务)");
        return Ok(());
    }
    println!(
        "{:<38} {:<10} {:<8} {:<28} {}",
        "TASK ID", "类型", "状态", "当前步骤", "名称"
    );
    for item in &items {
        println!(
            "{:<38} {:<10} {:<8} {:<28} {}",
            item["id"].as_str().unwrap_or(""),
            item["type"].as_str().unwrap_or(""),
            status_label(item["status"].as_str().unwrap_or("")),
            item["currentStep"].as_str().unwrap_or(""),
            item["name"].as_str().unwrap_or(""),
        );
    }
    println!("\n共 {} 条", data["total"].as_i64().unwrap_or(items.len() as i64));
    Ok(())
}

/// 阻塞等待任务到终态。返回 Ok 表示 Success;失败/取消/超时返回 Err。
pub fn wait(
    profile: &str,
    task_id: &str,
    timeout_secs: u64,
    interval_secs: u64,
) -> Result<()> {
    let session = resolve(profile)?;
    let client = PanelClient::from_session(&session)?;
    wait_with(&client, task_id, timeout_secs, interval_secs)
}

pub fn wait_with(
    client: &PanelClient,
    task_id: &str,
    timeout_secs: u64,
    interval_secs: u64,
) -> Result<()> {
    let started = Instant::now();
    let timeout = Duration::from_secs(timeout_secs);
    let interval = Duration::from_secs(interval_secs.max(1));
    let mut last_step = String::new();

    loop {
        if started.elapsed() > timeout {
            return Err(anyhow!(
                "等待任务 {task_id} 超时({timeout_secs}s)。任务可能仍在执行,可用 `1panel-agent-cli task list` 复查。"
            ));
        }
        match fetch(client, task_id)? {
            None => {
                // 任务可能还没落库,继续等
            }
            Some(task) => {
                let status = task["status"].as_str().unwrap_or("").to_string();
                let step = task["currentStep"].as_str().unwrap_or("").to_string();
                if step != last_step && !step.is_empty() {
                    println!("  [{:>5.1}s] {} ({})", started.elapsed().as_secs_f64(), status_label(&status), step);
                    last_step = step;
                }
                if is_terminal(&status) {
                    let name = task["name"].as_str().unwrap_or("");
                    if status == "Success" {
                        println!("任务成功: {name} (id {task_id})");
                        return Ok(());
                    }
                    let err = task["errorMsg"].as_str().unwrap_or("").trim();
                    let reason = if err.is_empty() {
                        "面板未提供错误信息,可到 面板 → 任务 查看日志".to_string()
                    } else {
                        err.to_string()
                    };
                    return Err(anyhow!(
                        "任务{}: {name} (id {task_id})\n原因: {reason}",
                        status_label(&status)
                    ));
                }
            }
        }
        sleep(interval);
    }
}