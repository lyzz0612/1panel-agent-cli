# Tasks

## 1. 客户端流式读取

- [ ] 1.1 在 `cli/src/client.rs` 新增 `stream_lines(path, query, node)`：以 `Accept: text/event-stream` 发请求，按行消费响应体，返回日志行迭代器；同时兼容带 `data:` 前缀与纯文本两种形态。验证：单测用本地起的一个返回 `data: a\n\ndata: b\n\n` 的假端点，断言得到 `["a","b"]`。
- [ ] 1.2 为该函数加超时与中断处理：读流超过空闲阈值后结束而不是无限阻塞。验证：单测用一个只发一行不关闭的假端点，断言在阈值内返回已读行。

## 2. 输出约定落地

- [ ] 2.1 在 `cli/src/commands.rs`（或新 `output.rs`）实现 `emit_json(&Value)` 与 `emit_table(headers, rows)` 两个辅助；`emit_json` 只写 stdout 并且只写一次。验证：单测捕获输出，断言 JSON 可被 `serde_json::from_str` 解析且无前后杂讯。
- [ ] 2.2 给 9 条新命令加 `--json` 参数；确认同一参数加在未支持命令上会报参数错误。验证：`dashboard --json` 输出可解析 JSON；`container list --json` 报参数错误。
- [ ] 2.3 统一敏感字段处理：复用 `redact()`，`--json` 分支先脱敏再输出。验证：单测喂一个含 `password` 键的对象，断言输出被替换为脱敏标记。

## 3. dashboard 命令

- [ ] 3.1 实现 `dashboard`：聚合 `dashboard/base/os`、`dashboard/current/{io}/{net}`、`dashboard/current/top/cpu`、`dashboard/current/top/mem`，支持 `--io`/`--net`（默认 `all`）与 `--json`。验证：真机执行输出四项信息齐全；单测用桩响应断言字段映射。
- [ ] 3.2 实现分段降级：任一子请求失败只把该段标为不可用，其余照常输出，退出码为 0；全部失败时非零。验证：单测分别模拟一个子请求失败与全部失败，断言输出与退出码。
- [ ] 3.3 实现 `dashboard history --range`：支持相对时长与绝对区间，落到 `hosts/monitor/search`。验证：真机取最近 1 小时数据非空；非法范围报参数错误。

## 4. 容器观测

- [ ] 4.1 在 `cli/src/container.rs` 新增 `status`：合并 `containers/status` 与 `containers/limit`。验证：真机执行能看到 Docker 状态与资源上限；`--json` 输出含两类字段。
- [ ] 4.2 新增 `container logs <name>`：支持 `--tail`（默认 200）、`--since`（相对或绝对），使用 1.1 的流式读取。验证：对运行中的容器取 20 行，行数与内容与面板 UI 一致。
- [ ] 4.3 容器不存在时的错误：把面板返回映射为「容器未找到」，退出码非零。验证：对不存在的名字执行，断言 stderr 文案与退出码。

## 5. logs 域

- [ ] 5.1 新增 `cli/src/logs.rs` 的 `operation` 子命令：分页、`--status`、`--all`，输出含认证方式与 API Key 名的来源列。验证：真机执行能看到本轮探针留下的 api_key 记录；`--status failed` 只返回失败项。
- [ ] 5.2 新增 `login` 子命令：分页输出 IP、状态、时间。验证：真机执行非空。
- [ ] 5.3 新增 `tail <system:date|website:domain/file>`：`system` 先查 `logs/system/files` 的可用日期，再走 `files/read/:type`（固定 page/pageSize）；日期或域名不存在时提示可用值。验证：三种入参（有效系统日期、有效网站日志、不存在日期）各跑一次，断言输出与错误文案。

## 6. cronjob 域

- [ ] 6.1 新增 `cli/src/cronjob.rs` 的 `list`：固定补 `orderBy=created_at`、`order=descending`，支持 `--info`、`--order-by`、`--order`、分页。验证：真机执行返回任务列表，不因缺 OrderBy 报 400。
- [ ] 6.2 新增 `records <id>`：列出执行记录，`--log` 追加最近一次记录日志。验证：对一个有执行历史的任务执行两种形态，断言记录条数与日志内容。

## 7. 能力不可用提示

- [ ] 7.1 在客户端错误处理里对 404/403 增加上下文（命令名 + 请求路径），输出「面板版本不支持」/「key 无权访问」并保留面板原始消息。验证：单测用桩响应断言两种文案；真机用不存在的路径触发 404 观察实际文案。

## 8. 文档

- [ ] 8.1 `commands.md` 新增 `dashboard`、`logs`、`cronjob` 三节，标注 `--json` 支持范围与默认分页、时间格式。验证：按文档示例逐条执行，命令均可用。
- [ ] 8.2 `SKILL.md` 增加「先观测再操作」的指引：排查类请求优先用这些命令，`api` 只用于长尾。验证：通读 skill，确认有明确优先级描述与至少两个示例。
- [ ] 8.3 `README.md` 命令面总览表补充三个新域。验证：表格行与 `commands.md` 一致。

## 9. 集成验证

- [ ] 9.1 `cargo test` 全绿，新增用例覆盖流式解析、分段降级、分页翻页、相对时间解析。验证：测试输出。
- [ ] 9.2 真机走一遍排障链路：`dashboard` → `container status` → `container logs` → `logs operation --status failed` → `cronjob list`，全部成功且每条 `--json` 可解析。验证：五条命令的实际输出。
- [ ] 9.3 `cargo build --release` 零警告；确认 `container logs` 未引入新 crate。验证：`Cargo.toml` diff 与构建输出。

## Workflow follow-up

- 与 `add-file-and-compose-commands` 一起发布 2.1.1 后归档。
