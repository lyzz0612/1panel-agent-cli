# Proposal

## Why

文件读写是这个 CLI 里唯一一个「必须靠 `api` 手拼 JSON 才能做」的高频操作。后果是硬的：

- `api --body` 在 PowerShell 5.1 下连合法 JSON 都传不进去（`--body '{"path":...}'` 被 shell 吞掉引号，本轮已现场复现），改一个 yaml 字段要先想办法绕过 shell。
- 面板的 compose 升级有两条 yaml 相关路径（改 tag → 保存 → `compose/update`），本地 CLI 目前既没有 `files` 也没有 `compose`，整条路走不通。用户 2026-12-11 想改 compose 里的镜像 tag 就是这样卡住的。
- 面板 `files/save` 自带的文件历史与回收站（本轮已实测：mdcz 的 `docker-compose.yml` 有 3 条 save 历史，`history/restore` 只要一个 ID）意味着"可回滚的写"是面板现成能力，本地不暴露等于白放着。

同时，`compose` 是整个面板里唯一一块完全没有对应命令的通用模块（`containers/compose/*` 9 条路由）。

## What Changes

- 新增 `files` 命令域 13 条：`ls`、`tree`、`read`、`grep`、`download`、`write`、`upload`、`mkdir`、`mv`、`rm`、`log`、`show`、`restore`。读与写对称覆盖，回滚层直接接面板的文件历史。
- 新增 `compose` 命令域 9 条：`list`、`info`、`test`、`create`、`update`、`up`、`down`、`restart`、`stop`。
- 新增 `cli-payload-input` 能力：内容型入参统一走 `--file <path>`（`-` 表示 stdin），JSON 请求体走 `--body-file`，输出落盘走 `--out`/位置参数，避免把大段内容塞进命令行。
- `api post/put` 增加 `--body-file`，修复 PowerShell 下无法传 JSON 的既有缺陷。
- `files download` 需要二进制流式落盘，客户端补一条流式写入通路。
- `compose list` 输出的 `env` 字段含明文密钥，MUST 默认脱敏。

## Capabilities

### New Capabilities

- `panel-files`: 面板主机文件系统的读写命令面——列目录、读内容、按内容搜索、下载、写入、上传、创建/移动/删除，以及基于面板文件历史的查看与回滚。
- `panel-compose`: 面板 Docker Compose 编排的只读与生命周期命令面——列举、详情、校验、创建、更新（含 yaml 内容替换）、启停与重建。
- `cli-payload-input`: 内容型入参与输出落盘的约定——何时走文件、何时走 stdin、编码与 BOM 处理、命令行长度与 shell 转义的规避、本地校验。

### Modified Capabilities

（无。`openspec/specs/` 当前为空。）

## Impact

- 代码：新增 `cli/src/files.rs`、`cli/src/compose.rs`；扩展 `cli/src/client.rs`（流式下载、`--body-file` 相关请求构造）、`cli/src/commands.rs`（`api` 子命令参数）、`cli/src/main.rs`（两个命令域）。
- 依赖：不新增 crate（流式下载用 reqwest 的分块读取）。
- 文档：`commands.md` 新增 `files`、`compose` 两节并补 `api --body-file`；`SKILL.md` 增加"改配置优先 `compose update --file`，不要用 `api` 拼 JSON"的指引；`README.md` 的命令面总览与「已知限制」需改口——不再宣称只有结构化 API、补充文件读写与面板 UI 等价、写操作可通过文件历史回滚。
- 风险面：`files` 写层使 CLI 具备主机任意写能力（不再只是"面板 UI 的等价操作"），文档必须如实描述，不做路径白名单（已裁定）。
- 发布：与 `add-observability-commands` 一起作为 2.1.1 发布。
