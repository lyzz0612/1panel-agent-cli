//! 环境自检:只报告问题与修复指导,不自动改任何配置。

use anyhow::Result;
use serde_json::Value;

use crate::client::PanelClient;
use crate::session::resolve;

fn step(n: usize, total: usize, title: &str, ok: bool, detail: &str) {
    let mark = if ok { "通过" } else { "失败" };
    println!("[{n}/{total}] {title} ... {mark} ({detail})");
}

fn guidance(lines: &[&str]) {
    for l in lines {
        println!("    - {l}");
    }
}

pub fn doctor(profile: &str) -> Result<()> {
    let total = 4;
    println!("1panel-agent-cli 环境检查 (profile: {profile})\n");

    // 1. 配置完整性
    let session = match resolve(profile) {
        Ok(s) => s,
        Err(e) => {
            step(1, total, "配置", false, "缺少必填项");
            println!("    {e:#}");
            println!("\n环境检查未通过,请按上面提示修复后重试。");
            return Ok(());
        }
    };
    step(
        1,
        total,
        "配置",
        true,
        &format!(
            "URL={}, key={}, 签名={}",
            session.panel_url,
            session.auth.masked(),
            session.auth.sign_version().as_str()
        ),
    );
    let mut all_ok = true;

    // 2. 面板地址连通性(匿名请求)
    let probe = PanelClient::anonymous(
        &session.panel_url,
        session.insecure,
        &session.node,
        &session.language,
    )?;
    match probe.get("api/v2/core/auth/setting") {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let body = resp.text().unwrap_or_default();
            let code = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["code"].as_i64());
            let ok = status == 200 && code == Some(200);
            step(2, total, "面板地址连通性", ok, &format!("HTTP {status}"));
            if !ok {
                all_ok = false;
                let snippet: String = body.chars().take(120).collect();
                println!("    - 面板返回异常: {snippet}");
                guidance(&[
                    "检查 url 是否正确(含端口)并能在浏览器访问",
                    "检查服务器网络/防火墙是否放行该端口、面板服务是否在运行(1pctl status)",
                ]);
            }
        }
        Err(e) => {
            step(2, total, "面板地址连通性", false, &format!("{e:#}"));
            all_ok = false;
            guidance(&[
                "url 格式应为 http://IP:端口 或 https://域名",
                "确认目标主机可达、端口已放行",
                "HTTPS 自签名证书需 `config set insecure true`",
            ]);
        }
    }

    // 3. API Key 鉴权
    match crate::commands::check_current(profile) {
        Ok(name) => step(
            3,
            total,
            "API Key 鉴权",
            true,
            &format!(
                "身份 {name}, key id {}, 本机时间戳 {}",
                if session.auth.key_id.is_empty() { "(未指定)" } else { &session.auth.key_id },
                crate::apikey::now_ts()
            ),
        ),
        Err(e) => {
            step(3, total, "API Key 鉴权", false, "面板拒绝");
            println!("    {e:#}");
            guidance(&["用 `1panel-agent-cli config show` 核对 key / key-id / sign,修正后重跑 doctor"]);
            all_ok = false;
        }
    }

    // 4. 面板版本兼容性
    match crate::commands::panel_version(profile) {
        Ok((version, edition)) => {
            let compatible = version.starts_with("v2.") || version.starts_with("2.");
            step(
                4,
                total,
                "面板版本兼容性",
                compatible,
                &format!("{version} ({edition});已验证基线 dev-v2"),
            );
            if !compatible {
                all_ok = false;
                guidance(&["当前工具面向 1Panel v2;请升级面板后再使用写操作。"]);
            }
        }
        Err(e) => {
            step(4, total, "面板版本兼容性", false, &e.to_string());
            all_ok = false;
        }
    }

    println!();
    if all_ok {
        println!("环境检查全部通过,可以开始使用:");
        println!("  {:<34} 谁有新版本", "1panel-agent-cli container updates");
        println!("  {:<34} 查看升级计划(不提交)", "1panel-agent-cli container upgrade <name> --dry-run");
        println!("  {:<34} 提交并等待结果", "1panel-agent-cli container upgrade <name> --wait");
        println!("  {:<34} 安装到 agent 目录", "1panel-agent-cli skill install");
        println!("  {:<34} 更多命令", "1panel-agent-cli --help");
    } else {
        println!("环境检查未全部通过,请按上面提示修复后重试。");
    }
    Ok(())
}
