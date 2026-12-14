# Spec Delta

## Purpose

让 CLI 能管理面板上的 Docker Compose 编排：查看编排与其容器、校验 yaml、创建与整体更新（含替换 yaml 内容后自动拉起），从而覆盖"改 compose 文件里的镜像 tag 并生效"这类此前只能靠手拼 API 完成的场景。

## ADDED Requirements

### Requirement: 编排列表

`compose list` SHALL 输出面板上的 Compose 编排，含名称、配置路径、工作目录、容器数与运行数、创建时间；`env` 字段 MUST 默认脱敏。

#### Scenario: 列出编排

- **WHEN** 用户执行 `compose list`
- **THEN** 输出每个编排的名称、路径、容器运行数与创建时间

#### Scenario: 环境变量脱敏

- **WHEN** 某编排的环境变量中含密码、密钥一类值
- **THEN** 默认输出中被替换为脱敏标记，未脱敏的原值只能在显式开关下取得

### Requirement: 编排详情

`compose info` SHALL 输出单个编排的配置路径、工作目录、容器列表（名称、状态、端口）与脱敏后的环境变量。

#### Scenario: 查看详情

- **WHEN** 用户执行 `compose info storybloom`
- **THEN** 输出该编排的路径、容器状态与端口映射

#### Scenario: 编排不存在

- **WHEN** 名称不存在
- **THEN** 命令以非零退出码结束并列出可用编排名

### Requirement: 新建前预检

`compose test --file <yaml>` SHALL 在不落盘的前提下校验一份新编排能否创建：名称合法、yaml 可被 compose 解析、与已有编排不重名，并输出校验结果。面板的校验接口只针对新建，已有编排的 yaml 修改由 `compose update` 的失败回滚兜底。

#### Scenario: 校验通过

- **WHEN** 用户执行 `compose test --file ./docker-compose.yml --name demo`
- **THEN** 命令以退出码 0 结束并提示可以创建

#### Scenario: 校验失败

- **WHEN** yaml 存在语法错误
- **THEN** 命令以非零退出码结束并输出面板返回的错误要点

#### Scenario: 名称已被占用

- **WHEN** 指定的名称与已有编排重名
- **THEN** 命令以非零退出码结束并说明该名称已存在

### Requirement: 创建编排

`compose create` SHALL 从本地 yaml 文件创建编排，并支持在创建后等待异步任务结束。

#### Scenario: 从文件创建

- **WHEN** 用户执行 `compose create --file ./docker-compose.yml`
- **THEN** 面板出现对应编排，命令输出编排名与路径

### Requirement: 更新编排内容

`compose update <name> --file` SHALL 用本地 yaml 覆盖面板上的编排文件并触发重建；支持 `--wait` 等待异步任务到终态，失败时输出面板错误信息。

#### Scenario: 保留编排的环境变量

- **WHEN** 用户执行 `compose update app --file ./docker-compose.yml` 且未提供 `--env-file`
- **THEN** 编排原有的 `.env` 内容保持不变

#### Scenario: 改镜像 tag 并生效

- **WHEN** 用户把本地 yaml 的 `image:` 改成新 tag 后执行 `compose update app --file ./docker-compose.yml --wait`
- **THEN** 面板上的编排文件被替换，任务完成且退出码为 0

#### Scenario: 任务失败

- **WHEN** 任务以失败结束
- **THEN** 命令以非零退出码结束并输出面板的失败原因与任务 ID

### Requirement: 编排生命周期操作

`compose up`、`compose down`、`compose restart`、`compose stop` SHALL 对指定编排执行对应操作，命令在操作完成后返回结果。

#### Scenario: 停止编排

- **WHEN** 用户执行 `compose stop app`
- **THEN** 该编排的容器停止，命令输出结果并以退出码 0 结束

### Requirement: 与文件命令的分工

`compose` 命令 MUST 只负责编排层面的操作；查看或编辑 yaml 内容由 `files read` / `files write` 或本地编辑器完成。CLI MUST NOT 提供"场景专用的 yaml 字段替换命令"。

#### Scenario: 修改 yaml 字段

- **WHEN** 用户需要改 compose 文件里的某个字段
- **THEN** 通过 `files read` 取出、本地修改、再用 `compose update --file` 提交，命令面不提供字段级替换子命令
