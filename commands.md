# 1panel-agent-cli v2.1.2 命令速查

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
| `container status [--json]` | Docker 服务状态、容器数量(运行/退出/重启中…)与可分配的 CPU/内存上限 |
| `container logs <NAME> [-n 200] [--since 10m] [-t] [--json]` | 读容器日志:`-n` 取最近行数,`--since` 接受相对时长或 RFC3339,`-t` 每行带时间戳 |
| `container upgrade <NAME...> [--image IMG] [--no-force-pull] [--wait] [--timeout 600] [--dry-run]` | force 升级容器 |

`container logs` 不跟随(无 `--follow`);容器不存在时以非 0 退出并给出 Docker 原文。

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

## 观测命令(只读)

排查「服务器怎么了」时先用这一组,不要先拼 `api` 请求。全部只读,都支持 `--json`。

**`--json` 约定**:stdout 只有一份 JSON 文档,提示与告警一律 stderr;列表类为 `{"items": [...], "total": N}`;密码/密钥/token/私钥字段默认脱敏。`--json` 只加在下表的命令上,其他命令传它会报参数错误(退出码 2),不会被静默忽略。

**分页**:列表类默认 `--page 1 --page-size 50`;`--all` 自动翻页取全部,最多 100 页,超出时 stderr 提示剩余条数。

**时间格式**:相对时长 `30s` / `10m` / `1h` / `7d`,或 RFC3339(`2026-12-14T08:00:00+08:00`);范围写成 `开始/结束`,两端各用上述任一格式。

### dashboard — 主机与面板概览

| 命令 | 说明 |
|---|---|
| `dashboard [--io all] [--net all] [--json]` | 系统与内核、CPU/负载/内存/Swap、各磁盘用量,以及 CPU 与内存占用最高的前 3 个进程。四个数据源独立获取,单个失败只把该段标为不可用 |
| `dashboard history [--range 1h] [--param all] [--io all] [--net all] [--json]` | 监控历史序列。`--param` 取 `all` / `cpu` / `memory` / `load` / `io` / `network`;采样间隔由面板「监控」设置决定(默认 5 分钟) |

### logs — 面板审计日志与日志行

| 命令 | 说明 |
|---|---|
| `logs operation [--status success\|failed] [--source files] [分页] [--json]` | 面板操作日志。来源列中 `key:<名称>` 表示该操作由 API Key 发起;失败项附面板原因 |
| `logs login [--status success\|failed] [--ip X] [分页] [--json]` | 面板登录日志:时间、用户、IP、归属地、客户端 |
| `logs tail <目标> [-n 200] [--json]` | 读日志尾部。目标为 `system:<YYYY-MM-DD>`(面板系统日志)或 `website:<域名>/<access.log\|error.log>`(网站日志) |

`logs tail` 不需要知道日志的绝对路径。日期不存在时会列出可用日期,域名不存在时会列出可用网站。

### cronjob — 计划任务

| 命令 | 说明 |
|---|---|
| `cronjob list [--info X] [--order-by createdAt\|name\|status] [--order descending\|ascending] [分页] [--json]` | 计划任务列表:ID、名称、类型、状态、周期、上次执行 |
| `cronjob records <ID> [--range 7d] [--status S] [--log] [分页] [--json]` | 执行记录;`--log` 附带最近一条记录的执行日志 |

本组只读,不提供「立即执行一次计划任务」。

示例:

```sh
1panel-agent-cli dashboard                                  # 现在怎么样
1panel-agent-cli dashboard history --range 6h --param load  # 从什么时候开始不对
1panel-agent-cli container status                           # Docker 本身是否正常
1panel-agent-cli container logs app -n 100 --since 30m      # 容器最近在说什么
1panel-agent-cli logs operation --status failed             # 谁、在什么时候、动了面板什么
1panel-agent-cli logs tail website:example.com/error.log -n 50
1panel-agent-cli cronjob records 3 --log                    # 定时任务跑成什么样
```

## skill — 安装到 agent

| 命令 | 说明 |
|---|---|
| `skill install [--target agents\|claude\|all] [--project]` | 安装(默认用户级,覆盖写入) |
| `skill list` | 查看已安装位置、文档版本、记录的本机 CLI 路径及其是否可用 |
| `skill uninstall [--target agents\|claude\|all]` | 卸载(用户级) |

目标目录:

```
用户级   ~/.agents/skills/1panel-agent-cli      ~/.claude/skills/1panel-agent-cli
项目级   ./.agents/skills/1panel-agent-cli      ./.claude/skills/1panel-agent-cli
```

Skill 文档随二进制编译,安装结果与当前 CLI 版本一致,可反复执行(覆盖写入)。

**不复制可执行文件**。安装时把当前 CLI 的绝对路径写进 `SKILL.md` 开头的「本机 CLI 路径」,agent 直接调用它;因此:

- 升级 CLI 后 skill 立刻用上新版本,不需要重装。
- skill 目录只有文档与路由清单(约 270 KB),不再有十几 MB 的二进制副本。
- 切换 Node 版本、重装或迁移导致路径失效时,`skill list` 会提示,重跑 `skill install` 重新记录;`SKILL.md` 也写了回退到 `PATH` 上 `1panel-agent-cli`。
- 2.1.1 及更早版本复制进 `bin/` 的二进制会在下次 `skill install` 时自动清理。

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

## files — 面板主机文件读写

远程路径一律写绝对路径(以 `/` 开头)。内容型输入只从文件或 stdin 读(`--file <本地文件>`,`-` 表示 stdin),不接受把正文写在命令行里;读取的 UTF-8 BOM 会被去掉,非 UTF-8 文件直接报错。落盘由 CLI 自己写文件,不要用 shell 重定向(Windows PowerShell 5.1 的 `>` 会转码,二进制会损坏)。

| 命令 | 说明 |
|---|---|
| `files ls <DIR> [-a] [-l] [--page N] [--page-size 200] [--json]` | 列目录;`-a` 含隐藏项,`-l` 显示权限、属主、大小、修改时间 |
| `files tree <DIR> [--depth 1\|2] [--size] [-a] [--json]` | 目录树,面板一次最多展开 2 层;`--size` 附带一级子目录大小 |
| `files read <FILE> [--lines A-B \| --tail N] [-n 200] [--json]` | 读文本,带行号;不指定范围时只显示前 `-n` 行,并在 stderr 说明总行数 |
| `files read <FILE> --out <LOCAL>` | 全文按字节保存到本地(走下载通路,不经过终端) |
| `files grep <PATTERN> <DIR> [-r] [-i] [-w] [-E] [--ext yml] [--max-files 500] [--json]` | 在目录里按内容搜索,输出 `路径:行号: 内容`;默认只扫当前目录,`-r` 含子目录 |
| `files download <FILE> [LOCAL]` | 下载到本地;省略 LOCAL 存到当前目录,LOCAL 是目录时沿用远程文件名 |
| `files write <FILE> --file <LOCAL\|-> [--create]` | 用本地内容覆盖远程文件;目标不存在时需要 `--create` |
| `files upload <LOCAL> <DIR>` | 上传本地文件到远程目录,保留文件名,适合二进制与大文件 |
| `files mkdir <DIR>` | 创建目录(含父目录);已存在时不报错 |
| `files mv <SRC> <DST>` | 移动或改名;`DST` 是完整的新路径,已存在时拒绝 |
| `files rm <PATH...> [--force]` | 删除,进面板回收站;回收站关闭时拒绝执行,`--force` 才永久删除 |
| `files log [FILE] [分页] [--json]` | 文件历史:带路径时列该文件的版本链(含改名前的记录),否则列最近记录 |
| `files show <ID> [--json]` | 查看某条历史记录保存的内容 |
| `files restore <ID>` | 把文件恢复到该记录的内容;恢复前的内容也会记入历史 |

**可回滚的写**:面板在每次 `files write` 前把原内容存进文件历史,`write` 成功后会打印 `回滚到写入前: files restore <ID>`。内容与原文件相同、或面板「文件 → 设置」关闭了文件历史时不会产生记录,命令会在 stderr 说明。`files log` 里每条记录保存的都是**该次操作之前**的内容;只有「保存」「恢复」两类记录能用 `restore`。

`files write` 与 `files upload` 的区别:`write` 写文本内容、目标是完整文件路径、会记文件历史;`upload` 传任意文件到目录、保留原文件名、不记历史。

不设路径白名单:能读写的范围与面板文件管理页面一致,面板自身拒绝的路径(如 `~/.ssh` 下的私钥)同样读不到。

示例:

```sh
1panel-agent-cli files ls /opt/1panel/docker/compose -l
1panel-agent-cli files grep image: /opt/1panel/docker/compose -r --ext yml
1panel-agent-cli files read /opt/app/config.yml --out ./config.yml   # 取到本地编辑
1panel-agent-cli files write /opt/app/config.yml --file ./config.yml   # 写回,打印回滚 ID
1panel-agent-cli files log /opt/app/config.yml
1panel-agent-cli files restore 42                                     # 写坏了,回到写入前
```

## compose — Docker Compose 编排

`compose` 只管编排对象;yaml 内容用 `files read --out` 取到本地、改完再 `compose update --file` 提交。没有「替换 yaml 里某个字段」的专用命令。

| 命令 | 说明 |
|---|---|
| `compose list [--name X] [--show-secret] [--json]` | 编排列表:运行/总数、来源(1Panel / Apps)、配置文件 |
| `compose info <NAME> [--show-secret] [--json]` | 详情:配置文件、工作目录、容器状态与端口、`.env` |
| `compose test --file <LOCAL\|-> [--name N]` | 新建前预检:名称、yaml 语法与重名,不落盘 |
| `compose create --file <LOCAL\|-> [--name N] [--env-file F] [--no-force-pull] [--wait] [--timeout 600]` | 新建编排,文件写到面板数据目录下的 `docker/compose/<名称>/` |
| `compose update <NAME> --file <LOCAL\|-> [--env-file F] [--no-force-pull] [--wait] [--timeout 600]` | 用本地 yaml 覆盖编排主文件并重建 |
| `compose up\|down\|restart\|stop <NAME>` | 生命周期操作,同步执行,完成后返回 |

注意:

- `.env` 里的密码、密钥、token 一类值默认脱敏;`--show-secret` 显示原值。
- `compose update` 默认保留原 `.env`;只有给了 `--env-file` 才替换。
- `compose update` 总是先拉镜像再重建(默认强制拉取,浮动 `latest` 才能拿到新内容)。重建失败时面板会自动写回旧的 yaml,`--wait` 会打印失败原因与任务 ID。
- 由多个 yaml 组成的编排,`update` 只替换主文件(`compose info` 的「配置文件」),其余文件不变。
- `compose test` 只能校验「新建」;对已有编排的改动,直接 `update --wait`,失败会自动回滚 yaml。
- 名称省略时取 yaml 顶层的 `name:`;两者都没有时报错。

改镜像 tag 的完整流程(容器级的 `container upgrade` 不改 yaml,下次 `compose up` 会把 tag 拉回去):

```sh
1panel-agent-cli compose info mdcz                                         # 找到配置文件路径
1panel-agent-cli files read /opt/1panel/docker/compose/mdcz/docker-compose.yml --out ./mdcz.yml
# 本地编辑 ./mdcz.yml 里的 image:
1panel-agent-cli compose update mdcz --file ./mdcz.yml --wait
```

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
| `api post <PATH> [--body JSON \| --body-file <LOCAL\|->]` | POST |
| `api put <PATH> [--body JSON \| --body-file <LOCAL\|->]` | PUT |
| `api delete <PATH>` | DELETE |

**请求体优先用 `--body-file`**。Windows PowerShell 5.1 调用原生程序时会吞掉参数里的双引号,`--body '{"page":1}'` 到 CLI 手里已经不是合法 JSON。`--body-file` 从文件或 stdin(`-`)读,发送前本地校验,出错时给出行号与列号,不会把坏 JSON 发给面板。两个参数互斥;不支持 `--body @文件` 写法(`@` 在 PowerShell 里是语法)。

路径相对 `/api/v2`,请求自动带凭据头(Cookie+CSRF 或 API Key 签名)、`Accept-Language` 和 `CurrentNode`。响应默认脱敏(`password` / `apikey` / `token` / `secret` / 私钥块 → `***REDACTED***`)。

这是**受控的通用兜底**:覆盖面板全部路由,结构化、有审计、无 shell 注入面。不提供交互式终端,也不设「在面板本机执行任意命令」的接口。
