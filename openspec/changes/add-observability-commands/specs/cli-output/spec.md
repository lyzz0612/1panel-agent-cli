# Spec Delta

## Purpose

约定 CLI 在机器消费场景下的输出形态，使 agent 与脚本能稳定解析命令结果，而不必从人类可读的表格里做正则提取。

## ADDED Requirements

### Requirement: 结构化输出开关

声明支持结构化的命令 SHALL 接受 `--json`，启用后把结果作为单个 JSON 文档输出；未启用时保持人类可读输出。

#### Scenario: 启用

- **WHEN** 用户执行 `dashboard --json`
- **THEN** stdout 是一段可直接解析的 JSON，退出码为 0

#### Scenario: 未启用

- **WHEN** 用户执行 `dashboard`
- **THEN** stdout 是人类可读文本，不含裸 JSON 片段

### Requirement: stdout 纯净性

启用 `--json` 时，除结果文档外 MUST NOT 向 stdout 输出任何内容；提示、告警、进度与调试信息 SHALL 写入 stderr。

#### Scenario: 附带的提示

- **WHEN** 命令在输出结果前需要提示（如分页截断、字段被脱敏）
- **THEN** 提示出现在 stderr，stdout 仍是完整可解析的 JSON

### Requirement: 结果文档形态

`--json` 输出的顶层 SHALL 是对象或数组之一；列表类命令 SHALL 在对象中同时给出条目与总数，使调用方不依赖 stderr 判断是否还有下一页。

#### Scenario: 列表结果

- **WHEN** 用户执行 `cronjob list --json`
- **THEN** 顶层对象含条目数组与总条数字段

#### Scenario: 单条结果

- **WHEN** 用户执行 `dashboard --json`
- **THEN** 顶层是一个对象，字段与人类可读输出所展示的信息一致

### Requirement: 错误表达

命令失败时 SHALL 向 stderr 输出可读原因并以非零退出码结束；启用 `--json` 时 MUST NOT 在 stdout 输出半截 JSON。

#### Scenario: 请求失败

- **WHEN** 面板返回 4xx/5xx 或网络不可达
- **THEN** stdout 无输出，stderr 有原因说明，退出码非零

### Requirement: 敏感字段默认脱敏

`--json` 输出 SHALL 默认对密码、密钥、令牌一类字段脱敏，与 `api` 命令现有行为一致；需要原值时 SHALL 要求显式开关。

#### Scenario: 默认脱敏

- **WHEN** 输出中包含名称形如 password/token/secret 的字段
- **THEN** 值被替换为脱敏标记

#### Scenario: 显式请求原值

- **WHEN** 用户显式要求显示原值
- **THEN** 字段以原值输出，并在 stderr 提示该输出含敏感信息

### Requirement: 适用范围可发现

`--json` 的支持范围 SHALL 在命令帮助与 `commands.md` 中可查；未支持的命令 MUST NOT 静默接受该参数并忽略它。

#### Scenario: 不支持的命令

- **WHEN** 用户对未支持 `--json` 的命令传入该参数
- **THEN** 命令报参数错误而不是静默忽略
