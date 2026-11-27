# 1Panel dev-v2(下一版)兼容性审计

审计日期:2026-08-31。基线为官方开发分支 `origin/dev-v2`(`433f1a940fff0fdbaf0a14def61283f0685199dc`,即 v2.2.5 之后的下一版);同时保留对稳定版 `v2.2.5`(`e7ef35740ccd5ea026e091ee15168a2ba35ab923`)的兼容。内置 API 清单由 `scripts/generate_api_catalog.py` 从该提交源码重新生成,共 **766 条路由**(Swagger 收录 750 条,源码注册多于 Swagger)。

## 结论

- dev-v2 相比 v2.2.5 **删除了 12 条旧防火墙路由**,新增 **23 条防火墙路由 + 1 条文件路由**(`POST /files/move/stop`);其余路由(登录、应用商店、数据库、Redis、网站、容器、Compose、AI 等)在 router 层没有任何增删改。
- v0.3.0 CLI 对旧版/新版防火墙做双模适配:先探测 `GET /api/v2/hosts/firewall/settings`,存在则走新版统一规则/独立转发/Docker 守护 API,否则回退到 v2.2.5 旧路由。因此两个版本的面板都能使用专用命令。
- 登录、请求头(`authSource=local`、`Accept-Language`、URI 编码的 `CurrentNode`)、CSRF 与会话模型在 dev-v2 中未变化,CLI 无需改动。
- dev-v2 新增了 Docker 端口守护(port guard)子系统,CLI v0.3.0 新增 `firewall docker` 命令组覆盖其核心操作。

## dev-v2 移除的路由(旧防火墙)

旧版按"端口/IP/转发/批量/过滤器"分离的接口全部移除:

```
POST /hosts/firewall/search            POST /hosts/firewall/port
POST /hosts/firewall/ip                POST /hosts/firewall/forward
POST /hosts/firewall/batch             POST /hosts/firewall/update/port
POST /hosts/firewall/update/addr       POST /hosts/firewall/update/description
POST /hosts/firewall/filter/rule/search
POST /hosts/firewall/filter/rule/operate
POST /hosts/firewall/filter/rule/batch
POST /hosts/firewall/filter/chain/status
```

## dev-v2 新增的路由

统一规则 / 后端设置:

```
GET  /hosts/firewall/settings
POST /hosts/firewall/settings/operate
POST /hosts/firewall/rules/search
POST /hosts/firewall/rules/check
POST /hosts/firewall/rules
POST /hosts/firewall/rules/update
POST /hosts/firewall/rules/delete
POST /hosts/firewall/rules/reorder
POST /hosts/firewall/rules/reset
POST /hosts/firewall/rules/native/detail
POST /hosts/firewall/rules/sync
POST /hosts/firewall/rules/sync/preview
GET  /hosts/firewall/rules/sync/task
```

独立转发:

```
POST /hosts/firewall/forward/base
POST /hosts/firewall/forward/search
POST /hosts/firewall/forward/operate
POST /hosts/firewall/forward/enable
```

Docker 端口守护:

```
GET  /hosts/firewall/docker/ports
GET  /hosts/firewall/docker/endpoints
POST /hosts/firewall/docker/sync
POST /hosts/firewall/docker/operate
POST /hosts/firewall/docker/policies/batch
POST /hosts/firewall/docker/policies/delete/batch
```

文件:

```
POST /files/move/stop
```

## 请求模型要点(v0.3.0 已对齐)

| 接口 | 模型要点 |
|---|---|
| `rules/search` | `page/pageSize/scopes/all/info/families/actions/states/excludeChains`;scopes 用 `ManagedInputScopes`:iptables/nftables 为 2 族 × 3 链(`1PANEL_BASIC_BEFORE/BASIC/AFTER`),firewalld 为 `inet/public`,ufw 为 2 族 × `incoming` |
| `rules/check` → `rules` | 响应含 `decision/classification/reason/requestedRule/allowedActions/checkFlag`;CLI 对 `blocked` 报错、`no_change`/`exact_managed`/`exact_external` 跳过,其余携带 `checkFlag` + `action=create` + `sourceKind=user` 提交。checkFlag 为服务端 HMAC 签名,必须原样回传且规则对象与检查时一致 |
| `rules/delete` | 请求体 `{"uuids": [...]}`;仅删除托管规则(desired UUID),外部/受保护规则不删 |
| `forward/search` | `page/pageSize/info/status/strategy`;响应字段与旧版一致(`num/targetIP/targetPort/interface`) |
| `forward/operate` | `{"rules":[{operation,num,protocol,port,targetIP,targetPort,interface}],"forceDelete":false}`,operation 为 `add/remove` |
| `docker/policies/batch` | `endpoints`(family/hostIP/hostPort/protocol)+ `mode`(`allow_sources`/`deny_sources`/`deny_all`)+ `sources` + `description`;`deny_all` 时 sources 为空 |
| `base`(LoadFirewallBaseInfo) | 响应升级为 `FirewallSubsystemStatus`,新增 `backend/conflictBackend/ipv4/ipv6` 等字段;`name` 仍为后端名,旧版兼容 |
| `operate`(生命周期) | operation 白名单 `start/stop/restart/disableBanPing/enableBanPing`,与旧版一致 |

## 其他非防火墙变化

- `POST /files/move/stop`:停止文件移动任务(配合已有的 `/files/move`),可用 `api post files/move/stop` 调用。
- 面板设置新增 `AllowIPTrustedProxies`,API 设置页新增 `apiTrustedProxies`(仅影响服务端解析客户端 IP,不影响 CLI)。
- Dashboard 新增 NPU/GPU 字段(`npuData`、`pciBdfAddress` 等),纯响应扩展,不破坏解析。

## v0.6.0 的变化

### 改名:工具、仓库、安装位置

工具与仓库由 `1panel-cli` 更名为 **`1panel-agent-cli`**,以准确表达它面向 agent 而非人机交互:

| 项 | 旧 | 新 |
|---|---|---|
| 可执行文件 | `1panel-cli` | `1panel-agent-cli`(Windows 加 `.exe`) |
| skill 目录 | `~/.agents/skills/1panel-cli` | `~/.agents/skills/1panel-agent-cli` |
| 凭据目录 | `~/.config/1panel-cli` | `~/.config/1panel-agent-cli` |
| Release 产物 | `1panel-skill*.zip` | `1panel-agent-skill*.zip` |

旧凭据目录**不会**自动迁移;若此前已 `login` 过,需重新 `login` 或 `key use` 一次。

### 移除终端 WebSocket 通道

v0.4.x 曾提供 `exec`(经 `/hosts/terminal/local` 在面板本机执行单行命令),0.6.0 起**整体移除**:

- 面板的终端 WS 是「任意命令执行」通道,无法按语义分类,因此也无法纳入审批分级;
- 它依赖面板「设置 → 终端 → SSH 本地连接」凭据(CLI 侧还要 `LINUX_SSH_USER/PWD` 明文 SSH 口令);
- 同类需求可用面板自带结构化接口覆盖:文件走 `/files/*`,容器与镜像走 `/containers/*`,
  需要跑一段脚本时用 `/cronjobs` + `/cronjobs/handle`(界面上可见、有执行记录、可审批)。

因此本报告不再记录 `/hosts/terminal/*` 与 `/settings/ssh*` 的兼容性细节。

## API Key 鉴权(0.6.0 新增)

面板 dev-v2 的运行时代码(`core/app/auth/api_auth.go`)决定:

```
md5 形态        panelToken == md5("1panel" + apiKey + timestamp)
HMAC 形态       panelToken == HMAC-SHA256(apiKey, "1panel:" + timestamp)
请求头          1Panel-Token / 1Panel-Timestamp / 1Panel-Key-ID? / 1Panel-Signature-Version?
版本头取值      v1|md5|hmac-sha256;留空则服务端先试 md5 再试 hmac
时间戳窗口      ApiKeyValidityTime(分钟);0 = 不校验;允许 +60s 时钟偏差;-1 = 一律拒绝
IP 白名单       空白名单一律拒绝(IsIPInWhiteList 直接返回 false)
CSRF            鉴权成功时 API_AUTH=true,CSRF 校验被豁免
```

两代凭据并存:`core/auth/api/generate|update` 是旧版单 key(设置项);`core/auth/api/keys/*`
是新版多 key(表存储,带 revision/状态/过期时间)。CLI 的 `key` 命令走新版接口。

引导顺序上的硬约束:`core/auth/api/keys/reveal` **不在** API Key 管理白名单里,因此取回明文
必须有会话身份;`core/auth/api/keys/create` 则可由已有 key 身份调用(要求 panel 超管 owner)。

## 范围与限制

- 清单覆盖开源仓库 `agent/router` 与 `core/router`。企业版闭源 LDAP/OIDC/SAML 扩展路由不在源码清单内。
- CLI 的交互式登录仅支持本地账号密码源。已有 Cookie 会话仍可调用其权限范围内的接口。
- dev-v2 为开发分支,接口仍可能在正式发布前变化。每次稳定版升级应重新运行 `scripts/generate_api_catalog.py` 并复核本报告。

## 再生成 API 清单

```sh
python3 scripts/generate_api_catalog.py \
  --source /path/to/1Panel \
  --version dev-v2 \
  --output references/api-dev-v2.json
```