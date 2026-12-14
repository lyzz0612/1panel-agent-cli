---
name: 1panel-agent-cli
description: >-
  管理 1Panel v2 面板的命令行工具(1panel-agent-cli)。当用户提到 1Panel / 面板运维,或需要
  检查并升级 Docker 容器(尤其是镜像用 latest 后的新版本)、等待面板长任务结果、用 API Key
  以无状态方式接入面板、管理应用商店(openresty、mysql、redis、phpmyadmin 等)、查看应用
  连接信息、改数据库/Redis 密码、创建与管理网站与域名、读写 nginx 配置、配置 HTTPS/SSL、
  管理 MySQL/MariaDB 与 Redis、管理防火墙端口/IP/转发规则、发现和调用面板 API,或把本
  skill 安装到 agent 目录时使用。执行前先运行 `1panel-agent-cli doctor`;原始 API 调用前先用
  `api list` / `api describe` 查询,不要猜测路径。
compatibility: claude-code, agents
metadata:
  tool: 1panel-agent-cli
  panel: 1Panel
  verified-panel-version: dev-v2
  version: 2.1.2
---

# 1panel-agent-cli — 1Panel v2 面板管理

通过 1Panel 官方 API 管理面板。验证基线是 1Panel **dev-v2**;部分能力要求面板 v2.3+ / v2.5+(更新检测、多 key 管理),旧版会明确报错。

**本工具不提供在面板本机执行任意 shell 的能力。** 所有操作走面板结构化 API;面板 API 覆盖不到的事情不做,不做「想办法绕过」。

## 环境

按顺序探测可执行文件,使用第一个存在的:

1. 本文件开头记录的「本机 CLI 路径」——安装到 agent 目录时由 `skill install` 写入的绝对路径
2. `<仓库>/cli/target/release/1panel-agent-cli`(直接从源码目录使用时)
3. `PATH` 中的 `1panel-agent-cli`

记录路径失效时(切换 Node 版本、重装、迁移)直接回退到 `PATH`;两者都不可用时提示用户运行 `1panel-agent-cli skill install` 重新记录。仓库里的这份说明没有记录路径,以安装后的副本为准。

只用 API Key 鉴权。先看是否已配置:

```sh
1panel-agent-cli config show       # 每项的生效值与来源,key 已脱敏
```

未配置时向用户要面板地址与 API Key,再非交互写入(key 走 stdin,不要放进命令行参数):

```sh
echo "<secret>" | 1panel-agent-cli init --url https://panel.example.com:41394 --key - --key-id <id>
1panel-agent-cli config set sign hmac-sha256    # 单项修改;config unset <项> 清空
```

也可用环境变量 `PANEL_URL` / `PANEL_API_KEY` / `PANEL_KEY_ID` / `PANEL_KEY_SIGN` 覆盖 profile。不带子命令的 `config` 与无参数的 `init` 是交互式逐项问答,只适合人在终端里用。

配置文件位置:Unix `~/.config/1panel-agent-cli/<profile>.json`,Windows `%USERPROFILE%\.config\1panel-agent-cli\<profile>.json`;以 `config show` 打印的路径为准。旧版留在 `%APPDATA%` 的配置会在首次运行时自动迁移,迁移提示只出现在 stderr。

## 操作流程

任何面板操作前先执行,四项全通过再继续:

```sh
1panel-agent-cli doctor
```

`doctor` 会把鉴权错误码翻成可照做的提示,例如 IP 白名单不命中、时间戳超窗、该接口不接受 key。

**排查类请求先观测,再操作。** 用户问「服务器怎么了 / 为什么慢 / 容器起不来 / 谁改了什么」时,按这个顺序取证,不要先拼 `api` 请求,也不要一上来就重启或升级:

```sh
1panel-agent-cli dashboard                              # 1) 现在:负载、内存、磁盘、高占用进程
1panel-agent-cli dashboard history --range 6h --param load   # 2) 从什么时候开始
1panel-agent-cli container status                       # 3) Docker 本身是否正常
1panel-agent-cli container logs <name> -n 100 --since 30m    # 4) 出问题的容器在说什么
1panel-agent-cli logs operation --status failed         # 5) 谁动过面板(含 API Key 调用)
1panel-agent-cli cronjob list                           # 6) 定时任务是否在折腾
```

这组命令都支持 `--json`:stdout 只有一份 JSON(列表为 `{"items":[...],"total":N}`),提示走 stderr,需要解析时用它。读网站或面板日志用 `logs tail system:<日期>` / `logs tail website:<域名>/access.log`,不需要知道绝对路径。

**优先用专用命令,其次 `api`。** 专用命令有参数校验与结果判定;`api` 是受控兜底:

```sh
1panel-agent-cli api list --filter template
1panel-agent-cli api describe POST websites/templates/search
1panel-agent-cli api post websites/templates/search --body-file ./req.json   # 请求体写进文件
```

`api` 的请求体**一律用 `--body-file`**(文件或 `-` 表示 stdin)。Windows PowerShell 5.1 会吞掉 `--body '{"a":1}'` 里的双引号,CLI 收到的已不是 JSON。

## 改文件与改 compose 配置

文件读写用 `files`,不要用 `api` 拼 `files/save` 请求。内容一律经本地文件传递,不要把正文写进命令行参数:

```sh
1panel-agent-cli files read /opt/app/config.yml --out ./config.yml   # 1) 取到本地(按字节原样)
# 2) 编辑本地文件
1panel-agent-cli files write /opt/app/config.yml --file ./config.yml   # 3) 写回;输出里有「回滚到写入前: files restore <ID>」
```

写坏了用输出里的 ID 回滚:`files restore <ID>`;找历史用 `files log <路径>`。`files rm` 进回收站。写之前照常先给用户看计划(改哪个文件、改了什么),写之后把回滚 ID 告诉用户。

**改 compose 的镜像 tag 或其他配置**,用编排命令而不是 `files write`(后者只换文件、不重建容器):

```sh
1panel-agent-cli compose info <name>                                  # 看配置文件路径与容器状态
1panel-agent-cli files read <配置文件路径> --out ./compose.yml
# 编辑 ./compose.yml
1panel-agent-cli compose update <name> --file ./compose.yml --wait     # 覆盖并重建;失败时面板自动写回旧文件
```

`compose update` 默认保留原 `.env`,并且总是先拉镜像。`.env` 里的密钥在输出中默认脱敏,不要用 `--show-secret` 去读,除非用户要求。

## 主场景:升级用 latest 的容器

面板自己算好了「谁有新版本」,不要自己去比 registry。

```sh
1panel-agent-cli container updates                     # 1) 检测:列出 hasUpdate 的容器与 latestVersion
1panel-agent-cli container upgrade <name> --dry-run    # 2) 出计划,先给用户看
1panel-agent-cli container upgrade <name> --wait       # 3) 提交并等到终态
```

`--wait` 失败时会打印面板返回的 `errorMsg`;若用户不想等,记下输出的 taskID,稍后:

```sh
1panel-agent-cli task wait <taskID>
1panel-agent-cli task list --status Failed
```

### 必须分清的两件事

```
tag 不变、内容变了(latest 漂移)  → forcePull 升级即可,compose 文件不用动
tag 本身要变(latest → 1.2.3)      → 只升容器不改 yaml,下次 compose up 会把 tag 拉回去
                                     ⇒ 这种情况要同时改 compose 文件,并且要提醒用户
```

默认 `forcePull` 开启 —— 这是让浮动 `latest` 真正拉到新内容的关键,不要随手关掉。

其他约束:

- 同一镜像的多个容器会合并成一次提交。
- 应用商店创建的容器升级后会脱离应用管理,面板与 CLI 都会提示这一点;遇到要先告知用户。
- 当前镜像以 `sha256:` 摘要记录时,必须用 `--image` 明确给出目标。
- **浮动 tag 没有自动回滚**。升级前 CLI 会把旧镜像引用写进配置目录的 `upgrade-history.jsonl`(Unix `~/.config/1panel-agent-cli/`,Windows `%USERPROFILE%\.config\1panel-agent-cli\`),但旧内容被覆盖后凭 yaml 无法复原。对生产服务,先建议备份/确认可快速重建。

## 命令速查

```sh
# 凭据
1panel-agent-cli status
1panel-agent-cli config show
1panel-agent-cli key create --name agent --ip-whitelist 203.0.113.7 --show-secret
1panel-agent-cli key list
1panel-agent-cli key revoke <id>

# 容器
1panel-agent-cli container list
1panel-agent-cli container updates
1panel-agent-cli container upgrade <name> --wait
1panel-agent-cli container status
1panel-agent-cli container logs <name> -n 200 --since 10m

# 观测(只读,均支持 --json)
1panel-agent-cli dashboard
1panel-agent-cli dashboard history --range 1h --param cpu
1panel-agent-cli logs operation --status failed
1panel-agent-cli logs login
1panel-agent-cli logs tail system:2026-12-14 -n 100
1panel-agent-cli logs tail website:example.com/error.log
1panel-agent-cli cronjob list
1panel-agent-cli cronjob records <id> --log

# 文件
1panel-agent-cli files ls /opt/app -l
1panel-agent-cli files grep image: /opt/1panel/docker/compose -r --ext yml
1panel-agent-cli files read /opt/app/config.yml --tail 50
1panel-agent-cli files read /opt/app/config.yml --out ./config.yml
1panel-agent-cli files write /opt/app/config.yml --file ./config.yml
1panel-agent-cli files log /opt/app/config.yml
1panel-agent-cli files restore <id>
1panel-agent-cli files upload ./dist.tar.gz /opt/app
1panel-agent-cli files download /opt/app/app.log ./app.log

# 编排
1panel-agent-cli compose list
1panel-agent-cli compose info <name>
1panel-agent-cli compose update <name> --file ./compose.yml --wait
1panel-agent-cli compose restart <name>

# 任务
1panel-agent-cli task wait <id>
1panel-agent-cli task list --type Image

# 应用与数据库
1panel-agent-cli apps list --installed
1panel-agent-cli apps install mysql --wait
1panel-agent-cli apps info mysql
1panel-agent-cli db list
1panel-agent-cli db create appdb --user app --password 'App@123'
1panel-agent-cli redis info redis

# 网站
1panel-agent-cli web list
1panel-agent-cli web create example.com --type static
1panel-agent-cli web config example.com
1panel-agent-cli web https example.com --enable --ssl-id <ID>
1panel-agent-cli web ssl example.com --email admin@example.com

# 防火墙
1panel-agent-cli firewall status
1panel-agent-cli firewall port add 8080 --protocol tcp
1panel-agent-cli firewall ip add 1.2.3.4 --strategy drop
1panel-agent-cli firewall forward add 18080 --to 10.0.0.2:8080
1panel-agent-cli firewall docker status

# API 发现与调用
1panel-agent-cli api list --filter compose
1panel-agent-cli api describe POST containers/compose/operate
1panel-agent-cli api get core/auth/current

# skill 自身
1panel-agent-cli skill install
1panel-agent-cli skill list
```

完整参数见 `commands.md`。

## 关键约定

1. 专用命令优先于原始 `api`;原始调用必须先 `api list` / `api describe`,不要猜路径。
2. `api` 路径相对 `/api/v2`;也接受完整的 `/api/v2/...` 路径。
3. 登录使用本地密码源 `authSource=local`;LDAP/OIDC/SAML 等企业认证不由本 CLI 代办。
4. 多节点面板务必选对 `PANEL_NODE` / `--node`;未指定时发送 `CurrentNode: local`。
5. 新版防火墙创建会先调规则检查接口并使用签名 `checkFlag`;不要绕过该流程手拼请求。
6. nginx 配置保存后面板会 reload;写入前先读原配置。
7. Swagger 不是完整路由清单;以 `references/api-dev-v2.json` 的源码路由为准。该清单快照可能滞后于面板最新分支,查不到时用 `api describe` 直接问面板。
8. **API Key 的三条约束**:IP 白名单不能为空(面板一律拒绝空白名单);时间戳窗口以分钟计且允许 +60s 偏差;部分接口强制要求会话身份。`doctor` 会指名道姓地报出是哪一条。
9. `api` 响应默认脱敏。需要原值时不要绕过脱敏机制,而是让用户自己决定是否展示。
10. **写操作前先给计划**。`container upgrade` 用 `--dry-run`;其他写操作先说明将改动什么、影响范围、如何回退,再执行。生产环境的写操作要先取得用户确认。
