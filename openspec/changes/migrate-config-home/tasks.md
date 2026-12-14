# Tasks

## 1. 配置目录解析

- [x] 1.1 在 `cli/src/session.rs` 新增 `home_dir()`（读 `HOME`，Windows 读 `USERPROFILE`）并让 `config_dir()` 改为拼接 `<home>/.config/1panel-agent-cli`；两个变量都缺失时才回退 `dirs::config_dir()`。验证：单测覆盖 Unix 与 Windows 两条解析分支（注入环境变量而非依赖真实 HOME）。
- [x] 1.2 新增 `legacy_config_dir()` 返回旧版路径（原 `dirs::config_dir()` 行为）；在 Unix 上两者应相等。验证：单测断言 Unix 下新旧路径相同、Windows 下不同。
- [x] 1.3 把"本次生效目录"放进进程级 `OnceLock<PathBuf>`，`config_dir()` 优先读取它、未设置时才做纯路径解析。验证：单测先设 OnceLock 再断言 `profile_path()` 使用该目录。

## 2. 迁移状态机

- [x] 2.1 实现单 profile 迁移：旧文件原子改名为 `<profile>.json.migrating` → 反序列化校验 → 写新目录 `.tmp` → 收紧 Unix 权限 → 原子改名到 `<profile>.json` → 中间态改名为 `<profile>.json.legacy`。验证：单测以临时目录构造场景，断言新文件内容等价、旧目录只剩 `.legacy`、权限为 0600（Unix）。
- [x] 2.2 实现"新配置已存在则不迁移""两边都没有则无操作""新旧相同路径时整体跳过"三条短路。验证：三个单测分别断言无写入、无改名、无报错。
- [x] 2.3 实现逐文件容错：反序列化失败或写入失败时尽力把 `.migrating` 改回原名，记录告警并继续下一个 profile。验证：单测放入一个损坏 JSON 与一个正常 JSON，断言正常那个迁移成功、损坏那个保持原名、函数返回成功。
- [x] 2.4 迁移所有 `*.json`（多 profile）并处理 `upgrade-history.jsonl` 的追加合并。验证：单测构造 `default.json` + `prod.json` + 两端各一条 history，断言三个产物齐全且 history 行数为 2、旧记录在前。
- [x] 2.5 迁移前探测新目录可写；不可写时把旧目录写入 `OnceLock` 并告警，函数返回成功。验证：单测把新目录路径指向只读位置（或注入写入失败），断言生效目录为旧目录且不返回 Err。

## 3. 启动钩子

- [x] 3.1 在 `cli/src/main.rs` 的 `fn main()` 分发前调用一次 `session::migrate_legacy()`，并把结果目录写进 `OnceLock`。验证：手工在临时 HOME 下放旧配置后运行 `1panel-agent-cli config show`，断言读到的是迁移后的配置。
- [x] 3.2 确认迁移钩子对 `init`、`config`、`doctor`、`api` 全部生效（`configcmd` 走 `profile_path()` 而非 `resolve()`）。验证：分别执行这四个子命令各一次，均能在新目录看到配置。

## 4. 提示与可见性

- [x] 4.1 迁移成功、迁移失败回退、跳过损坏文件三类信息一律写 stderr，且只在真正发生时输出。验证：捕获 stdout/stderr 分别断言；未发生迁移时 stderr 为空。
- [x] 4.2 `config show` 在解释旧目录存在时追加一行状态（已迁移 / 已忽略），并保持 `配置文件: <绝对路径>` 指向新目录。验证：构造"旧目录只剩 .legacy"与"新旧都有"两种场景，断言输出文案。

## 5. 文档与权限表述

- [x] 5.1 `commands.md`、`README.md`、`SKILL.md` 的配置路径改为「Unix `~/.config/1panel-agent-cli/`；Windows `%USERPROFILE%\.config\1panel-agent-cli\`」。验证：全文搜索 `APPDATA` 与 `~/.config` 后逐处核对。
- [x] 5.2 把"权限 0600"改为只在 Unix 语境成立，并在 README「已知限制」补一条：Windows 上无等价权限保护、`.legacy` 为明文副本。验证：通读 README 安全章节，确认无 Windows 0600 的表述。
- [x] 5.3 在 README 补升级说明：老用户首次执行任意命令即自动迁移，降级时需把 `.legacy` 改回原名。验证：按文档描述在临时 HOME 上走一遍升级与降级路径。

## 6. 集成验证

- [x] 6.1 `cargo test` 全绿且新增单测覆盖第 1、2 组全部分支。验证：本地 `cargo test` 输出通过数与新增用例数一致。
- [x] 6.2 在真实面板上跑一次端到端：临时 HOME 放入旧配置 → `config show` 确认迁移 → `doctor` 四项通过 → `api get core/auth/current` 成功。验证：四条命令的实际输出。
- [x] 6.3 `cargo build --release` 零警告，`cargo clippy` 不新增告警。验证：构建输出。

## Workflow follow-up

- 归档本变更前确认 2.1.0 已发布且文档与实现一致。
