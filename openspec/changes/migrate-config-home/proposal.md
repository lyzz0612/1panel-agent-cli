# Proposal

## Why

CLI 目前用 `dirs::config_dir()` 定位配置目录，Windows 上落到 `%APPDATA%\1panel-agent-cli`，而 `commands.md`、`README.md`、`SKILL.md` 三处文档都承诺位置是 `~/.config/1panel-agent-cli`。文档与实现不一致，按文档找配置的 agent 会找不到（本轮排查已实测踩中）。

更实际的问题是 Windows 侧的安全面：配置里存着 API Key 明文，`0600` 权限收紧包在 `#[cfg(unix)]` 里，Windows 完全不生效。本机实测该目录继承了一条 `CodexSandboxUsers:(OI)(CI)(RX)` 的可读 ACE，两个沙箱账户 `CodexSandboxOffline` / `CodexSandboxOnline` 因此能读到明文 key。而 `~/.config` 的继承链上没有这条 ACE。

同时这台机器上 `~/.config` 已经是 8 个工具的落脚点（opencode、openspec、fish、git 等），统一到那里既符合用户既有习惯，也让文档不用改口。

## What Changes

- 配置目录改为全平台统一 `$HOME/.config/1panel-agent-cli`（Windows 取 `%USERPROFILE%\.config\1panel-agent-cli`），不再走 `dirs::config_dir()` 的平台差异。
- **升级后自动迁移**：启动任意子命令时检测旧目录，把旧 profile（含多 profile）与 `upgrade-history.jsonl` 迁移到新目录。
- 迁移是原子的、可重入的：旧文件先原子改名为中间态再处理，旧文件最终保留为 `<profile>.json.legacy`，不删除用户数据。
- 迁移失败或新目录不可写时，回退到旧目录继续工作；迁移属增强能力，不得让 CLI 不可用。
- `config show` 增加旧配置状态与路径显示。
- **BREAKING**（仅对直接引用旧路径的外部脚本；配置本身由自动迁移承接，无需人工搬运）。
- 文档修正：Windows 路径说明；「权限 0600」改为如实的平台差异描述（Windows 无等价保护）。

## Capabilities

### New Capabilities

- `config-storage`: 凭据配置文件的存放位置、目录解析优先级、旧路径自动迁移与失败回退行为。

### Modified Capabilities

（无。`openspec/specs/` 当前为空，本次是该能力的首次定义。）

## Impact

- 代码：`cli/src/session.rs`（`config_dir()` 与迁移状态机）、`cli/src/main.rs`（分发前挂迁移钩子）、`cli/src/configcmd.rs`（`config show` 输出）、`cli/src/container.rs`（`upgrade-history.jsonl` 随 `config_root()` 走）。
- 行为：配置读写路径变化；首次启动多一次目录检测与可能的一次性迁移。
- 不改：环境变量 `PANEL_*` 与 `--env` `.env` 加载优先级、profile 文件 JSON 结构、`--profile` 语义。
- 文档：`README.md`、`commands.md`、`SKILL.md` 的路径与权限章节。
- 发布：作为 2.1.0 单独发布，先于后续命令面变更。
