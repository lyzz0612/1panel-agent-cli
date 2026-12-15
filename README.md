<a id="readme-top"></a>

<!-- PROJECT SHIELDS -->

<div align="center">

<h3 align="center">1panel-agent-cli</h3>

  <p align="center">
    1Panel v2 面板管理 Skill + CLI —— 面向 agent 的无状态运维工具
    <br />
    <em>前身 <code>tech-1panel-cli</code>，最初版本 fork 自 <a href="https://github.com/lu9944/tech-1panel-cli">lu9944/tech-1panel-cli</a></em>
    <br />
    <em>后经重构，已与原项目基本无关，故断开了 fork 关联；v0.6.0 起更名为 <code>1panel-agent-cli</code></em>
    <br />
    <a href="commands.md"><strong>命令速查表 »</strong></a>
    <br />
    <br />
    <a href="https://github.com/lyzz0612/1panel-agent-cli/issues">提交问题</a>
    ·
    <a href="SKILL.md">Skill 主体</a>
    ·
    <a href="references/compatibility-dev-v2.md">兼容性审计</a>
  </p>

[![Release][release-shield]][release-url]
[![Version][version-shield]][release-url]
[![Rust][rust-shield]][rust-url]
[![Platform][platform-shield]][release-url]
[![License][license-shield]][license-url]

[![LINUX DO][linux-do-shield]][linux-do-url]

<sub>本项目积极参与并认可 <a href="https://linux.do">LINUX DO</a> 社区。</sub>
<br />
<sub>1panel-agent-cli is proud to be part of the <a href="https://linux.do">LINUX DO</a> community.</sub>

</div>

<!-- TABLE OF CONTENTS -->
<details>
  <summary>目录</summary>
  <ol>
    <li>
      <a href="#关于本项目">关于本项目</a>
      <ul>
        <li><a href="#设计取向">设计取向</a></li>
        <li><a href="#技术栈">技术栈</a></li>
      </ul>
    </li>
    <li><a href="#当前状态">当前状态</a></li>
    <li><a href="#快速开始">快速开始</a>
      <ul>
        <li><a href="#前置要求">前置要求</a></li>
        <li><a href="#安装">安装</a></li>
        <li><a href="#使用">使用</a></li>
      </ul>
    </li>
    <li><a href="#api-key-的三条硬约束必读">API Key 的三条硬约束（必读）</a></li>
    <li><a href="#配置说明env">配置说明（.env）</a></li>
    <li><a href="#安全说明">安全说明</a></li>
    <li><a href="#仓库结构">仓库结构</a></li>
    <li><a href="#文档">文档</a></li>
    <li><a href="#已知限制">已知限制</a></li>
    <li><a href="#参与贡献">参与贡献</a></li>
    <li><a href="#许可">许可</a></li>
    <li><a href="#联系">联系</a></li>
    <li><a href="#致谢">致谢</a></li>
  </ol>
</details>

<!-- ABOUT THE PROJECT -->

## 关于本项目

`1panel-agent-cli` 是 1Panel v2 面板的命令行客户端 + 配套 Agent Skill。名字里的 **agent** 指目标使用者：它被设计成让 agent 调用，而不是给人手工敲。

通过它管理 [1Panel](https://1panel.cn) v2 面板，所有操作均通过面板官方 API 完成，效果与面板管理页面一致。

它同时提供两种形态：

- **Agent Skill**：符合 [Agent Skills](https://opencode.ai/docs/skills/) 标准的 `SKILL.md`，可直接用于 Claude Code 等工具，让 AI 通过 CLI 安全地完成面板运维。
- **Rust CLI**：`1panel-agent-cli` 可执行文件，纯 Rust 实现，单文件无运行时依赖。

当前验证基线为 **1Panel dev-v2**，同时兼容 v2.2.5 及更早稳定版的部分接口。详细审计见 [`references/compatibility-dev-v2.md`](references/compatibility-dev-v2.md)。

### 设计取向

这一版把工具从「人用的命令行」改成「agent 用的工具」，三条硬约束：

1. **无状态凭据** —— 只用 API Key。agent 不需要密码、不需要过 MFA、不会因为会话过期而失效。
2. **没有裸 shell 逃生门** —— 不提供交互式终端，也不提供「在面板本机执行任意命令」的接口。写操作一律走面板结构化 API（进面板操作日志、可分类、可审批）。文件读写与面板「文件」页面等价、不设路径白名单；每次 `files write` 前面板会存一份原内容，删除进回收站，写坏了能回滚。
3. **长任务可判定** —— 面板写操作多为异步任务，`task wait` 把「已提交」变成明确的成功/失败。

### 技术栈

- **语言**：Rust 2021（`clap` 解析、`reqwest` + `rustls` 收发、`serde` / `serde_json`）
- **凭据**：API Key（现算签名头，无会话），由 `init` / `config` 写入 profile
- **Skill 分发**：`SKILL.md` 随二进制编译内嵌，`skill install` 装出的文档与 CLI 版本一致；不复制二进制，只把当前 CLI 路径写进 skill
- **发布**：推 tag 触发 GitHub Actions，构建 Linux x86_64 / aarch64（musl 静态）、Windows x86_64、macOS（Intel / Apple Silicon），发布到 Releases 与 npm（`@lyzz0612/1panel-agent-cli`），资产契约见 [docs/release-assets.md](docs/release-assets.md)

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- STATUS -->

## 当前状态

版本 **v2.1.2**，已具备日常面板运维的完整命令面（配置、容器、任务、观测与日志、计划任务、应用商店、数据库、Redis、网站、防火墙、API 兜底、Skill 自装）。

v0.6.0 是**破坏性改名**版本：工具与仓库名由 `1panel-cli` 改为 `1panel-agent-cli`（仓库早期标题为 `tech-1panel-cli`）。GitHub 上旧仓库名会 301 重定向到新名，克隆地址与 Issues 链接一律以 `1panel-agent-cli` 为准。

| 项目 | 旧 | 新 |
|---|---|---|
| 二进制 / 包名 | `1panel-cli` / `panel_cli` | `1panel-agent-cli` / `panel_agent_cli` |
| Skill 名与安装目录 | `1panel-cli` | `1panel-agent-cli` |
| 凭据目录 | `~/.config/1panel-cli` | `~/.config/1panel-agent-cli` |
| Release 资产 | `1panel-skill*.zip` | `1panel-agent-cli-<target>.tar.gz` |
| 调试开关 | `PANEL_CLI_DEBUG` | `PANEL_AGENT_CLI_DEBUG` |

旧凭据目录**不会自动迁移**：升级后需重新 `skill install`，并用 `init` 重建配置。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- GETTING STARTED -->

## 快速开始

### 前置要求

- 一台可访问的 1Panel v2 面板（验证基线为 dev-v2；v2.2.5 及更早版本仅部分接口兼容）
- 面板侧有一个 API Key（可在「设置 → API 接口」创建，或用 CLI 的 `key create`）
- 无需在目标机装 Rust：Release 产物是单文件可执行程序

### 安装

#### 方式一：安装脚本（Linux / macOS）

```sh
curl -fsSL https://github.com/lyzz0612/1panel-agent-cli/releases/latest/download/install.sh | sh
```

装到 `~/.local/bin`，下载后按 `SHA256SUMS` 校验；重跑即升级。`PANEL_VERSION=2.1.2` 指定版本，`PANEL_INSTALL_DIR=/usr/local/bin` 改安装目录。Linux 产物是 musl 静态链接，Debian / Ubuntu / CentOS / Alpine 通用。

#### 方式二：mise（任意平台）

```sh
mise use -g github:lyzz0612/1panel-agent-cli          # 最新
mise use -g github:lyzz0612/1panel-agent-cli@2.1.2    # 固定版本
```

#### 方式三：npm（任意平台，含 Windows）

```sh
npm i -g @lyzz0612/1panel-agent-cli
# 或不安装直接运行
npx @lyzz0612/1panel-agent-cli doctor
```

npm 按平台只装对应的二进制包，无安装脚本，pnpm 无需配置构建白名单。

#### 手动下载

[Releases](https://github.com/lyzz0612/1panel-agent-cli/releases) 里每个平台一个 `1panel-agent-cli-<target>.tar.gz`，解压即是单个可执行文件：

| 文件 | 平台 |
|---|---|
| `1panel-agent-cli-x86_64-unknown-linux-musl.tar.gz` | Linux x86_64 |
| `1panel-agent-cli-aarch64-unknown-linux-musl.tar.gz` | Linux aarch64 |
| `1panel-agent-cli-x86_64-pc-windows-gnu.tar.gz` | Windows x86_64 |
| `1panel-agent-cli-aarch64-apple-darwin.tar.gz` | macOS Apple Silicon |
| `1panel-agent-cli-x86_64-apple-darwin.tar.gz` | macOS Intel |

#### 源码构建

```sh
git clone https://github.com/lyzz0612/1panel-agent-cli.git
cd 1panel-agent-cli/cli
cargo build --release --locked
# 产物: cli/target/release/1panel-agent-cli（Windows 为 1panel-agent-cli.exe）
```

#### 装到 agent（推荐用自带命令）

```sh
1panel-agent-cli skill install                        # 用户级，装到 ~/.agents/skills 与 ~/.claude/skills
1panel-agent-cli skill install --target claude        # 只装 Claude Code
1panel-agent-cli skill install --project              # 装到当前目录（项目级）
1panel-agent-cli skill list                           # 查看已安装
```

Skill 文档随二进制编译，装出来与当前 CLI 版本一致，可反复执行（覆盖写入）。

`skill install` **不复制可执行文件**：它把当前 CLI 的绝对路径写进 `SKILL.md` 开头的「本机 CLI 路径」，agent 直接调用该路径。因此升级 CLI 后 skill 自动用上新版本，skill 目录也只有约 270 KB 文档（旧版本会在 `bin/` 里塞一份十几 MB 的二进制副本，安装时自动清理）。路径失效（切换 Node 版本、重装）时 `skill list` 会提示，重跑 `skill install` 即可；`SKILL.md` 同时约定回退到 `PATH`。

### 使用

API Key 模式的最小闭环：

```sh
# 1) 在面板「设置 → API 接口」创建 key（IP 白名单必填，详见下方说明）

# 2) 逐项配置本机：面板地址、API Key、Key ID、签名版本……
1panel-agent-cli init
#    非交互（agent / CI）：key 从 stdin 读，不进 shell 历史
echo "$PANEL_KEY" | 1panel-agent-cli init --url https://panel.example.com:41394 --key - --key-id <id>

# 3) 查看 / 修改配置，自检
1panel-agent-cli config show
1panel-agent-cli config set insecure true                # 改单项；不带子命令的 config 为交互式逐项修改
1panel-agent-cli doctor

# 4) 常用命令
1panel-agent-cli container updates                       # 谁有新版本
1panel-agent-cli container upgrade app --dry-run         # 先看计划
1panel-agent-cli container upgrade app --wait            # 提交并等待结果
```

已有一把 key 后，可用 `key create` 在面板上再建 key（如给另一台机器）。
命令面按域划分，完整参数见 [`commands.md`](commands.md)：

| 域 | 命令 | 说明 |
|---|---|---|
| 配置 | `init` / `config` / `config show/set/unset` | 逐项初始化、修改、查看本机配置 |
| 凭据 | `status` / `doctor` | 凭据检查；四项环境检查与可执行修复提示 |
| 凭据 | `key create/list/revoke` | 面板侧 API Key 管理 |
| 容器 | `container list/updates/check/upgrade` | 更新检测与 force 升级（语义同面板 UI） |
| 容器 | `container status/logs` | Docker 状态与资源上限；读容器日志 |
| 概览 | `dashboard`、`dashboard history` | 系统、负载、内存、磁盘、高占用进程；监控历史 |
| 日志 | `logs operation/login/tail` | 面板操作与登录日志；按类别读系统/网站日志 |
| 计划任务 | `cronjob list/records` | 计划任务列表与执行记录（只读） |
| 文件 | `files ls/tree/read/grep/download` | 列目录、读文本、按内容搜索、下载 |
| 文件 | `files write/upload/mkdir/mv/rm` | 写入（内容走 `--file`）、上传、建目录、改名、删除（进回收站） |
| 文件 | `files log/show/restore` | 面板文件历史：查看与回滚 |
| 编排 | `compose list/info/test/create/update/up/down/restart/stop` | Compose 编排；`update --file` 用本地 yaml 覆盖并重建 |
| 任务 | `task wait/list` | 长任务阻塞到终态或查看历史 |
| 应用商店 | `apps list/install/info/config/password/tags` | 含数据库与 Redis 连接信息 |
| 数据库 | `db list/create/delete/users/user/passwd` | MySQL / MariaDB 数据库与用户 |
| Redis | `redis list/info/config/passwd` | 实例状态、配置、密码 |
| 网站 | `web list/create/config/https/ssl/upload/extract` | nginx 配置读写（保存后自动 reload） |
| 防火墙 | `firewall ...`、`firewall docker ...` | 新旧接口自动适配 + Docker 端口守护 |
| API | `api list/describe/get/post/put/delete` | 766 条源码路由目录，响应默认脱敏；请求体可用 `--body-file` |
| Skill | `skill install/list/uninstall` | 把自带 skill 装到 agent 目录（记录 CLI 路径，不复制二进制） |

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- API KEY CONSTRAINTS -->

## API Key 的三条硬约束（必读）

1. **IP 白名单不能为空**。面板对空白名单的 key 一律拒绝。这是面板侧策略，CLI 不探测、不自动改写；`key create` 因此强制要求显式传 `--ip-whitelist`。
2. **时间戳窗口**。key 的「API 密钥有效期」以分钟计，`0` 表示不校验；允许 +60s 时钟偏差。本机时钟偏差过大或该值过小都会报 `ErrApiConfigKeyTimeInvalid`。
3. **不是所有接口都接受 key**。面板对少数接口强制要求登录会话（如取回 key 明文）。本工具只用 API Key，这类接口无法调用，请在面板网页上操作。

`doctor` 会把这些错误码翻成可直接照做的提示。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- CONFIG -->

## 配置说明

配置项由 `init` / `config` 写入 profile 文件，每项也可用环境变量覆盖：

| 项 | 环境变量 | 必填 | 说明 |
|---|---|---|---|
| `url` | `PANEL_URL` | 是 | 面板地址；带安全入口路径会自动去掉 |
| `key` | `PANEL_API_KEY` | 是 | API Key 明文 |
| `key-id` | `PANEL_KEY_ID` | 否 | key 的 id，建议填写 |
| `sign` | `PANEL_KEY_SIGN` | 否 | 签名版本 `auto`（默认）/ `md5` / `hmac-sha256` |
| `insecure` | `PANEL_INSECURE` | 否 | 面板为 HTTPS 且自签名时设 `true` |
| `node` | `PANEL_NODE` / `--node` | 否 | 多节点目标节点，默认 `local` |
| `language` | `PANEL_LANGUAGE` | 否 | 请求语言，默认 `zh` |

优先级：环境变量 > profile 文件 > 默认值，`config show` 会标出每项的来源。CLI 启动时依次从当前目录、可执行文件所在目录加载 `.env`（也可 `--env <path>` 指定），其中的变量按环境变量处理。用 `--profile <name>` 保存多套配置。

v1.0.0 由 `key use` 写入的 profile 会自动识别；只有 `login` 会话的旧 profile 需 `init --force` 重建。

配置文件位置：Unix 为 `~/.config/1panel-agent-cli/<profile>.json`，Windows 为 `%USERPROFILE%\.config\1panel-agent-cli\<profile>.json`，以 `config show` 打印的路径为准。

从 2.0.x 升级：2.0.x 在 Windows 上把配置放在 `%APPDATA%\1panel-agent-cli\`。2.1.0 首次执行任意命令时会自动迁移到新目录，旧文件保留为 `<profile>.json.legacy`。如需降级回 2.0.x，把 `.legacy` 改回 `<profile>.json` 即可。
<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- SECURITY -->

## 安全说明

- `.env` 可能包含 API Key 明文，**请勿提交到版本库**。
- `init` / `config` 会把 key 明文写入配置目录的 `<profile>.json`。Unix 下权限收紧为 0600；**Windows 下没有等价的权限收紧**，文件沿用用户目录的默认 ACL。交互输入 key 时不回显，非交互可用 `--key -` 从 stdin 传入，避免进入 shell 历史。
- `api` 命令的响应默认脱敏：命中 `password` / `apikey` / `token` / `secret` / 私钥等字段输出为 `***REDACTED***`。
- `container upgrade` 会在配置目录的 `upgrade-history.jsonl` 记录升级前的镜像引用，便于事后追查。
- 不发送 CSRF 头 —— 面板在 `API_AUTH=true` 时已豁免 CSRF 校验。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- REPO STRUCTURE -->

## 仓库结构

```
1panel-agent-cli/
├── SKILL.md               # 技能主体（触发条件、环境检查、命令速查、关键约定）
├── commands.md            # 完整命令速查表
├── .env.example           # 配置模板
├── references/            # dev-v2 API 清单与兼容性审计
│   ├── api-dev-v2.json
│   └── compatibility-dev-v2.md
├── scripts/               # API 清单生成器
├── cli/                   # 1panel-agent-cli Rust 源码
│   ├── src/
│   ├── Cargo.toml
│   └── README.md
├── install.sh             # curl | sh 安装脚本（随 Release 发布）
├── npm/                   # npm 主包 launcher 与 6 个包的生成脚本
│   ├── cli.js
│   ├── platforms.json
│   └── build.mjs
├── docs/
│   └── release-assets.md  # 发布资产与分发契约
└── .github/workflows/
    └── release.yml        # 推 tag → 多平台构建 → Releases → npm
```

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- DOCS -->

## 文档

| 文档 | 内容 |
|---|---|
| [`SKILL.md`](SKILL.md) | Skill 主体：触发条件、配置与环境检查、操作流程、关键约定 |
| [`commands.md`](commands.md) | 全部命令与参数、示例 |
| [`references/compatibility-dev-v2.md`](references/compatibility-dev-v2.md) | dev-v2 兼容性审计与改名对照表 |
| [`references/api-dev-v2.json`](references/api-dev-v2.json) | 面板源码路由清单（`api list/describe` 的数据源） |
| [`cli/README.md`](cli/README.md) | CLI 自身的构建、凭据与行为约定（退出码、超时、脱敏） |

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- LIMITATIONS -->

## 已知限制

- **不提供任意命令执行**。没有 `exec`，也没有交互式终端：所有能力走面板结构化 API。
- **文件写入没有路径白名单**。能写的范围与面板「文件」页面一致（面板自身拒绝的路径除外），写系统目录与在面板网页上操作等价。可回滚的前提是面板开启了「文件历史」与「回收站」：关闭文件历史时 `files write` 不留旧版本；关闭回收站时 `files rm` 默认拒绝执行，需 `--force`。
- **取回 API Key 明文需要会话**。面板仅允许会话身份调用该接口，纯 key 模式下不可用。
- **`latest` 漂移与 tag 变更要区分**。`forcePull` 能拉到新内容，但如果 compose 文件里写死了 tag，升级后下次 `compose up` 会拉回去，需要同时改 compose 文件。
- **Windows 上配置文件没有 0600 等价保护**。key 明文文件沿用用户目录的默认 ACL；从 2.0.x 迁移后旧目录留下的 `.legacy` 也是明文副本，确认无误后可手动删除。
- **部分能力依赖新版面板**。更新检测、多 key 管理、统一防火墙与 Docker 端口守护要求 dev-v2 / v2.3+，旧版会明确报错。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- CONTRIBUTING -->

## 参与贡献

1. Fork 本仓库
2. 新建分支（`git checkout -b feat/xxx`）
3. 提交改动（`git commit -m "feat: ..."`）
4. 推送分支（`git push origin feat/xxx`）
5. 发起 Pull Request

改动命令面时请同步更新 [`commands.md`](commands.md) 与 [`SKILL.md`](SKILL.md)，并重新生成 `references/api-dev-v2.json`（`scripts/generate_api_catalog.py`）。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- LICENSE -->

## 许可

MIT。

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- CONTACT -->

## 联系

- Issues：<https://github.com/lyzz0612/1panel-agent-cli/issues>
- 仓库：<https://github.com/lyzz0612/1panel-agent-cli>

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- ACKNOWLEDGMENTS -->

## 致谢

- [1Panel](https://1panel.cn) —— 面板本体与官方 API
- [lu9944/tech-1panel-cli](https://github.com/lu9944/tech-1panel-cli) —— 最初版本的来源（重构后已与原项目断开关联）
- [othneildrew/Best-README-Template](https://github.com/othneildrew/Best-README-Template) —— README 结构基准

<p align="right">(<a href="#readme-top">返回顶部</a>)</p>

<!-- MARKDOWN LINKS & IMAGES -->
<!-- https://www.markdownguide.org/basic-syntax/#reference-style-links -->

[release-shield]: https://img.shields.io/github/actions/workflow/status/lyzz0612/1panel-agent-cli/release.yml?label=release
[release-url]: https://github.com/lyzz0612/1panel-agent-cli/releases
[version-shield]: https://img.shields.io/badge/version-2.1.2-blue
[rust-shield]: https://img.shields.io/badge/Rust-2021-orange?logo=rust
[rust-url]: https://www.rust-lang.org
[platform-shield]: https://img.shields.io/badge/platform-linux%20%7C%20macOS%20%7C%20Windows-lightgrey
[license-shield]: https://img.shields.io/badge/license-MIT-green
[license-url]: https://opensource.org/licenses/MIT
[linux-do-shield]: https://img.shields.io/badge/LINUX%20DO-Community-1f425f?style=for-the-badge&logo=discourse&logoColor=white
[linux-do-url]: https://linux.do
