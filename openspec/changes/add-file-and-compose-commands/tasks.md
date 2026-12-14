# Tasks

## 1. 内容入参与落盘基础

- [ ] 1.1 新增 `read_payload(path)`：`-` 读 stdin、剥 UTF-8 BOM、非法 UTF-8 报错带路径。验证：单测覆盖 BOM、空文件、非法字节、stdin 四种输入。
- [ ] 1.2 新增 `read_json_payload(path)`：在 1.1 基础上解析 JSON，错误带行号与列号。验证：单测用坏 JSON 断言错误文本含 `line`/`column`。
- [ ] 1.3 在 `cli/src/client.rs` 新增 `download_to(remote_path, local_path)`：分块读取写入文件，失败时删除半成品。验证：真机下载一个文本文件与一个二进制文件，与远程 `sha256` 一致；模拟失败后本地无残留文件。
- [ ] 1.4 给 `api post` / `api put` 增加 `--body-file`，与 `--body` 互斥；`--body @x` 按字面处理并给出改用提示。验证：三种入参各跑一次，断言互斥报错、文件模式成功、`@` 模式给出提示。

## 2. files 读侧

- [ ] 2.1 新增 `cli/src/files.rs` 的 `ls`：固定 `expand=true`，支持 `--all`（隐藏项）、`--page/--page-size`、长格式与 `--json`。验证：真机列 `/etc` 得到 217 项中的一页；不带 `--all` 时隐藏项被排除。
- [ ] 2.2 新增 `tree`：确认 `files/tree` 的真实参数形状后实现到 `--depth` 层，`--size` 附带大小。验证：真机在与 2.1 相同目录输出层数正确的树。
- [ ] 2.3 新增 `read`：走 `files/content`，默认只打印前 N 行并注明总行数，支持 `--lines`、`--tail` 与 `--out`（复用 1.3 落盘）。验证：对 `/etc/nginx/nginx.conf` 三种形态各跑一次；二进制文件被拒绝并提示改用 `download`。
- [ ] 2.4 新增 `grep`：走 `files/ai-search`，输出文件、行号、命中行。先真机确认未配置面板 AI 时的行为，不可用时报明确提示。验证：在 compose 目录搜 `image:` 命中 mdcz 的 yaml；无命中时退出码 0。
- [ ] 2.5 新增 `download`：走 `files/download`，支持省略本地路径（取远程文件名）与 `--out`。验证：与 1.3 的字节一致性测试复用。

## 3. files 写侧

- [ ] 3.1 新增 `write`：不带 `--create` 时先 `files/check` 判断存在，不存在则报错；带 `--create` 时先 `POST files` 建空文件再 `save`。内容来自 `--file`。验证：三种场景（覆盖成功、缺失报错、创建成功）各一次，断言远程内容与本地一致。
- [ ] 3.2 `write` 成功后查询该路径最新历史并输出历史 ID；查询失败不使写入失败。验证：真机写一个文件后输出含历史 ID；用桩让历史查询失败，断言写入仍成功。
- [ ] 3.3 新增 `upload`：复用现有 `upload_file` 的 multipart 通路，保留原文件名。验证：上传 1MB 文件后核对远程大小与本地一致。
- [ ] 3.4 新增 `mkdir`、`mv`（含改名）、`rm`：`rm` 走面板回收站语义，输出可恢复提示。验证：三个命令各跑一次；`rm` 后条目消失且在面板回收站可见。

## 4. files 回滚侧

- [ ] 4.1 新增 `log`：`files/history/search`（scope=all）分页拉取，客户端按路径过滤，默认上限 10 页并提示可能不全；支持 `--json`。验证：对 mdcz 的 `docker-compose.yml` 能列出已知的 3 条历史。
- [ ] 4.2 新增 `show <id>`：`files/history/content` 输出指定版本内容；ID 不存在时报错。验证：用 4.1 拿到的 ID 取内容，与预期片段一致。
- [ ] 4.3 新增 `restore <id>`：`files/history/restore`，并从列表解析目标路径用于输出。验证：先写坏一个测试文件再回滚，断言内容恢复且输出路径正确。

## 5. compose 读侧

- [ ] 5.1 新增 `cli/src/compose.rs` 的 `list`：分页、`--json`，`env` 按行脱敏（新增 `redact_env`），支持 `--show-secret`。验证：真机输出中 `ADMIN_PASSWORD`、`MASTER_KEY` 一类被替换为脱敏标记；`--show-secret` 时还原。
- [ ] 5.2 新增 `info <name>`：输出路径、工作目录、容器列表与脱敏 env；名称不存在时列出可用编排名。验证：对 `storybloom` 与一个不存在的名字各跑一次。
- [ ] 5.3 新增 `test <name>`：走 `containers/compose/test`，成功与失败两种输出。验证：对正常编排返回成功；故意改坏测试目录里的 yaml 后返回失败要点。

## 6. compose 写侧

- [ ] 6.1 新增 `create --file`：从本地 yaml 创建编排，支持 `--wait`。验证：在测试目录创建后 `compose list` 能看到新编排。
- [ ] 6.2 新增 `update <name> --file`：`Path` 取 `configFile`，缺失退到 `path`，都没有则报错要求 `--path`；内容取 `--file`；异步任务支持 `--wait`。验证：改测试编排的 `image:` tag 后执行，任务成功且 `compose info` 显示新配置。
- [ ] 6.3 新增 `up` / `down` / `restart` / `stop`：走 `containers/compose/operate`，支持 `--wait`。验证：对测试编排依次 up/stop/down，容器状态与面板 UI 一致。
- [ ] 6.4 复用任务等待逻辑：把 `task wait` 的轮询抽成内部函数供 compose 使用，`--wait` 失败时输出任务 ID 与面板错误。验证：单测用桩任务状态断言超时与失败两种终态处理。

## 7. 文档改口

- [ ] 7.1 `commands.md` 新增 `files` 与 `compose` 两节，含 `--file`/`--out`/`--body-file` 用法、`files log` 的分页限制、`compose update` 会先 pull 的语义。验证：按文档示例逐条执行可用。
- [ ] 7.2 `SKILL.md` 增加「改配置的正确路径」：`compose list` → `files read --out` → 本地改 → `compose update --file`，并说明不要用 `api` 拼 JSON（PowerShell 5.1 下会失败）。验证：通读确认含该流程与反例。
- [ ] 7.3 `README.md` 更新命令面总览与「已知限制」：删除"不提供文件写"的表述，改为"文件读写与面板 UI 等价；写操作可经面板文件历史与回收站回滚；`files write` 不设路径白名单"。验证：通读安全与限制两节，确认无过时表述。

## 8. 集成验证

- [ ] 8.1 `cargo test` 全绿，新增用例覆盖 payload 编码、下载字节一致、env 脱敏、历史过滤、任务等待。验证：测试输出。
- [ ] 8.2 端到端：对测试编排完成「读 yaml → 改 tag → update --wait → 验证容器镜像」「写坏配置 → files log → restore 回滚」两条链路。验证：两条链路的命令输出与面板 UI 状态。
- [ ] 8.3 `cargo build --release` 零警告；`Cargo.toml` 无新增依赖。验证：构建输出与依赖 diff。

## Workflow follow-up

- 与 `add-observability-commands` 一起发布 2.1.1 后归档。
