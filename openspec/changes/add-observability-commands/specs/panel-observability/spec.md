# Spec Delta

## Purpose

给 agent 与运维者提供一套面向排障的只读命令，覆盖"现在怎么样、谁在吃资源、谁动过面板、定时任务跑成什么样"四类问题，使排查不需要再手拼面板 API 请求体。

## ADDED Requirements

### Requirement: 主机与面板概览

`dashboard` SHALL 在一次调用中输出面板所在主机的操作系统、内核版本与架构、磁盘容量、当前 CPU/内存/负载，以及占用 CPU 与内存最高的前若干进程。

#### Scenario: 默认概览

- **WHEN** 用户执行 `1panel-agent-cli dashboard`
- **THEN** 输出包含 OS 与内核信息、磁盘总量、当前负载、以及 CPU 与内存各前 3 的进程

#### Scenario: 指定 IO/网络维度

- **WHEN** 用户执行 `dashboard --io vda --net eth0`
- **THEN** 当前负载取自指定磁盘与网卡维度，未指定时使用面板的 `all`

### Requirement: 历史监控数据

`dashboard history` SHALL 支持按时间范围读取监控序列，至少覆盖 CPU、内存、磁盘与网络。

#### Scenario: 取最近一小时 CPU

- **WHEN** 用户执行 `dashboard history --range 1h --param cpu`
- **THEN** 输出该时间段内的采样序列，时间戳递增

#### Scenario: 非法范围

- **WHEN** 用户给出无法解析的范围值
- **THEN** 命令以非零退出码结束并在 stderr 说明可接受的格式

### Requirement: 容器状态汇总

`container status` SHALL 输出 Docker 服务状态与容器资源上限（CPU/内存），使"容器为什么起不来"能在第一条命令里被区分成 Docker 不可用还是容器自身问题。

#### Scenario: Docker 正常运行

- **WHEN** 面板主机 Docker 可用，用户执行 `container status`
- **THEN** 输出包含 Docker 运行状态与可分配的 CPU/内存上限

### Requirement: 容器日志读取

`container logs` SHALL 按容器名读取日志，支持 `--tail` 指定行数与 `--since` 指定时间起点，输出按时间顺序。

#### Scenario: 取最近 200 行

- **WHEN** 用户执行 `container logs app --tail 200`
- **THEN** 输出该容器最近 200 行日志，退出码为 0

#### Scenario: 容器不存在

- **WHEN** 用户给出不存在的容器名
- **THEN** 命令以非零退出码结束并说明容器未找到

### Requirement: 面板操作日志

`logs operation` SHALL 输出面板操作日志，支持按状态与分页过滤，并保留调用来源信息（认证方式、API Key 名、路径、耗时）。

#### Scenario: 查看失败操作

- **WHEN** 用户执行 `logs operation --status failed`
- **THEN** 只输出状态为失败的操作记录，且每条包含请求路径与失败原因

#### Scenario: 识别 API Key 调用

- **WHEN** 某条记录由 API Key 发起
- **THEN** 输出中标明认证方式为 api_key 与所用 key 名称

### Requirement: 登录日志

`logs login` SHALL 输出面板登录日志，支持分页。

#### Scenario: 查看登录记录

- **WHEN** 用户执行 `logs login`
- **THEN** 输出来源 IP、状态与时间戳

### Requirement: 按类别读取日志行

`logs tail` SHALL 支持 `system:<日期>` 与 `website:<域名>/<文件名>` 两种定位方式，读取对应日志的尾部若干行，无需用户提供绝对路径。

#### Scenario: 系统日志

- **WHEN** 用户执行 `logs tail system:2026-12-14`
- **THEN** 输出该日期的面板系统日志行，日期不存在时提示可用日期

#### Scenario: 网站访问日志

- **WHEN** 用户执行 `logs tail website:example.com/access.log`
- **THEN** 输出该网站访问日志的尾部若干行

### Requirement: 计划任务列表

`cronjob list` SHALL 输出计划任务列表，默认按创建时间倒序分页；面板要求显式排序字段，CLI MUST 提供默认值而不是把它变成必填参数。

#### Scenario: 默认列表

- **WHEN** 用户执行 `cronjob list`
- **THEN** 输出第一页计划任务，含名称、状态、下次执行时间

#### Scenario: 按名称过滤

- **WHEN** 用户执行 `cronjob list --info backup`
- **THEN** 只输出名称匹配的任务

### Requirement: 计划任务执行记录

`cronjob records <id>` SHALL 列出指定任务的执行记录，`--log` SHALL 追加输出最近一次记录的执行日志。

#### Scenario: 查看记录

- **WHEN** 用户执行 `cronjob records 12`
- **THEN** 输出该任务的执行记录，含状态与起止时间

#### Scenario: 查看记录日志

- **WHEN** 用户执行 `cronjob records 12 --log`
- **THEN** 除记录列表外还输出记录日志内容

### Requirement: 分页与默认值

所有列表类观测命令 SHALL 提供默认分页（第 1 页、可读的页大小）并支持指定页与页大小；需要全量时 SHALL 提供一次性翻完的选项。

#### Scenario: 指定分页

- **WHEN** 用户执行 `cronjob list --page 2 --page-size 50`
- **THEN** 命令按指定分页请求面板

#### Scenario: 全量

- **WHEN** 用户执行 `logs operation --all`
- **THEN** 命令自动翻页直到取完全部结果，并说明总条数

### Requirement: 相对时间入参

需要时间参数的观测命令 SHALL 接受相对时长（如 `10m`、`1h`、`24h`）与绝对时间两种写法。

#### Scenario: 相对时长

- **WHEN** 用户执行 `container logs app --since 10m`
- **THEN** 起点被解析为当前时间减 10 分钟

#### Scenario: 绝对时间

- **WHEN** 用户执行 `dashboard history --range 2026-12-14T00:00:00/2026-12-14T12:00:00`
- **THEN** 使用给定的起止时间

### Requirement: 能力不可用时的明确提示

当所需面板接口在该版本上不存在（404）或因授权不可用（403）时，命令 SHALL 给出"该面板版本不支持"或"当前 key 无权访问"的明确提示与所请求的路径，MUST NOT 直接抛出原始 HTTP 错误。

#### Scenario: 旧面板缺接口

- **WHEN** 面板返回 404
- **THEN** stderr 提示该能力在面板 vX 不可用，并给出请求路径，退出码非零
