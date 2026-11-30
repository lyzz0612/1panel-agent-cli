# 发布资产与分发契约

本文描述「发什么、叫什么、谁消费、怎么验收」。实现见 [`.github/workflows/release.yml`](../.github/workflows/release.yml)、[`install.sh`](../install.sh)、[`npm/`](../npm/)。

## 0. 速览

推 tag `vX.Y.Z` → 一条流水线产出一份 GitHub Release，三种安装方式都消费它：

| 方式 | 用户命令 | 额外发布动作 |
|---|---|---|
| 安装脚本 | `curl -fsSL https://github.com/lyzz0612/1panel-agent-cli/releases/latest/download/install.sh \| sh` | 无 |
| mise | `mise use -g github:lyzz0612/1panel-agent-cli` | 无 |
| npm | `npm i -g @lyzz0612/1panel-agent-cli` / `npx @lyzz0612/1panel-agent-cli` | 6 次 `npm publish`（trusted publishing，无 token） |

不做：Homebrew / Scoop / crates.io / apt / winget。不再发布 `1panel-agent-skill*.zip`：`SKILL.md` 等已编进二进制，`skill install` 直接落盘。

## 1. Release 资产

```
1panel-agent-cli-x86_64-unknown-linux-musl.tar.gz     Linux x86_64(静态)
1panel-agent-cli-aarch64-unknown-linux-musl.tar.gz    Linux aarch64(静态)
1panel-agent-cli-x86_64-apple-darwin.tar.gz           macOS Intel
1panel-agent-cli-aarch64-apple-darwin.tar.gz          macOS Apple Silicon
1panel-agent-cli-x86_64-pc-windows-gnu.tar.gz         Windows x86_64
install.sh
SHA256SUMS                                            以上 6 个文件的 sha256sum 输出
```

- 命名：`<仓库名>-<Rust target triple>.tar.gz`。mise 的 `github:` 后端按资产名里的 OS / 架构 / libc 关键词打分选包，triple 是它认得的词表；`macos-intel` 这类自造词它分不出。
- 一律 tar.gz（含 Windows），打包逻辑只有一个分支。
- **扁平布局**：归档根就是可执行文件（`1panel-agent-cli` 或 `1panel-agent-cli.exe`），没有外层目录。mise 规则「安装目录直接含可执行文件」直接命中；cargo-binstall 将来接入也无需 `bin-dir` 覆盖。

## 2. Linux 用 musl 静态链接

原先在 Ubuntu 24.04 runner 上编 `*-linux-gnu`，glibc 底线 2.39，Debian 12（2.36）、Ubuntu 22.04（2.35）、CentOS 7（2.17）都会报 `GLIBC_2.39 not found`，Alpine 没有 glibc。

改为 `x86_64-unknown-linux-musl` / `aarch64-unknown-linux-musl`：libc 静态编进二进制，运行只依赖内核。依赖全走 `rustls`（`ring` 的 C 部分用 `musl-gcc` 编），没有 OpenSSL。

- 构建：`apt install musl-tools`，设 `CC_<target>=musl-gcc`；aarch64 在 `ubuntu-24.04-arm` 原生编译。
- 守门：build job 用 `ldd` 检查，出现动态依赖即失败；非交叉编译的目标顺带跑一次 `--version`。
- 副作用：musl 自带 DNS 解析器，不读 NSS 配置（`/etc/nsswitch.conf`、LDAP）。连公网面板域名不受影响。

## 3. install.sh

| 项 | 行为 |
|---|---|
| 版本 | 默认 `releases/latest/download/`（GitHub 重定向，不耗 API 额度）；`PANEL_VERSION=0.6.0` 走 `/download/v0.6.0/` |
| 平台 | `uname -s` / `uname -m` → 四个 triple；Windows 提示改用 npm / mise |
| 校验 | 下载 `SHA256SUMS`，`sha256sum`（macOS 回落 `shasum -a 256`）比对，不符即失败 |
| 目录 | `PANEL_INSTALL_DIR`，默认 `~/.local/bin`，不用 sudo |
| 升级 | 重跑即覆盖；先写临时文件再 `mv`，覆盖运行中的旧版本也安全 |

## 4. mise

```sh
mise use -g github:lyzz0612/1panel-agent-cli
mise use -g github:lyzz0612/1panel-agent-cli@0.6.0
```

- `ubi:` 后端已在 mise 2026.11.14 之后移除，必须用 `github:`。
- tag `v0.6.0` → mise 版本 `0.6.0`；tag 必须是 semver。
- 有 `SHA256SUMS` 时 mise 自动校验。

## 5. npm

### 5.1 六个包

| 包名 | `os` | `cpu` | 内容 |
|---|---|---|---|
| `@lyzz0612/1panel-agent-cli` | — | — | `cli.js` launcher + `platforms.json`，`optionalDependencies` 指向下面 5 个 |
| `@lyzz0612/1panel-agent-cli-linux-x64-musl` | linux | x64 | `bin/1panel-agent-cli` |
| `@lyzz0612/1panel-agent-cli-linux-arm64-musl` | linux | arm64 | `bin/1panel-agent-cli` |
| `@lyzz0612/1panel-agent-cli-darwin-arm64` | darwin | arm64 | `bin/1panel-agent-cli` |
| `@lyzz0612/1panel-agent-cli-darwin-x64` | darwin | x64 | `bin/1panel-agent-cli` |
| `@lyzz0612/1panel-agent-cli-win32-x64` | win32 | x64 | `bin/1panel-agent-cli.exe` |

这是 rspack / biome / turbo / rollup 的做法：包管理器按 `os`/`cpu` 只装匹配的平台包，无安装脚本，离线镜像可用，pnpm 无需 `onlyBuiltDependencies`。

平台清单只有一份 [`npm/platforms.json`](../npm/platforms.json)；[`npm/build.mjs`](../npm/build.mjs) 由它和 tag 版本生成 6 个 `package.json`，不手维护。

### 5.2 平台包不写 `libc`

Linux 只发 musl 静态二进制，glibc 宿主同样能跑。写 `libc: ["musl"]` 会让 glibc 机器跳过这个 optionalDependency，主包装上了却找不到二进制。esbuild（Go 静态二进制）同样不写；swc / rspack 写是因为它们 gnu、musl 两套都发。

### 5.3 launcher

`cli.js` 按 `process.platform-process.arch` 在 `platforms.json` 查包名，`require.resolve` 找到平台包里的二进制后 `spawn`：

- stdio 全继承（进度输出不丢）；
- 退出码原样返回，子进程被信号杀死时父进程以同一信号退出；
- SIGTERM / SIGHUP 转发给子进程（容器 stop、CI 取消）；Ctrl-C 由终端直接送达子进程，父进程不抢先退出；
- 平台不支持或平台包缺失（`--omit=optional`）时给出可照做的提示，不抛 `MODULE_NOT_FOUND`。

### 5.4 发布顺序与幂等

`build.mjs` 写出 `publish-order.txt`：5 个平台包在前，主包最后。反序会出现「装得上、跑不起来」。

同一版本号 publish 后不可重发，因此每个包发布前 `npm view <包>@<版本>` 判断，已存在就跳过，整个 job 可以安全重跑。

参数：`--access public`（scoped 包默认 private）、`--provenance`（公开仓库生成构建证明，复用 `id-token: write`）。带 `-` 的预发布版本用 dist-tag `next`，不覆盖 `latest`。

### 5.5 认证：npm trusted publishing（无 token）

npm job 不持有任何 npm token。6 个包在 npmjs.com 上都配置了 trusted publisher：GitHub Actions，仓库 `lyzz0612/1panel-agent-cli`，workflow `release.yml`，允许 `npm publish`。npm CLI（≥ 11.5.1）检测到 `id-token: write` 后，用 job 的 OIDC 令牌换取短期发布凭据，并自动生成 provenance。

为什么不用 token：最初从 Secret Gate 取 `npm/access_token`（`NPM_ACCESS_TOKEN`），首跑时 npm 返回 `EOTP`，并提示「绕过 2FA 的 token 正在被限制直接发包」。新建的写权限 granular token 最长 90 天有效，需要定期轮换。

要点：

- trusted publisher 只能配在已存在的包上，所以 0.6.0 由本地登录账号手工首发，随后用 `npm trust github <包> --file release.yml --repo lyzz0612/1panel-agent-cli --allow-publish` 逐个配置；
- 新增平台包时，同样要先手工发一次、再配 trust；
- workflow 文件名改了，6 个包的 trust 都要重配；
- `package.json` 的 `repository.url` 必须与 GitHub 仓库完全一致（`build.mjs` 已写入）。

## 6. 版本与触发

```
改 cli/Cargo.toml 的 version → 提交推送 → git tag vX.Y.Z → git push origin vX.Y.Z
```

| 环节 | 来源 |
|---|---|
| 二进制 `--version` | `cli/Cargo.toml` |
| Release / 资产 / mise 版本 | git tag |
| 6 个 npm 包的 version | tag 去掉 `v` |

`guard` job 断言 tag 与 `Cargo.toml` 一致，不一致即失败：版本已编进二进制，事后无法追认。没有 `workflow_dispatch`，不存在第二个版本来源。

## 7. 流水线

```
guard ──▶ build ×5 ──▶ release ──▶ npm
```

| job | 权限 | 内容 |
|---|---|---|
| guard | read | tag 是 semver 且等于 Cargo.toml 版本 |
| build ×5 | read | 编译、静态链接检查、上传裸二进制 artifact |
| release | contents: write | 扁平 tar.gz + install.sh + SHA256SUMS → GitHub Release |
| npm | id-token: write | 生成 6 个包 → trusted publishing 发布：平台包 → 主包 |

失败恢复：npm publish 之前的任何失败，删 tag 重推即可；npm 一旦发出，该版本号就用掉了，修复只能发下一个版本。

## 8. 验收

| # | 命令 | 否证什么 |
|---|---|---|
| ① | Debian 12 容器：`curl -fsSL .../latest/download/install.sh \| sh && ~/.local/bin/1panel-agent-cli --version` | glibc 版本问题已消除；install.sh 校验链路正确 |
| ② | Alpine 容器：`mise use -g github:lyzz0612/1panel-agent-cli && mise exec -- 1panel-agent-cli --version` | 静态链接成立；mise 能按资产名选中 |
| ③ | 任意有 Node 的机器：`npx @lyzz0612/1panel-agent-cli --version` | 平台包被正确选装；launcher 能启动 |

## 9. 待首跑确认

| 项 | 如何确认 |
|---|---|
| aarch64 musl 原生编译、`ldd` 检查通过 | build job |
| trusted publishing 链路 | 0.6.0 手工首发并配 trust 后，下一个 tag 的 npm job |
