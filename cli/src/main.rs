use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

mod apikey;
mod apps;
mod catalog;
mod client;
mod commands;
mod config;
mod configcmd;
mod container;
mod cronjob;
mod dashboard;
mod db;
mod doctor;
mod files;
mod compose;
mod firewall;
mod keycmd;
mod logs;
mod output;
mod payload;
mod redis;
mod session;
mod skillcmd;
mod task;
mod web;

use commands::ApiMethod;

#[derive(Parser)]
#[command(
    name = "1panel-agent-cli",
    version,
    about = "用 API Key 调用 1Panel 面板的命令行工具",
    after_help = "示例:\n  init        逐项配置面板地址与 API Key\n  config show 查看当前配置\n  doctor      检查环境与凭据\n  api get core/auth/current  调用面板 API"
)]
struct Cli {
    /// .env 配置文件路径(默认查找当前目录与程序目录下的 .env)
    #[arg(short, long, global = true, value_name = "PATH")]
    env: Option<PathBuf>,

    /// profile 名称,可同时保存多个面板的配置
    #[arg(
        short,
        long,
        global = true,
        default_value = "default",
        value_name = "NAME"
    )]
    profile: String,

    /// 目标节点标识(多节点面板使用;覆盖 profile 的 node,也可设置 PANEL_NODE;init 时写入 profile)
    #[arg(long, global = true, value_name = "NODE")]
    node: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 初始化 profile:逐项配置面板地址、API Key 等(已提供参数的项不再询问)
    Init {
        /// 面板地址(可含安全入口路径,会自动去掉)
        #[arg(long)]
        url: Option<String>,
        /// API Key 明文;传 - 从 stdin 读取(推荐,避免进入 shell 历史)
        #[arg(long)]
        key: Option<String>,
        /// 面板 key ID
        #[arg(long)]
        key_id: Option<String>,
        /// 签名版本: auto / md5 / hmac-sha256
        #[arg(long)]
        sign: Option<String>,
        /// 信任自签名证书: true / false
        #[arg(long)]
        insecure: Option<bool>,
        /// 请求语言(默认 zh)
        #[arg(long)]
        language: Option<String>,
        /// profile 已存在时覆盖重建
        #[arg(long)]
        force: bool,
    },
    /// 修改或查看 profile 配置;不带子命令时交互式逐项修改
    Config {
        #[command(subcommand)]
        action: Option<ConfigAction>,
    },
    /// 检查当前凭据并显示面板版本
    Status,
    /// 使用已保存的凭据调用面板 API
    Api {
        #[command(subcommand)]
        action: ApiAction,
    },
    /// 应用商店操作
    Apps {
        #[command(subcommand)]
        action: AppsAction,
    },
    /// 网站(OpenResty/nginx)操作
    Web {
        #[command(subcommand)]
        action: WebAction,
    },
    /// 数据库操作(MySQL 数据库/用户管理)
    Db {
        #[command(subcommand)]
        action: DbAction,
    },
    /// Redis 实例操作
    Redis {
        #[command(subcommand)]
        action: RedisAction,
    },
    /// 防火墙操作
    Firewall {
        #[command(subcommand)]
        action: FirewallAction,
    },
    /// 检查配置、连通性与凭据(只报告问题,不改配置)
    #[command(alias = "check")]
    Doctor,
    /// 在面板上创建/列出/吊销 API Key
    Key {
        #[command(subcommand)]
        action: KeyAction,
    },
    /// 容器实例:更新检测与 force 升级
    Container {
        #[command(subcommand)]
        action: ContainerAction,
    },
    /// 主机与面板概览:系统、负载、内存、磁盘、高占用进程(只读)
    Dashboard {
        #[command(subcommand)]
        action: Option<DashboardAction>,
        /// IO 维度(磁盘名,默认 all)
        #[arg(long, default_value = "all")]
        io: String,
        /// 网络维度(网卡名,默认 all)
        #[arg(long, default_value = "all")]
        net: String,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 面板审计日志与按类别读日志行(只读)
    Logs {
        #[command(subcommand)]
        action: LogsAction,
    },
    /// 计划任务列表与执行记录(只读)
    Cronjob {
        #[command(subcommand)]
        action: CronjobAction,
    },
    /// 面板主机文件读写;写操作可经面板文件历史与回收站找回
    Files {
        #[command(subcommand)]
        action: FilesAction,
    },
    /// Docker Compose 编排:列表、详情、预检、创建、更新与启停
    Compose {
        #[command(subcommand)]
        action: ComposeAction,
    },
    /// 面板长任务:等待到终态或列出任务
    Task {
        #[command(subcommand)]
        action: TaskAction,
    },
    /// 把本工具的 Agent Skill 安装到 agent 目录(.agents / .claude)
    Skill {
        #[command(subcommand)]
        action: SkillAction,
    },
}

/// 列表类观测命令共用的分页参数
#[derive(clap::Args)]
struct PageArgs {
    /// 页码
    #[arg(long, default_value_t = 1)]
    page: i64,
    /// 每页条数
    #[arg(long, default_value_t = 50)]
    page_size: i64,
    /// 自动翻页取全部(最多 100 页)
    #[arg(long)]
    all: bool,
}

impl PageArgs {
    fn opts(&self) -> logs::PageOptions {
        logs::PageOptions {
            page: self.page,
            page_size: self.page_size,
            all: self.all,
        }
    }
}

#[derive(Subcommand)]
enum DashboardAction {
    /// 历史监控序列
    History {
        /// 时间范围:相对时长(1h / 24h)或 `开始/结束`(RFC3339 或相对时长)
        #[arg(long, default_value = "1h")]
        range: String,
        /// all / cpu / memory / load / io / network
        #[arg(long, default_value = "all")]
        param: String,
        /// IO 维度(磁盘名,默认 all)
        #[arg(long, default_value = "all")]
        io: String,
        /// 网络维度(网卡名,默认 all)
        #[arg(long, default_value = "all")]
        net: String,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum LogsAction {
    /// 面板操作日志(含 API Key 调用)
    Operation {
        /// 按状态过滤: success / failed
        #[arg(long, default_value = "")]
        status: String,
        /// 按模块过滤(如 files / containers / websites)
        #[arg(long, default_value = "")]
        source: String,
        #[command(flatten)]
        page: PageArgs,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 面板登录日志
    Login {
        /// 按状态过滤: success / failed
        #[arg(long, default_value = "")]
        status: String,
        /// 按来源 IP 过滤
        #[arg(long, default_value = "")]
        ip: String,
        #[command(flatten)]
        page: PageArgs,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 读日志尾部:system:<YYYY-MM-DD> 或 website:<域名>/<access.log|error.log>
    Tail {
        /// 日志目标
        target: String,
        /// 行数
        #[arg(long, short = 'n', default_value_t = 200)]
        lines: i64,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum CronjobAction {
    /// 列出计划任务
    List {
        /// 按名称过滤
        #[arg(long, default_value = "")]
        info: String,
        /// 排序字段: createdAt / name / status
        #[arg(long, default_value = "createdAt")]
        order_by: String,
        /// 排序方向: descending / ascending
        #[arg(long, default_value = "descending")]
        order: String,
        #[command(flatten)]
        page: PageArgs,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 计划任务的执行记录
    Records {
        /// 计划任务 ID(见 cronjob list)
        id: i64,
        /// 按状态过滤(Success / Failed / Waiting)
        #[arg(long, default_value = "")]
        status: String,
        /// 时间范围:相对时长(7d)或 `开始/结束`
        #[arg(long, default_value = "7d")]
        range: String,
        /// 附带最近一条记录的执行日志
        #[arg(long)]
        log: bool,
        #[command(flatten)]
        page: PageArgs,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum FilesAction {
    /// 列目录
    Ls {
        /// 远程目录(绝对路径)
        path: String,
        /// 显示隐藏项
        #[arg(long, short = 'a')]
        all: bool,
        /// 长格式:权限、属主、大小、修改时间
        #[arg(short = 'l')]
        long: bool,
        /// 页码
        #[arg(long, default_value_t = 1)]
        page: i64,
        /// 每页条数
        #[arg(long, default_value_t = 200)]
        page_size: i64,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 目录树(最多 2 层)
    Tree {
        /// 远程目录(绝对路径)
        path: String,
        /// 展开层数: 1 或 2
        #[arg(long, default_value_t = 2)]
        depth: u8,
        /// 附带一级子目录大小
        #[arg(long)]
        size: bool,
        /// 显示隐藏项
        #[arg(long, short = 'a')]
        all: bool,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 读文本文件(默认只显示开头若干行)
    Read {
        /// 远程文件(绝对路径)
        path: String,
        /// 行范围,如 10-40 或 100-(到末尾)
        #[arg(long, conflicts_with = "tail")]
        lines: Option<String>,
        /// 只看最后 N 行
        #[arg(long)]
        tail: Option<usize>,
        /// 不指定范围时显示的行数
        #[arg(long, short = 'n', default_value_t = 200)]
        head: usize,
        /// 全文保存到本地文件(按字节原样)
        #[arg(long, value_name = "LOCAL", conflicts_with_all = ["lines", "tail", "json"])]
        out: Option<PathBuf>,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 在目录里按内容搜索
    Grep {
        /// 要找的内容
        pattern: String,
        /// 搜索目录(绝对路径)
        dir: String,
        /// 包含子目录
        #[arg(short = 'r', long)]
        recursive: bool,
        /// 忽略大小写
        #[arg(short = 'i', long)]
        ignore_case: bool,
        /// 整词匹配
        #[arg(short = 'w', long)]
        word: bool,
        /// pattern 按正则处理
        #[arg(short = 'E', long)]
        regex: bool,
        /// 只搜这些扩展名(可重复,如 --ext yml --ext conf)
        #[arg(long = "ext")]
        extensions: Vec<String>,
        /// 最多扫描的目录项数(1-2000)
        #[arg(long, default_value_t = 500, value_parser = clap::value_parser!(i64).range(1..=2000))]
        max_files: i64,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 下载文件到本地
    Download {
        /// 远程文件(绝对路径)
        path: String,
        /// 本地文件或目录;省略时存到当前目录
        local: Option<PathBuf>,
    },
    /// 用本地文件内容覆盖远程文件(面板会记文件历史)
    Write {
        /// 远程文件(绝对路径)
        path: String,
        /// 内容来源:本地文件,或 - 表示 stdin
        #[arg(long, value_name = "LOCAL|-")]
        file: String,
        /// 目标不存在时新建
        #[arg(long)]
        create: bool,
    },
    /// 上传本地文件到远程目录(保留文件名,适合二进制与大文件)
    Upload {
        /// 本地文件
        local: PathBuf,
        /// 远程目录(绝对路径)
        remote_dir: String,
    },
    /// 创建目录(含父目录)
    Mkdir {
        /// 远程目录(绝对路径)
        path: String,
    },
    /// 移动或改名(目标已存在时拒绝)
    Mv {
        /// 源路径
        src: String,
        /// 目标路径(完整路径,含新名称)
        dst: String,
    },
    /// 删除(进面板回收站)
    Rm {
        /// 一个或多个远程路径
        #[arg(required = true)]
        paths: Vec<String>,
        /// 回收站关闭时仍执行(永久删除)
        #[arg(long)]
        force: bool,
    },
    /// 文件历史:带路径时列该文件的版本链,否则列最近记录
    Log {
        /// 远程文件(绝对路径)
        path: Option<String>,
        #[command(flatten)]
        page: PageArgs,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 查看某条历史记录的内容
    Show {
        /// 历史记录 ID(见 files log)
        id: u64,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 把文件恢复到某条历史记录的内容
    Restore {
        /// 历史记录 ID(见 files log)
        id: u64,
    },
}

#[derive(Subcommand)]
enum ComposeAction {
    /// 列出编排
    List {
        /// 按名称过滤
        #[arg(long, default_value = "")]
        name: String,
        /// 显示环境变量原值(默认脱敏)
        #[arg(long)]
        show_secret: bool,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 编排详情:文件、容器、端口、环境变量
    Info {
        /// 编排名
        name: String,
        /// 显示环境变量原值(默认脱敏)
        #[arg(long)]
        show_secret: bool,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 新建前预检:名称、yaml 语法与重名(不落盘)
    Test {
        /// yaml 来源:本地文件,或 - 表示 stdin
        #[arg(long, value_name = "LOCAL|-")]
        file: String,
        /// 编排名;省略时取 yaml 顶层 name:
        #[arg(long)]
        name: Option<String>,
    },
    /// 用本地 yaml 新建编排(异步任务)
    Create {
        /// yaml 来源:本地文件,或 - 表示 stdin
        #[arg(long, value_name = "LOCAL|-")]
        file: String,
        /// 编排名;省略时取 yaml 顶层 name:
        #[arg(long)]
        name: Option<String>,
        /// .env 内容来源(本地文件)
        #[arg(long, value_name = "LOCAL")]
        env_file: Option<String>,
        /// 不强制拉取镜像(默认强制拉取)
        #[arg(long)]
        no_force_pull: bool,
        /// 等待任务到终态
        #[arg(long)]
        wait: bool,
        /// --wait 的超时秒数
        #[arg(long, default_value_t = 600)]
        timeout: u64,
    },
    /// 用本地 yaml 覆盖编排的主文件并重建(异步任务,失败时面板自动写回旧文件)
    Update {
        /// 编排名
        name: String,
        /// yaml 来源:本地文件,或 - 表示 stdin
        #[arg(long, value_name = "LOCAL|-")]
        file: String,
        /// 同时替换 .env(默认保留原 .env)
        #[arg(long, value_name = "LOCAL")]
        env_file: Option<String>,
        /// 不强制拉取镜像(默认强制拉取,浮动 tag 才能拿到新内容)
        #[arg(long)]
        no_force_pull: bool,
        /// 等待任务到终态
        #[arg(long)]
        wait: bool,
        /// --wait 的超时秒数
        #[arg(long, default_value_t = 600)]
        timeout: u64,
    },
    /// docker compose up -d
    Up {
        /// 编排名
        name: String,
    },
    /// docker compose down
    Down {
        /// 编排名
        name: String,
    },
    /// docker compose restart
    Restart {
        /// 编排名
        name: String,
    },
    /// docker compose stop
    Stop {
        /// 编排名
        name: String,
    },
}

#[derive(Subcommand)]
enum KeyAction {
    /// 在面板上创建 API Key
    Create {
        /// key 名称
        #[arg(long)]
        name: String,
        /// IP 白名单(必填:空白名单的 key 面板一律拒绝)
        #[arg(long)]
        ip_whitelist: String,
        /// 用途说明
        #[arg(long, default_value = "")]
        description: String,
        /// 时间戳校验窗口(分钟),0 = 不校验时间戳
        #[arg(long, default_value_t = 0)]
        validity_minutes: i64,
        /// 过期时间(RFC3339,如 2030-01-01T00:00:00Z);省略表示不过期
        #[arg(long, default_value = "")]
        expires_at: String,
        /// 允许应用绑定
        #[arg(long)]
        allow_app_binding: bool,
        /// 可信代理(仅在面板前置了反向代理时需要)
        #[arg(long, default_value = "")]
        trusted_proxies: String,
        /// 直接打印明文 secret
        #[arg(long)]
        show_secret: bool,
    },
    /// 列出面板上的 API Key
    List {
        /// 页码
        #[arg(long, default_value_t = 1)]
        page: i64,
        /// 每页条数
        #[arg(long, default_value_t = 50)]
        page_size: i64,
        /// 包含已吊销的 key
        #[arg(long)]
        include_revoked: bool,
    },
    /// 吊销 API Key
    Revoke {
        /// API Key 的 id
        id: String,
        /// 版本号(省略时自动查最新)
        #[arg(long)]
        revision: Option<u64>,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// 查看各项生效值与来源(环境变量 / profile / 默认值)
    Show {
        /// 显示 API Key 明文
        #[arg(long)]
        show_secret: bool,
    },
    /// 修改单项(非交互):url / key / key-id / sign / insecure / node / language
    Set {
        /// 配置项名
        key: String,
        /// 新值;传 - 从 stdin 读取
        value: String,
    },
    /// 清空单项,回落到默认值
    Unset {
        /// 配置项名
        key: String,
    },
}
#[derive(Subcommand)]
enum ContainerAction {
    /// 列出容器(带面板检测到的更新信息)
    List {
        /// 按名称过滤
        #[arg(long)]
        name: Option<String>,
        /// 只显示有新版本的
        #[arg(long)]
        updates_only: bool,
    },
    /// 只列出有新版本的容器
    Updates,
    /// 触发面板的镜像更新检测(异步)
    Check,
    /// Docker 服务状态、容器数量统计与资源上限
    Status {
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 读取容器日志
    Logs {
        /// 容器名
        name: String,
        /// 取最近多少行
        #[arg(long, short = 'n', default_value_t = 200)]
        tail: u32,
        /// 起点:相对时长(10m / 1h)或 RFC3339
        #[arg(long)]
        since: Option<String>,
        /// 每行带时间戳
        #[arg(long, short = 't')]
        timestamps: bool,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// force 升级容器(与面板 UI 的「实例升级」一致)
    Upgrade {
        /// 容器名(可多个;同一镜像的会合并成一次提交)
        names: Vec<String>,
        /// 目标镜像(如 repo/name:1.2.3);省略则沿用容器当前镜像
        #[arg(long)]
        image: Option<String>,
        /// 关闭 forcePull。默认开启,否则浮动的 latest 不会真正拉新内容
        #[arg(long)]
        no_force_pull: bool,
        /// 提交后阻塞等待任务到终态
        #[arg(long)]
        wait: bool,
        /// --wait 的超时秒数
        #[arg(long, default_value_t = 600)]
        timeout: u64,
        /// 只打印升级计划,不提交
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum TaskAction {
    /// 阻塞等待任务到终态
    Wait {
        /// 任务 ID
        id: String,
        /// 超时秒数
        #[arg(long, default_value_t = 600)]
        timeout: u64,
        /// 轮询间隔秒数
        #[arg(long, default_value_t = 3)]
        interval: u64,
    },
    /// 列出面板任务
    List {
        /// 按状态过滤(Success / Failed / Executing …)
        #[arg(long, default_value = "")]
        status: String,
        /// 按任务类型过滤(Container / Image / App …)
        #[arg(long = "type", default_value = "")]
        task_type: String,
        /// 页码
        #[arg(long, default_value_t = 1)]
        page: i64,
        /// 每页条数
        #[arg(long, default_value_t = 20)]
        page_size: i64,
    },
}

#[derive(Subcommand)]
enum SkillAction {
    /// 安装 skill 到 agent 目录(覆盖写入,内容与当前二进制版本一致)
    Install {
        /// 目标: agents / claude / all
        #[arg(long, default_value = "all")]
        target: String,
        /// 安装到当前目录(项目级),默认用户级
        #[arg(long)]
        project: bool,
    },
    /// 查看已安装的 skill
    List,
    /// 卸载 skill
    Uninstall {
        /// 目标: agents / claude / all
        #[arg(long, default_value = "all")]
        target: String,
    },
}

fn body_arg<'a>(body: &'a Option<String>, body_file: &'a Option<String>) -> commands::Body<'a> {
    match (body, body_file) {
        (_, Some(f)) => commands::Body::File(f),
        (Some(b), None) => commands::Body::Literal(b),
        (None, None) => commands::Body::None,
    }
}

fn parse_targets(raw: &str) -> Result<Vec<skillcmd::Target>> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        match part.trim().to_lowercase().as_str() {
            "agents" | "agent" => out.push(skillcmd::Target::Agents),
            "claude" => out.push(skillcmd::Target::Claude),
            "all" => {
                out.push(skillcmd::Target::Agents);
                out.push(skillcmd::Target::Claude);
            }
            other => {
                return Err(anyhow::anyhow!(
                    "未知安装目标 {other:?}(可选 agents / claude / all)"
                ))
            }
        }
    }
    out.dedup();
    Ok(out)
}

#[derive(Subcommand)]
enum ApiAction {
    /// 列出 API 路由(合并内置 dev-v2 清单与当前面板 Swagger)
    List {
        /// 按路径、处理器、摘要或标签过滤
        #[arg(long, default_value = "")]
        filter: String,
    },
    /// 查看指定 API 的定义和请求模型
    Describe {
        /// HTTP 方法,如 GET / POST
        method: String,
        /// API 路径,可省略 /api/v2 前缀
        path: String,
    },
    /// GET 请求,如: get core/auth/current
    Get { path: String },
    /// POST 请求
    Post {
        path: String,
        /// JSON 请求体(字面值);含引号或较长时改用 --body-file
        #[arg(short, long, conflicts_with = "body_file")]
        body: Option<String>,
        /// 从文件读取 JSON 请求体(`-` 表示 stdin),发送前本地校验
        #[arg(long, value_name = "PATH")]
        body_file: Option<String>,
    },
    /// PUT 请求
    Put {
        path: String,
        /// JSON 请求体(字面值);含引号或较长时改用 --body-file
        #[arg(short, long, conflicts_with = "body_file")]
        body: Option<String>,
        /// 从文件读取 JSON 请求体(`-` 表示 stdin),发送前本地校验
        #[arg(long, value_name = "PATH")]
        body_file: Option<String>,
    },
    /// DELETE 请求
    Delete { path: String },
}

#[derive(Subcommand)]
enum AppsAction {
    /// 列出可安装应用
    List {
        /// 页码(默认 1)
        #[arg(long, default_value_t = 1)]
        page: i64,
        /// 每页数量(默认 50)
        #[arg(long, default_value_t = 50)]
        page_size: i64,
        /// 按名称模糊搜索
        #[arg(long)]
        name: Option<String>,
        /// 按应用类型过滤(如 website / runtime / tool)
        #[arg(long)]
        r#type: Option<String>,
        /// 按标签过滤(如 AI / Database / Website)
        #[arg(long)]
        tag: Option<String>,
        /// 只显示已安装的应用
        #[arg(long)]
        installed: bool,
        /// 拉取全部应用
        #[arg(long)]
        all: bool,
    },
    /// 安装指定应用
    Install {
        /// 应用名称(key),如 openresty / mysql / redis
        name: String,
        /// 指定安装版本(默认使用最新版本)
        #[arg(long)]
        version: Option<String>,
        /// 覆盖安装参数,格式 KEY=VALUE,可多次指定
        #[arg(long = "param", value_parser = parse_kv)]
        params: Vec<(String, String)>,
        /// 等待安装完成并显示进度
        #[arg(long)]
        wait: bool,
        /// 等待超时时间(秒,默认 600)
        #[arg(long, default_value_t = 600)]
        timeout: i64,
    },
    /// 列出所有应用分类标签
    Tags,
    /// 查看已安装应用的详细信息(含数据库/Redis 连接信息)
    Info {
        /// 已安装应用的名称,如 mysql / redis
        name: String,
    },
    /// 查看或修改已安装应用的配置参数
    Config {
        /// 已安装应用的名称,如 mysql / redis / openresty
        name: String,
        /// 修改配置项,格式 KEY=VALUE,可多次指定;不带此参数时仅查看
        #[arg(long = "set", value_parser = parse_kv)]
        set: Vec<(String, String)>,
        /// 同时显示 docker-compose 内容
        #[arg(long)]
        compose: bool,
    },
    /// 修改数据库 root 密码(mysql / mariadb / redis)
    Password {
        /// 数据库应用名称,如 mysql / redis
        name: String,
        /// 新密码
        value: String,
    },
}

fn parse_kv(s: &str) -> Result<(String, String), String> {
    let (k, v) = s
        .split_once('=')
        .ok_or_else(|| format!("参数格式应为 KEY=VALUE: {s}"))?;
    Ok((k.trim().to_string(), v.trim().to_string()))
}

#[derive(Subcommand)]
enum WebAction {
    /// 列出所有网站/域名
    List,
    /// 新建网站
    Create {
        /// 域名,如 test3.bitzh.edu.cn
        domain: String,
        /// 网站类型: static / deployment / proxy / runtime / stream(默认 static)
        #[arg(long, default_value = "static")]
        r#type: String,
        /// 网站别名(默认取域名首段)
        #[arg(long)]
        alias: Option<String>,
        /// 备注
        #[arg(long)]
        remark: Option<String>,
    },
    /// 读取或修改指定域名的 nginx 配置
    Config {
        /// 域名,如 test.local
        domain: String,
        /// 用本地文件内容更新 nginx 配置(不带此参数时仅读取)
        #[arg(long)]
        file: Option<String>,
    },
    /// 查看或设置网站 HTTPS
    Https {
        /// 域名,如 test.local
        domain: String,
        /// 开启 HTTPS;搭配 --ssl-id 或 --cert/--key 使用
        #[arg(long)]
        enable: bool,
        /// 关闭 HTTPS
        #[arg(long)]
        disable: bool,
        /// 证书 ID(web ssl 申请成功后返回)
        #[arg(long)]
        ssl_id: Option<u64>,
        /// 证书 PEM 文件(手动导入证书时使用)
        #[arg(long)]
        cert: Option<String>,
        /// 私钥 PEM 文件(手动导入证书时使用)
        #[arg(long)]
        key: Option<String>,
        /// HTTP 处理方式: HTTPSOnly / HTTPToHTTPS / HTTPAlso
        #[arg(long, default_value = "HTTPToHTTPS")]
        http_config: String,
    },
    /// 申请 SSL 证书(Let's Encrypt)
    Ssl {
        /// 域名,如 test.local
        domain: String,
        /// ACME 账号邮箱
        #[arg(long)]
        email: String,
        /// 验证方式: http / dnsAccount(默认 http)
        #[arg(long, default_value = "http")]
        provider: String,
        /// 密钥类型(默认 RSA2048)
        #[arg(long, default_value = "RSA2048")]
        key_type: String,
        /// 自动续期(默认开启)
        #[arg(long)]
        no_auto_renew: bool,
    },
    /// 上传本地文件到网站目录
    Upload {
        /// 域名,如 test.local
        domain: String,
        /// 本地文件路径
        file: String,
        /// 网站目录下的子目录(默认网站根目录)
        #[arg(long, default_value = "")]
        to: String,
    },
    /// 解压网站目录中的压缩包
    Extract {
        /// 域名,如 test.local
        domain: String,
        /// 压缩包路径(相对于网站目录,或以 / 开头的绝对路径)
        archive: String,
        /// 解压目标子目录(默认网站根目录)
        #[arg(long, default_value = "")]
        to: String,
        /// 压缩类型(默认按扩展名识别): zip / tar.gz / tar / gz ...
        #[arg(long, default_value = "")]
        r#type: String,
    },
}

#[derive(Subcommand)]
enum DbAction {
    /// 列出数据库/实例
    List {
        /// 类型: mysql / redis(默认 mysql)
        #[arg(long, default_value = "mysql")]
        r#type: String,
        /// 数据库实例名(默认与 --type 相同)
        #[arg(long)]
        instance: Option<String>,
    },
    /// 创建数据库(MySQL)
    Create {
        /// 数据库名
        name: String,
        /// 同时创建的用户名(可选)
        #[arg(long)]
        user: Option<String>,
        /// 用户密码(可选)
        #[arg(long)]
        password: Option<String>,
        /// MySQL 实例名(默认 mysql)
        #[arg(long, default_value = "mysql")]
        instance: String,
        /// 字符集(默认 utf8mb4)
        #[arg(long, default_value = "utf8mb4")]
        format: String,
        /// 用户访问权限(默认 %)
        #[arg(long, default_value = "%")]
        permission: String,
        /// 备注
        #[arg(long)]
        remark: Option<String>,
    },
    /// 删除数据库(MySQL)
    Delete {
        /// 数据库名
        name: String,
        /// 强制删除(忽略被引用资源)
        #[arg(long)]
        force: bool,
        /// 数据库类型: mysql / mariadb
        #[arg(long, default_value = "mysql")]
        r#type: String,
        /// 数据库实例名(默认与 --type 相同)
        #[arg(long)]
        instance: Option<String>,
    },
    /// 列出数据库用户
    Users {
        /// MySQL 实例名(默认 mysql)
        #[arg(long, default_value = "mysql")]
        instance: String,
    },
    /// 用户管理
    User {
        #[command(subcommand)]
        action: DbUserAction,
    },
    /// 修改数据库 root 密码(MySQL)
    Passwd {
        /// 新密码
        password: String,
        /// MySQL 实例名(默认 mysql)
        #[arg(long, default_value = "mysql")]
        instance: String,
    },
}

#[derive(Subcommand)]
enum RedisAction {
    /// 列出 Redis 实例
    List,
    /// 查看 Redis 实例状态与配置
    Info {
        /// Redis 实例名(默认 redis)
        name: String,
    },
    /// 读取或修改 Redis 配置
    Config {
        /// Redis 实例名(默认 redis)
        name: String,
        /// 修改配置项,格式 KEY=VALUE(timeout/maxclients/maxmemory),可多次指定
        #[arg(long = "set", value_parser = parse_kv)]
        set: Vec<(String, String)>,
    },
    /// 修改 Redis 密码
    Passwd {
        /// Redis 实例名(默认 redis)
        name: String,
        /// 新密码
        password: String,
    },
}

#[derive(Subcommand)]
enum FirewallAction {
    /// 查看防火墙状态
    Status,
    /// 启动防火墙
    Start,
    /// 停止防火墙
    Stop,
    /// 重启防火墙
    Restart,
    /// 允许 Ping
    AllowPing,
    /// 禁止 Ping
    BanPing,
    /// 列出防火墙规则
    List {
        /// 规则类型: port / address(默认 port)
        #[arg(long, default_value = "port")]
        r#type: String,
        /// 按端口/地址关键字过滤
        #[arg(long, default_value = "")]
        info: String,
        /// 按策略过滤: accept / drop
        #[arg(long, default_value = "")]
        strategy: String,
    },
    /// 端口规则
    Port {
        #[command(subcommand)]
        action: PortAction,
    },
    /// IP 规则
    Ip {
        #[command(subcommand)]
        action: IpAction,
    },
    /// 端口转发
    Forward {
        #[command(subcommand)]
        action: ForwardAction,
    },
    /// Docker 端口守护(新版统一防火墙 API)
    Docker {
        #[command(subcommand)]
        action: DockerAction,
    },
    /// 批量添加端口放行
    Batch {
        /// 添加多个端口,逗号分隔,如 8080,9090
        ports: String,
        /// 协议: tcp / udp / tcp/udp(默认 tcp)
        #[arg(long, default_value = "tcp")]
        protocol: String,
        /// 策略: accept / drop(默认 accept)
        #[arg(long, default_value = "accept")]
        strategy: String,
        /// 来源地址(默认 Anywhere)
        #[arg(long, default_value = "")]
        source: String,
        /// 备注
        #[arg(long, default_value = "")]
        desc: String,
    },
}

#[derive(Subcommand)]
enum DockerAction {
    /// 查看 Docker 端口守护状态(后端/绑定/初始化)
    Status,
    /// 列出 Docker 已发布端口与防护策略
    Ports,
    /// 同步 Docker 端口防护规则
    Sync,
    /// 初始化/绑定/解绑 Docker 端口守护
    Operate {
        /// 操作: init / bind / unbind(默认 init)
        #[arg(long, default_value = "init")]
        operation: String,
    },
    /// 放行已发布端口(仅允许指定来源访问)
    Allow {
        /// 宿主端口,如 8080 或 0.0.0.0:8080
        port: String,
        /// 协议: tcp / udp / tcp/udp(默认 tcp)
        #[arg(long, default_value = "tcp")]
        protocol: String,
        /// 允许访问的来源 IP(逗号分隔,必填)
        #[arg(long, default_value = "")]
        sources: String,
        /// 备注
        #[arg(long, default_value = "")]
        desc: String,
    },
    /// 拒绝指定来源访问已发布端口(不带 --sources 时拒绝所有来源)
    Deny {
        /// 宿主端口,如 8080 或 0.0.0.0:8080
        port: String,
        /// 协议: tcp / udp / tcp/udp(默认 tcp)
        #[arg(long, default_value = "tcp")]
        protocol: String,
        /// 拒绝访问的来源 IP(逗号分隔;为空则拒绝所有来源)
        #[arg(long, default_value = "")]
        sources: String,
        /// 备注
        #[arg(long, default_value = "")]
        desc: String,
    },
    /// 删除 Docker 端口守护策略
    PolicyDel {
        /// 策略 UUID(firewall docker ports 中查看)
        #[arg(long)]
        uuid: String,
    },
}

#[derive(Subcommand)]
enum PortAction {
    /// 添加端口规则
    Add {
        /// 端口,如 8080 或 8080-8090
        port: String,
        /// 协议: tcp / udp / tcp/udp(默认 tcp)
        #[arg(long, default_value = "tcp")]
        protocol: String,
        /// 策略: accept / drop(默认 accept)
        #[arg(long, default_value = "accept")]
        strategy: String,
        /// 来源地址(默认 Anywhere)
        #[arg(long, default_value = "")]
        source: String,
        /// 备注
        #[arg(long, default_value = "")]
        desc: String,
    },
    /// 删除端口规则
    Del {
        /// 端口
        port: String,
        /// 协议(需与添加时一致,默认 tcp)
        #[arg(long, default_value = "tcp")]
        protocol: String,
        /// 策略(需与添加时一致,默认 accept)
        #[arg(long, default_value = "accept")]
        strategy: String,
        /// 来源地址(默认 Anywhere)
        #[arg(long, default_value = "")]
        source: String,
    },
}

#[derive(Subcommand)]
enum IpAction {
    /// 添加 IP 规则
    Add {
        /// IP 或网段,如 1.2.3.4 或 1.2.3.0/24
        address: String,
        /// 策略: accept / drop(默认 drop)
        #[arg(long, default_value = "drop")]
        strategy: String,
        /// 备注
        #[arg(long, default_value = "")]
        desc: String,
    },
    /// 删除 IP 规则
    Del {
        /// IP 或网段
        address: String,
        /// 策略(默认 drop)
        #[arg(long, default_value = "drop")]
        strategy: String,
    },
}

#[derive(Subcommand)]
enum ForwardAction {
    /// 添加端口转发
    Add {
        /// 监听端口
        port: String,
        /// 转发目标,格式 IP:端口,如 10.0.0.2:8080
        #[arg(long)]
        to: String,
        /// 协议: tcp / udp / tcp/udp(默认 tcp)
        #[arg(long, default_value = "tcp")]
        protocol: String,
        /// 网卡(可选)
        #[arg(long, default_value = "")]
        interface: String,
    },
    /// 删除端口转发
    Del {
        /// 监听端口
        port: String,
        /// 转发目标,格式 IP:端口
        #[arg(long)]
        to: String,
        /// 协议(默认 tcp)
        #[arg(long, default_value = "tcp")]
        protocol: String,
        /// 网卡(可选)
        #[arg(long, default_value = "")]
        interface: String,
        /// 规则编号(firewall list --type forward 中的编号)
        #[arg(long, default_value = "")]
        num: String,
    },
}

#[derive(Subcommand)]
enum DbUserAction {
    /// 创建用户
    Add {
        /// 用户名
        username: String,
        /// 密码
        password: String,
        /// 允许的主机(默认 %)
        #[arg(long, default_value = "%")]
        host: String,
        /// 授权的数据库(逗号分隔,可选)
        #[arg(long, default_value = "")]
        dbs: String,
        /// 备注
        #[arg(long)]
        remark: Option<String>,
        /// MySQL 实例名(默认 mysql)
        #[arg(long, default_value = "mysql")]
        instance: String,
    },
    /// 删除用户
    Del {
        /// 用户名
        username: String,
        /// 主机(默认 %)
        #[arg(long, default_value = "%")]
        host: String,
        /// MySQL 实例名(默认 mysql)
        #[arg(long, default_value = "mysql")]
        instance: String,
    },
    /// 修改用户密码
    Passwd {
        /// 用户名
        username: String,
        /// 新密码
        password: String,
        /// 主机(默认 %)
        #[arg(long, default_value = "%")]
        host: String,
        /// MySQL 实例名(默认 mysql)
        #[arg(long, default_value = "mysql")]
        instance: String,
    },
}

fn main() -> Result<()> {
    // 避免管道输出被提前关闭(如 | head)时出现 Broken pipe panic
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }

    let cli = Cli::parse();
    // 分发子命令前确定配置目录;2.0.x 留在旧目录的配置在这里自动迁移(提示只写 stderr)
    session::init_config_dir();
    config::load_env_file(cli.env.as_deref())?;
    config::set_node_override(cli.node.as_deref());

    match cli.command {
        Commands::Init {
            url,
            key,
            key_id,
            sign,
            insecure,
            language,
            force,
        } => configcmd::init(
            &cli.profile,
            configcmd::InitArgs {
                url,
                key,
                key_id,
                sign,
                insecure,
                node: cli.node.clone(),
                language,
                force,
            },
        )?,
        Commands::Config { action } => match action {
            None => configcmd::edit(&cli.profile)?,
            Some(ConfigAction::Show { show_secret }) => configcmd::show(&cli.profile, show_secret)?,
            Some(ConfigAction::Set { key, value }) => configcmd::set(&cli.profile, &key, value)?,
            Some(ConfigAction::Unset { key }) => configcmd::set(&cli.profile, &key, String::new())?,
        },
        Commands::Status => commands::status(&cli.profile)?,
        Commands::Api { action } => match action {
            ApiAction::List { filter } => catalog::list(&cli.profile, &filter)?,
            ApiAction::Describe { method, path } => {
                catalog::describe(&cli.profile, &method, &path)?
            }
            ApiAction::Get { path } => {
                commands::api_call(&cli.profile, ApiMethod::Get, &path, commands::Body::None)?
            }
            ApiAction::Post { path, body, body_file } => {
                commands::api_call(&cli.profile, ApiMethod::Post, &path, body_arg(&body, &body_file))?
            }
            ApiAction::Put { path, body, body_file } => {
                commands::api_call(&cli.profile, ApiMethod::Put, &path, body_arg(&body, &body_file))?
            }
            ApiAction::Delete { path } => {
                commands::api_call(&cli.profile, ApiMethod::Delete, &path, commands::Body::None)?
            }
        },
        Commands::Apps { action } => match action {
            AppsAction::List {
                page,
                page_size,
                name,
                r#type,
                tag,
                installed,
                all,
            } => {
                let q = apps::AppsQuery {
                    page,
                    page_size,
                    name,
                    r#type,
                    tag,
                    installed,
                    all,
                };
                apps::list(&cli.profile, &q)?;
            }
            AppsAction::Tags => apps::tags(&cli.profile)?,
            AppsAction::Info { name } => apps::info(&cli.profile, &name)?,
            AppsAction::Config { name, set, compose } => {
                let opts = apps::ConfigOptions {
                    set,
                    show_compose: compose,
                };
                apps::config(&cli.profile, &name, &opts)?;
            }
            AppsAction::Password { name, value } => apps::password(&cli.profile, &name, &value)?,
            AppsAction::Install {
                name,
                version,
                params,
                wait,
                timeout,
            } => {
                let opts = apps::InstallOptions {
                    version,
                    params,
                    wait,
                    timeout,
                };
                apps::install(&cli.profile, &name, &opts)?;
            }
        },
        Commands::Web { action } => match action {
            WebAction::List => web::list(&cli.profile)?,
            WebAction::Create {
                domain,
                r#type,
                alias,
                remark,
            } => {
                let opts = web::CreateOptions {
                    r#type,
                    alias,
                    remark,
                };
                web::create(&cli.profile, &domain, &opts)?;
            }
            WebAction::Config { domain, file } => {
                let opts = web::ConfigOptions { file };
                web::config(&cli.profile, &domain, &opts)?;
            }
            WebAction::Https {
                domain,
                enable,
                disable,
                ssl_id,
                cert,
                key,
                http_config,
            } => {
                let opts = web::HttpsOptions {
                    enable: if disable {
                        Some(false)
                    } else if enable || ssl_id.is_some() || cert.is_some() {
                        Some(true)
                    } else {
                        None
                    },
                    ssl_id,
                    http_config: Some(http_config),
                    cert_file: cert,
                    key_file: key,
                };
                web::https(&cli.profile, &domain, &opts)?;
            }
            WebAction::Ssl {
                domain,
                email,
                provider,
                key_type,
                no_auto_renew,
            } => {
                let opts = web::SslOptions {
                    email,
                    provider,
                    key_type,
                    auto_renew: !no_auto_renew,
                };
                web::ssl(&cli.profile, &domain, &opts)?;
            }
            WebAction::Upload { domain, file, to } => {
                web::upload(&cli.profile, &domain, &file, &to)?;
            }
            WebAction::Extract {
                domain,
                archive,
                to,
                r#type,
            } => web::extract(&cli.profile, &domain, &archive, &to, &r#type)?,
        },
        Commands::Db { action } => match action {
            DbAction::List { r#type, instance } => {
                db::list(&cli.profile, &r#type, instance.as_deref())?
            }
            DbAction::Create {
                name,
                user,
                password,
                instance,
                format,
                permission,
                remark,
            } => {
                let opts = db::CreateOptions {
                    user,
                    password,
                    instance,
                    format,
                    permission,
                    remark,
                };
                db::create(&cli.profile, &name, &opts)?;
            }
            DbAction::Delete {
                name,
                force,
                r#type,
                instance,
            } => {
                let opts = db::DeleteOptions {
                    instance: instance.unwrap_or_else(|| r#type.clone()),
                    db_type: r#type,
                    force,
                };
                db::delete(&cli.profile, &name, &opts)?;
            }
            DbAction::Users { instance } => db::users(&cli.profile, &instance)?,
            DbAction::User { action } => match action {
                DbUserAction::Add {
                    username,
                    password,
                    host,
                    dbs,
                    remark,
                    instance,
                } => {
                    let opts = db::UserOptions {
                        instance,
                        host,
                        dbs: dbs
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect(),
                        remark,
                    };
                    db::user_add(&cli.profile, &username, &password, &opts)?;
                }
                DbUserAction::Del {
                    username,
                    host,
                    instance,
                } => {
                    let opts = db::UserOptions {
                        instance,
                        host,
                        dbs: vec![],
                        remark: None,
                    };
                    db::user_del(&cli.profile, &username, &opts)?;
                }
                DbUserAction::Passwd {
                    username,
                    password,
                    host,
                    instance,
                } => {
                    let opts = db::UserOptions {
                        instance,
                        host,
                        dbs: vec![],
                        remark: None,
                    };
                    db::user_passwd(&cli.profile, &username, &password, &opts)?;
                }
            },
            DbAction::Passwd { instance, password } => {
                db::root_passwd(&cli.profile, &instance, &password)?;
            }
        },
        Commands::Redis { action } => match action {
            RedisAction::List => redis::list(&cli.profile)?,
            RedisAction::Info { name } => redis::info(&cli.profile, &name)?,
            RedisAction::Config { name, set } => {
                let opts = redis::ConfigOptions { set };
                redis::config(&cli.profile, &name, &opts)?;
            }
            RedisAction::Passwd { name, password } => {
                redis::passwd(&cli.profile, &name, &password)?;
            }
        },
        Commands::Firewall { action } => match action {
            FirewallAction::Status => firewall::status(&cli.profile)?,
            FirewallAction::Start => firewall::operate(&cli.profile, "start")?,
            FirewallAction::Stop => firewall::operate(&cli.profile, "stop")?,
            FirewallAction::Restart => firewall::operate(&cli.profile, "restart")?,
            FirewallAction::AllowPing => firewall::operate(&cli.profile, "allow-ping")?,
            FirewallAction::BanPing => firewall::operate(&cli.profile, "ban-ping")?,
            FirewallAction::List {
                r#type,
                info,
                strategy,
            } => {
                let opts = firewall::ListOptions {
                    r#type,
                    info,
                    strategy,
                };
                firewall::list(&cli.profile, &opts)?;
            }
            FirewallAction::Port { action } => match action {
                PortAction::Add {
                    port,
                    protocol,
                    strategy,
                    source,
                    desc,
                } => {
                    let opts = firewall::PortOptions {
                        protocol,
                        strategy,
                        source,
                        desc,
                    };
                    firewall::port_add(&cli.profile, &port, &opts)?;
                }
                PortAction::Del {
                    port,
                    protocol,
                    strategy,
                    source,
                } => {
                    let opts = firewall::PortOptions {
                        protocol,
                        strategy,
                        source,
                        desc: String::new(),
                    };
                    firewall::port_del(&cli.profile, &port, &opts)?;
                }
            },
            FirewallAction::Ip { action } => match action {
                IpAction::Add {
                    address,
                    strategy,
                    desc,
                } => {
                    let opts = firewall::IpOptions { strategy, desc };
                    firewall::ip_add(&cli.profile, &address, &opts)?;
                }
                IpAction::Del { address, strategy } => {
                    let opts = firewall::IpOptions {
                        strategy,
                        desc: String::new(),
                    };
                    firewall::ip_del(&cli.profile, &address, &opts)?;
                }
            },
            FirewallAction::Forward { action } => match action {
                ForwardAction::Add {
                    port,
                    to,
                    protocol,
                    interface,
                } => {
                    let opts = firewall::ForwardOptions {
                        protocol,
                        target: to,
                        interface,
                        num: String::new(),
                    };
                    firewall::forward_add(&cli.profile, &port, &opts)?;
                }
                ForwardAction::Del {
                    port,
                    to,
                    protocol,
                    interface,
                    num,
                } => {
                    let opts = firewall::ForwardOptions {
                        protocol,
                        target: to,
                        interface,
                        num,
                    };
                    firewall::forward_del(&cli.profile, &port, &opts)?;
                }
            },
            FirewallAction::Docker { action } => match action {
                DockerAction::Status => firewall::docker_status(&cli.profile)?,
                DockerAction::Ports => firewall::docker_ports(&cli.profile)?,
                DockerAction::Sync => firewall::docker_sync(&cli.profile)?,
                DockerAction::Operate { operation } => {
                    firewall::docker_operate(&cli.profile, &operation)?
                }
                DockerAction::Allow {
                    port,
                    protocol,
                    sources,
                    desc,
                } => firewall::docker_apply(
                    &cli.profile,
                    &port,
                    &protocol,
                    &sources,
                    &desc,
                    "allow_sources",
                )?,
                DockerAction::Deny {
                    port,
                    protocol,
                    sources,
                    desc,
                } => {
                    let mode = if sources.trim().is_empty() {
                        "deny_all"
                    } else {
                        "deny_sources"
                    };
                    firewall::docker_apply(&cli.profile, &port, &protocol, &sources, &desc, mode)?;
                }
                DockerAction::PolicyDel { uuid } => {
                    firewall::docker_policy_del(&cli.profile, &uuid)?
                }
            },
            FirewallAction::Batch {
                ports,
                protocol,
                strategy,
                source,
                desc,
            } => {
                let opts = firewall::PortOptions {
                    protocol,
                    strategy,
                    source,
                    desc,
                };
                firewall::batch_add(&cli.profile, &ports, &opts)?;
            }
        },
        Commands::Doctor => doctor::doctor(&cli.profile)?,
        Commands::Key { action } => match action {
            KeyAction::Create {
                name,
                ip_whitelist,
                description,
                validity_minutes,
                expires_at,
                allow_app_binding,
                trusted_proxies,
                show_secret,
            } => {
                let opts = keycmd::CreateOptions {
                    name,
                    ip_whitelist,
                    description,
                    validity_minutes,
                    expires_at,
                    allow_app_binding,
                    trusted_proxies,
                };
                keycmd::create(&cli.profile, &opts, show_secret)?;
            }
            KeyAction::List {
                page,
                page_size,
                include_revoked,
            } => keycmd::list(&cli.profile, page, page_size, include_revoked)?,
            KeyAction::Revoke { id, revision } => keycmd::revoke(&cli.profile, &id, revision)?,
        },
        Commands::Container { action } => match action {
            ContainerAction::List { name, updates_only } => {
                container::list(&cli.profile, name.as_deref().unwrap_or(""), updates_only)?
            }
            ContainerAction::Updates => container::list(&cli.profile, "", true)?,
            ContainerAction::Check => container::check(&cli.profile)?,
            ContainerAction::Status { json } => container::status(&cli.profile, json)?,
            ContainerAction::Logs {
                name,
                tail,
                since,
                timestamps,
                json,
            } => {
                let opts = container::LogsOptions {
                    tail,
                    since,
                    timestamps,
                    json,
                };
                container::logs(&cli.profile, &name, &opts)?;
            }
            ContainerAction::Upgrade {
                names,
                image,
                no_force_pull,
                wait,
                timeout,
                dry_run,
            } => {
                let opts = container::UpgradeOptions {
                    names,
                    image,
                    force_pull: !no_force_pull,
                    wait,
                    timeout_secs: timeout,
                    dry_run,
                };
                container::upgrade(&cli.profile, &opts)?;
            }
        },
        Commands::Dashboard {
            action,
            io,
            net,
            json,
        } => match action {
            None => dashboard::show(&cli.profile, &io, &net, json)?,
            Some(DashboardAction::History {
                range,
                param,
                io,
                net,
                json,
            }) => {
                let opts = dashboard::HistoryOptions {
                    range,
                    param,
                    io,
                    net,
                    json,
                };
                dashboard::history(&cli.profile, &opts)?;
            }
        },
        Commands::Logs { action } => match action {
            LogsAction::Operation {
                status,
                source,
                page,
                json,
            } => logs::operation(&cli.profile, &status, &source, &page.opts(), json)?,
            LogsAction::Login {
                status,
                ip,
                page,
                json,
            } => logs::login(&cli.profile, &status, &ip, &page.opts(), json)?,
            LogsAction::Tail {
                target,
                lines,
                json,
            } => logs::tail(&cli.profile, &target, lines, json)?,
        },
        Commands::Cronjob { action } => match action {
            CronjobAction::List {
                info,
                order_by,
                order,
                page,
                json,
            } => {
                let opts = cronjob::ListOptions {
                    info,
                    order_by,
                    order,
                    page: page.opts(),
                    json,
                };
                cronjob::list(&cli.profile, &opts)?;
            }
            CronjobAction::Records {
                id,
                status,
                range,
                log,
                page,
                json,
            } => {
                let opts = cronjob::RecordsOptions {
                    status,
                    range,
                    with_log: log,
                    page: page.opts(),
                    json,
                };
                cronjob::records(&cli.profile, id, &opts)?;
            }
        },
        Commands::Files { action } => match action {
            FilesAction::Ls {
                path,
                all,
                long,
                page,
                page_size,
                json,
            } => {
                let opts = files::LsOptions {
                    all,
                    long,
                    page,
                    page_size,
                    json,
                };
                files::ls(&cli.profile, &path, &opts)?;
            }
            FilesAction::Tree {
                path,
                depth,
                size,
                all,
                json,
            } => files::tree(&cli.profile, &path, depth, size, all, json)?,
            FilesAction::Read {
                path,
                lines,
                tail,
                head,
                out,
                json,
            } => {
                let opts = files::ReadOptions {
                    lines,
                    tail,
                    head,
                    out,
                    json,
                };
                files::read(&cli.profile, &path, &opts)?;
            }
            FilesAction::Grep {
                pattern,
                dir,
                recursive,
                ignore_case,
                word,
                regex,
                extensions,
                max_files,
                json,
            } => {
                let opts = files::GrepOptions {
                    recursive,
                    ignore_case,
                    word,
                    regex,
                    extensions,
                    max_files,
                    json,
                };
                files::grep(&cli.profile, &pattern, &dir, &opts)?;
            }
            FilesAction::Download { path, local } => files::download(&cli.profile, &path, local.as_deref())?,
            FilesAction::Write { path, file, create } => files::write(&cli.profile, &path, &file, create)?,
            FilesAction::Upload { local, remote_dir } => files::upload(&cli.profile, &local, &remote_dir)?,
            FilesAction::Mkdir { path } => files::mkdir(&cli.profile, &path)?,
            FilesAction::Mv { src, dst } => files::mv(&cli.profile, &src, &dst)?,
            FilesAction::Rm { paths, force } => files::rm(&cli.profile, &paths, force)?,
            FilesAction::Log { path, page, json } => files::log(&cli.profile, path.as_deref(), &page.opts(), json)?,
            FilesAction::Show { id, json } => files::show(&cli.profile, id, json)?,
            FilesAction::Restore { id } => files::restore(&cli.profile, id)?,
        },
        Commands::Compose { action } => match action {
            ComposeAction::List {
                name,
                show_secret,
                json,
            } => compose::list(&cli.profile, &name, show_secret, json)?,
            ComposeAction::Info {
                name,
                show_secret,
                json,
            } => compose::info(&cli.profile, &name, show_secret, json)?,
            ComposeAction::Test { file, name } => compose::test(&cli.profile, &file, name.as_deref())?,
            ComposeAction::Create {
                file,
                name,
                env_file,
                no_force_pull,
                wait,
                timeout,
            } => {
                let opts = compose::CreateOptions {
                    name,
                    env_file,
                    force_pull: !no_force_pull,
                    wait,
                    timeout,
                };
                compose::create(&cli.profile, &file, &opts)?;
            }
            ComposeAction::Update {
                name,
                file,
                env_file,
                no_force_pull,
                wait,
                timeout,
            } => {
                let opts = compose::UpdateOptions {
                    env_file,
                    force_pull: !no_force_pull,
                    wait,
                    timeout,
                };
                compose::update(&cli.profile, &name, &file, &opts)?;
            }
            ComposeAction::Up { name } => compose::operate(&cli.profile, &name, "up")?,
            ComposeAction::Down { name } => compose::operate(&cli.profile, &name, "down")?,
            ComposeAction::Restart { name } => compose::operate(&cli.profile, &name, "restart")?,
            ComposeAction::Stop { name } => compose::operate(&cli.profile, &name, "stop")?,
        },
        Commands::Task { action } => match action {
            TaskAction::Wait {
                id,
                timeout,
                interval,
            } => task::wait(&cli.profile, &id, timeout, interval)?,
            TaskAction::List {
                status,
                task_type,
                page,
                page_size,
            } => task::list(&cli.profile, &status, &task_type, page, page_size)?,
        },
        Commands::Skill { action } => match action {
            SkillAction::Install { target, project } => {
                let targets = parse_targets(&target)?;
                let scope = if project {
                    skillcmd::Scope::Project
                } else {
                    skillcmd::Scope::User
                };
                skillcmd::install(&targets, scope)?;
            }
            SkillAction::List => skillcmd::list()?,
            SkillAction::Uninstall { target } => {
                let targets = parse_targets(&target)?;
                skillcmd::uninstall(&targets, skillcmd::Scope::User)?;
            }
        },
    }

    Ok(())
}
