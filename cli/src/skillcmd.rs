//! 把本仓库自带的 Agent Skill 安装到 agent 的 skill 目录。
//!
//! 内容全部随二进制编译进来(include_str!),因此无论从哪个目录运行
//! 都能装出与当前版本一致的一套 skill,不依赖解压后的 zip 布局。
//!
//! 不再把可执行文件复制进 skill 目录:安装时把**当前 CLI 的绝对路径**写进
//! SKILL.md 的「本机 CLI 路径」,agent 直接调用它。这样 CLI 升级后 skill 立刻
//! 用上新版本,也不会在 skill 目录里堆一份十几 MB 的旧副本。
//!
//! 目标目录(用户级):
//! - `~/.agents/skills/1panel-agent-cli`  ← 本 harness / agent 通用约定
//! - `~/.claude/skills/1panel-agent-cli`  ← Claude Code
//!
//! 项目级则落在当前仓库下 `./.agents/skills` 与 `./.claude/skills`。

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const SKILL_NAME: &str = "1panel-agent-cli";
const MANIFEST: &str = ".1panel-agent-cli-skill.json";
/// 旧版本会把这个目录连同 exe 一起复制过去;现在只用于清理
const LEGACY_BIN_DIR: &str = "bin";
/// 注入块的起止标记,便于重复安装时不叠加、也便于定位
const ENTRY_MARK: &str = "> **本机 CLI 路径**";

// 随二进制嵌入的 skill 载荷
const SKILL_MD: &str = include_str!("../../SKILL.md");
const COMMANDS_MD: &str = include_str!("../../commands.md");
const README_MD: &str = include_str!("../../README.md");
const ENV_EXAMPLE: &str = include_str!("../../.env.example");
const COMPAT_MD: &str = include_str!("../../references/compatibility-dev-v2.md");
const API_CATALOG: &str = include_str!("../../references/api-dev-v2.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Agents,
    Claude,
}

impl Target {
    fn dir_name(self) -> &'static str {
        match self {
            Target::Agents => ".agents",
            Target::Claude => ".claude",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    User,
    Project,
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    version: String,
    panel_baseline: String,
    installed_at: String,
    source: String,
    /// 安装时记录的可执行文件绝对路径;旧清单没有此字段
    #[serde(default)]
    binary: String,
}

/// 把本机 CLI 路径写进 SKILL.md:插在 frontmatter 之后的一级标题下面。
///
/// 重复安装时先删掉旧的注入块,避免叠加。
pub fn inject_entry(skill_md: &str, bin: &str) -> String {
    let block = format!(
        "{ENTRY_MARK}:`{bin}`\n\
         > 该路径优先使用;不存在时(切换 Node 版本、重装或迁移后)回退到 `PATH` 上的 `1panel-agent-cli`。\n"
    );
    let lines: Vec<&str> = skill_md.lines().collect();

    // 去掉上一次安装留下的注入块(标记行 + 紧随的一行说明)
    let mut cleaned: Vec<&str> = Vec::with_capacity(lines.len());
    let mut skip = 0;
    for line in &lines {
        if skip > 0 {
            skip -= 1;
            continue;
        }

        if line.starts_with(ENTRY_MARK) {
            skip = 1;
            continue;
        }
        cleaned.push(line);
    }

    // frontmatter 结束位置
    let fm_end = if cleaned.first().is_some_and(|l| l.trim() == "---") {
        cleaned
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, l)| l.trim() == "---")
            .map(|(i, _)| i)
    } else {
        None
    };

    // 插到 frontmatter 之后第一个一级标题的下一行;没有标题就紧跟 frontmatter
    let mut out: Vec<String> = Vec::with_capacity(cleaned.len() + 4);
    let mut inserted = false;
    for (i, line) in cleaned.iter().enumerate() {
        out.push((*line).to_string());
        if inserted {
            continue;
        }

        let after_fm = fm_end.is_none_or(|end| i > end);
        if !after_fm {
            continue;
        }

        let at_heading = line.starts_with("# ");
        let at_fm_end = fm_end == Some(i);
        if at_heading || (at_fm_end && !cleaned.iter().skip(i + 1).any(|l| l.starts_with("# "))) {
            out.push(String::new());
            out.push(block.trim_end().to_string());
            inserted = true;
        }
    }

    // 兜底:原文没有任何可插入的位置,就把块放到最前面
    if !inserted {
        out.insert(0, block.trim_end().to_string());
        out.insert(0, String::new());
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

fn base_dir(target: Target, scope: Scope) -> Result<PathBuf> {
    let root = match scope {
        Scope::User => dirs::home_dir().ok_or_else(|| anyhow!("无法确定用户主目录"))?,
        Scope::Project => std::env::current_dir().context("无法确定当前目录")?,
    };
    Ok(root.join(target.dir_name()).join("skills").join(SKILL_NAME))
}

pub fn install(targets: &[Target], scope: Scope) -> Result<()> {
    if targets.is_empty() {
        return Err(anyhow!("没有指定安装目标"));
    }
    let exe = std::env::current_exe().context("无法定位当前可执行文件")?;
    let mut installed = Vec::new();

    for target in targets {
        let dir = base_dir(*target, scope)?;
        fs::create_dir_all(&dir).with_context(|| format!("创建目录失败: {}", dir.display()))?;
        fs::create_dir_all(dir.join("references"))
            .with_context(|| format!("创建目录失败: {}", dir.display()))?;

        // 旧版本在 skill 目录里复制过 exe,升级后要清掉,否则留着一份旧二进制
        let legacy_bin = dir.join(LEGACY_BIN_DIR);
        if legacy_bin.is_dir() {
            fs::remove_dir_all(&legacy_bin)
                .with_context(|| format!("清理旧的可执行文件目录失败: {}", legacy_bin.display()))?;
            println!("  已清理旧版本复制的 bin/ 目录: {}", legacy_bin.display());
        }

        // 无条件覆盖:skill 内容必须与当前二进制版本一致,不做“已存在就跳过”
        write_file(&dir.join("SKILL.md"), inject_entry(SKILL_MD, &exe.display().to_string()).as_bytes())?;
        write_file(&dir.join("commands.md"), COMMANDS_MD.as_bytes())?;
        write_file(&dir.join("README.md"), README_MD.as_bytes())?;
        write_file(&dir.join(".env.example"), ENV_EXAMPLE.as_bytes())?;
        write_file(
            &dir.join("references").join("compatibility-dev-v2.md"),
            COMPAT_MD.as_bytes(),
        )?;
        write_file(
            &dir.join("references").join("api-dev-v2.json"),
            API_CATALOG.as_bytes(),
        )?;

        let manifest = Manifest {
            version: env!("CARGO_PKG_VERSION").to_string(),
            panel_baseline: "dev-v2".to_string(),
            installed_at: crate::config::now_string(),
            source: exe.display().to_string(),
            binary: exe.display().to_string(),
        };
        write_file(
            &dir.join(MANIFEST),
            serde_json::to_string_pretty(&manifest)?.as_bytes(),
        )?;
        installed.push(dir);
    }

    println!(
        "已安装 skill {SKILL_NAME} v{} ({} 个目标)",
        env!("CARGO_PKG_VERSION"),
        installed.len()
    );
    for dir in &installed {
        println!("  {}  (CLI: {})", dir.display(), exe.display());
    }
    println!("\nskill 不再复制可执行文件,而是调用上面这个路径;升级 CLI 后无需重装 skill。");
    println!("切换 Node 版本或重装后若路径失效,重跑 `1panel-agent-cli skill install` 记录新路径。");
    println!("\n自检: 先运行 1panel-agent-cli init 配置面板地址与 API Key,再跑 1panel-agent-cli doctor");
    Ok(())
}

pub fn list() -> Result<()> {
    let mut found = 0;
    for scope in [Scope::User, Scope::Project] {
        for target in [Target::Agents, Target::Claude] {
            let dir = match base_dir(target, scope) {
                Ok(d) => d,
                Err(_) => continue,
            };
            if !dir.exists() {
                continue;
            }
            found += 1;
            let manifest = fs::read_to_string(dir.join(MANIFEST)).ok();
            let parsed = manifest.as_deref().and_then(|text| serde_json::from_str::<Manifest>(text).ok());
            let scope_label = if scope == Scope::User { "用户级" } else { "项目级" };

            let Some(m) = parsed else {
                println!("{scope_label:<12} {} 无版本清单(建议重跑 skill install)", dir.display());
                continue;
            };

            println!("{scope_label:<12} {} v{} (安装于 {})", dir.display(), m.version, m.installed_at);
            println!("{:<12} CLI: {}", "", if m.binary.is_empty() { "(旧清单未记录)" } else { &m.binary });

            // 记录路径是否还有效、以及实际版本是否与文档版本一致
            if m.binary.is_empty() {
                continue;
            }

            let bin = Path::new(&m.binary);
            if !bin.is_file() {
                println!(
                    "{:<12} 警告: 记录的路径已不存在(切换 Node 版本或重装过?),重跑 skill install 重新记录;目前只能靠 PATH 上的 1panel-agent-cli",
                    ""
                );
                continue;
            }

            match probe_version(bin) {
                Some(live) if live != m.version => println!(
                    "{:<12} 提示: CLI 已是 v{live},skill 文档是 v{};重跑 skill install 更新文档与记录",
                    "", m.version
                ),
                Some(live) => println!("{:<12} 路径有效,当前 CLI v{live}", ""),
                None => println!("{:<12} 警告: 该路径无法执行(权限或文件损坏)", ""),
            }
        }
    }
    if found == 0 {
        println!("尚未安装任何 1panel-agent-cli skill。执行: 1panel-agent-cli skill install");
    }
    Ok(())
}

/// 跑一次 `<bin> --version`,取出版本号;失败返回 None。
fn probe_version(bin: &Path) -> Option<String> {
    let out = std::process::Command::new(bin).arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }

    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace().last().map(str::to_string)
}

pub fn uninstall(targets: &[Target], scope: Scope) -> Result<()> {
    let mut removed = 0;
    for target in targets {
        let dir = base_dir(*target, scope)?;
        if dir.exists() {
            fs::remove_dir_all(&dir)
                .with_context(|| format!("删除失败: {}", dir.display()))?;
            println!("已删除 {}", dir.display());
            removed += 1;
        }
    }
    if removed == 0 {
        println!("没有找到需要删除的安装");
    }
    Ok(())
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes).with_context(|| format!("写入失败: {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "---\nname: x\n---\n\n# 标题\n\n正文第一行\n";

    #[test]
    fn entry_goes_under_first_heading_after_frontmatter() {
        let out = inject_entry(DOC, r"D:\npm\1panel-agent-cli.cmd");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "---", "frontmatter 必须在最前");
        assert_eq!(lines[2], "---");
        assert_eq!(lines[4], "# 标题");
        // 标题后空一行,再接注入块
        assert_eq!(lines[5], "");
        assert!(lines[6].starts_with(ENTRY_MARK), "{out}");
        assert!(lines[6].contains(r"D:\npm\1panel-agent-cli.cmd"), "{out}");
        assert!(lines[7].contains("PATH"), "{out}");
        assert!(out.contains("正文第一行"));
    }

    #[test]
    fn second_install_does_not_stack_blocks() {
        let once = inject_entry(DOC, "/usr/local/bin/1panel-agent-cli");
        let twice = inject_entry(&once, "/opt/bin/1panel-agent-cli");
        assert_eq!(twice.matches(ENTRY_MARK).count(), 1, "{twice}");
        assert!(twice.contains("/opt/bin/1panel-agent-cli"));
        assert!(!twice.contains("/usr/local/bin/1panel-agent-cli"));
    }

    #[test]
    fn document_without_frontmatter_still_gets_marker() {
        let out = inject_entry("# 只有标题\n\n正文\n", "/x/cli");
        assert!(out.starts_with("# 只有标题\n"), "{out}");
        assert_eq!(out.matches(ENTRY_MARK).count(), 1);
        assert!(out.contains("/x/cli"));
    }

    #[test]
    fn document_without_heading_falls_back_to_top() {
        let out = inject_entry("纯文本说明\n", "/x/cli");
        assert!(out.contains(ENTRY_MARK) && out.contains("/x/cli"), "{out}");
        assert!(out.contains("纯文本说明"));
    }

    #[test]
    fn real_skill_md_survives_injection() {
        let out = inject_entry(SKILL_MD, "/usr/local/bin/1panel-agent-cli");
        assert!(out.starts_with("---\nname: 1panel-agent-cli"), "frontmatter 必须完好");
        assert_eq!(out.matches(ENTRY_MARK).count(), 1);
        assert!(out.contains("## 环境"));
        // 注入块在「## 环境」之前:agent 先看到路径再读探测顺序
        let entry_at = out.find(ENTRY_MARK).unwrap();
        let env_at = out.find("## 环境").unwrap();
        assert!(entry_at < env_at, "本机路径应出现在环境章节之前");
    }
}
