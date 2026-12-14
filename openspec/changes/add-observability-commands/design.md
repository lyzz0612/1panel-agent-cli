# Design

## Context

- 面板 v2.4.2 实测结论（本轮探针，只读）：`dashboard/base/os` 返回 `{os, platform, prettyDistro, kernelVersion, kernelArch, diskSize}`；`hosts/monitor/iooptions` 与 `netoptions` 返回字符串数组；`core/logs/operation` 分页返回条目中含 `authMethod`、`apiKeyName`、`path`、`status`、`latency`、`ip`、`userAgent`；`logs/system/files` 返回**日期字符串数组**；`cronjobs/search` 是少数强制 `OrderBy` + `Order` 的接口；`files/read/:type` 强制 `Page` + `PageSize`。
- `containers/search/log` 用普通 JSON 请求得到 `{"code":200,"data":null,"message":"success"}`，0.6 秒返回——日志内容走事件流，现有的"取 JSON 再打印"通路取不到正文。
- 现有 `cli/src/client.rs` 只有 `get/post_json/post/put_json/delete` 与 multipart 上传，返回 `reqwest::blocking::Response`，没有按行消费响应的能力。
- 现有输出风格：`container list` 等给人类看表格；`api` 打印 JSON。两类混用，没有统一抽象。
- `commands.rs` 已有 `redact()` 对 `password`/`apikey`/`token`/`secret` 键做替换。

## Goals / Non-Goals

**Goals:**

- 9 条只读命令，全部支持 `--json`，默认输出保持人读。
- 容器日志与按行读日志在不引入新依赖的前提下可用。
- 观测命令的错误信息面向"接下来该做什么"，而不是原始 HTTP 状态。

**Non-Goals:**

- 不做 `--follow` 持续跟随日志（需要长连接与中断语义，单独评估）。
- 不做指标绘图、阈值告警、趋势判断。
- 不覆盖官方的 56 个读能力全量（`nodes`、GPU、证书详情等按需再加）。
- 不改动现有命令的输出形态。

## Decisions

### 1. 按「排障对象」分模块，不按面板路由分

- `dashboard.rs`：概览与历史。
- `logs.rs`：面板操作/登录日志、按类别读日志行。
- `cronjob.rs`：计划任务列表与执行记录。
- `container.rs`：在现有文件里追加 `status`、`logs`（已有 list/updates/upgrade，语义同域）。

理由：agent 拿到的任务描述是"看下容器发生了什么"，而不是"这个路由属于哪个 tag"。

### 2. `dashboard` 一条命令聚合四个只读请求

`dashboard` 依次请求 `base/os`、`current/{io}/{net}`、`top/cpu`、`top/mem`，串行执行；`--io`/`--net` 未指定时用 `all`。失败时降级：任一子请求失败只把该段标记为不可用，其余照常输出，整体退出码为 0；全部失败才非零。

- 备选：拆成 4 条命令——对 agent 来说等于让它多轮调用才能回答"现在怎么样"，违背初衷。
- 备选：并发请求——`reqwest::blocking` 下单进程并发需要线程池，收益（约 1 秒）不抵复杂度，暂缓。

### 3. `--json` 按命令声明，不做全局开关

`--json` 作为各命令自己的 `bool` 参数加到新命令上，不挂到全局 `Cli`。理由：现有 `container list` 等只有表格输出，全局开关会让它们"接受但不生效"，与 `cli-output` 的"适用范围可发现"要求冲突。

实现上提供两个小工具收敛重复：

- `emit_json(&Value)`：序列化到 stdout，一次写完，自带换行。
- `emit_table(headers, rows)`：人读分支。

需要"结果 + 总数"的命令统一输出 `{"items": [...], "total": N}`；单一对象命令直接输出对象。

### 4. 容器日志按事件流消费

`client.rs` 新增 `stream_lines(path, query, node) -> impl Iterator<Item=String>`：以 `Accept: text/event-stream` 发起请求，按行读取响应体，剥掉 `data:` 前缀与空行，返回日志行。

- 备选：把整个响应 buffer 后当纯文本切行——缓冲策略在 `--follow` 未来加入时无法复用。
- v2.4.2 真机已确认：`GET containers/search/log?container=<name>&tail=N&follow=false` 返回 `text/event-stream`，每行 `data: <日志行>` 后跟空行，`follow=false` 时服务端写完即关闭连接。容器不存在时也是 200 + 一条 `data: Error response from daemon: No such container: ...`，因此"容器未找到"要按内容识别，不能靠状态码。
- `since` 接受相对时长（`10m`）与 RFC3339；CLI 侧统一换算成 RFC3339 传入，不依赖面板的解析差异。
- 解析层仍兼容无 `data:` 前缀的纯文本行，防止其他版本的面板返回非 SSE 分帧。

### 5. 日志行读取走 `files/read/:type`

`logs tail system:<date>` 与 `logs tail website:<domain>/<file>` 都落到 `POST files/read/:type`（`type` 在路径里；把 `type` 放进 body 发到 `files/read` 是 404），`name` 为日期或日志文件名；`website` 额外需要网站 `id`，由 `websites/list` 按 `primaryDomain` 解析。

v2.4.2 实测分页语义是"从文件头往后翻"：响应含 `lines`、`total`（总页数）、`totalLines`、`end`。取尾部 N 行的做法：先以 `pageSize=N` 请求第 1 页拿到 `total`，再请求最后一页，不足 N 行时补上倒数第二页。`system` 的可用日期来自 `GET logs/system/files`；日期或网站日志不存在时面板返回 500，CLI 把可用日期 / 可用网站放进错误提示。

### 6. `cronjob list` 自己补排序默认值

`cronjobs/search` 要求 `OrderBy` 与 `Order` 必填且无服务端默认（v2.4.2 源码 `PageCronjob`：`orderBy oneof=name status createdAt`，`order oneof=null ascending descending`），因此命令固定补 `orderBy=createdAt`、`order=descending`，`--order-by`/`--order` 覆盖时按该枚举校验。这一点必须在设计里写明，否则实现时容易照抄其他 search 命令而漏字段。

`cronjob records` 走 `cronjobs/search/records`（必填 `page`/`pageSize`，带 `cronjobID`、`startTime`、`endTime`、`status`），记录日志走 `cronjobs/records/log {id}`。

### 7. 历史监控取值

`hosts/monitor/search` 的 `param` 只接受 `all|cpu|memory|load|io|network`（v2.4.2 `MonitorSearch`），返回 `[{param, date[], value[]}]`。`cpu`、`memory`、`load` 三个参数都返回 `param=base` 那一组（字段 `cpu`、`memory`、`cpuLoad1/5/15`、`loadUsage`），`io`、`network` 各自一组。命令按用户选的 `--param` 抽取对应列输出。

### 8. 分页与相对时间

- 列表类默认 `page=1`、`pageSize=50`；日志行默认 `pageSize=200`。
- `--all` 自动翻页直到取完，人读模式在末尾打印总条数与"已翻 N 页"，JSON 模式只在 stderr 提示。
- 时间入参统一解析：`10m`/`1h`/`24h` → 相对当前时间；`a/b` 或 RFC3339 → 绝对。解析失败即参数错误（非零退出）。

### 9. 404/403 映射为能力提示

`client.rs` 的响应处理对 404/403 增加一层：命令侧带 context（如"计划任务列表"与请求路径），错误信息输出「该能力在当前面板版本不可用（请求 <path>）」或「当前 API Key 无权访问 <path>」，并保留面板原始 message 作为第二行。

### 10. 脱敏沿用 `redact()`，不额外发明规则

观测类输出里可能出现的敏感值主要是操作日志中的请求体与路径参数。沿用现有语义：键名命中 `password|apikey|token|secret` 或以私钥块开头时替换。不为此新增配置项。

## Risks / Trade-offs

- [容器日志端点形态与预期不符] → 解析层同时兼容 SSE 与纯文本两种前缀；真机验证失败时先降级为「提示该面板版本不支持」。
- [`dashboard` 四次串行请求在慢网络上体感变差] → 单请求超时沿用现有 per-request 30 秒，失败分段降级；需要更快时再引入并发。
- [`logs tail` 依赖日期清单，跨天时列表不含"今天之后"] → 命令先查清单再读；读不到就提示可用日期，不猜。
- [面板不同版本字段缺失] → 输出对缺失字段显示 `-`，`--json` 下省略该键而不是给 `null`，避免调用方把 `null` 当有效值。
- [`--json` 只在部分命令生效造成认知负担] → `commands.md` 与帮助文本明确标注支持范围；未支持命令传该参数会报参数错误而非静默忽略。

## Migration Plan

- 纯新增命令，无数据迁移；与 `add-file-and-compose-commands` 一起发 2.1.1。
- 回滚：降级到 2.1.0 即可，不涉及配置或数据格式变化。

## Open Questions

- `--follow` 跟随日志是否值得做（需要 Ctrl-C 语义与行缓冲），留待后续单独变更评估。
