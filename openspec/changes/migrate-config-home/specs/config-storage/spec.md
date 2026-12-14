# Spec Delta

## Purpose

定义 1panel-agent-cli 的凭据配置存于何处、路径如何解析、旧版本遗留的配置如何被自动迁移，以及迁移失败时如何保证工具仍可用。

## ADDED Requirements

### Requirement: 配置目录位置

CLI SHALL 在全部受支持平台上把 profile 配置存于 `$HOME/.config/1panel-agent-cli/`（Windows 取 `%USERPROFILE%\.config\1panel-agent-cli\`），而不是平台默认的应用数据目录。

#### Scenario: Linux / macOS

- **WHEN** 在 Linux 或 macOS 上保存 profile `default`
- **THEN** 配置写入 `~/.config/1panel-agent-cli/default.json`

#### Scenario: Windows

- **WHEN** 在 Windows 上保存 profile `default`
- **THEN** 配置写入 `%USERPROFILE%\.config\1panel-agent-cli\default.json`，且不再写入 `%APPDATA%\1panel-agent-cli\`

### Requirement: 无法确定主目录时的回退

当 `$HOME` 与 `%USERPROFILE%` 都无法解析时，CLI SHALL 回退到平台默认配置目录，并保证命令仍可执行。

#### Scenario: 缺少 HOME 与 USERPROFILE

- **WHEN** 两个主目录环境变量都缺失
- **THEN** CLI 使用平台默认配置目录保存配置，不异常退出

### Requirement: 旧配置自动迁移

CLI SHALL 在任子命令执行前检测旧目录，并在新目录尚无该 profile 时把旧目录里的配置迁移到新位置，不需要用户手工搬运或重新 `init`。

#### Scenario: 只有旧配置

- **WHEN** 旧目录存在 `default.json` 且新目录不存在 `default.json`，用户执行任一子命令
- **THEN** 命令正常执行，且新目录出现等价内容的 `default.json`

#### Scenario: 新配置已存在

- **WHEN** 新目录与旧目录都含有 `default.json`
- **THEN** CLI 使用新目录的配置，不覆盖、不合并，也不重复迁移

#### Scenario: 两边都没有配置

- **WHEN** 新旧目录都不存在 profile 文件
- **THEN** CLI 不执行任何迁移动作，未配置的提示与现状一致

#### Scenario: 迁移多个 profile

- **WHEN** 旧目录存在 `default.json` 与 `prod.json` 两个 profile
- **THEN** 两个 profile 都被迁移到新目录

### Requirement: 迁移的原子性与可重入性

单个 profile 的迁移 SHALL 通过中间态改名完成，使并发启动的多个进程最多只有一个执行迁移，且中断后再次启动不会产生半成品配置。

#### Scenario: 两个进程同时启动

- **WHEN** 两个 CLI 进程同时启动并同时发现待迁移的旧配置
- **THEN** 只有一个进程完成迁移，另一个看到新配置已存在并按"新配置已存在"处理

#### Scenario: 迁移中途被终止

- **WHEN** 迁移进行到一半时进程被终止
- **THEN** 旧配置文件未被破坏，下一次启动可以重新尝试迁移

### Requirement: 部分文件失败不阻塞

迁移 SHALL 逐文件独立处理；某个 profile 无法反序列化或写入失败时，CLI SHALL 跳过该文件、继续其他文件，并仍正常执行本次命令。

#### Scenario: 旧配置文件损坏

- **WHEN** 旧目录中的 `default.json` 内容不是合法 JSON
- **THEN** 该文件被跳过并在 stderr 说明，命令继续执行，其余 profile 正常迁移

### Requirement: 旧文件保留

迁移完成后 CLI SHALL 把旧文件重命名为 `<profile>.json.legacy` 保留在原处，不得删除；被重命名后的文件不得再被当作有效配置读取。

#### Scenario: 迁移后的旧文件

- **WHEN** 迁移完成后检查旧目录
- **THEN** 存在 `default.json.legacy`，不存在 `default.json`

#### Scenario: legacy 文件不被加载

- **WHEN** 新目录不存在配置而旧目录只有 `default.json.legacy`
- **THEN** CLI 视为未配置，不读取 `.legacy` 内容

### Requirement: 迁移失败时回退旧目录

当新目录不可写或迁移整体失败时，CLI SHALL 继续使用旧目录完成本次命令，只向 stderr 告警，不得因迁移失败而报错退出。

#### Scenario: 新目录不可写

- **WHEN** 新目录因权限或只读文件系统无法写入
- **THEN** 命令使用旧目录的配置正常执行，stderr 给出告警

### Requirement: 迁移提示只写 stderr

迁移发生与迁移失败的信息 SHALL 只输出到 stderr；stdout 的输出内容不得因迁移而改变，以保证 `--json` 与 `api` 等消费 stdout 的场景不受影响。

#### Scenario: 迁移后执行 JSON 输出命令

- **WHEN** 首次启动触发迁移，且本次执行的命令输出 JSON
- **THEN** stdout 仍是完整可解析的 JSON，迁移提示出现在 stderr

### Requirement: 升级历史随配置目录

`upgrade-history.jsonl` SHALL 与 profile 存于同一配置目录，并在迁移时一并迁移；新旧目录都存在该文件时 SHALL 按时间顺序合并而非覆盖。

#### Scenario: 两端都有历史

- **WHEN** 旧目录与新目录都存在 `upgrade-history.jsonl`
- **THEN** 迁移后的文件包含两者全部记录，旧记录在前

### Requirement: 配置路径可见

`config show` SHALL 打印当前生效的配置文件绝对路径，并在存在旧目录配置时说明其状态（已迁移或已忽略）。

#### Scenario: 查看配置

- **WHEN** 用户执行 `1panel-agent-cli config show`
- **THEN** 输出包含一行 `配置文件: <绝对路径>`，指向新目录

### Requirement: 文档如实描述平台差异

`README.md`、`commands.md`、`SKILL.md` SHALL 说明 Windows 与 Unix 的配置路径差异，并 MUST NOT 声明 Windows 上具备 Unix `0600` 的等价权限保护。

#### Scenario: 文档检查

- **WHEN** 审阅三处文档的配置与安全章节
- **THEN** 路径描述覆盖两个平台，权限描述只在 Unix 语境下声明 `0600`
