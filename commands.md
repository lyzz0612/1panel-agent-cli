# 1panel-agent-cli v2.0.1 命令速查

先运行 `1panel-agent-cli init` 配置面板地址与 API Key,再用 `1panel-agent-cli doctor` 确认四项检查通过。所有命令支持全局参数 `--env <PATH>`、`--profile <NAME>`、`--node <NODE>`;节点也可由 `PANEL_NODE` 设置。

## 配置

本工具只用 API Key 鉴权。每个 profile 存一份配置:Unix 为 `~/.config/1panel-agent-cli/<profile>.json`(权限 0600),Windows 为 `%USERPROFILE%\.config\1panel-agent-cli\<profile>.json`(无等价权限收紧)。`config show` 会打印实际路径。

2.0.x 在 Windows 上把配置写在 `%APPDATA%\1panel-agent-cli\`。升级后首次执行任意命令会自动迁移到新目录,stderr 打印一行提示,旧文件保留为 `<profile>.json.legacy`(明文副本,确认无误后可手动删除)。新目录已有同名 profile 时以新目录为准,旧文件不动。

| 命令 | 说明 |
|---|---|
| `init [--url URL] [--key SECRET\|-] [--key-id ID] [--sign S] [--insecure true\|false] [--language L] [--force]` | 新建 profile。交互终端下逐项询问(已给参数的项跳过);非交互时 `--url` 与 `--key` 必填。`--key -` 从 stdin 读 key。profile 已存在时需 `--force` |
| `config` | 交互式逐项修改:回车保留当前值,非必填项输入 `-` 清空 |
| `config show [--show-secret]` | 查看每项的生效值与来源(环境变量 / profile / 默认值),key 默认脱敏 |
| `config set <项> <值>` | 非交互修改单项;值传 `-` 从 stdin 读 |
| `config unset <项>` | 清空单项,回落到默认值 |
| `status` | 检查当前凭据并显示面板版本 |
| `doctor` | 四项检查:配置 / 连通性 / API Key 鉴权 / 面板版本。只报告,不改配置 |

配置项:

| 项 | 环境变量 | 默认 | 说明 |
|---|---|---|---|
| `url` | `PANEL_URL` | 必填 | 面板地址;带安全入口路径会自动去掉 |
| `key` | `PANEL_API_KEY` | 必填 | API Key 明文 |
| `key-id` | `PANEL_KEY_ID` | 空 | key 的 id,填了面板可直达定位 |
| `sign` | `PANEL_KEY_SIGN` | `auto` | `auto` / `md5` / `hmac-sha256` |
| `insecure` | `PANEL_INSECURE` | `false` | 信任自签名证书 |
| `node` | `PANEL_NODE` / `--node` | `local` | 多节点面板的目标节点 |
| `language` | `PANEL_LANGUAGE` | `zh` | 请求语言 |

优先级:环境变量(含 `.env` 与 `--node`)> profile > 默认值。

## key — 面板侧 API Key 管理

| 命令 | 说明 |
|---|---|
| `key create --name NAME --ip-whitelist LIST [--description D] [--validity-minutes N] [--expires-at RFC3339] [--allow-app-binding] [--trusted-proxies P] [--show-secret]` | 在面板上创建 key |
| `key list [--page N] [--page-size N] [--include-revoked]` | 列出面板上的 key |
| `key revoke <ID> [--revision N]` | 吊销 key |

key 明文只在创建时返回一次;面板的「取回明文」接口只接受登录会话,本工具不提供。
`--ip-whitelist` 是**必填**项:面板对空白名单的 key 一律拒绝。常用值 `0.0.0.0/0`(放行全部 IPv4)、`::/0`(IPv6)、或具体 IP/CIDR。

`--validity-minutes` 是**时间戳校验窗口**(分钟),不是 key 寿命;`0` 表示不校验时间戳,上限 1440。key 寿命用 `--expires-at`。

签名算法(面板侧 `core/app/auth/api_auth.go`):

```
md5          : md5("1panel" + secret + timestamp)
hmac-sha256  : HMAC-SHA256(secret, "1panel:" + timestamp)
头           : 1Panel-Timestamp / 1Panel-Token / 1Panel-Key-ID? / 1Panel-Signature-Version?
```

## container — 容器实例

| 命令 | 说明 |
|---|---|
| `container list [--name X] [--updates-only]` | 列出容器,含面板检测到的更新信息 |
| `container updates` | 只列出有新版本的容器 |
| `container check` | 触发面板的镜像更新检测(异步) |
| `container upgrade <NAME...> [--image IMG] [--no-force-pull] [--wait] [--timeout 600] [--dry-run]` | force 升级容器 |

`upgrade` 与面板 UI「容器 → 升级」语义一致:按目标镜像分组,每组以本地生成的 `taskID` 提交 `/containers/upgrade {names, image, forcePull}`,再按 taskID 轮询 `/logs/tasks/search`。

**`latest` 的两种情形必须区分:**

```
tag 不变、内容变了(latest 漂移)  → forcePull 升级即可,compose 文件无需改动   ✅ 本命令适用
tag 本身要变(latest → 1.2.3)      → 只改容器不改 yaml,下次 compose up 会拉回去 ❗ 需同时改 compose 文件
```

其他注意:

- `forcePull` 默认开启。这是让浮动 `latest` 真正拉到新内容的关键;`--no-force-pull` 只在镜像本地缺失时才拉。
- 同一镜像的多个容器合并成一次提交(与 UI 一致)。
- 由应用商店创建的容器升级后会脱离应用管理,命令会打印提示。
- 当前镜像若以 `sha256:` 摘要记录,必须用 `--image` 明确指定目标。
- 提交前建议 `--dry-run` 先看影响面(适合审批前评估)。
- 升级前的镜像引用记录在配置目录下的 `upgrade-history.jsonl`。**浮动 tag 没有自动回滚**:旧内容一旦被覆盖,凭 compose 文件无法复原。

示例:

```sh
1panel-agent-cli container updates
1panel-agent-cli container upgrade app --dry-run
1panel-agent-cli container upgrade app --wait
1panel-agent-cli container upgrade app --image registry.example.com/app:1.2.3 --wait
1panel-agent-cli container upgrade app --no-force-pull          # 仅当本地缺镜像时才拉
```

## task — 面板长任务

| 命令 | 说明 |
|---|---|
| `task wait <ID> [--timeout 600] [--interval 3]` | 阻塞到终态;失败时打印面板返回的 `errorMsg` |
| `task list [--status S] [--type T] [--page N] [--page-size N]` | 列出任务 |

面板写操作多为异步任务,接口返回的是「已提交」。`task wait` 把这一步变成可判定的成功/失败,适合脚本与 agent 消费。

## skill — 安装到 agent

| 命令 | 说明 |
|---|---|
| `skill install [--target agents\|claude\|all] [--project]` | 安装(默认用户级,覆盖写入) |
| `skill list` | 查看已安装位置与版本 |
| `skill uninstall [--target agents\|claude\|all]` | 卸载(用户级) |

目标目录:

```
用户级   ~/.agents/skills/1panel-agent-cli      ~/.claude/skills/1panel-agent-cli
项目级   ./.agents/skills/1panel-agent-cli      ./.claude/skills/1panel-agent-cli
```

Skill 内容随二进制编译,安装结果与当前 CLI 版本必然一致,可反复执行。

## apps — 应用商店

| 命令 | 说明 |
|---|---|
| `apps list [--name X] [--type X] [--tag X] [--installed] [--all]` | 列出应用 |
| `apps install <name> [--version V] [--param K=V] [--wait]` | 安装应用 |
| `apps info <name>` | 应用详情及数据库/Redis 连接信息 |
| `apps config <name> [--set K=V] [--compose]` | 查看/修改配置 |
| `apps password <name> <new>` | 修改 mysql/mariadb/redis root 密码 |
| `apps tags` | 列出分类标签 |

## db — MySQL / MariaDB

| 命令 | 说明 |
|---|---|
| `db list [--type mysql\|mariadb] [--instance NAME]` | 列出指定类型和实例的数据库 |
| `db create <name> [--user U] [--password P] [--instance NAME]` | 创建数据库 |
| `db delete <name> [--type mysql\|mariadb] [--instance NAME] [--force]` | 按正确数据库类型删除 |
| `db users [--instance NAME]` | 列出用户 |
| `db user add <user> <pass> [--host %] [--dbs a,b] [--instance NAME]` | 创建用户并授权 |
| `db user del <user> [--host %] [--instance NAME]` | 删除用户 |
| `db user passwd <user> <new> [--host %] [--instance NAME]` | 修改用户密码 |
| `db passwd <new> [--instance NAME]` | 修改实例 root 密码 |

## redis

| 命令 | 说明 |
|---|---|
| `redis list` | 列出实例 |
| `redis info <name>` | 状态与配置 |
| `redis config <name> [--set K=V]` | 查看/修改配置 |
| `redis passwd <name> <new>` | 修改密码 |

## web — 网站 / OpenResty

| 命令 | 说明 |
|---|---|
| `web list` | 列出网站和实际网站目录 |
| `web create <domain> [--type static] [--alias X]` | 新建网站 |
| `web config <domain> [--file x.conf]` | 读取/修改 nginx 配置(保存后自动 reload) |
| `web https <domain> [--enable --ssl-id N \| --cert/--key \| --disable]` | 查看/设置 HTTPS |
| `web ssl <domain> --email x [--provider http]` | 申请证书 |
| `web upload <domain> <file> [--to DIR]` | 上传文件 |
| `web extract <domain> <archive> [--to DIR] [--type zip]` | 解压文件 |

## firewall

命令自动探测新版统一规则接口(`/hosts/firewall/settings`)和 v2.2.5 旧接口。新版创建流程会自动执行 `rules/check` → `rules`,删除使用托管规则 UUID;转发走独立 `/forward/*` 接口。

| 命令 | 说明 |
|---|---|
| `firewall status` | 状态、后端与新版后端选择 |
| `firewall start\|stop\|restart` | 生命周期操作 |
| `firewall allow-ping\|ban-ping` | Ping 策略 |
| `firewall list [--type port\|address\|forward] [--info X] [--strategy X]` | 规则列表 |
| `firewall port add <port> [--protocol tcp\|udp\|tcp/udp] [--strategy accept\|drop] [--source IP] [--desc X]` | 添加端口规则 |
| `firewall port del <port> [--protocol P] [--strategy S] [--source IP]` | 删除匹配的端口规则 |
| `firewall batch <p1,p2,...> [--protocol P]` | 批量添加端口规则 |
| `firewall ip add <address> [--strategy drop] [--desc X]` | 添加 IP 规则 |
| `firewall ip del <address> [--strategy drop]` | 删除匹配的 IP 规则 |
| `firewall forward add <port> --to IP:PORT [--protocol P]` | 添加端口转发 |
| `firewall forward del <port> --to IP:PORT [--num N]` | 删除端口转发 |

### firewall docker(新版 Docker 端口守护,仅新版面板)

| 命令 | 说明 |
|---|---|
| `firewall docker status` | 守护状态 |
| `firewall docker ports` | 已发布端口与防护策略 |
| `firewall docker sync` | 同步 Docker 端口防护规则 |
| `firewall docker operate [--operation init\|bind\|unbind]` | 初始化/绑定/解绑守护 |
| `firewall docker allow <PORT> --sources a,b [--protocol P] [--desc X]` | 仅允许指定来源 |
| `firewall docker deny <PORT> [--sources a,b] [--protocol P] [--desc X]` | 拒绝指定来源 |
| `firewall docker policy-del --uuid <UUID>` | 删除一条防护策略 |

## api — 发现和调用 API

| 命令 | 说明 |
|---|---|
| `api list [--filter TEXT]` | 列出官方源码路由 |
| `api describe <METHOD> <PATH>` | 路由元数据 + 当前面板 Swagger 请求模型 |
| `api get <PATH>` | GET |
| `api post <PATH> [--body JSON]` | POST |
| `api put <PATH> [--body JSON]` | PUT |
| `api delete <PATH>` | DELETE |

路径相对 `/api/v2`,请求自动带凭据头(Cookie+CSRF 或 API Key 签名)、`Accept-Language` 和 `CurrentNode`。响应默认脱敏(`password` / `apikey` / `token` / `secret` / 私钥块 → `***REDACTED***`)。

这是**受控的通用兜底**:覆盖面板全部路由,结构化、有审计、无 shell 注入面。面板 API 覆盖不到的能力不提供,不设「在面板本机执行任意命令」的接口。
