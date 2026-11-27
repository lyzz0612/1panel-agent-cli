//! 把本仓库自带的 Agent Skill 安装到 agent 的 skill 目录。
//!
//! 内容全部随二进制编译进来(include_str!),因此无论从哪个目录运行
//! 都能装出与当前版本一致的一套 skill,不依赖解压后的 zip 布局。
//!
//! 目标目录(用户级):
//! - `~/.agents/skills/1panel-agent-cli`  ← 本 harness / agent 通用约定
//! - `~/.claude/skills/1panel-agent-cli`  ← Claude Code
//! 项目级则落在当前仓库下 `./.agents/skills` 与 `./.claude/skills`。

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const SKILL_NAME: &str = "1panel-agent-cli";
const MANIFEST: &str = ".1panel-agent-cli-skill.json";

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
        fs::create_dir_all(dir.join("bin"))
            .with_context(|| format!("创建目录失败: {}", dir.display()))?;
        fs::create_dir_all(dir.join("references"))
            .with_context(|| format!("创建目录失败: {}", dir.display()))?;

        // 无条件覆盖:skill 内容必须与当前二进制版本一致,不做“已存在就跳过”
        write_file(&dir.join("SKILL.md"), SKILL_MD.as_bytes())?;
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

        // 复制当前二进制;若当前进程就跑在目标位置则跳过,避免自我覆盖
        let bin_name = format!("1panel-agent-cli{}", std::env::consts::EXE_SUFFIX);
        let dest_bin = dir.join("bin").join(&bin_name);
        let same_file = fs::canonicalize(&exe).ok() == fs::canonicalize(&dest_bin).ok()
            && fs::canonicalize(&dest_bin).is_ok();
        if same_file {
            println!("  二进制已在目标位置,跳过复制: {}", dest_bin.display());
        } else {
            fs::copy(&exe, &dest_bin).with_context(|| {
                format!("复制可执行文件失败: {} → {}", exe.display(), dest_bin.display())
            })?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&dest_bin, fs::Permissions::from_mode(0o755));
            }
        }

        let manifest = Manifest {
            version: env!("CARGO_PKG_VERSION").to_string(),
            panel_baseline: "dev-v2".to_string(),
            installed_at: crate::auth::now_string(),
            source: exe.display().to_string(),
        };
        write_file(
            &dir.join(MANIFEST),
            serde_json::to_string_pretty(&manifest)?.as_bytes(),
        )?;
        installed.push((dir, bin_name));
    }

    println!(
        "已安装 skill {SKILL_NAME} v{} ({} 个目标)",
        env!("CARGO_PKG_VERSION"),
        installed.len()
    );
    for (dir, bin) in &installed {
        println!("  {}  (入口 bin/{bin})", dir.display());
    }
    println!("\n自检: 先配置凭据(PANEL_URL + PANEL_API_KEY,或 login 会话),再跑 1panel-agent-cli doctor");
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
            let detail = match manifest {
                Some(text) => match serde_json::from_str::<Manifest>(&text) {
                    Ok(m) => format!("v{} (安装于 {})", m.version, m.installed_at),
                    Err(_) => "清单损坏".to_string(),
                },
                None => "无版本清单".to_string(),
            };
            let bin_ok = dir
                .join("bin")
                .join(format!("1panel-agent-cli{}", std::env::consts::EXE_SUFFIX))
                .exists();
            println!(
                "{:<12} {} {}{}",
                if scope == Scope::User { "用户级" } else { "项目级" },
                dir.display(),
                detail,
                if bin_ok { "" } else { "  [缺可执行文件]" }
            );
        }
    }
    if found == 0 {
        println!("尚未安装任何 1panel-agent-cli skill。执行: 1panel-agent-cli skill install");
    }
    Ok(())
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