# Design

## Context

- 现状：`cli/src/session.rs` 的 `config_dir()` 调 `dirs::config_dir()`，Windows 得到 `%APPDATA%\<app>`，Unix 得到 `~/.config/<app>`；`profile_path()`、`save_profile()`、`load_profile()`、`config_root()` 全部基于它。
- `config_root()` 另被 `cli/src/container.rs` 用于写 `upgrade-history.jsonl`。
- `configcmd.rs` 的 `show()` 已打印 `配置文件: <path>`，所以路径可见性不是缺口，缺口是路径与文档不一致。
- `main.rs` 是 `clap` 单入口，所有子命令在 `fn main()` 里一次分发，适合挂一次性钩子。
- 权限：`save_profile()` 的 `set_permissions(0o600)` 在 `#[cfg(unix)]` 内，Windows 无等价动作（本轮已裁定不做 ACL）。
- 面板侧与本变更无关，只涉及本地文件布局。

## Goals / Non-Goals

**Goals:**

- 配置目录全平台统一为 `$HOME/.config/1panel-agent-cli`，使三处文档的路径描述成为事实。
- 升级后用户零操作：首次执行任意子命令即完成迁移，且不破坏现有 key。
- 迁移的任何失败路径都不能使 CLI 不可用。

**Non-Goals:**

- 不做配置文件加密或 DPAPI；不做 Windows ACL 收紧。
- 不做 profile 的跨机器同步。
- 不清理 `.legacy` 文件（保留给用户与回滚）。
- 不改变 profile JSON 结构、环境变量优先级与 `--env` 语义。

## Decisions

### 1. 显式解析 `$HOME/.config`，不再用 `dirs::config_dir()`

`config_dir()` 改为：优先 `$HOME`（Windows 取 `%USERPROFILE%`），拼 `.config/1panel-agent-cli`；两者都缺失时才回退 `dirs::config_dir()`。这样 Unix 行为不变，Windows 与文档一致。

- 备选 A：改用 `%LOCALAPPDATA%`——符合 Windows「本机数据」惯例，但依旧与文档不一致，且需要平台分支。
- 备选 B：保持 `dirs::config_dir()` 只改文档——零代码，但把明文 key 留在可漫游语义的目录里，且平台分支叙事保留。
- 选显式解析：一次改动让实现、文档、用户既有习惯（该机 `~/.config` 已有 8 个工具）三者一致。

### 2. `$HOME` 缺失时不迁移，直接回退旧默认目录

旧默认目录用 `dirs::config_dir()` 计算，仅在需要判断迁移来源时使用；Unix 上它与新目录同值，此时新旧相同，迁移自然为空操作，不需要 `#[cfg]` 分支。

### 3. 迁移单点挂在 `fn main()` 开头，不塞进 `config_dir()`

迁移需要一个"本次进程实际生效的目录"，而 `config_dir()` 是纯路径函数、会被多次调用。做法：

- `migrate_legacy()` 在 `fn main()` 分发前调用一次。
- 它内部解析新旧两个目录、执行迁移，并把**最终生效目录**写入进程级 `OnceLock<PathBuf>`。
- `config_dir()` 先查 `OnceLock`，命中即返回；未命中（如单元测试直接调用）走纯路径解析。

备选：在 `config_dir()` 里懒迁移——会被 `profile_path()`/`save_profile()`/`load_profile()` 多处触发，容易重复迁移与递归（迁移本身要读写配置目录），排除。

### 4. 每个 profile 用「改名中间态」实现原子与并发安全

单个 profile 的迁移序列：

1. 旧 `<profile>.json` 原子 `rename` 为 `<profile>.json.migrating`（并发时只有一个进程成功，另一个看到文件已不在，按"无事可做"处理）。
2. 读 `.migrating` 内容并反序列化为 `Profile` 校验。
3. 写新目录 `<profile>.json.tmp` → 收紧权限（Unix）→ 原子 `rename` 到 `<profile>.json`。
4. `.migrating` 改名为 `<profile>.json.legacy`。

任一步失败：尝试把 `.migrating` 改回原名（尽力而为），记录告警，继续下一个 profile。

- 备选：先 `copy` 再 `delete` 旧文件——中间态会同时存在两份有效配置，且中断后难以判断谁赢。
- 用 `rename` 而非先读后删，是因为 `rename` 在同一文件系统内是原子的，天然充当互斥。

### 5. 新目录不可写时 `config_dir()` 返回旧目录

迁移开始时先探测新目录可写（创建目录 + 写临时探针）。不可写则把旧目录写入 `OnceLock` 并告警，本次进程所有读写都落在旧目录；下次启动重试。这样"迁移"是纯增强，不构成单点故障。

### 6. `upgrade-history.jsonl` 按追加合并

该文件是 append-only JSONL。新目录无文件时直接迁移；两边都有时，把旧内容放在前面拼接后写入新文件，旧文件改名 `.legacy`。不做去重——重复记录无副作用，交给使用者阅读。

### 7. 提示一律 stderr

迁移成功、迁移失败、跳过损坏文件、回退旧目录四类信息都写 stderr。理由：`api get` 与后续 `--json` 命令的 stdout 会被上游程序或 agent 直接解析。

### 8. 损坏的 profile 文件不阻塞

反序列化失败视为"该文件不可迁移"，跳过并告警；不改名、不删除，便于用户自行修复。

## Risks / Trade-offs

- [用户回退到旧版 CLI] → 旧版读旧目录，而旧配置已变成 `.json.legacy`，表现为"未配置"。Mitigation：迁移提示里写明 `.legacy` 路径；文档"已知限制"补一句降级时手动改回。
- [迁移后旧文件仍含明文 key] → `.legacy` 留在旧目录里，等于没消除旧目录的暴露面。Mitigation：接受（用户裁定不删）；文档说明 `.legacy` 是明文副本，可自行删除。
- [`.legacy` 被误读] → `load_profile()` 只认 `<profile>.json`，`.legacy` 不会命中；测试覆盖该场景。
- [`$HOME` 与 `%USERPROFILE%` 不一致]（如 Git Bash 设 `HOME`）→ 以环境变量为准，与既有 `--env` 行为一致；迁移判定用同一套解析，不会造成两处目录互斥。
- [并发下两个进程都拿到 `.migrating` 失败] → 失败方按"旧文件已不在"直接跳过，本次命令用新目录配置（此时新文件可能尚未落盘，退化为"未配置"并提示 `init`）。接受该极端窗口。

## Migration Plan

1. 发 2.1.0；老用户升级后首次执行任意子命令触发迁移，stderr 有一行提示。
2. 回滚：把 `<profile>.json.legacy` 改名回 `<profile>.json`，并降级到 2.0.x。
3. 不提供自动回滚命令（一次性迁移，成本高于收益）。

## Open Questions

- `.legacy` 是否在后续版本里提供 `config clean-legacy` 清理命令：不影响本次 spec 与实现，可延后。
