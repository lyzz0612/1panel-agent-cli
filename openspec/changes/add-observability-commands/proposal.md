# Proposal

## Why

官方面向 agent 的 skill 提供 56 个只读能力（监控、容器状态与日志、面板操作日志、计划任务记录等），而本地 CLI 的读侧几乎是空的：`container` 只有 list/updates/check/upgrade，`logs`、`cronjob`、`dashboard` 三个域一条命令都没有。agent 被问「服务器怎么了」时，第一步就没有结构化取数手段，只能靠 `api` 拼 JSON——而 `api --body` 在 PowerShell 5.1 下连合法 JSON 都传不进去（本轮已现场复现 `--body 不是合法的 JSON`）。

结果是：工具会改不会看，agent 排查只能猜。这不是「命令数量对齐」问题，而是排障链路的入口缺失。

## What Changes

- 新增 `dashboard`：一条命令给出 OS/内核/负载/内存/磁盘与前 3 个吃 CPU/内存的进程；`dashboard history --range` 取历史曲线。
- 新增 `container status`、`container logs <name> --tail/--since`：容器排障三件套里最常用的两件（status 合并 Docker 状态与资源上限）。
- 新增 `logs operation`、`logs login`、`logs tail <website:..|system:..>`：面板操作日志、登录日志、按类别读日志行。
- 新增 `cronjob list`、`cronjob records <id> [--log]`：计划任务列表与执行记录（含记录日志）。
- 新增 `cli-output` 能力：这些命令支持 `--json`，stdout 只输出可解析的结构化结果，提示与告警一律 stderr。
- 容器日志端点返回事件流，客户端需要新增流式读取能力（当前只有 JSON 与 multipart 上传）。
- 本次**不**新增任何写操作，也不引入 `cronjob run`（已裁定暂缓）。

## Capabilities

### New Capabilities

- `panel-observability`: 面向排障的只读命令面——面板与主机概览、容器状态与日志、面板审计日志、计划任务记录，及其分页、时间范围与默认值约定。
- `cli-output`: CLI 的结构化输出约定——`--json` 的适用范围、stdout 纯净性与 stderr 分工、错误与非零退出码的表达。

### Modified Capabilities

（无。`openspec/specs/` 当前为空。）

## Impact

- 代码：新增 `cli/src/dashboard.rs`、`cli/src/logs.rs`、`cli/src/cronjob.rs`；扩展 `cli/src/container.rs`、`cli/src/client.rs`（事件流读取）、`cli/src/main.rs`（子命令与 `--json` 参数）。
- 依赖：不新增 crate（SSE 用 reqwest 的流式响应按行解析）。
- 文档：`commands.md` 新增三节，`SKILL.md` 补「何时用观测命令替代 api」，`README.md` 命令面总览表增行。
- 面板兼容：基于 1Panel v2.4.2 实测路由；`logs tail` 依赖 `logs/system/files` 返回的日期清单。
- 发布：与 `add-file-and-compose-commands` 一起作为 2.1.1 发布。
