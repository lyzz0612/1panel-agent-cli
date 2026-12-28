<a id="readme-top"></a>

<!-- PROJECT SHIELDS -->

<div align="center">

<h3 align="center">1panel-mcp</h3>

  <p align="center">
    1Panel v2 面板的 MCP over HTTP 服务 —— 只暴露 <code>list_tools</code> 与 <code>call_tool</code> 两个工具
    <br />
    <em>同一份面板领域逻辑,两个前端:<code>1panel-agent-cli</code>(命令行)与 <code>1panel-mcp</code>(MCP 服务)</em>
    <br />
    <a href="#快速开始"><strong>部署 »</strong></a>
    ·
    <a href="#工具清单">工具清单</a>
    ·
    <a href="#部署参考">部署参考</a>
    <br />
    <br />
    <a href="https://github.com/lyzz0612/1panel-agent-cli/issues">提交问题</a>
  </p>

[![MCP Image][image-shield]][image-url]
[![Rust][rust-shield]][rust-url]
[![Platform][platform-shield]][platform-url]
[![License][license-shield]][license-url]

[![LINUX DO][linux-do-shield]][linux-do-url]

<sub>本项目积极参与并认可 <a href="https://linux.do">LINUX DO</a> 社区。</sub>

</div>

<!-- TABLE OF CONTENTS -->
<details>
  <summary>目录</summary>
  <ol>
    <li><a href="#关于本项目">关于本项目</a>
      <ul>
        <li><a href="#为什么只有两个工具">为什么只有两个工具</a></li>
        <li><a href="#与-cli-分支的关系">与 CLI 分支的关系</a></li>
      </ul>
    </li>
    <li><a href="#快速开始">快速开始</a>
      <ul>
        <li><a href="#前置要求">前置要求</a></li>
        <li><a href="#docker-compose-部署推荐">Docker Compose 部署(推荐)</a></li>
        <li><a href="#验证">验证</a></li>
        <li><a href="#接入客户端">接入客户端</a></li>
      </ul>
    </li>
    <li><a href="#配置说明">配置说明</a></li>
    <li><a href="#工具清单">工具清单</a></li>
    <li><a href="#两个工具怎么用">两个工具怎么用</a></li>
    <li><a href="#部署参考">部署参考</a>
      <ul>
        <li><a href="#镜像与-tag">镜像与 tag</a></li>
        <li><a href="#容器怎么访问宿主机上的面板">容器怎么访问宿主机上的面板</a></li>
        <li><a href="#端口与网络">端口与网络</a></li>
        <li><a href="#反向代理与-tls">反向代理与 TLS</a></li>
        <li><a href="#不用-docker直接跑二进制">不用 Docker:直接跑二进制</a></li>
        <li><a href="#升级与回滚">升级与回滚</a></li>
        <li><a href="#排障">排障</a></li>
      </ul>
    </li>
    <li><a href="#安全说明">安全说明</a></li>
    <li><a href="#api-key-的三条硬约束必读">API Key 的三条硬约束(必读)</a></li>
    <li><a href="#仓库结构">仓库结构</a></li>
    <li><a href="#已知限制">已知限制</a></li>
    <li><a href="#许可">许可</a></li>
  </ol>
</details>

## 关于本项目

`1panel-mcp` 把 [1Panel](https://1panel.cn) v2 面板的运维能力以 [MCP](https://modelcontextprotocol.io) 服务的形式暴露给 AI 客户端。所有操作仍然走面板官方 API,效果与在面板管理页面上点一遍一致。

它对应的 CLI 形态见 master 分支的 [`1panel-agent-cli`](https://github.com/lyzz0612/1panel-agent-cli)。两者共用同一份 lib:面板客户端、API Key 签名、各域请求组装、长任务轮询都在 lib 里,MCP 只是换了一种输入输出方式——参数来自 JSON 而不是 clap,结果返回结构化 JSON 而不是人读表格。

当前验证基线为 **1Panel dev-v2**,同时兼容 v2.2.5 及更早稳定版的部分接口。详细审计见 [`references/compatibility-dev-v2.md`](references/compatibility-dev-v2.md)。

### 为什么只有两个工具

MCP 客户端会把每个工具的定义塞进上下文。74 个工具的完整 schema 一次占用几十 KB,在真正干活之前就先把上下文预算吃掉了。所以这里改成两步收敛:

```
list_tools(type=all|域名|read|write, detail=summary|full)   ← 先查目录
call_tool(name="container.updates", arguments={})           ← 再按名调用
```

- `detail=summary`(默认)只给名字、一句话摘要、是否写操作,`type=all` 也只有几 KB;
- 需要参数细节时再 `detail=full` 拿该域的 JSON Schema;
- 调用未知工具名时,返回最接近的三个候选,让模型自己纠正。

**设计取向**与 CLI 一致的三条硬约束:无状态凭据(只用 API Key)、没有裸 shell 逃生门(写操作全走面板结构化 API)、长任务可判定(默认返回 `taskID`,用 `task.wait` 收敛)。

### 与 CLI 分支的关系

| | master | mcp(本分支) |
|---|---|---|
| 形态 | CLI + Agent Skill | MCP over HTTP 容器 |
| 凭据来源 | profile 文件 / 环境变量 | 仅环境变量 |
| 参数层 | clap | JSON Schema |
| 输出 | 人读表格 / `--json` | 结构化 JSON |
| 文件类能力 | `files *` 完整 | **不迁移**(容器里没有宿主机文件) |

本分支独立演进,**不承诺与 master 的 CLI 行为逐字一致**;`cli/` 下的领域代码两边共享模式相同,但命令面的调整只在各自分支进行。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 快速开始

### 前置要求

- 一台可访问的 1Panel v2 面板(验证基线 dev-v2)
- 面板「设置 → API 接口」里创建的 **API Key**,且 **IP 白名单填上跑容器的机器出口 IP**
- Docker(或 Podman)与 Compose v2;架构支持 `linux/amd64` 与 `linux/arm64`

### Docker Compose 部署(推荐)

```sh
git clone https://github.com/lyzz0612/1panel-agent-cli.git
cd 1panel-agent-cli
git checkout mcp

cp .env.mcp.example .env
# 编辑 .env,至少填这三项:
#   PANEL_URL=https://127.0.0.1:8443
#   PANEL_API_KEY=面板里创建的 key
#   MCP_TOKEN=自己生成的长随机串

docker compose up -d
docker compose logs -f 1panel-mcp
```

不落仓库、直接用 `docker run`:

```sh
docker run -d --name 1panel-mcp --restart unless-stopped \
  -p 127.0.0.1:8787:8787 \
  -e PANEL_URL=https://127.0.0.1:8443 \
  -e PANEL_API_KEY=你的key \
  -e PANEL_INSECURE=false \
  -e MCP_TOKEN=自己生成的长随机串 \
  ghcr.io/lyzz0612/1panel-mcp:latest
```

### 验证

```sh
# 1) 进程活着
curl -s http://127.0.0.1:8787/healthz
# {"name":"1panel-mcp","ok":true,"tools":74,"version":"2.1.2"}

# 2) 鉴权生效(不带 token 应返回 401)
curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:8787/mcp

# 3) 面板凭据可用(真正的健康检查:能不能读到面板)
#    在 MCP 客户端里调用 system.health,返回面板版本即通
```

### 接入客户端

MCP 端点固定为 `http://<host>:8787/mcp`,鉴权头 `Authorization: Bearer <MCP_TOKEN>`。

**Claude Code**

```sh
claude mcp add --transport http 1panel http://127.0.0.1:8787/mcp \
  --header "Authorization: Bearer $MCP_TOKEN"
```

**Cursor / Windsurf / 其他支持 HTTP MCP 的客户端**

```json
{
  "mcpServers": {
    "1panel": {
      "url": "http://127.0.0.1:8787/mcp",
      "headers": { "Authorization": "Bearer 你的MCP_TOKEN" }
    }
  }
}
```

**Claude Desktop 桌面版**不支持自定义远程 HTTP 连接器,需要走支持远程 MCP 的客户端(或等待后续提供 stdio 形态)。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 配置说明

全部来自环境变量,模板见 [`.env.mcp.example`](.env.mcp.example)。**缺 `MCP_TOKEN` 或缺面板凭据会直接拒绝启动**,不会带着错配置上线。

### 面板凭据

| 变量 | 必填 | 说明 |
|---|---|---|
| `PANEL_URL` | 是 | 面板地址,带协议与端口;安全入口路径会自动去掉。**面板在宿主机时用 `host.docker.internal`,不能写 `127.0.0.1`** |
| `PANEL_API_KEY` | 是 | 面板「设置 → API 接口」创建的 key |
| `PANEL_KEY_ID` | 否 | 旧版面板需要 |
| `PANEL_KEY_SIGN` | 否 | `md5` / `hmac`;旧版面板需要,新版留空 |
| `PANEL_INSECURE` | 否 | 面板 HTTPS 用自签证书时设 `true` |
| `PANEL_NODE` | 否 | 多节点面板的目标节点,默认 `local` |
| `PANEL_LANGUAGE` | 否 | 请求语言,默认 `zh` |

### MCP 服务

| 变量 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `MCP_TOKEN` | 是 | — | `/mcp` 的 Bearer token,建议 `openssl rand -hex 32` |
| `MCP_PORT` | 否 | `8787` | 监听端口 |
| `MCP_HOST` | 否 | `0.0.0.0` | 监听地址;只能本机访问时设 `127.0.0.1` |
| `MCP_READONLY` | 否 | `false` | 只读模式:隐藏并拒绝全部写工具 |
| `MCP_ALLOWED_HOSTS` | 否 | 不校验 | 逗号分隔的 Host 白名单;走反代时可收紧 |

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 工具清单

共 **74 个**工具。`list_tools(type=read)` 可拿只读切片(37 个),`type=write` 拿写操作切片。

| 域 | 工具 | 说明 |
|---|---|---|
| `system` | `system.health` | 凭据与连通性自检,返回面板版本 |
| `dashboard` | `dashboard.overview` `dashboard.history` | 概览、CPU/内存/负载/IO/网络历史序列 |
| `logs` | `logs.operation` `logs.login` `logs.tail` | 操作日志、登录日志、系统/网站日志尾部 |
| `cronjob` | `cronjob.list` `cronjob.records` | 计划任务与执行记录(可附带日志) |
| `task` | `task.list` `task.wait` | 长任务列表与等待到终态 |
| `container` | `list` `updates` `check` `status` `logs` `upgrade` | 容器列表、更新检测、日志、force 升级 |
| `apps` | `list` `tags` `info` `config` `set_config` `password` `install` | 应用商店与已安装应用 |
| `db` | `list` `create` `delete` `users` `user.add` `user.delete` `user.password` `root_password` | MySQL / MariaDB |
| `redis` | `list` `info` `config` `set_config` `password` | Redis 实例 |
| `web` | `list` `create` `config` `update_config` `https` `set_https` `ssl` | 网站、nginx 配置、HTTPS、证书申请 |
| `compose` | `list` `info` `test` `create` `update` `up` `down` `restart` `stop` | Compose 编排,yaml 内联传入 |
| `firewall` | `status` `operate` `list` `port.*` `ip.*` `forward.*` `batch_add` `docker.*` | 系统防火墙与 Docker 端口守护 |
| `key` | `list` `create` `revoke` | 面板侧 API Key 管理(写操作,谨慎开放) |
| `api` | `routes` `describe` `request` | 766 条路由清单与任意 API 兜底调用 |

标记为写操作的工具在 `MCP_READONLY=true` 时既不列出也不可执行。长任务(`container.upgrade`、`apps.install`、`compose.create/update`、`web.ssl`)默认只返回 `taskID`。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 两个工具怎么用

手写 JSON-RPC 调试时,streamable HTTP 需要先 `initialize` 拿 `Mcp-Session-Id`,后续请求都带上它。响应可能是 `text/event-stream`,取 `data:` 行里的 JSON。

```sh
URL=http://127.0.0.1:8787/mcp
H=(-H "Authorization: Bearer $MCP_TOKEN"
   -H 'Content-Type: application/json'
   -H 'Accept: application/json, text/event-stream')

# 1) 握手
SID=$(curl -sS -D - -o /dev/null "${H[@]}" "$URL" -d '{
  "jsonrpc":"2.0","id":1,"method":"initialize",
  "params":{"protocolVersion":"2025-06-18","capabilities":{},
            "clientInfo":{"name":"curl","version":"0"}}}' \
  | tr -d '\r' | awk -F': ' 'tolower($1)=="mcp-session-id"{print $2}')

# 2) 查目录(默认只读切片,几 KB)
curl -sS "${H[@]}" -H "Mcp-Session-Id: $SID" "$URL" -d '{
  "jsonrpc":"2.0","id":2,"method":"tools/call",
  "params":{"name":"list_tools","arguments":{"type":"container","detail":"full"}}}'

# 3) 调用
curl -sS "${H[@]}" -H "Mcp-Session-Id: $SID" "$URL" -d '{
  "jsonrpc":"2.0","id":3,"method":"tools/call",
  "params":{"name":"call_tool","arguments":{
    "name":"container.upgrade",
    "arguments":{"names":["web","api"],"image":"nginx:1.27","dry_run":true}}}}'
```

也可以直接用真实工具名调用(等价于 `call_tool` 的简写):

```json
{"jsonrpc":"2.0","id":4,"method":"tools/call",
 "params":{"name":"task.wait","arguments":{"id":"<taskID>","timeout":180}}}
```

返回体统一带 `tool` 字段;失败时 `isError=true`,内容形如
`{"ok":false,"error":"未知工具 container.updat。相近的有: container.updates, container.upgrade, container.list"}`。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 部署参考

### 镜像与 tag

```
ghcr.io/lyzz0612/1panel-mcp:latest   # mcp 分支最新一次构建
ghcr.io/lyzz0612/1panel-mcp:edge     # 与 latest 同源,保留的别名
ghcr.io/lyzz0612/1panel-mcp:sha-<7>  # 按提交定位,便于回滚
ghcr.io/lyzz0612/1panel-mcp:2.1.2    # 打 v* tag 时的语义版本
```

多架构(`linux/amd64` + `linux/arm64`),NAS 上的 arm64 直接可用。运行镜像基于 distroless:**没有 shell**,`docker exec` 进去也敲不了命令,排障靠日志与 `/healthz`。

### 容器怎么访问宿主机上的面板

**容器里的 `127.0.0.1` 是容器自己,不是宿主机。** 所以面板装在宿主机上时,`PANEL_URL` 不能填 `https://127.0.0.1:8443`。三种做法:

| 做法 | `PANEL_URL` | 适用 | 代价 |
|---|---|---|---|
| `host.docker.internal`(推荐) | `https://host.docker.internal:8443` | Linux(Docker 20.10+)、macOS、Windows | 无;compose 模板已内置 `host-gateway` 映射 |
| 宿主机局域网 IP | `https://192.168.1.10:8443` | 任意平台,面板监听 `0.0.0.0` 且防火墙放行 | IP 变了要改配置 |
| `network_mode: host` | `https://127.0.0.1:8443` | 仅 Linux | 容器与宿主机共享网络栈,`ports` 映射失效,`MCP_PORT` 直接占宿主机端口 |

`compose.yaml` 里已经带好这一行,不用额外操作:

```yaml
extra_hosts:
  - "host.docker.internal:host-gateway"
```

面板走 HTTPS 且是自签证书时,再补 `PANEL_INSECURE=true`。

**接着要处理面板侧的 IP 白名单**——面板看到的来源 IP 不是你的电脑,而是容器出网的地址:

```sh
# bridge 网络(默认):看容器所在网络的网关,通常是 172.17.0.1 或 172.18.0.1
docker inspect 1panel-mcp \
  --format '{{range $k,$v := .NetworkSettings.Networks}}{{$k}} gateway={{$v.Gateway}}{{"\n"}}{{end}}'

# host 网络:来源就是 127.0.0.1 或宿主机 LAN 地址
```

把拿到的网关地址加进面板「设置 → API 接口」中该 key 的 **IP 白名单**(必填项,不能留空)。如果面板另外还开了授权 IP / 系统防火墙只放行特定来源,同样要把这个地址加上。

验证顺序:先 `curl http://127.0.0.1:8787/healthz` 确认服务活着,再在客户端调用 `system.health`——返回面板版本说明链路通;报 `ErrApiConfigKeyIpInvalid` 之类就是白名单没加对。

### 端口与网络

- 默认只绑 `127.0.0.1:8787`,即只有宿主机能连。这是刻意的:token 走明文 HTTP。
- 要让局域网其他机器连:改成 `-p 8787:8787`,最好同时配 `MCP_ALLOWED_HOSTS`。
- 要让公网连:必须放在 TLS 反代后面,`Authorization` 头原样透传。
- 面板与容器不在同一台机器时,注意面板侧 API Key 的 IP 白名单填容器的出口 IP。

### 反向代理与 TLS

nginx 示例(流式响应要关缓冲):

```nginx
location /mcp {
    proxy_pass         http://127.0.0.1:8787/mcp;
    proxy_http_version 1.1;
    proxy_set_header   Host $host;
    proxy_set_header   Authorization $http_authorization;
    proxy_set_header   X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_buffering    off;          # SSE 必须
    proxy_read_timeout 3600s;
    chunked_transfer_encoding on;
}
```

配了反代后建议设 `MCP_ALLOWED_HOSTS=mcp.example.com`,把 Host 校验打开。

### 不用 Docker:直接跑二进制

镜像里的就是单个静态二进制,也可以自己编或从源码跑:

```sh
cd cli
cargo build --release --bin 1panel-mcp
MCP_TOKEN=xxx PANEL_URL=https://127.0.0.1:8443 PANEL_API_KEY=yyy \
  ./target/release/1panel-mcp
```

systemd 单元示例:

```ini
[Unit]
Description=1panel-mcp
After=network-online.target

[Service]
EnvironmentFile=/etc/1panel-mcp.env
ExecStart=/usr/local/bin/1panel-mcp
Restart=always
RestartSec=3
DynamicUser=yes
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes

[Install]
WantedBy=multi-user.target
```

### 升级与回滚

```sh
docker compose pull && docker compose up -d      # 升级
docker compose down                              # 停止

# 回滚到具体提交(compose.yaml 里的镜像 tag 换成 sha-<7 位>)
sed -i 's#:latest#:sha-1e3f194#' compose.yaml && docker compose up -d
```

容器本身无状态:没有落盘配置、没有会话,重启即恢复。唯一的例外是 `container.upgrade` 会尝试写升级记录,容器内不可写时静默跳过。

### 排障

| 现象 | 原因与处理 |
|---|---|
| 启动即退出,提示缺少 `MCP_TOKEN` | 必填项没给;`openssl rand -hex 32` 生成一个 |
| 启动即退出,提示缺少 `PANEL_URL` / `PANEL_API_KEY` | 凭据没注入,检查 `docker compose config` 展开结果 |
| `/healthz` 通,但工具调用报连接失败 | `PANEL_URL` 写成了 `127.0.0.1`(容器里指容器自己),改 `host.docker.internal`;或容器到面板不通,或面板是自签证书而 `PANEL_INSECURE` 没开 |
| 调用返回 `401` | `Authorization: Bearer` 的 token 与服务端不一致 |
| 调用返回 403 `Host header is not allowed` | 设了 `MCP_ALLOWED_HOSTS`,但当前访问域名不在列表里 |
| 面板返回 `ErrApiConfigKeyTimeInvalid` | key 的有效期窗口太小或本机时钟偏差大 |
| 面板返回 `ErrApiConfigKeyIpInvalid` 或直接 403 | API Key 的 IP 白名单里没有容器出网的网关地址,见上文「容器怎么访问宿主机上的面板」 |
| 写工具“未知工具” | 服务是只读模式(`MCP_READONLY=true`),写工具被隐藏 |
| 升级类操作马上返回 `taskID` 就结束 | 设计如此,用 `task.wait` 跟到终态 |

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 安全说明

- **`MCP_TOKEN` 是唯一入口凭据**,缺省拒绝启动。它只是传输层鉴权,**面板权限完全由 `PANEL_API_KEY` 决定**;想限制 AI 能做什么,最有效的是 `MCP_READONLY=true` 加面板侧 key 的最小权限。
- **默认只绑回环**。跨机器访问请走 TLS 反代,不要在公网裸开 HTTP。
- **`key.create` / `key.revoke` 是把发凭据的能力交给了 MCP**。不需要时建议只读模式,或用 `MCP_ALLOWED_HOSTS` + 网络策略收紧。
- **`api.request` 的响应默认脱敏**:命中 `password` / `apikey` / `token` / `secret` / 私钥等字段输出为 `***REDACTED***`。
- **容器内不落盘凭据**:`.env` 请留在宿主机,不要 `COPY` 进镜像;不要提交到版本库。
- **`container.upgrade` 会尝试记录升级前的镜像引用**,便于事后追查(在容器里通常写不进,属正常)。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## API Key 的三条硬约束(必读)

1. **IP 白名单不能为空**。面板对空白名单的 key 一律拒绝;`key.create` 因此强制要求 `ip_whitelist`。
2. **时间戳窗口**。key 的「API 密钥有效期」以分钟计,`0` 表示不校验;允许 +60s 时钟偏差。容器时区/时钟偏差过大会报 `ErrApiConfigKeyTimeInvalid`。
3. **不是所有接口都接受 key**。面板对少数接口强制要求登录会话(如取回 key 明文),纯 key 模式下这类调用会失败,请在面板网页上操作。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 仓库结构

```
1panel-agent-cli/                 (分支: mcp)
├── cli/
│   ├── src/
│   │   ├── lib.rs                # 领域逻辑入口:20 个模块,CLI 与 MCP 共用
│   │   ├── main.rs               # 1panel-agent-cli(clap + 渲染)
│   │   ├── bin/mcp.rs            # 1panel-mcp 入口
│   │   ├── mcp/
│   │   │   ├── mod.rs            # MCP 服务:HTTP 传输、Bearer 鉴权、两个元工具
│   │   │   ├── registry.rs       # 74 个工具的注册表
│   │   │   ├── schema.rs         # 参数声明 → JSON Schema
│   │   │   ├── tool.rs           # ToolSpec 与共用小工具
│   │   │   └── tools/            # 各域 handler
│   │   └── …                     # client / apikey / session / container / apps …
│   ├── Cargo.toml
│   └── Cargo.lock
├── Dockerfile                    # 多阶段构建,运行镜像 distroless
├── compose.yaml                  # 部署模板
├── .env.mcp.example              # 环境变量模板
├── .github/workflows/
│   ├── mcp-image.yml             # mcp 分支 → 多架构镜像 → GHCR
│   └── release.yml               # CLI 的多平台发布(与本分支无关)
├── references/                   # dev-v2 API 清单与兼容性审计
├── SKILL.md / commands.md        # CLI 形态的 skill 与命令速查(master 使用)
└── docs/
```

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 已知限制

- **只提供 HTTP 传输**。stdio 形态没有实现,Claude Desktop 桌面版暂时接不上。
- **`files` 域未迁移**。MCP 服务跑在容器里,拿不到客户端机器的本地文件;文本类配置请用 `api.request` 或面板网页,从 URL 拉文件可走面板的远程下载接口。
- **`compose.create` / `compose.update` 传内联 yaml 字符串**,不再接受 `--file`。
- **长任务一律异步**。`container.upgrade`、`apps.install`、`web.ssl` 只返回 `taskID`;客户端侧有调用超时,阻塞等待不可靠。
- **只读模式是粗粒度开关**,按 `write` 标记整域拦截,不能做到「这个域可写、那个域不可写」。
- **部分能力依赖新版面板**。更新检测、多 key 管理、统一防火墙与 Docker 端口守护要求 dev-v2 / v2.3+,旧版会明确报错。
- **本分支不与 master 的 CLI 保持行为同步**,两边的命令面各自演进。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 许可

MIT。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 联系

- Issues:<https://github.com/lyzz0612/1panel-agent-cli/issues>
- 仓库:<https://github.com/lyzz0612/1panel-agent-cli>
- MCP 分支:<https://github.com/lyzz0612/1panel-agent-cli/tree/mcp>

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

## 致谢

- [1Panel](https://1panel.cn) —— 面板本体与官方 API
- [Model Context Protocol](https://modelcontextprotocol.io) —— 协议与 Rust SDK [`rmcp`](https://crates.io/crates/rmcp)
- [lu9944/tech-1panel-cli](https://github.com/lu9944/tech-1panel-cli) —— 最初版本的来源(重构后已与原项目断开关联)
- [othneildrew/Best-README-Template](https://github.com/othneildrew/Best-README-Template) —— README 结构基准

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- MARKDOWN LINKS & IMAGES -->

[image-shield]: https://img.shields.io/badge/image-ghcr.io%2Flyzz0612%2F1panel--mcp-blue
[image-url]: https://github.com/lyzz0612/1panel-agent-cli/pkgs/container/1panel-mcp
[rust-shield]: https://img.shields.io/badge/Rust-2021-orange?logo=rust
[rust-url]: https://www.rust-lang.org
[platform-shield]: https://img.shields.io/badge/platform-linux%2Famd64%20%7C%20linux%2Farm64-lightgrey
[platform-url]: https://github.com/lyzz0612/1panel-agent-cli/pkgs/container/1panel-mcp
[license-shield]: https://img.shields.io/badge/license-MIT-green
[license-url]: https://opensource.org/licenses/MIT
[linux-do-shield]: https://img.shields.io/badge/LINUX%20DO-Community-1f425f?style=for-the-badge&logo=discourse&logoColor=white
[linux-do-url]: https://linux.do
