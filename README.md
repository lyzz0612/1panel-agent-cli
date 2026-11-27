# 1panel-agent-cli v0.6.0 — 1Panel v2 面板管理 Skill + CLI

通过命令行工具 `1panel-agent-cli` 管理 [1Panel](https://1panel.cn) 面板。所有操作均通过面板官方 API 完成,效果与面板管理页面一致。

当前验证基线为 **1Panel dev-v2**,同时兼容 v2.2.5 及更早稳定版的部分接口。详细审计见 [`references/compatibility-dev-v2.md`](references/compatibility-dev-v2.md)。

项目同时提供:

- **Agent Skill**:符合 [Agent Skills](https://opencode.ai/docs/skills/) 标准的 `SKILL.md`,可直接用于 Claude Code 等工具,让 AI 通过 CLI 安全地完成面板运维。
- **Rust CLI**:`1panel-agent-cli` 可执行文件,纯 Rust 实现,单文件无运行时依赖。
- **自动发布**:GitHub Actions 构建 Linux x86_64 / aarch64、Windows x86_64、macOS(Intel / Apple Silicon)二进制,打包为 `1panel-agent-skill*.zip` 发布到 Releases。

## 设计取向

这一版把工具从「人用的命令行」改成「agent 用的工具」,三条硬约束:

1. **无状态凭据优先** —— API Key 为主,账号会话兜底。agent 不需要密码、不需要过 MFA、不会因为会话过期而失效。
2. **没有裸 shell 逃生门** —— 不提供「在面板本机执行任意命令」的接口。写操作一律走面板结构化 API(有审计、可分类、可审批);面板 API 覆盖不到的事情不做,而不是留个洞。
3. **长任务可判定** —— 面板写操作多为异步任务,`task wait` 把「已提交」变成明确的成功/失败。

## 功能

- **凭据**
  - `key use` / `key create` / `key list` / `key reveal` / `key revoke` —— API Key 的本地接入与面板侧管理
  - `login` / `status` / `info` / `logout` —— 账号密码会话(备选路径)
  - `doctor` —— 七项环境检查,含 API Key 自检与鉴权错误的可执行提示
- **容器 `container`**
  - `updates` / `check` —— 谁有新版本(面板已算好 `hasUpdate` / `latestVersion`)
  - `upgrade` —— force 升级,语义与面板 UI「容器 → 升级」完全一致(`forcePull` + 任务轮询)
- **任务 `task`** —— `wait` 阻塞到终态,`list` 查看历史
- **应用商店 `apps`** —— 列表/安装/详情(含数据库与 Redis 连接信息)/改配置/改 root 密码
- **数据库 `db`** —— MySQL/MariaDB 数据库与用户增删改查、root 密码
- **Redis `redis`** —— 实例状态、配置读写、密码
- **网站 `web`** —— 网站列表、nginx 配置读写(保存后自动 reload)、HTTPS/SSL、文件上传与解压
- **防火墙 `firewall`** —— 自动适配新版统一规则接口与 v2.2.5 旧接口,含 Docker 端口守护
- **API `api`** —— 700+ 条源码路由目录,可 list/describe 并调用任意接口;响应默认脱敏
- **Skill `skill`** —— `install` / `list` / `uninstall`,把自带 skill 装到 `~/.agents/skills` 与 `~/.claude/skills`

## 安装

### 方式一:从 Releases 下载(推荐)

打开 [Releases](https://github.com/lyzz0612/1panel-agent-cli/releases),按平台下载:

| 文件 | 平台 |
|---|---|
| `1panel-agent-skill.zip` | Linux x86_64 |
| `1panel-agent-skill-aarch64.zip` | Linux aarch64 |
| `1panel-agent-skill-windows.zip` | Windows x86_64 |
| `1panel-agent-skill-macos.zip` | macOS Apple Silicon (aarch64) |
| `1panel-agent-skill-macos-intel.zip` | macOS Intel (x86_64) |

解压后结构:

```
1panel-agent-skill/
├── SKILL.md
├── commands.md
├── README.md
├── .env.example
├── references/
│   ├── compatibility-dev-v2.md
│   └── api-dev-v2.json
└── bin/
    ├── 1panel-agent-cli        # Windows 为 1panel-agent-cli.exe
    └── .env.example
```

### 方式二:源码构建

```sh
git clone https://github.com/lyzz0612/1panel-agent-cli.git
cd 1panel-agent-cli/cli
cargo build --release --locked
# 产物: cli/target/release/1panel-agent-cli(Windows 为 1panel-agent-cli.exe)
```

### 装到 agent(推荐用自带命令)

```sh
1panel-agent-cli skill install                        # 用户级,装到 ~/.agents/skills 与 ~/.claude/skills
1panel-agent-cli skill install --target claude        # 只装 Claude Code
1panel-agent-cli skill install --project              # 装到当前目录(项目级)
1panel-agent-cli skill list                           # 查看已安装
```

Skill 内容随二进制编译,`skill install` 装出来的版本必然与当前 CLI 版本一致,可反复执行(覆盖写入)。

## 快速开始(API Key 模式)

```sh
# 1) 在面板「设置 → API 接口」创建 key,或直接用 CLI 创建(需已有会话或 key)
1panel-agent-cli login                                   # 先用账号登录一次
1panel-agent-cli key create --name agent \
  --ip-whitelist 203.0.113.7 --show-secret         # 白名单必填,详见下方说明

# 2) 把 key 接入本机
1panel-agent-cli key use --url https://panel.example.com:41394 \
  --key '<刚才的 secret>' --key-id <key 的 id>

# 3) 自检
1panel-agent-cli doctor

# 4) 常用命令
1panel-agent-cli container updates                       # 谁有新版本
1panel-agent-cli container upgrade app --dry-run         # 先看计划
1panel-agent-cli container upgrade app --wait            # 提交并等待结果
```

## API Key 的三条硬约束(必读)

1. **IP 白名单不能为空**。面板对空白名单的 key 一律拒绝。这是面板侧策略,CLI 不探测、不自动改写;`key create` 因此强制要求显式传 `--ip-whitelist`。
2. **时间戳窗口**。key 的「API 密钥有效期」以分钟计,`0` 表示不校验;允许 +60s 时钟偏差。本机时钟偏差过大或该值过小都会报 `ErrApiConfigKeyTimeInvalid`。
3. **不是所有接口都接受 key**。面板对部分接口强制要求登录会话(如取回 key 明文)。这些场景仍需 `login` 会话兜底 —— 所以是「key 为主、会话并存」,不是纯 key。

`doctor` 会把这些错误码翻成可直接照做的提示。

## 配置说明(.env)

| 变量 | 必填 | 说明 |
|---|---|---|
| `PANEL_URL` | 是 | 面板地址,可包含安全入口路径 |
| `PANEL_API_KEY` | 二选一 | API Key 明文;填了即进入 key 模式,不需要账号密码 |
| `PANEL_KEY_ID` | 否 | key 的 id,建议填写 |
| `PANEL_KEY_SIGN` | 否 | 签名版本 `auto`(默认)/ `md5` / `hmac-sha256` |
| `PANEL_USERNAME` / `PANEL_PASSWORD` | 二选一 | 账号密码模式(`login` 用) |
| `PANEL_ENTRANCE` | 否 | 安全入口(也可从 `PANEL_URL` 路径识别) |
| `PANEL_LANGUAGE` | 否 | 请求语言,默认 `zh` |
| `PANEL_NODE` | 否 | 多节点目标节点,默认 `local` |
| `PANEL_MFA_CODE` | 否 | 开启 MFA 时的动态验证码 |
| `PANEL_CAPTCHA` / `PANEL_CAPTCHA_ID` | 否 | 登录验证码答案与 ID |
| `PANEL_INSECURE` | 否 | 面板为 HTTPS 且自签名时设 `true` |

凭据查找顺序:`PANEL_API_KEY` 环境变量 → profile 文件里的 `auth` 块(`key use` 写入)→ profile 文件里的会话 cookie(`login` 写入)。

CLI 启动时依次从当前目录、可执行文件所在目录查找 `.env`,也可用 `--env <path>` 指定,或通过 `--profile <name>` 保存多套配置。

## 安全说明

- `.env` 可能包含面板密码或 API Key 明文,**请勿提交到版本库**。
- `key use` 会把 key 写入 `~/.config/1panel-agent-cli/<profile>.json`(权限 0600)。
- `api` 命令的响应默认脱敏:命中 `password` / `apikey` / `token` / `secret` / 私钥等字段输出为 `***REDACTED***`。
- `container upgrade` 会在 `~/.config/1panel-agent-cli/upgrade-history.jsonl` 记录升级前的镜像引用,便于事后追查。

## 仓库结构

```
1panel-agent-cli/
├── SKILL.md               # 技能主体(触发条件、环境检查、命令速查、关键约定)
├── commands.md            # 完整命令速查表
├── .env.example           # 配置模板
├── references/            # dev-v2 API 清单与兼容性审计
├── scripts/               # API 清单生成器
├── cli/                   # 1panel-agent-cli Rust 源码
│   ├── src/
│   ├── Cargo.toml
│   └── README.md
└── .github/workflows/
    └── release.yml        # 多平台构建 → 打包 → 发布 Releases
```

## License

MIT