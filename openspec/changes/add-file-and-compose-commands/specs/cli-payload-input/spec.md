# Spec Delta

## Purpose

约定所有"内容型"输入输出如何经过文件系统而不是命令行参数，避免 shell 引号吞字、命令行长度上限、编码转换与多行文本改写这几类反复出现的实际问题。

## ADDED Requirements

### Requirement: 内容型入参一律走文件

需要传入大段文本或结构化内容的命令 SHALL 通过 `--file <path>` 读取，MUST NOT 要求调用方把内容本身写在命令行参数里。

#### Scenario: 写文件内容

- **WHEN** 用户执行 `files write /opt/app/config.yml --file ./config.yml`
- **THEN** 内容取自本地文件，命令行中不出现文件正文

#### Scenario: 不提供内联内容参数

- **WHEN** 用户尝试以 `--content "..."` 形式传入内容
- **THEN** 命令报参数错误，提示改用 `--file`

### Requirement: stdin 作为内容来源

`--file -` SHALL 表示从标准输入读取内容，使管道组合可用。

#### Scenario: 管道写入

- **WHEN** 用户执行 `cat a.yml | 1panel-agent-cli files write /opt/app/b.yml --file -`
- **THEN** 内容取自 stdin，写入成功

### Requirement: 编码与 BOM 处理

读取内容文件时 CLI SHALL 剥除 UTF-8 BOM，并按 UTF-8 解码；遇到非法 UTF-8 字节时 MUST 报错并指出文件路径，不得静默替换字符。

#### Scenario: 带 BOM 的文件

- **WHEN** `--file` 指向一个以 UTF-8 BOM 开头的文件
- **THEN** 写入远程的内容不含 BOM

#### Scenario: 非 UTF-8 文件

- **WHEN** 文件含非法 UTF-8 字节
- **THEN** 命令以非零退出码结束并说明该文件不是合法 UTF-8

### Requirement: JSON 请求体走文件并本地校验

`api post` 与 `api put` SHALL 支持 `--body-file <path>`；CLI MUST 在发送前本地解析校验，失败时给出行列位置，而不是把坏 JSON 发给面板换取一个服务端错误。

#### Scenario: 合法 JSON 文件

- **WHEN** 用户执行 `api post files/content --body-file ./req.json`
- **THEN** 请求体取自该文件并成功发出

#### Scenario: 非法 JSON

- **WHEN** 文件内容不是合法 JSON
- **THEN** 命令在本地失败，错误信息包含行号与列号，且不发出请求

#### Scenario: 兼容既有参数

- **WHEN** 用户仍使用 `--body <json>`
- **THEN** 原有行为保持不变，两种方式互斥使用

### Requirement: 不使用 @file 简写

CLI MUST NOT 采用 `--body @file` 一类简写。`@` 在 PowerShell 中是保留语法，会被 shell 先行展开。

#### Scenario: 防止歧义

- **WHEN** 用户传入 `--body @req.json`
- **THEN** 命令按字面值处理并因 JSON 非法而失败，错误信息提示改用 `--body-file`

### Requirement: 输出落盘由 CLI 完成

需要把内容写到本地文件的命令（下载、读取全文）SHALL 由 CLI 直接写文件并支持 `--out <path>`；MUST NOT 依赖 shell 重定向，以避免 Windows 下不同 shell 的编码差异与二进制损坏。

#### Scenario: 二进制下载

- **WHEN** 用户执行 `files download /opt/app/data.bin --out ./data.bin`
- **THEN** 本地文件与远程逐字节一致

#### Scenario: 读取全文落盘

- **WHEN** 用户执行 `files read /opt/app/app.log --out ./app.log`
- **THEN** 本地文件内容与远程一致，终端不输出全文

### Requirement: 文件不可用的明确报错

当 `--file` / `--body-file` 指向的文件不存在、不可读或为空目录时，CLI SHALL 在发起任何网络请求前失败，并指出具体路径与原因。

#### Scenario: 文件不存在

- **WHEN** `--file` 指向的路径不存在
- **THEN** 命令立即以非零退出码结束，stderr 指出该路径不存在，且不发出请求

### Requirement: 空内容是合法输入

内容为空（0 字节）SHALL 被视为合法输入并原样发送，使"清空一个文件"这类操作可用。

#### Scenario: 清空文件

- **WHEN** 用户用一个空文件执行 `files write /opt/app/empty.conf --file ./empty.txt`
- **THEN** 远程文件被写成空内容，命令成功
