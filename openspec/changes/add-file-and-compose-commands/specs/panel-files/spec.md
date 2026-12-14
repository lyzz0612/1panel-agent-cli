# Spec Delta

## Purpose

让 CLI 能以命令行的粒度读写面板所在主机的文件系统，并把面板自带的文件历史与回收站作为写操作的回滚保障暴露出来，使"改一个配置文件"不再需要手拼 API 请求体。

## ADDED Requirements

### Requirement: 列目录

`files ls` SHALL 列出指定目录的直接子项（面板接口默认不展开目录，CLI MUST 显式请求展开），并支持隐藏文件、分页与长格式。

#### Scenario: 默认列目录

- **WHEN** 用户执行 `files ls /opt/1panel/docker/compose`
- **THEN** 输出该目录下的直接子项，含名称、类型、大小与修改时间

#### Scenario: 隐藏文件

- **WHEN** 用户执行 `files ls /root --all`
- **THEN** 输出包含以点开头的隐藏项

#### Scenario: 目录不存在

- **WHEN** 路径不存在
- **THEN** 命令以非零退出码结束并说明路径不存在

### Requirement: 目录树

`files tree` SHALL 以缩进形式展示指定目录到给定深度的结构，可在需要时附带每项大小。

#### Scenario: 限定深度

- **WHEN** 用户执行 `files tree /opt/1panel/docker/compose --depth 2`
- **THEN** 输出深度不超过 2 层的树形结构

### Requirement: 读取文件内容

`files read` SHALL 读取文本文件内容并支持按行区间或尾部行数取用；不带范围参数时 MUST 只输出预览而不是整文件。

#### Scenario: 默认预览

- **WHEN** 用户执行 `files read /etc/nginx/nginx.conf`
- **THEN** 输出带行号的前若干行，并说明文件总行数与未被显示的部分

#### Scenario: 指定行区间

- **WHEN** 用户执行 `files read /etc/nginx/nginx.conf --lines 10-40`
- **THEN** 只输出第 10 至 40 行

#### Scenario: 非文本文件

- **WHEN** 目标是二进制文件
- **THEN** 命令拒绝直接输出并提示改用 `files download`

### Requirement: 按内容搜索

`files grep` SHALL 在指定路径下按关键字搜索文件内容，返回命中文件、行号与命中行。

#### Scenario: 搜索 compose 文件中的镜像

- **WHEN** 用户执行 `files grep "image:" /opt/1panel/docker/compose`
- **THEN** 输出命中文件路径、行号与该行内容

#### Scenario: 无命中

- **WHEN** 关键字没有匹配
- **THEN** 命令以退出码 0 结束并说明未找到匹配

### Requirement: 下载文件

`files download` SHALL 把远程文件完整写到本地路径，二进制内容 MUST 按字节写入而不经过终端编码转换。

#### Scenario: 下载到指定路径

- **WHEN** 用户执行 `files download /opt/app/config.yml ./config.yml`
- **THEN** 本地出现与远程字节一致的 `config.yml`

#### Scenario: 省略本地路径

- **WHEN** 用户执行 `files download /opt/app/config.yml`
- **THEN** 文件以远程文件名落到当前目录

### Requirement: 写入文件内容

`files write` SHALL 从本地文件或 stdin 读取内容并写入远程路径，支持创建新文件；覆盖已有文件时 MUST 默认执行而不额外确认。

#### Scenario: 覆盖配置

- **WHEN** 用户执行 `files write /opt/app/config.yml --file ./config.yml`
- **THEN** 远程文件内容与本地一致，并输出目标路径与字节数

#### Scenario: 从 stdin 写入

- **WHEN** 用户执行 `files read /opt/app/a.conf | files write /opt/app/b.conf --file -`
- **THEN** b.conf 内容与 a.conf 一致

#### Scenario: 目标不存在且未要求创建

- **WHEN** 目标路径不存在且未传 `--create`
- **THEN** 命令以非零退出码结束并提示需要 `--create`

### Requirement: 上传本地文件

`files upload` SHALL 把本地文件上传到远程目录并保留原文件名，适用于二进制与大文件。

#### Scenario: 上传到目录

- **WHEN** 用户执行 `files upload ./backup.tar.gz /opt/backups`
- **THEN** 远程出现 `/opt/backups/backup.tar.gz`，大小与本地一致

### Requirement: 目录与条目管理

`files mkdir`、`files mv`、`files rm` SHALL 分别创建目录、移动或改名、删除条目；删除 MUST 走面板回收站语义（可恢复），不得静默永久删除。

#### Scenario: 创建目录

- **WHEN** 用户执行 `files mkdir /opt/app/logs`
- **THEN** 目录被创建，重复执行不报致命错误

#### Scenario: 移动

- **WHEN** 用户执行 `files mv /opt/app/a.yml /opt/app/b.yml`
- **THEN** 原路径不存在、新路径存在

#### Scenario: 删除

- **WHEN** 用户执行 `files rm /opt/app/old.log`
- **THEN** 条目从原路径消失且可通过面板回收站恢复

#### Scenario: 回收站已关闭

- **WHEN** 面板回收站处于关闭状态，用户执行 `files rm` 且未传 `--force`
- **THEN** 命令不删除并以非零退出码结束，说明删除将不可恢复、需要 `--force` 才执行

### Requirement: 文件历史列表

`files log` SHALL 列出文件历史版本，含历史 ID、涉及的路径、操作类型、时间、内容大小；可按路径过滤。

#### Scenario: 查看某文件历史

- **WHEN** 用户执行 `files log /opt/1panel/docker/compose/mdcz/docker-compose.yml`
- **THEN** 输出该文件的历次保存记录，每条带可用于回滚的历史 ID

#### Scenario: 不限路径

- **WHEN** 用户执行 `files log`
- **THEN** 输出最近的文件历史记录（跨文件），按时间倒序

### Requirement: 查看历史内容

`files show` SHALL 按历史 ID 输出该版本的文件内容，供回滚前比对。

#### Scenario: 查看历史版本内容

- **WHEN** 用户执行 `files show 3`
- **THEN** 输出该历史 ID 对应的文件内容

#### Scenario: ID 不存在

- **WHEN** 历史 ID 不存在
- **THEN** 命令以非零退出码结束并说明未找到

### Requirement: 按历史回滚

`files restore` SHALL 按历史 ID 把文件恢复到该版本，并说明恢复的目标路径。

#### Scenario: 回滚写坏的配置

- **WHEN** 用户执行 `files restore 3`
- **THEN** 目标文件内容恢复为该历史版本，命令输出恢复的路径

### Requirement: 写操作的可回滚性提示

凡是会产生文件历史或回收站条目的写命令，SHALL 在成功输出中带上可回滚所需的标识（历史 ID 或"已进入回收站"），使调用方不需要额外查询就能组织回滚。

#### Scenario: 写入后提示回滚标识

- **WHEN** `files write` 成功覆盖一个文件
- **THEN** 输出包含可回到写入前内容的历史 ID

#### Scenario: 面板未记录历史

- **WHEN** 写入内容与原文件相同，或面板关闭了文件历史
- **THEN** 写命令仍成功，并在 stderr 说明本次没有可回滚的历史记录
