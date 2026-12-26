//! profile 配置文件与运行时凭据解析。
//!
//! 本工具只支持 API Key 凭据。每个 profile 是配置目录下的一个
//! `<profile>.json`(Unix 下 0600),由 `init` / `config` 写入。
//! 配置目录全平台统一为 `<主目录>/.config/1panel-agent-cli`;
//! 2.0.x 在 Windows 上写在 `%APPDATA%\1panel-agent-cli`,启动时由 [`init_config_dir`] 自动迁移。
//! 各项生效值的优先级:环境变量(含 .env、--node)> profile 文件 > 内置默认值。

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use crate::apikey::ApiKeyAuth;

const APP_DIR: &str = "1panel-agent-cli";
const HISTORY_FILE: &str = "upgrade-history.jsonl";
/// 超过这个时长的 `.migrating` 视为上次迁移中断留下的,恢复原名后重试
const STALE_MIGRATING: Duration = Duration::from_secs(60);

/// 本进程实际生效的配置目录,由 [`init_config_dir`] 在分发子命令前写入一次。
static ACTIVE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// 落盘的 profile 配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    /// 面板地址(已去掉安全入口路径)
    #[serde(default)]
    pub url: String,
    /// API Key 明文
    #[serde(default)]
    pub key: String,
    /// 面板 key ID,可选
    #[serde(default)]
    pub key_id: String,
    /// auto / md5 / hmac-sha256,空等同 auto
    #[serde(default)]
    pub sign: String,
    /// 信任自签名证书
    #[serde(default)]
    pub insecure: bool,
    /// 多节点面板的目标节点,空等同 local
    #[serde(default)]
    pub node: String,
    /// 请求语言,空等同 zh
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub updated_at: String,

    // ---- 旧版文件(login / key use 写入)的字段,只读不写 ----
    #[serde(default, skip_serializing)]
    panel_url: String,
    #[serde(default, skip_serializing)]
    auth: Option<ApiKeyAuth>,
}

impl Profile {
    /// 把旧版 `{panel_url, auth:{...}}` 结构折算到新字段。
    /// 旧版仅有 cookie 会话的文件会得到一个没有 key 的 profile,需重新 init。
    fn migrate_legacy(&mut self) {
        if self.url.is_empty() && !self.panel_url.is_empty() {
            self.url = std::mem::take(&mut self.panel_url);
        }
        if let Some(auth) = self.auth.take() {
            if self.key.is_empty() {
                self.key = auth.secret;
                self.key_id = auth.key_id;
                self.sign = auth.sign;
            }
        }
    }
}

/// 运行时生效的凭据上下文,业务命令统一通过 [`resolve`] 获取。
#[derive(Debug, Clone)]
pub struct Session {
    pub panel_url: String,
    pub insecure: bool,
    pub node: String,
    pub language: String,
    pub auth: ApiKeyAuth,
}

// ===================== 配置目录解析 =====================

/// 按平台取主目录:Windows 先看 USERPROFILE 再看 HOME,其余平台只看 HOME。空值视为未设置。
fn home_from(get: impl Fn(&str) -> Option<String>, windows: bool) -> Option<PathBuf> {
    let keys: &[&str] = if windows { &["USERPROFILE", "HOME"] } else { &["HOME"] };
    keys.iter()
        .filter_map(|k| get(k))
        .find(|v| !v.trim().is_empty())
        .map(PathBuf::from)
}

fn home_dir() -> Option<PathBuf> {
    home_from(|k| std::env::var(k).ok(), cfg!(windows))
}

/// 2.0.x 使用的旧目录(平台默认配置目录)。Unix 上通常与新目录相同。
pub fn legacy_config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join(APP_DIR))
}

/// 新的默认目录 `<主目录>/.config/1panel-agent-cli`;主目录不可知时回退平台默认目录。
pub fn default_config_dir() -> Result<PathBuf> {
    if let Some(home) = home_dir() {
        return Ok(home.join(".config").join(APP_DIR));
    }

    legacy_config_dir().ok_or_else(|| anyhow!("无法确定主目录,也无法取得系统配置目录"))
}

/// 当前生效的配置目录:优先用启动时确定的目录,否则(如单元测试)按默认规则解析。
fn config_dir() -> Result<PathBuf> {
    let dir = match ACTIVE_DIR.get() {
        Some(d) => d.clone(),
        None => default_config_dir()?,
    };
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn config_root() -> Result<PathBuf> {
    config_dir()
}

pub fn profile_path(profile: &str) -> Result<PathBuf> {
    if profile.is_empty() || profile.contains(['/', '\\']) {
        return Err(anyhow!("非法的 profile 名称: {profile:?}"));
    }
    Ok(config_dir()?.join(format!("{profile}.json")))
}

/// 含 API Key 明文的文件在 Unix 上收紧为 0600;Windows 无等价动作。
fn restrict_permissions(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

pub fn save_profile(profile: &str, data: &Profile) -> Result<PathBuf> {
    let path = profile_path(profile)?;
    let json = serde_json::to_string_pretty(data)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, json)?;
    restrict_permissions(&tmp)?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

fn parse_profile(data: &str) -> serde_json::Result<Profile> {
    // 记事本 / PowerShell 5 写出的文件可能带 UTF-8 BOM
    serde_json::from_str(data.trim_start_matches('\u{feff}'))
}

/// 读取 profile 文件;文件不存在返回 `Ok(None)`。
pub fn load_profile(profile: &str) -> Result<Option<Profile>> {
    let path = profile_path(profile)?;
    if !path.exists() {
        return Ok(None);
    }
    let data = fs::read_to_string(&path)
        .with_context(|| format!("读取配置文件失败: {}", path.display()))?;
    let mut p = parse_profile(&data).with_context(|| format!("配置文件损坏: {}", path.display()))?;
    p.migrate_legacy();
    Ok(Some(p))
}

// ===================== 旧目录迁移 =====================

/// 一次迁移的结果:本进程应使用的目录,以及要写到 stderr 的提示。
#[derive(Debug)]
pub struct MigrationOutcome {
    pub active: PathBuf,
    pub notes: Vec<String>,
}

/// 启动时调用一次:确定生效目录(必要时从旧目录迁移),提示写 stderr。
/// 任何失败都只告警,不会让命令无法执行。
pub fn init_config_dir() {
    let Ok(new_dir) = default_config_dir() else {
        return;
    };
    let outcome = match legacy_config_dir() {
        Some(old_dir) => migrate_dirs(&new_dir, &old_dir),
        None => MigrationOutcome {
            active: new_dir,
            notes: Vec::new(),
        },
    };
    for note in &outcome.notes {
        eprintln!("{note}");
    }
    let _ = ACTIVE_DIR.set(outcome.active);
}

/// 把 `old` 里的 profile 与升级历史迁到 `new`。规则见 openspec config-storage:
/// 新目录已有同名 profile 时以新为准;单个文件失败不影响其他文件;
/// 新目录不可写时整体回退到旧目录。
pub fn migrate_dirs(new: &Path, old: &Path) -> MigrationOutcome {
    let mut notes = Vec::new();
    let unchanged = |notes| MigrationOutcome {
        active: new.to_path_buf(),
        notes,
    };

    // 新旧是同一目录(Unix 常见,或主目录不可知时)
    if same_dir(new, old) {
        return unchanged(notes);
    }

    recover_stale_migrating(old);
    let profiles = legacy_profiles(old);
    let has_history = old.join(HISTORY_FILE).is_file();

    // 旧目录没有可迁移的东西
    if profiles.is_empty() && !has_history {
        return unchanged(notes);
    }

    // 新目录不可写:本次继续用旧目录,下次启动再试
    if let Err(e) = probe_writable(new) {
        notes.push(format!(
            "警告: 新配置目录不可写({e}),本次继续使用旧目录 {}",
            old.display()
        ));
        return MigrationOutcome {
            active: old.to_path_buf(),
            notes,
        };
    }

    let mut migrated = Vec::new();
    for name in profiles {
        // 新目录已有同名 profile:以新为准,旧文件原样留着
        if new.join(format!("{name}.json")).exists() {
            continue;
        }

        match migrate_profile(new, old, &name) {
            Ok(true) => migrated.push(format!("{name}.json")),
            // 被并发进程抢先处理
            Ok(false) => {}
            Err(e) => notes.push(format!("警告: 跳过旧配置 {name}.json: {e:#}")),
        }
    }

    if has_history {
        match migrate_history(new, old) {
            Ok(true) => migrated.push(HISTORY_FILE.to_string()),
            Ok(false) => {}
            Err(e) => notes.push(format!("警告: 迁移 {HISTORY_FILE} 失败: {e:#}")),
        }
    }

    if !migrated.is_empty() {
        notes.insert(
            0,
            format!(
                "已迁移配置({}): {} → {}(旧文件保留为 .legacy)",
                migrated.join(", "),
                old.display(),
                new.display()
            ),
        );
    }
    unchanged(notes)
}

fn same_dir(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }

    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// 旧目录下待迁移的 profile 名(`<name>.json`,不含 `.legacy` 等)。
fn legacy_profiles(old: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(old) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            file.strip_suffix(".json").map(str::to_string)
        })
        .filter(|n| !n.is_empty())
        .collect();
    names.sort();
    names
}

/// 上次迁移被中断时,`.migrating` 会残留;足够旧的恢复原名,让本次重试。
fn recover_stale_migrating(old: &Path) {
    let Ok(entries) = fs::read_dir(old) else {
        return;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some(original) = file.strip_suffix(".migrating") else {
            continue;
        };
        let age = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .unwrap_or_default();
        let target = old.join(original);

        // 太新的可能正被另一个进程处理;原名已存在则不覆盖
        if age < STALE_MIGRATING || target.exists() {
            continue;
        }

        let _ = fs::rename(&path, &target);
    }
}

/// 创建目录并写一个探针文件,确认可写。
fn probe_writable(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".write-probe-{}", std::process::id()));
    fs::write(&probe, b"")?;
    fs::remove_file(&probe)
}

/// 旧文件改名占位,返回占位路径;文件已被别的进程拿走时返回 `None`。
fn claim(path: &Path) -> std::io::Result<Option<PathBuf>> {
    let claimed = append_ext(path, "migrating");
    match fs::rename(path, &claimed) {
        Ok(()) => Ok(Some(claimed)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// 占位文件转为 `.legacy`;已有同名 `.legacy` 时追加时间戳,不覆盖旧备份。
fn retire(claimed: &Path, original: &Path) -> std::io::Result<()> {
    let mut legacy = append_ext(original, "legacy");
    if legacy.exists() {
        let ts = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        legacy = append_ext(original, &format!("legacy.{ts}"));
    }
    fs::rename(claimed, legacy)
}

fn append_ext(path: &Path, ext: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".");
    s.push(ext);
    PathBuf::from(s)
}

/// 写临时文件、收紧权限、原子改名到目标。
fn write_atomic(target: &Path, data: &[u8]) -> Result<()> {
    let tmp = append_ext(target, "tmp");
    fs::write(&tmp, data).with_context(|| format!("写入 {} 失败", tmp.display()))?;
    let result = restrict_permissions(&tmp)
        .and_then(|_| fs::rename(&tmp, target).with_context(|| format!("写入 {} 失败", target.display())));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// 迁移一个 profile。返回 `Ok(false)` 表示文件已被并发进程处理。
fn migrate_profile(new: &Path, old: &Path, name: &str) -> Result<bool> {
    let original = old.join(format!("{name}.json"));
    let Some(claimed) = claim(&original)? else {
        return Ok(false);
    };

    let result = (|| -> Result<()> {
        let data = fs::read_to_string(&claimed).context("读取失败")?;
        parse_profile(&data).context("不是合法的配置文件")?;
        write_atomic(&new.join(format!("{name}.json")), data.as_bytes())
    })();

    // 失败:尽力恢复原名,便于用户自行修复或下次重试
    if let Err(e) = result {
        let _ = fs::rename(&claimed, &original);
        return Err(e);
    }

    retire(&claimed, &original)
        .with_context(|| format!("新配置已写入,但旧文件改名为 .legacy 失败: {}", claimed.display()))?;
    Ok(true)
}

/// 迁移升级历史:新目录已有时把旧记录拼在前面(JSONL 按时间追加)。
fn migrate_history(new: &Path, old: &Path) -> Result<bool> {
    let original = old.join(HISTORY_FILE);
    let Some(claimed) = claim(&original)? else {
        return Ok(false);
    };

    let result = (|| -> Result<()> {
        let mut merged = fs::read(&claimed).context("读取失败")?;
        let target = new.join(HISTORY_FILE);
        if target.exists() {
            if !merged.is_empty() && !merged.ends_with(b"\n") {
                merged.push(b'\n');
            }
            merged.extend(fs::read(&target).context("读取新目录的升级历史失败")?);
        }
        write_atomic(&target, &merged)
    })();

    if let Err(e) = result {
        let _ = fs::rename(&claimed, &original);
        return Err(e);
    }

    retire(&claimed, &original)?;
    Ok(true)
}

/// 给 `config show` 用:旧目录里与该 profile 有关的状态说明。
pub fn legacy_status(profile: &str) -> Option<String> {
    let active = config_dir().ok()?;
    let old = legacy_config_dir()?;
    let new = default_config_dir().ok()?;

    // 迁移失败回退到了旧目录
    if same_dir(&active, &old) && !same_dir(&new, &old) {
        return Some(format!(
            "注意    : 新配置目录 {} 不可写,当前使用旧目录",
            new.display()
        ));
    }

    // 新旧本来就是同一个目录
    if same_dir(&active, &old) {
        return None;
    }

    let pending = old.join(format!("{profile}.json"));
    if pending.is_file() {
        return Some(format!("旧配置  : {} (已忽略,以上面的配置文件为准)", pending.display()));
    }

    let legacy = old.join(format!("{profile}.json.legacy"));
    if legacy.is_file() {
        return Some(format!("旧配置  : {} (已迁移,可手动删除)", legacy.display()));
    }

    None
}

/// 某一项的生效值及其来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Env,
    Profile,
    Default,
}

impl Source {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Env => "环境变量",
            Self::Profile => "profile",
            Self::Default => "默认值",
        }
    }
}

/// 按「环境变量 > profile > 默认值」取某个配置项。
pub fn effective(field: &crate::configcmd::Field, profile: Option<&Profile>) -> (String, Source) {
    if let Some(v) = crate::config::env_get(field.env) {
        return (v, Source::Env);
    }
    if let Some(p) = profile {
        let v = crate::configcmd::get_field(p, field.key);
        if !v.is_empty() {
            return (v, Source::Profile);
        }
    }
    (field.default.to_string(), Source::Default)
}

/// 只从环境变量构造会话,完全不读写 profile 文件。
///
/// MCP 服务跑在容器里,没有主目录、也没有 profile:凭据一律来自
/// `PANEL_URL` / `PANEL_API_KEY` 等环境变量。
pub fn from_env() -> Result<Session> {
    use crate::configcmd::field;

    let (raw_url, _) = effective(field("url"), None);
    let (key, _) = effective(field("key"), None);
    if raw_url.is_empty() || key.is_empty() {
        let missing = match (raw_url.is_empty(), key.is_empty()) {
            (true, true) => "PANEL_URL 与 PANEL_API_KEY",
            (true, false) => "PANEL_URL",
            _ => "PANEL_API_KEY",
        };
        return Err(anyhow!("缺少{missing}:MCP 服务的凭据只从环境变量读取"));
    }

    let (panel_url, _) = crate::config::split_url(&raw_url)?;
    let (key_id, _) = effective(field("key-id"), None);
    let (sign, _) = effective(field("sign"), None);
    let (insecure, _) = effective(field("insecure"), None);
    let (node, _) = effective(field("node"), None);
    let (language, _) = effective(field("language"), None);

    Ok(Session {
        panel_url,
        insecure: crate::config::parse_bool(&insecure).unwrap_or(false),
        node,
        language,
        auth: ApiKeyAuth::new(key.trim().to_string(), key_id, sign),
    })
}

/// 解析当前 profile 生效的凭据上下文。缺少面板地址或 API Key 时给出可照做的报错。
pub fn resolve(profile: &str) -> Result<Session> {
    use crate::configcmd::field;
    let stored = load_profile(profile)?;
    let p = stored.as_ref();

    let (raw_url, _) = effective(field("url"), p);
    let (key, _) = effective(field("key"), p);
    if raw_url.is_empty() || key.is_empty() {
        let missing = match (raw_url.is_empty(), key.is_empty()) {
            (true, true) => "面板地址与 API Key",
            (true, false) => "面板地址",
            _ => "API Key",
        };
        return Err(anyhow!(
            "profile {profile:?} 缺少{missing}。\n\
             请运行 `1panel-agent-cli init` 逐项配置(非交互可用 `init --url ... --key -`),\n\
             或通过环境变量 PANEL_URL / PANEL_API_KEY 提供。"
        ));
    }
    let (panel_url, _) = crate::config::split_url(&raw_url)?;
    let (key_id, _) = effective(field("key-id"), p);
    let (sign, _) = effective(field("sign"), p);
    let (insecure, _) = effective(field("insecure"), p);
    let (node, _) = effective(field("node"), p);
    let (language, _) = effective(field("language"), p);

    Ok(Session {
        panel_url,
        insecure: crate::config::parse_bool(&insecure).unwrap_or(false),
        node,
        language,
        auth: ApiKeyAuth::new(key.trim().to_string(), key_id, sign),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_api_key_file_is_migrated() {
        let raw = r#"{"profile":"default","panel_url":"https://p:1","entrance":"",
            "username":"(api-key)","panel_name":"","logged_in_at":"x","insecure":true,
            "cookies":[],"auth":{"key_id":"7","secret":"s3","sign":"md5"}}"#;
        let mut p: Profile = serde_json::from_str(raw).unwrap();
        p.migrate_legacy();
        assert_eq!(p.url, "https://p:1");
        assert_eq!(p.key, "s3");
        assert_eq!(p.key_id, "7");
        assert_eq!(p.sign, "md5");
        assert!(p.insecure);
        let out = serde_json::to_string(&p).unwrap();
        assert!(!out.contains("panel_url") && !out.contains("\"auth\""));
    }

    #[test]
    fn legacy_cookie_file_has_no_key() {
        let raw = r#"{"panel_url":"http://p","cookies":[{"name":"a","value":"b"}]}"#;
        let mut p: Profile = serde_json::from_str(raw).unwrap();
        p.migrate_legacy();
        assert_eq!(p.url, "http://p");
        assert!(p.key.is_empty());
    }

    // ---------- 配置目录解析 ----------

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn home_resolution_per_platform() {
        let both = [("USERPROFILE", r"C:\Users\u"), ("HOME", "/home/u")];
        assert_eq!(home_from(env_of(&both), true), Some(PathBuf::from(r"C:\Users\u")));
        assert_eq!(home_from(env_of(&both), false), Some(PathBuf::from("/home/u")));

        // Windows 上 USERPROFILE 缺失或为空时用 HOME(如 Git Bash)
        let home_only = [("USERPROFILE", " "), ("HOME", "/c/Users/u")];
        assert_eq!(home_from(env_of(&home_only), true), Some(PathBuf::from("/c/Users/u")));

        // Unix 不看 USERPROFILE;都没有时返回 None,由调用方回退平台默认目录
        let win_only = [("USERPROFILE", r"C:\Users\u")];
        assert_eq!(home_from(env_of(&win_only), false), None);
        assert_eq!(home_from(env_of(&[]), true), None);
    }

    #[test]
    fn default_dir_is_dot_config() {
        let dir = default_config_dir().unwrap();
        assert!(dir.ends_with(Path::new(".config").join(APP_DIR)), "{}", dir.display());
    }

    // ---------- 迁移 ----------

    const SAMPLE: &str = r#"{"url":"https://p.example.com","key":"s3cret","sign":"auto"}"#;

    struct Sandbox {
        root: PathBuf,
    }

    impl Sandbox {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().join(format!("pac-mig-{tag}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(root.join("old")).unwrap();
            Self { root }
        }
        fn new_dir(&self) -> PathBuf {
            self.root.join("new")
        }
        fn old_dir(&self) -> PathBuf {
            self.root.join("old")
        }
        fn put_old(&self, name: &str, data: &str) {
            fs::write(self.old_dir().join(name), data).unwrap();
        }
        fn put_new(&self, name: &str, data: &str) {
            fs::create_dir_all(self.new_dir()).unwrap();
            fs::write(self.new_dir().join(name), data).unwrap();
        }
        fn run(&self) -> MigrationOutcome {
            migrate_dirs(&self.new_dir(), &self.old_dir())
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn migrates_profile_and_keeps_legacy() {
        let sb = Sandbox::new("one");
        sb.put_old("default.json", SAMPLE);

        let out = sb.run();

        assert_eq!(out.active, sb.new_dir());
        assert_eq!(fs::read_to_string(sb.new_dir().join("default.json")).unwrap(), SAMPLE);
        assert!(!sb.old_dir().join("default.json").exists());
        assert!(sb.old_dir().join("default.json.legacy").is_file());
        assert_eq!(out.notes.len(), 1);
        assert!(out.notes[0].contains("已迁移配置"), "{:?}", out.notes);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(sb.new_dir().join("default.json")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // 第二次运行无事可做,也不再提示
        let again = sb.run();
        assert!(again.notes.is_empty(), "{:?}", again.notes);
    }

    #[test]
    fn existing_new_profile_wins() {
        let sb = Sandbox::new("both");
        sb.put_old("default.json", r#"{"url":"https://old"}"#);
        sb.put_new("default.json", SAMPLE);

        let out = sb.run();

        assert!(out.notes.is_empty(), "{:?}", out.notes);
        assert_eq!(fs::read_to_string(sb.new_dir().join("default.json")).unwrap(), SAMPLE);
        // 旧文件不动,由 config show 标为「已忽略」
        assert!(sb.old_dir().join("default.json").is_file());
        assert!(!sb.old_dir().join("default.json.legacy").exists());
    }

    #[test]
    fn nothing_to_migrate_creates_nothing() {
        let sb = Sandbox::new("empty");
        sb.put_old("default.json.legacy", SAMPLE);

        let out = sb.run();

        assert!(out.notes.is_empty());
        assert_eq!(out.active, sb.new_dir());
        // .legacy 不算待迁移配置,新目录也不会被创建
        assert!(!sb.new_dir().exists());
    }

    #[test]
    fn same_directory_is_noop() {
        let sb = Sandbox::new("same");
        sb.put_old("default.json", SAMPLE);

        let out = migrate_dirs(&sb.old_dir(), &sb.old_dir());

        assert!(out.notes.is_empty());
        assert!(sb.old_dir().join("default.json").is_file());
    }

    #[test]
    fn corrupt_profile_is_skipped_others_migrate() {
        let sb = Sandbox::new("corrupt");
        sb.put_old("broken.json", "{ not json");
        sb.put_old("default.json", SAMPLE);
        sb.put_old("prod.json", SAMPLE);

        let out = sb.run();

        assert!(sb.new_dir().join("default.json").is_file());
        assert!(sb.new_dir().join("prod.json").is_file());
        assert!(!sb.new_dir().join("broken.json").exists());
        // 损坏的文件恢复原名留在旧目录,便于用户修
        assert!(sb.old_dir().join("broken.json").is_file());
        assert!(!sb.old_dir().join("broken.json.migrating").exists());
        assert!(out.notes.iter().any(|n| n.contains("broken.json")), "{:?}", out.notes);
        assert!(out.notes[0].contains("default.json, prod.json"), "{:?}", out.notes);
    }

    #[test]
    fn history_is_merged_old_first() {
        let sb = Sandbox::new("hist");
        sb.put_old(HISTORY_FILE, "{\"at\":\"old\"}");
        sb.put_new(HISTORY_FILE, "{\"at\":\"new\"}\n");

        sb.run();

        let merged = fs::read_to_string(sb.new_dir().join(HISTORY_FILE)).unwrap();
        let lines: Vec<&str> = merged.lines().collect();
        assert_eq!(lines, vec!["{\"at\":\"old\"}", "{\"at\":\"new\"}"]);
        assert!(sb.old_dir().join(format!("{HISTORY_FILE}.legacy")).is_file());
    }

    #[test]
    fn unwritable_new_dir_falls_back_to_old() {
        let sb = Sandbox::new("ro");
        sb.put_old("default.json", SAMPLE);
        // 新目录的位置被一个普通文件占住,无法创建目录
        fs::write(sb.new_dir(), b"").unwrap();

        let out = sb.run();

        assert_eq!(out.active, sb.old_dir());
        assert!(out.notes[0].contains("不可写"), "{:?}", out.notes);
        assert!(sb.old_dir().join("default.json").is_file());
    }

    #[test]
    fn concurrent_claim_loses_gracefully() {
        let sb = Sandbox::new("race");
        sb.put_old("default.json", SAMPLE);
        // 模拟另一个进程刚刚抢到这个文件
        fs::rename(
            sb.old_dir().join("default.json"),
            sb.old_dir().join("default.json.migrating"),
        )
        .unwrap();
        fs::create_dir_all(sb.new_dir()).unwrap();

        assert!(!migrate_profile(&sb.new_dir(), &sb.old_dir(), "default").unwrap());
        // 新鲜的占位文件不会被当成中断残留恢复
        recover_stale_migrating(&sb.old_dir());
        assert!(sb.old_dir().join("default.json.migrating").is_file());
    }

    #[test]
    fn interrupted_migration_is_retried() {
        let sb = Sandbox::new("stale");
        let stale = sb.old_dir().join("default.json.migrating");
        fs::write(&stale, SAMPLE).unwrap();
        // 回拨修改时间,模拟上一次迁移中途被杀
        let past = SystemTime::now() - STALE_MIGRATING * 2;
        fs::File::options().write(true).open(&stale).unwrap().set_modified(past).unwrap();

        let out = sb.run();

        assert!(out.notes[0].contains("已迁移配置"), "{:?}", out.notes);
        assert_eq!(fs::read_to_string(sb.new_dir().join("default.json")).unwrap(), SAMPLE);
        assert!(!stale.exists());
    }

    #[test]
    fn existing_legacy_backup_is_not_overwritten() {
        let sb = Sandbox::new("legacy2");
        sb.put_old("default.json.legacy", "earlier backup");
        sb.put_old("default.json", SAMPLE);

        sb.run();

        assert_eq!(
            fs::read_to_string(sb.old_dir().join("default.json.legacy")).unwrap(),
            "earlier backup"
        );
        let backups = fs::read_dir(sb.old_dir())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("default.json.legacy."))
            .count();
        assert_eq!(backups, 1);
    }
}
