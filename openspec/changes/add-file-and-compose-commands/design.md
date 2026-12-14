# Design

## Context

- 面板 v2.4.2 实测（只读探针）后的关键形状：
  - `files/content`：必填 `Path`；返回 `{content, name, path, isDir, size, mode, user, group, uid, gid, modTime, itemTotal, items, ...}`。
  - `files/search`（handler `ListFiles`）：必填 `Path`；`expand` 默认 false 时只返回目录自身（`items: null`, `itemTotal: 0`），必须 `expand: true` 才返回子项。
  - `files/save`（`FileEdit`）：必填 `Path`，`content` 非必填（空内容合法）。
  - `files/ai-search`（`FileAISearch`）：必填 `Path` + `Query`，摘要称"content grep + optional AI summary"。
  - `files/history/search`：必填 `PageInfo.Page`、`PageInfo.PageSize`、`Scope`（oneof，`all` 合法）；条目含 `id`、`path`、`currentPath`、`operation`、`createdAt`、`contentSHA`、`contentSize`。
  - `files/history/content`、`files/history/restore`：只需 `ID`。
  - `files/read/:type`：必填 `PageInfo.Page`、`PageSize`。
  - `files/tree`：无必填字段，空请求返回 `data: null`（逐层懒加载）。
  - `containers/compose/search`：`{page,pageSize}`；条目含 `name`、`path`、`configFile`、`workdir`、`env`（`K=V\n` 明文串）、`containers[]`、`containerCount`、`runningCount`、`createdBy`、`createdAt`、`isPinned`。
  - `containers/compose/update`：必填 `Name`、`Path`、`Content`（三段全部必填）。
- 现有客户端：`client.rs` 有 `get/post_json/post/put_json/delete` 与 `upload_file`（multipart），返回 `reqwest::blocking::Response`；没有"把响应流写进本地文件"的能力。
- 现有参数风格：`web config <domain> --file x.conf` 已有 `--file` 先例；`apps install --param K=V` 是多值风格。
- 面板还有一组 `/containers/files/*`（容器内文件系统），本变更**不覆盖**。

## Goals / Non-Goals

**Goals:**

- 文件读写覆盖到"能改一个配置文件并回滚"的完整闭环。
- Compose 编排可从本地 yaml 创建与更新，改完立即生效并能等任务结束。
- 内容型入参统一走文件，命令行里不出现正文。

**Non-Goals:**

- 不做容器内文件操作（`/containers/files/*`）。
- 不做压缩/解压命令（`web extract` 已覆盖网站场景；通用压缩另议）。
- 不做 `files sub` 一类的字段级替换（已裁定不提供场景专用命令）。
- 不做路径白名单或写权限限制（已裁定）。
- 不做回收站浏览/清理命令（`files rm` 已保证可恢复，管理交给面板 UI）。

## Decisions

### 1. `files` 与 `compose` 分工：编排层面 vs 文件层面

`compose` 只负责编排对象（列表、详情、校验、创建、更新、生命周期）；yaml 内容由 `files` 命令或本地编辑器处理。改一个字段的完整流程是：

```
compose list                    找到 name 与 configFile/path
files read <path> --out ./x.yml 取到本地
（本地改）
compose update <name> --file ./x.yml --wait
```

这与"不为单场景加命令"的原则一致：没有 `files sub`，也没有 `container upgrade --write-tag`。

### 2. `files read` 与 `files download` 用不同端点与不同目的

- `files read` → `POST files/content`，语义是"看文本"，默认只输出带行号的前 N 行，`--lines`/`--tail` 控制范围。
- `files download` → `GET files/download`，语义是"取字节"，一律落盘，不往终端打内容。
- `files read --out <path>` 内部复用 download 通路（字节一致），避免"读全文再编码写盘"造成编码转换。

理由：面板这两个端点的响应形态不同（一个 JSON 内嵌文本，一个字节流），混用会在二进制与超长文本上出问题。

### 3. `files ls` 强制 `expand: true`，并显式分页

`paths` 实测：不传 `expand` 会得到一个空目录。命令固定补 `expand=true`，`--all` 对应隐藏文件开关的语义拆成两个参数：`--all`（显示隐藏项）与 `--page/--page-size`（分页）。默认页大小 200（目录项多为轻量对象）。

### 4. `files write` 的创建语义显式化

面板 `save` 对不存在路径的行为未在探针中确认。为避免依赖隐式创建：

- 不带 `--create`：先 `POST files/check` 判断存在，不存在则直接报错，不发写请求。
- 带 `--create`：先 `POST files` 建空文件，再 `save` 写入。

写入后输出 `path`、字节数，并追加调用 `files/history/search`（scope=all, 第 1 页）取最新一条该 path 的记录作为"可回滚历史 ID"。取不到就只提示"可通过 files log 查看历史"，不因取历史失败而让写命令失败。

### 5. `files log` 的路径过滤在客户端完成

`FileHistorySearchReq` 实测只有 `PageInfo` 与 `Scope` 两个字段，没有 path 过滤项。因此 `files log <path>` 的实现是：分页拉取 `scope=all`，在客户端按 `path`/`currentPath` 过滤。

- 代价：历史很多时要翻页。实现上默认最多翻 `--max-pages`（默认 10）页，超出时在 stderr 提示"可能未覆盖全部历史，可调大 --max-pages 或缩小范围"。
- 备选：要求用户先拿到 history ID——不可行，ID 只能从列表获得。
- 该限制写进 `commands.md`。

### 6. `files restore` 的结果路径来自历史条目

`restore` 只接受 ID，面板不接受目标路径。因此实现先 `history/content` 或列表解析出该 ID 的 `path`，恢复后再输出该路径。若列表里拿不到对应条目，直接发 restore 并把结果原样输出（面板返回值不解析为成功细节）。

### 7. compose 的 env 脱敏按行解析

`compose/search` 的 `env` 是 `K=V\n` 形式的整体字符串，现有 `redact()` 按 JSON 键匹配，抓不到。新增 `redact_env(&str)`：按行切分，键名命中 `(?i)pass|secret|token|key|pwd` 时把值替换为 `***REDACTED***`，保留键名与行结构。默认启用，`--show-secret` 关闭。

### 8. compose update 的路径从搜索结要，不猜

`compose/update` 需要 `Name` + `Path` + `Content`。`Path` 取 `compose/search` 条目里的 `configFile`，缺失时退到 `path`，两者都空则报错要求用户显式提供 `--path`。不根据 `workdir` 拼接文件名。

### 9. `--wait` 复用现有任务等待

`compose update` 与生命周期操作都是异步任务。已有 `task wait` 的轮询逻辑（`/logs/tasks/search` 到终态），抽成内部函数复用；`--wait` 未指定时只输出"已提交 + taskID"。

### 10. 内容入参实现集中在 `cli-payload-input`

- `read_payload(&path) -> Result<Vec<u8>>`：`-` 读 stdin；剥 UTF-8 BOM；非法 UTF-8 报错并带路径。
- `read_json_payload(&path) -> Result<Value>`：在上述基础上解析 JSON，错误带行/列（`serde_json::Error` 的 line/column）。
- `write_output(&path, &[u8])`：落盘，父目录不存在时报错。
- `api post/put` 增加 `--body-file`，与 `--body` 互斥（clap 的 `conflicts_with`），不做 `@file` 简写。

### 11. 流式下载的一条通路

`client.rs` 新增 `download_to(remote_path, local_path)`：`GET files/download`，按 `chunk` 写入文件，写完 flush。用于 `files download` 与 `files read --out`。失败时删除半成品文件，避免留下截断文件被误用。

## Risks / Trade-offs

- [文件历史无 path 过滤，历史多时 `files log <path>` 慢或漏] → 默认 10 页上限 + stderr 提示；文档写明。
- [`files write` 覆盖无确认，误写会覆盖配置] → 面板历史提供回滚，命令输出历史 ID；文档强调这是"可回滚的写"而非"安全的写"。
- [`compose update` 总是先 pull，可能顺带拉新镜像] → `commands.md` 明确说明语义是"以给定 yaml 重建"，与 `container upgrade` 的实例级升级不同；`--wait` 便于观察结果。
- [`files/ai-search` 可能依赖面板 AI 配置，未配置时的行为未验证] → 实现时先做一次真机验证；不可用时 `files grep` 报"该面板未启用内容搜索"并给出 `files read` 的替代建议。
- [`files/tree` 空请求返回 null，参数形状未完全确认] → 实现前用 `api describe` + 一次真实请求确认字段（如需 `path`），确认为懒加载则改为逐层请求拼接。
- [大文件下载占用带宽与磁盘] → 不在本次加限制；文档提示用 `--out` 指定位置。

## Migration Plan

- 纯新增命令与参数，无数据迁移。
- 文档需同步改口三处：`commands.md`（新增两节 + `api --body-file`）、`SKILL.md`（改配置的推荐路径）、`README.md`（命令面总览 + 已知限制中"不提供任意写"的表述改为"文件读写与面板 UI 等价，可经面板历史回滚"）。
- 回滚：降级到 2.1.0 即可，不涉及配置格式。

## Open Questions

- `files write` 是否在写入前自动 `read` 一次以输出 diff 摘要：对审批与自检有价值，但会给每次写多一次请求，留待后续评估。
- `files/tree` 的真实参数形状（懒加载层级、是否需要 `path`）需实现时确认。
