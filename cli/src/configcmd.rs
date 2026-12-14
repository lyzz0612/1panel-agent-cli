//! `init` / `config`:逐项创建、修改、查看 profile 配置。
//!
//! - `init`          新建 profile:交互式逐项询问;非交互时全部由参数提供
//! - `config`        交互式逐项修改,回车保留当前值
//! - `config show`   查看各项生效值与来源(环境变量 / profile / 默认值)
//! - `config set`    非交互修改单项

use anyhow::{anyhow, Result};
use std::io::{self, BufRead, IsTerminal, Read, Write};

use crate::apikey::{mask_secret, SignVersion};
use crate::config::{now_string, parse_bool, split_url};
use crate::session::{effective, load_profile, profile_path, save_profile, Profile, Source};

/// 一个可配置项的元数据。顺序即 init / config 的询问顺序。
pub struct Field {
    /// `config set` 使用的项名
    pub key: &'static str,
    /// 覆盖该项的环境变量
    pub env: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub default: &'static str,
    pub required: bool,
    pub secret: bool,
}

pub const FIELDS: &[Field] = &[
    Field {
        key: "url",
        env: crate::config::ENV_URL,
        label: "面板地址",
        help: "如 https://panel.example.com:41394;带安全入口路径也可以,API Key 鉴权不需要入口,会自动去掉",
        default: "",
        required: true,
        secret: false,
    },
    Field {
        key: "key",
        env: crate::config::ENV_API_KEY,
        label: "API Key",
        help: "面板「设置 → API 接口」里的密钥明文",
        default: "",
        required: true,
        secret: true,
    },
    Field {
        key: "key-id",
        env: crate::config::ENV_KEY_ID,
        label: "Key ID",
        help: "可选;填了面板能直达定位这把 key,不必遍历",
        default: "",
        required: false,
        secret: false,
    },
    Field {
        key: "sign",
        env: crate::config::ENV_KEY_SIGN,
        label: "签名版本",
        help: "auto(兼容最广) / md5 / hmac-sha256",
        default: "auto",
        required: false,
        secret: false,
    },
    Field {
        key: "insecure",
        env: crate::config::ENV_INSECURE,
        label: "信任自签名证书",
        help: "面板为 HTTPS 且用自签名证书时选 true",
        default: "false",
        required: false,
        secret: false,
    },
    Field {
        key: "node",
        env: crate::config::ENV_NODE,
        label: "目标节点",
        help: "多节点面板使用,单机保持 local",
        default: "local",
        required: false,
        secret: false,
    },
    Field {
        key: "language",
        env: crate::config::ENV_LANGUAGE,
        label: "请求语言",
        help: "面板返回消息的语言,zh / en 等",
        default: "zh",
        required: false,
        secret: false,
    },
];

pub fn field(key: &str) -> &'static Field {
    FIELDS
        .iter()
        .find(|f| f.key == key)
        .expect("内部错误: 未知配置项")
}

fn lookup(key: &str) -> Result<&'static Field> {
    let k = key.trim().to_lowercase().replace('_', "-");
    FIELDS.iter().find(|f| f.key == k).ok_or_else(|| {
        let names: Vec<&str> = FIELDS.iter().map(|f| f.key).collect();
        anyhow!("未知配置项 {key:?}(可选: {})", names.join(" / "))
    })
}

pub fn get_field(p: &Profile, key: &str) -> String {
    match key {
        "url" => p.url.clone(),
        "key" => p.key.clone(),
        "key-id" => p.key_id.clone(),
        "sign" => p.sign.clone(),
        "insecure" => {
            if p.insecure {
                "true".into()
            } else {
                String::new()
            }
        }
        "node" => p.node.clone(),
        "language" => p.language.clone(),
        _ => String::new(),
    }
}

/// 校验并规范化输入值。空字符串表示清空(回落到默认值)。
fn normalize(f: &Field, raw: &str) -> Result<String> {
    let v = raw.trim();
    if v.is_empty() {
        if f.required {
            return Err(anyhow!("{} 不能为空", f.label));
        }
        return Ok(String::new());
    }
    Ok(match f.key {
        "url" => {
            let (base, entrance) = split_url(v)?;
            base.parse::<reqwest::Url>()
                .map_err(|e| anyhow!("非法的面板地址 {base}: {e}"))?;
            if !entrance.is_empty() {
                eprintln!("  提示: 已去掉安全入口 /{entrance}(API Key 鉴权不经过安全入口)");
            }
            base
        }
        "sign" => SignVersion::parse(v)?.as_str().to_string(),
        "insecure" => parse_bool(v)
            .ok_or_else(|| anyhow!("{} 只接受 true / false", f.label))?
            .to_string(),
        _ => v.to_string(),
    })
}

fn set_field(p: &mut Profile, key: &str, value: String) {
    match key {
        "url" => p.url = value,
        "key" => p.key = value,
        "key-id" => p.key_id = value,
        "sign" => p.sign = value,
        "insecure" => p.insecure = value == "true",
        "node" => p.node = value,
        "language" => p.language = value,
        _ => {}
    }
}

fn display(f: &Field, value: &str, show_secret: bool) -> String {
    if value.is_empty() {
        "(未设置)".to_string()
    } else if f.secret && !show_secret {
        mask_secret(value)
    } else {
        value.to_string()
    }
}

// ---------------------------------------------------------------- 输入

fn read_line(prompt: &str) -> Result<String> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line)? == 0 {
        return Err(anyhow!("输入已结束(stdin 关闭)"));
    }
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

fn read_secret(prompt: &str) -> Result<String> {
    rpassword::prompt_password(prompt).map_err(|e| anyhow!("读取输入失败: {e}"))
}

/// `-` 表示从 stdin 读取,避免密钥出现在命令行参数与 shell 历史里。
fn value_or_stdin(raw: String) -> Result<String> {
    if raw != "-" {
        return Ok(raw);
    }
    let mut buf = String::new();
    io::stdin().read_to_string(&mut buf)?;
    Ok(buf.trim().to_string())
}

/// 交互式询问一项。`current` 为当前存储值,回车保留;输入 `-` 清空(非必填项)。
fn ask(f: &Field, current: &str) -> Result<String> {
    println!("\n{}  [{}]", f.label, f.key);
    println!("  {}", f.help);
    let shown = if current.is_empty() {
        if f.default.is_empty() {
            String::new()
        } else {
            format!(" [默认 {}]", f.default)
        }
    } else {
        format!(" [{}]", display(f, current, false))
    };
    loop {
        let prompt = format!("  {}{shown}: ", f.label);
        let input = if f.secret {
            read_secret(&prompt)?
        } else {
            read_line(&prompt)?
        };
        let input = input.trim();
        if input.is_empty() {
            if !current.is_empty() {
                return Ok(current.to_string());
            }
            if f.required {
                println!("  {} 为必填项", f.label);
                continue;
            }
            return Ok(String::new());
        }
        if input == "-" && !f.required {
            return Ok(String::new());
        }
        match normalize(f, input) {
            Ok(v) => return Ok(v),
            Err(e) => println!("  {e},请重新输入"),
        }
    }
}

fn require_tty(cmd: &str) -> Result<()> {
    if io::stdin().is_terminal() {
        return Ok(());
    }
    Err(anyhow!(
        "{cmd} 需要交互式终端。非交互环境请用参数提供,例如:\n  \
         1panel-agent-cli init --url https://panel:41394 --key -   (key 从 stdin 读取)\n  \
         1panel-agent-cli config set <项> <值>"
    ))
}

// ---------------------------------------------------------------- 命令

/// init 的命令行预设值;提供了的项不再询问。
#[derive(Default)]
pub struct InitArgs {
    pub url: Option<String>,
    pub key: Option<String>,
    pub key_id: Option<String>,
    pub sign: Option<String>,
    pub insecure: Option<bool>,
    pub node: Option<String>,
    pub language: Option<String>,
    pub force: bool,
}

impl InitArgs {
    fn preset(&self, key: &str) -> Option<String> {
        match key {
            "url" => self.url.clone(),
            "key" => self.key.clone(),
            "key-id" => self.key_id.clone(),
            "sign" => self.sign.clone(),
            "insecure" => self.insecure.map(|b| b.to_string()),
            "node" => self.node.clone(),
            "language" => self.language.clone(),
            _ => None,
        }
    }
}

pub fn init(profile: &str, args: InitArgs) -> Result<()> {
    let path = profile_path(profile)?;
    if path.exists() && !args.force {
        return Err(anyhow!(
            "profile {profile:?} 已存在: {}\n修改请用 `1panel-agent-cli config`,重新初始化请加 --force",
            path.display()
        ));
    }
    let mut args = args;
    let key_from_stdin = args.key.as_deref() == Some("-");
    if let Some(k) = args.key.take() {
        args.key = Some(value_or_stdin(k)?);
    }
    // key 走 stdin 时 stdin 已被读完,剩余项只能取参数或默认值
    let interactive = io::stdin().is_terminal() && !key_from_stdin;

    if interactive {
        println!("初始化 profile {profile:?},逐项配置(回车用默认值,Ctrl+C 放弃)");
    }
    let mut p = Profile::default();
    for f in FIELDS {
        let value = match args.preset(f.key) {
            Some(v) => normalize(f, &v)?,
            None if interactive => ask(f, "")?,
            None if f.required => {
                return Err(anyhow!(
                    "非交互模式缺少 --{}({})。key 建议用 `--key -` 从 stdin 传入",
                    f.key,
                    f.label
                ))
            }
            None => String::new(),
        };
        set_field(&mut p, f.key, value);
    }
    p.updated_at = now_string();
    let path = save_profile(profile, &p)?;
    println!("\n已保存 profile {profile:?}: {}", path.display());
    print_profile(profile, Some(&p), false);
    verify(profile);
    Ok(())
}

/// 交互式逐项修改已有 profile。
pub fn edit(profile: &str) -> Result<()> {
    require_tty("config")?;
    let mut p = load_profile(profile)?.ok_or_else(|| {
        anyhow!("profile {profile:?} 不存在,请先运行 `1panel-agent-cli init`")
    })?;
    println!("修改 profile {profile:?}(回车保留当前值,非必填项输入 - 清空)");
    for f in FIELDS {
        let current = get_field(&p, f.key);
        let value = ask(f, &current)?;
        set_field(&mut p, f.key, value);
    }
    p.updated_at = now_string();
    let path = save_profile(profile, &p)?;
    println!("\n已保存: {}", path.display());
    print_profile(profile, Some(&p), false);
    verify(profile);
    Ok(())
}

pub fn set(profile: &str, key: &str, value: String) -> Result<()> {
    let f = lookup(key)?;
    let value = value_or_stdin(value)?;
    let mut p = load_profile(profile)?.unwrap_or_default();
    let normalized = normalize(f, &value)?;
    set_field(&mut p, f.key, normalized.clone());
    p.updated_at = now_string();
    let path = save_profile(profile, &p)?;
    let shown = if normalized.is_empty() {
        format!("(已清空,生效默认值 {})", if f.default.is_empty() { "无" } else { f.default })
    } else {
        display(f, &normalized, false)
    };
    println!("{} [{}] = {shown}", f.label, f.key);
    println!("已保存: {}", path.display());
    if crate::config::env_get(f.env).is_some() {
        println!("注意: 环境变量 {} 已设置,会覆盖 profile 里的这一项", f.env);
    }
    Ok(())
}

pub fn show(profile: &str, show_secret: bool) -> Result<()> {
    let stored = load_profile(profile)?;
    print_profile(profile, stored.as_ref(), show_secret);
    let path = profile_path(profile)?;
    if stored.is_some() {
        println!("配置文件: {}", path.display());
    } else {
        println!("配置文件: {} (不存在,运行 `1panel-agent-cli init` 创建)", path.display());
    }
    if let Some(note) = crate::session::legacy_status(profile) {
        println!("{note}");
    }
    if let Some(env) = crate::config::find_env_file() {
        println!(".env    : {}", env.display());
    }
    if let Some(updated) = stored.as_ref().map(|p| p.updated_at.as_str()).filter(|s| !s.is_empty()) {
        println!("更新时间: {updated}");
    }
    Ok(())
}

fn print_profile(profile: &str, stored: Option<&Profile>, show_secret: bool) {
    println!("\nprofile: {profile}");
    for f in FIELDS {
        let (value, source) = effective(f, stored);
        let source = match source {
            Source::Env => format!("{}({})", source.label(), f.env),
            other => other.label().to_string(),
        };
        let value = display(f, &value, show_secret);
        println!("  {:<10} {:<36} {}", f.key, value, source);
    }
}

/// 保存后顺手连一次面板,只报告结果,不影响已保存的配置。
fn verify(profile: &str) {
    print!("\n连接验证 ... ");
    let _ = io::stdout().flush();
    match crate::commands::check_current(profile) {
        Ok(name) => println!("通过({name})"),
        Err(e) => {
            println!("未通过");
            println!("  {e:#}");
            println!("  配置已保存;修正后可用 `1panel-agent-cli config` 或 `config set` 修改,再跑 doctor 排查");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_validates_and_canonicalizes() {
        assert_eq!(normalize(field("url"), "p.example.com:1/abc").unwrap(), "http://p.example.com:1");
        assert_eq!(normalize(field("sign"), "HMAC").unwrap(), "hmac-sha256");
        assert!(normalize(field("sign"), "sha1").is_err());
        assert_eq!(normalize(field("insecure"), "yes").unwrap(), "true");
        assert!(normalize(field("insecure"), "maybe").is_err());
        assert!(normalize(field("key"), "  ").is_err());
        assert_eq!(normalize(field("node"), " ").unwrap(), "");
    }

    #[test]
    fn set_and_get_round_trip() {
        let mut p = Profile::default();
        for f in FIELDS {
            set_field(&mut p, f.key, "true".into());
            assert_eq!(get_field(&p, f.key), "true", "{}", f.key);
        }
        assert!(lookup("KEY_ID").is_ok());
        assert!(lookup("password").is_err());
    }
}
