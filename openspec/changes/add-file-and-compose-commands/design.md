# Design

## Context

- 面板 v2.4.2 实测（只读探针）后的关键形状：
  - `files/content`：必填 `Path`；返回 `{content, name, path, isDir, size, mode, user, group, uid, gid, modTime, itemTotal, items, ...}`。
  - `files/search`（handler `ListFiles`）：必填 `Path`；`expand` 默认 false 时只返回目录自身（`items: null`, `itemTotal: 0`），必须 `expand: true` 才返回子项。**实测两个坑**：路径不存在时回 200 + 空 `path`；路径是文件时**静默返回其父目录**（`isDir:true`、`path` 为父目录）。因此凡是用它判断「是文件还是目录」的地方都必须核对返回的 `path` 与请求一致，否则 `files rm <文件>` 会被当成删父目录。不一致时用 `files/content {isDetail:true}` 取文件元信息。
  - `files/save`（`FileEdit`）：必填 `Path`，`content` 非必填（空内容合法）。
  - `files/ai-search`（`FileAISearch`）：必填 `Path` + `Query`；`Path` 必须是目录（传文件返回「目录不存在」）。未配置面板 AI 时 `mode=grep`，只返回 `hits[{path,line,text}]`，无需额外配置。可选 `containSub`（默认 true）、`matchCase`、`wholeWord`、`useRegex`、`extensions`、`maxItems`（≤2000）。**实测坑**：`containSub=true` 时先按 `maxItems` 收集目录清单，大目录（如带 `data/` 的编排目录）会把清单名额耗在子目录上，导致同级文件没被扫描——mdcz 目录 `containSub=true` 扫描 1 个文件 0 命中，`containSub=false` 扫描 2 个文件命中 `docker-compose.yml:3`。
  - `files/history/search`（v2.4.2 源码 `FileHistorySearchReq`）：必填 `page`、`pageSize`、`scope`（`oneof=current all`）；**有 `path` 与 `operation` 过滤**。`scope=current` + `path` 返回该文件整条版本链（含改名/移动前的记录）；`scope=all` + `path` 按相关路径过滤。条目含 `id`、`path`、`currentPath`、`operation`（`save` / `restore` / `rename` / `move`）、`createdAt`、`contentSHA`、`contentSize`。
  - `files/history/content`、`files/history/restore`：只需 `ID`。
  - `files/history/restore` 只对 `operation ∈ {save, restore}` 的记录有效，写回 `currentPath`（跟随改名链），恢复前的当前内容会再记一条 `restore` 历史，所以回滚本身也可回滚。
  - `files/save`（`SaveContent`）：目标不存在时报错（先 `NewFileInfo` 再写）；内容与原文件相同时直接返回、不产生历史；写入成功后才 `RecordSave(旧内容)`，即**每条 save 历史存的是写之前的内容**。面板「文件历史」设置为 Disable 时不记历史。
  - `files/del`（`FileDelete{path,isDir,forceDelete}`）：回收站开启（`GET files/recycle/status` = `Enable`）时进回收站；关闭时直接永久删除。
  - `files`（`FileCreate{path,content,isDir,mode}`）：目标已存在报 `ErrFileIsExist`。
  - `files/rename{oldName,newName}`：两个都是完整路径；目标已存在拒绝。跨目录移动走异步 `files/move`（任务），本变更的 `files mv` 只用 `rename`。
  - `files/check{path}`：返回 `true/false`。
  - `GET files/download?path=`：成功是字节流（`Content-Disposition: attachment`）；失败仍是 **HTTP 200 + JSON 错误体**；传目录会返回一段非文件内容。`~/.ssh` 一类敏感路径被面板拒绝。
  - `files/tree`：请求体同 `files/search`（`path`/`expand`/`showHidden`），返回带 `children` 的嵌套结构，服务端固定展开 2 层。
  - `files/content`：文本超 10MB、二进制或块设备返回错误；mime 可能误判（mdcz 的 yaml 被标成 `application/octet-stream` 但内容正常返回）。
  - `files/read/:type`：必填 `PageInfo.Page`、`PageSize`。
  - `files/tree`：无必填字段，空请求返回 `data: null`（逐层懒加载）。
  - `containers/compose/search`：`{page,pageSize}`；条目含 `name`、`path`、`configFile`、`workdir`、`env`（`K=V\n` 明文串）、`containers[]`、`containerCount`、`runningCount`、`createdBy`、`createdAt`、`isPinned`。
  - `containers/compose/update`（`ComposeUpdate`）：必填 `name`、`path`、`content`；**实际写入的文件是 `detailPath`**，`path` 用于 `compose up`（可能是逗号分隔的多文件）。异步任务（`taskID` 可由调用方指定），总是先 pull（`forcePull` 控制是否强制）；`up` 失败时面板自动把旧 yaml 写回。会用请求里的 `env` 覆盖工作目录的 `.env`，**不传 env 会把 `.env` 清空**。
  - `containers/compose/operate`（`ComposeOperation`）：`name`、`path`、`operation oneof=up start restart stop down delete rebuild`；同步执行，不是任务。
  - `containers/compose/test`（`ComposeCreate`）：校验的是「新建编排」能否成立（名称合法、yaml 可解析、不重名），对已有编排返回「记录已存在」，因此**不能用来校验已有编排的当前 yaml**。
  - `containers/compose`（`ComposeCreate{name,dirName,from: edit|path|template,file,path,env,taskID,forcePull}`）：`from=edit` 时把 `file` 写到 `<数据目录>/docker/compose/<dirName>/docker-compose.yml`；异步任务。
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

面板 `save` 对不存在路径直接报错，因此：

- 不带 `--create`：先 `POST files/check` 判断存在，不存在则报错并提示 `--create`，不发写请求。
- 带 `--create`：目标不存在时先 `POST files {path, isDir:false}` 建空文件，再 `save` 写入；目标已存在时直接覆盖。

写入后输出路径与字节数，再用 `files/history/search {scope:current, path, operation:save}` 取最新一条记录作为回滚标识。因为面板存的是「写之前的内容」，所以这条记录就是"回到本次写入之前"的版本，输出写成 `回滚到写入前: files restore <id>`。查询失败、内容未变（面板不记历史）或面板关闭了文件历史时，只在 stderr 说明，不让写命令失败。

### 5. `files log` 用面板的路径过滤

`files log <path>` 发 `scope=current` + `path`，拿到该文件的完整版本链（含改名前的记录）；`files log` 不带路径时发 `scope=all`，按时间倒序列最近记录。分页复用观测命令的 `--page/--page-size/--all`。不在客户端翻页过滤。

### 6. `files restore` 的结果路径来自历史条目

`restore` 只接受 ID，返回恢复后的文件信息（`path`）。命令直接输出该路径；对 `rename` / `move` 一类非版本记录，面板返回参数错误，CLI 翻成「该记录不是内容版本，只能恢复 save / restore 记录」。恢复操作本身会产生一条新的 `restore` 历史，输出里一并提示。

### 7. compose 的 env 脱敏按行解析

`compose/search` 的 `env` 是 `K=V\n` 形式的整体字符串，现有 `redact()` 按 JSON 键匹配，抓不到。新增 `redact_env(&str)`：按行切分，键名命中 `(?i)pass|secret|token|key|pwd` 时把值替换为 `***REDACTED***`，保留键名与行结构。默认启用，`--show-secret` 关闭。

### 8. compose update 的路径与 env 从搜索结果取，不猜

`compose/update` 写 `detailPath`、用 `path` 执行 up，并用 `env` 覆盖 `.env`。实现：

- 先 `compose/search {info:<name>}` 精确匹配 name，拿 `path`（up 用，可能是多文件逗号串）与 `configFile`（主文件，作为 `detailPath`）。多文件编排时 `--file` 只替换主文件，命令输出里说明。
- `env` **原样回传**搜索结果里的值，避免把 `.env` 清空；`--env-file <path>` 显式提供时才替换。
- 编排不存在时报错并列出可用编排名；`configFile` 为空时报错，不从 `workdir` 拼文件名。
- `taskID` 本地生成，`--wait` 时轮询到终态；面板在 up 失败时会自动写回旧 yaml，CLI 失败输出里说明这一点。

### 8b. compose test 用于「新建前预检」

面板的 test 只校验新建请求（对已有编排报「记录已存在」）。因此 `compose test --file <yaml> [--name N]` 定义为「创建前预检」：用 `from=edit` 校验名称、yaml 语法与重名，不落盘。已有编排的 yaml 改完后直接 `compose update --wait`，失败时面板自动回滚旧文件。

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

- [`files write` 覆盖无确认，误写会覆盖配置] → 面板历史提供回滚，命令输出历史 ID；文档强调这是"可回滚的写"而非"安全的写"。
- [面板关闭了文件历史或回收站] → `files write` / `files rm` 在 stderr 明说「本次写入没有历史记录」/「回收站已关闭，删除不可恢复」。`files rm` 在回收站关闭时拒绝执行，除非显式 `--force`。
- [`files grep` 在大目录里因清单上限漏扫同级文件] → 默认 `containSub=false`（只扫当前目录），`-r` 才递归，并在结果里输出「扫描 N 个文件」与 truncated 提示。
- [`compose update` 不传 env 会清空 `.env`] → 回传原 env（见决策 8），单测覆盖。
- [`compose update` 总是先 pull，可能顺带拉新镜像] → `commands.md` 明确说明语义是"以给定 yaml 重建"，与 `container upgrade` 的实例级升级不同；`--wait` 便于观察结果。
- [`files tree` 服务端固定 2 层] → `--depth` 上限 2；更深请用 `files ls` 逐层看。
- [大文件下载占用带宽与磁盘] → 不在本次加限制；文档提示用 `--out` 指定位置。

## Migration Plan

- 纯新增命令与参数，无数据迁移。
- 文档需同步改口三处：`commands.md`（新增两节 + `api --body-file`）、`SKILL.md`（改配置的推荐路径）、`README.md`（命令面总览 + 已知限制中"不提供任意写"的表述改为"文件读写与面板 UI 等价，可经面板历史回滚"）。
- 回滚：降级到 2.1.0 即可，不涉及配置格式。

## Open Questions

- `files write` 是否在写入前自动 `read` 一次以输出 diff 摘要：对审批与自检有价值，但会给每次写多一次请求，留待后续评估。
