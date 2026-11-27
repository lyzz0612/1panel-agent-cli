use anyhow::Result;
use serde_json::Value;
use std::path::PathBuf;

use crate::client::PanelClient;
use crate::config::{ConfigOverrides, PanelConfig};
use crate::session::resolve;

fn step(n: usize, total: usize, title: &str, ok: bool, detail: &str) {
    let mark = if ok { "通过" } else { "失败" };
    println!("[{n}/{total}] {title} ... {mark} ({detail})");
}

fn skip(n: usize, total: usize, title: &str, detail: &str) {
    println!("[{n}/{total}] {title} ... 跳过 ({detail})");
}

fn guidance(lines: &[&str]) {
    for l in lines {
        println!("    - {l}");
    }
}

fn guidance_owned(lines: &[String]) {
    guidance(&lines.iter().map(String::as_str).collect::<Vec<_>>());
}

pub fn doctor(profile: &str, force: bool) -> Result<()> {
    let total = 7;
    let mut all_ok = true;

    println!("1panel-agent-cli 环境检查 (profile: {profile})\n");

    let using_env_key = crate::config::env_api_key().is_some();

    // 1. .env 配置文件
    let env_path = find_env_file();
    if let Some(p) = &env_path {
        step(1, total, ".env 配置文件", true, &p.display().to_string());
    } else if using_env_key {
        skip(
            1,
            total,
            ".env 配置文件",
            "未找到 .env,但已通过环境变量提供 PANEL_API_KEY",
        );
    } else {
        step(1, total, ".env 配置文件", false, "未找到");
        all_ok = false;
        guidance(&[
            "在以下位置创建 .env 文件:",
            "  1) 当前目录 ./.env",
            "  2) 可执行文件所在目录 ./.env",
            "  3) 或通过 --env <路径> 显式指定",
            "可参考项目中的 .env.example 模板。",
        ]);
    }

    // 2. 配置项与凭据模式
    let cfg = match PanelConfig::from_env(&ConfigOverrides::default()) {
        Ok(c) => Some(c),
        Err(e) => {
            println!("[2/{total}] 配置项 ... 失败 ({e})");
            guidance(&[
                "推荐使用 API Key 模式:",
                "  PANEL_URL=https://panel.example.com",
                "  PANEL_API_KEY=<面板创建的 key>",
                "  PANEL_KEY_ID=<key 的 id,可选但建议>",
                "或用账号密码模式:",
                "  PANEL_URL=... / PANEL_USERNAME=admin / PANEL_PASSWORD=...",
            ]);
            None
        }
    };
    let cfg = match cfg {
        Some(c) => c,
        None => return Ok(()),
    };
    let mode = if cfg.is_api_key() { "API Key" } else { "会话 Cookie" };
    let detail2 = format!(
        "URL={}, 凭据模式={}, ENTRANCE={}",
        cfg.url,
        mode,
        if cfg.entrance.is_empty() {
            "(无)"
        } else {
            &cfg.entrance
        }
    );
    step(2, total, "配置项与凭据模式", true, &detail2);

    // 3. 面板地址连通性
    let probe_client = match PanelClient::new(&cfg.url, None, cfg.insecure) {
        Ok(c) => c,
        Err(e) => {
            println!("[3/{total}] 面板地址 ... 失败 ({e})");
            return Ok(());
        }
    };
    match probe_client.get("api/v2/core/auth/setting") {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let body = resp.text().unwrap_or_default();
            let code = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["code"].as_i64());
            let ok3 = status == 200 && code == Some(200);
            step(3, total, "面板地址连通性", ok3, &format!("HTTP {status}"));
            if !ok3 {
                all_ok = false;
                let snippet: String = body.chars().take(120).collect();
                guidance_owned(&[
                    format!("面板返回异常状态: HTTP {status}, body: {snippet}"),
                    "请检查:".to_string(),
                    "  1) PANEL_URL 是否正确(含端口与路径)并能在浏览器访问".to_string(),
                    "  2) 服务器网络/防火墙是否放行了该端口".to_string(),
                    "  3) 面板服务是否在运行(可执行 1pctl status 查看)".to_string(),
                ]);
            }
        }
        Err(e) => {
            println!("[3/{total}] 面板地址 ... 失败 ({e})");
            all_ok = false;
            guidance(&[
                "无法连接面板地址,请检查:",
                "  1) PANEL_URL 格式是否为 http://IP:端口 或 https://域名",
                "  2) 目标主机是否可达(ping / curl 验证)",
                "  3) 面板端口是否放行;HTTPS 自签名证书需设置 PANEL_INSECURE=true",
            ]);
        }
    }

    // 4. 当前凭据可用性(会话或 key 统一走 resolve)
    let ctx = resolve(profile).ok();
    match &ctx {
        None => {
            step(4, total, "当前凭据", false, "没有可用凭据");
            all_ok = false;
            guidance(&[
                "两种方式任选其一:",
                "  1) API Key: 在 .env 写 PANEL_API_KEY(或执行 1panel-agent-cli key use --key ...)",
                "  2) 账号登录: 执行 1panel-agent-cli login",
            ]);
        }
        Some(session) => {
            if session.panel_url != cfg.url {
                step(
                    4,
                    total,
                    "当前凭据",
                    false,
                    &format!(
                        "凭据里记录的地址 {} 与 PANEL_URL {} 不一致",
                        session.panel_url, cfg.url
                    ),
                );
                all_ok = false;
                guidance(&[
                    "凭据与 .env 面板地址不匹配。",
                    "如多个面板,请用 --profile 区分;或重新 login / key use 写入正确地址。",
                ]);
            } else {
                let client = PanelClient::from_session(session)?;
                match client.get("api/v2/core/auth/current") {
                    Ok(resp) => {
                        let body = resp.text().unwrap_or_default();
                        let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                        let code = value["code"].as_i64().unwrap_or(-1);
                        let message = value["message"].as_str().unwrap_or("");
                        if code == 200 {
                            let name = value["data"]["name"]
                                .as_str()
                                .unwrap_or(&session.username)
                                .to_string();
                            step(
                                4,
                                total,
                                "当前凭据",
                                true,
                                &format!("{} 有效,身份 {name}", session.auth_mode_label()),
                            );
                        } else if let Some(hint) =
                            crate::apikey::explain_auth_error(code, message)
                        {
                            step(4, total, "当前凭据", false, &hint);
                            all_ok = false;
                            guidance(&["按上面的提示修正后重跑 doctor。"]);
                        } else {
                            step(
                                4,
                                total,
                                "当前凭据",
                                false,
                                &format!("code={code} {message}"),
                            );
                            all_ok = false;
                        }
                    }
                    Err(e) => {
                        step(4, total, "当前凭据", false, &format!("{e:#}"));
                        all_ok = false;
                    }
                }
            }
        }
    }

    // 5. 登录验证(仅账号密码模式有意义)
    if cfg.is_api_key() {
        skip(
            5,
            total,
            "账号登录验证",
            "API Key 模式不需要账号登录(key 与登录账号无关)",
        );
    } else {
        let session_ok = match &ctx {
            Some(s) => s.panel_url == cfg.url && verify_session(s),
            None => false,
        };
        if session_ok && !force {
            step(
                5,
                total,
                "账号登录验证",
                true,
                "会话有效,无需重新登录(可用 --force 强制验证凭据)",
            );
        } else {
            match crate::auth::login(&cfg, profile) {
                Ok(_) => step(5, total, "账号登录验证", true, "登录成功,凭据已保存"),
                Err(e) => {
                    step(5, total, "账号登录验证", false, &format!("{e}"));
                    all_ok = false;
                    guidance(&[
                        "请检查:",
                        "  1) PANEL_USERNAME / PANEL_PASSWORD 是否正确",
                        "  2) 若提示验证码:连续登录失败会触发验证码,请稍后重试",
                        "  3) 若提示 ErrEntrance:PANEL_ENTRANCE 安全入口是否正确",
                        "  4) 若开启 MFA:通过 PANEL_MFA_CODE 环境变量或 --mfa 参数提供",
                    ]);
                }
            }
        }
    }

    // 6. 面板版本兼容性
    match crate::commands::panel_version(profile) {
        Ok((version, edition)) => {
            let compatible = version.starts_with("v2.") || version.starts_with("2.");
            step(
                6,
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
            step(6, total, "面板版本兼容性", false, &e.to_string());
            all_ok = false;
        }
    }

    // 7. API Key 模式自检
    if cfg.is_api_key() {
        let key_id = cfg.api_key.as_ref().map(|k| k.key_id.clone()).unwrap_or_default();
        let masked = cfg
            .api_key
            .as_ref()
            .map(|k| crate::apikey::mask_secret(&k.secret))
            .unwrap_or_default();
        let sign = cfg
            .api_key
            .as_ref()
            .and_then(|k| crate::apikey::SignVersion::parse(&k.sign).ok())
            .map(|s| s.as_str())
            .unwrap_or("auto");
        let now = crate::apikey::now_ts();
        match &ctx {
            Some(session) if session.is_api_key() => {
                let client = PanelClient::from_session(session)?;
                match client.get("api/v2/core/auth/current") {
                    Ok(resp) => {
                        let body = resp.text().unwrap_or_default();
                        let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                        if v["code"].as_i64() == Some(200) {
                            step(
                                7,
                                total,
                                "API Key 自检",
                                true,
                                &format!(
                                    "签名 {sign}, key {masked}, id {}, 本机时间戳 {now}",
                                    if key_id.is_empty() { "(未指定)".to_string() } else { key_id.clone() }
                                ),
                            );
                        } else {
                            let code = v["code"].as_i64().unwrap_or(-1);
                            let msg = v["message"].as_str().unwrap_or("");
                            step(
                                7,
                                total,
                                "API Key 自检",
                                false,
                                &crate::apikey::explain_auth_error(code, msg)
                                    .unwrap_or_else(|| format!("code={code} {msg}")),
                            );
                            all_ok = false;
                        }
                    }
                    Err(e) => {
                        step(7, total, "API Key 自检", false, &format!("{e:#}"));
                        all_ok = false;
                    }
                }
            }
            _ => skip(7, total, "API Key 自检", "未使用 API Key 凭据"),
        }
    } else {
        skip(7, total, "API Key 自检", "未使用 API Key 凭据");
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

fn find_env_file() -> Option<PathBuf> {
    let candidates = {
        let mut v = vec![PathBuf::from(".env")];
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                v.push(dir.join(".env"));
            }
        }
        v
    };
    candidates.into_iter().find(|p| p.exists())
}

fn verify_session(s: &crate::session::Session) -> bool {
    let Ok(client) = PanelClient::from_session(s) else {
        return false;
    };
    let Ok(resp) = client.get("api/v2/core/auth/current") else {
        return false;
    };
    let Ok(body) = resp.text() else {
        return false;
    };
    serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| v["code"].as_i64())
        == Some(200)
}