# 1panel-agent-cli v2.1.1

`1panel-agent-cli` 是 1Panel v2 面板的命令行客户端,纯 Rust 实现、单文件无运行时依赖。
项目级功能与完整命令表见仓库根目录的 [`README.md`](../README.md) 与 [`commands.md`](../commands.md);本文只写 CLI 自身的构建、凭据与行为约定。

## 构建

```sh
cd cli
cargo build --release --locked
# 产物: target/release/1panel-agent-cli(Windows 为 1panel-agent-cli.exe)
```

## 凭据

只支持 API Key:每次请求现算签名头,没有会话过期问题。配置用 `init` / `config` 写入 profile 文件,也可用环境变量 `PANEL_URL` / `PANEL_API_KEY` 等覆盖(优先级:环境变量 > profile > 默认值,`config show` 可查看每项来源)。

v1.0.0 及更早由 `key use` 写入的 profile 文件会被自动识别;只有 `login` 会话的旧文件需要重新 `init --force`。
API Key 请求头(面板侧 `core/app/auth/api_auth.go`):

```
1Panel-Timestamp          当前 unix 秒
1Panel-Token              md5("1panel"+secret+ts) 或 HMAC-SHA256(secret, "1panel:"+ts)
1Panel-Key-ID             可选;给了面板可直达定位
1Panel-Signature-Version  可选;auto 时不发送,由面板自行判定
```

`sign` 配置项(或 `PANEL_KEY_SIGN`)可选 `auto`(默认)、`md5`、`hmac-sha256`。

不发送 CSRF 头 —— 面板在 `API_AUTH=true` 时已豁免 CSRF 校验。

## 行为约定

- **退出码**:成功 0;失败 1(clap 参数错误为 2)。`container upgrade --wait` 与 `task wait` 在任务失败时以非 0 退出,并打印面板返回的 `errorMsg`。
- **超时**:普通请求 30s;长耗时接口(容器升级、文件上传)用 600s,与面板前端的 10 分钟一致。这个区别很重要:全局 30s 会让一次真实的升级被误判为失败。
- **响应脱敏**:`api` 命令默认把 `password` / `apikey` / `token` / `secret` / PEM 私钥替换为 `***REDACTED***`。
- **不提供任意命令执行**。没有 `exec`,也不会有:所有能力走面板结构化 API。

## 本地文件

```
~/.config/1panel-agent-cli/<profile>.json      profile 配置(Unix 下 0600;含 API Key 明文)
~/.config/1panel-agent-cli/upgrade-history.jsonl   容器升级前镜像引用记录
```

Windows 上同样是主目录下的 `.config`:`%USERPROFILE%\.config\1panel-agent-cli\`,没有 0600 的等价权限收紧。主目录不可知时回退系统配置目录。

2.0.x 在 Windows 上用的是 `%APPDATA%\1panel-agent-cli\`。2.1.0 起每次启动先检查旧目录:新目录没有同名 profile 时把旧文件迁过来,旧文件改名为 `.legacy` 保留;新目录不可写时本次继续用旧目录并告警。提示一律写 stderr,不影响 stdout 的 JSON 输出。

## 常用

```sh
1panel-agent-cli init                           # 逐项配置面板地址与 API Key
1panel-agent-cli config show                    # 查看配置
1panel-agent-cli doctor                         # 四项环境检查
1panel-agent-cli container updates              # 谁有新版本
1panel-agent-cli container upgrade app --dry-run
1panel-agent-cli container upgrade app --wait
1panel-agent-cli task wait <id>
1panel-agent-cli skill install                  # 装到 ~/.agents/skills 与 ~/.claude/skills
1panel-agent-cli api get core/auth/current
```
