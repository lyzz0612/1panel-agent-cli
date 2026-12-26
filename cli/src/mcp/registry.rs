//! 工具注册表。
//!
//! 对外只暴露 `list_tools` / `call_tool` 两个 MCP 工具,真正的能力都在这里登记。
//! 新增一个能力 = 加一条 `ToolSpec`(参数声明 + 一个 handler),不必改动协议层。

use crate::mcp::schema::{
    choice, opt_bool, opt_int, opt_obj, opt_str, opt_strs, req_int, req_str, req_strs, Param,
};
use crate::mcp::tool::ToolSpec;
use crate::mcp::tools;

// ===================== 参数声明 =====================

static P_LOGS_OP: &[Param] = &[
    choice("status", "按状态过滤,supports success / failed", &["success", "failed"]),
    opt_str("source", "按模块过滤,如 files / containers / websites"),
    opt_int("page", "页码,默认 1"),
    opt_int("page_size", "每页条数,默认 50"),
    opt_bool("all", "自动翻页取全部(最多 100 页)"),
];

static P_LOGS_LOGIN: &[Param] = &[
    choice("status", "按状态过滤", &["success", "failed"]),
    opt_str("ip", "按来源 IP 过滤"),
    opt_int("page", "页码,默认 1"),
    opt_int("page_size", "每页条数,默认 50"),
    opt_bool("all", "自动翻页取全部"),
];

static P_LOGS_TAIL: &[Param] = &[
    req_str("target", "日志目标:system:<YYYY-MM-DD> 或 website:<域名>/<access.log|error.log>"),
    opt_int("lines", "读取末尾多少行,默认 200"),
];

static P_DASHBOARD: &[Param] = &[
    opt_str("io", "磁盘维度,默认 all"),
    opt_str("net", "网卡维度,默认 all"),
];

static P_DASHBOARD_HISTORY: &[Param] = &[
    opt_str("range", "时间范围:相对时长(1h / 24h)或 开始/结束,默认 1h"),
    choice("param", "指标维度", &["all", "cpu", "memory", "load", "io", "network"]),
    opt_str("io", "磁盘维度,默认 all"),
    opt_str("net", "网卡维度,默认 all"),
];

static P_CRONJOB_LIST: &[Param] = &[
    opt_str("info", "按名称过滤"),
    choice("order_by", "排序字段", &["createdAt", "name", "status"]),
    choice("order", "排序方向", &["descending", "ascending"]),
    opt_int("page", "页码,默认 1"),
    opt_int("page_size", "每页条数,默认 50"),
    opt_bool("all", "自动翻页取全部"),
];

static P_CRONJOB_RECORDS: &[Param] = &[
    req_int("id", "计划任务 ID(见 cronjob.list)"),
    choice("status", "按状态过滤", &["Success", "Failed", "Waiting"]),
    opt_str("range", "时间范围,默认 7d"),
    opt_bool("log", "附带最近一条记录的执行日志"),
    opt_int("page", "页码,默认 1"),
    opt_int("page_size", "每页条数,默认 50"),
    opt_bool("all", "自动翻页取全部"),
];

static P_TASK_LIST: &[Param] = &[
    opt_str("status", "按状态过滤,如 Success / Failed / Executing"),
    opt_str("type", "按任务类型过滤,如 Container / App / Website"),
    opt_str("task_id", "按 taskID 精确查询"),
    opt_int("page", "页码,默认 1"),
    opt_int("page_size", "每页条数,默认 20"),
];

static P_TASK_WAIT: &[Param] = &[
    req_str("id", "任务 ID"),
    opt_int("timeout", "最长等待秒数,默认 120"),
    opt_int("interval", "轮询间隔秒数,默认 3"),
];

static P_CONTAINER_LIST: &[Param] = &[
    opt_str("name", "按容器名过滤"),
    opt_bool("updates_only", "只返回有新版本的容器"),
];

static P_CONTAINER_LOGS: &[Param] = &[
    req_str("name", "容器名"),
    opt_int("tail", "取最近多少行,默认 200"),
    opt_str("since", "起点:相对时长(10m / 1h)或 RFC3339"),
    opt_bool("timestamps", "每行带时间戳"),
];

static P_CONTAINER_UPGRADE: &[Param] = &[
    req_strs("names", "容器名数组;同一镜像的容器会合并成一次提交"),
    opt_str("image", "目标镜像,如 repo/name:1.2.3;省略则沿用容器当前镜像"),
    opt_bool("force_pull", "提交前强制拉取,默认 true(latest 靠它拿新内容)"),
    opt_bool("dry_run", "只返回升级计划,不提交"),
];

static P_APPS_LIST: &[Param] = &[
    opt_int("page", "页码,默认 1"),
    opt_int("page_size", "每页条数,默认 50"),
    opt_str("name", "按名称模糊搜索"),
    opt_str("type", "按应用类型过滤,如 website / runtime / tool"),
    opt_str("tag", "按标签过滤,如 AI / Database"),
    opt_bool("installed", "只返回已安装的应用"),
    opt_bool("all", "拉取全部应用"),
];

static P_APPS_INSTALL: &[Param] = &[
    req_str("name", "应用 key,如 openresty / mysql / redis"),
    opt_str("version", "安装版本,省略用最新"),
    opt_obj("params", "覆盖安装参数,对象形式如 {\"PANEL_DB_NAME\":\"app\"}"),
    opt_bool("wait", "等待到终态;否则只返回 taskID"),
    opt_int("timeout", "wait 的超时秒数,默认 120"),
];

static P_APPS_CONFIG: &[Param] = &[req_str("name", "已安装应用的名称,如 mysql / redis")];

static P_APPS_SET_CONFIG: &[Param] = &[
    req_str("name", "已安装应用的名称"),
    req_obj_params(),
];

const fn req_obj_params() -> Param {
    Param {
        name: "params",
        ty: crate::mcp::schema::Ty::Obj,
        desc: "要修改的配置项,对象形式如 {\"KEY\":\"VALUE\"}",
        required: true,
        choices: &[],
    }
}

static P_APPS_PASSWORD: &[Param] = &[
    req_str("name", "数据库应用名称,如 mysql / mariadb / redis"),
    req_str("password", "新密码"),
];

static P_DB_LIST: &[Param] = &[
    choice("type", "数据库类型", &["mysql", "mariadb"]),
    opt_str("instance", "数据库实例名,默认与 type 相同"),
];

static P_DB_CREATE: &[Param] = &[
    req_str("name", "数据库名"),
    opt_str("user", "同时创建的用户名"),
    opt_str("password", "用户密码"),
    opt_str("instance", "MySQL 实例名,默认 mysql"),
    opt_str("format", "字符集,默认 utf8mb4"),
    opt_str("permission", "用户访问权限,默认 %"),
    opt_str("remark", "备注"),
];

static P_DB_DELETE: &[Param] = &[
    req_str("name", "数据库名"),
    opt_bool("force", "忽略被引用资源强制删除"),
    choice("type", "数据库类型", &["mysql", "mariadb"]),
    opt_str("instance", "数据库实例名"),
];

static P_DB_USERS: &[Param] = &[opt_str("instance", "MySQL 实例名,默认 mysql")];

static P_DB_USER_ADD: &[Param] = &[
    req_str("username", "用户名"),
    req_str("password", "密码"),
    opt_str("host", "允许的主机,默认 %"),
    opt_strs("dbs", "授权的数据库列表"),
    opt_str("remark", "备注"),
    opt_str("instance", "MySQL 实例名,默认 mysql"),
];

static P_DB_USER_DEL: &[Param] = &[
    req_str("username", "用户名"),
    opt_str("host", "主机,默认 %"),
    opt_str("instance", "MySQL 实例名,默认 mysql"),
];

static P_DB_USER_PASSWD: &[Param] = &[
    req_str("username", "用户名"),
    req_str("password", "新密码"),
    opt_str("host", "主机,默认 %"),
    opt_str("instance", "MySQL 实例名,默认 mysql"),
];

static P_DB_ROOT_PASSWD: &[Param] = &[
    req_str("password", "新密码"),
    opt_str("instance", "MySQL 实例名,默认 mysql"),
];

static P_REDIS_NAME: &[Param] = &[opt_str("name", "Redis 实例名,默认 redis")];

static P_REDIS_SET: &[Param] = &[
    opt_str("name", "Redis 实例名,默认 redis"),
    req_obj_params_named("params", "要修改的配置项,仅支持 timeout / maxclients / maxmemory"),
];

const fn req_obj_params_named(name: &'static str, desc: &'static str) -> Param {
    Param {
        name,
        ty: crate::mcp::schema::Ty::Obj,
        desc,
        required: true,
        choices: &[],
    }
}

static P_REDIS_PASSWORD: &[Param] = &[
    opt_str("name", "Redis 实例名,默认 redis"),
    req_str("password", "新密码"),
];

static P_WEB_CREATE: &[Param] = &[
    req_str("domain", "域名,如 app.example.com"),
    choice("type", "网站类型", &["static", "deployment", "proxy", "runtime", "stream"]),
    opt_str("alias", "网站别名,默认取域名首段"),
    opt_str("remark", "备注"),
];

static P_WEB_DOMAIN: &[Param] = &[req_str("domain", "域名")];

static P_WEB_UPDATE_CONFIG: &[Param] = &[
    req_str("domain", "域名"),
    req_str("content", "完整的 nginx 配置内容"),
];

static P_WEB_HTTPS: &[Param] = &[
    req_str("domain", "域名"),
    opt_bool("enable", "开启(true,默认)或关闭(false)HTTPS"),
    opt_int("ssl_id", "证书 ID(开启时必填,见 web.ssl)"),
    choice("http_config", "HTTP 处理方式", &["HTTPToHTTPS", "HTTPSOnly", "HTTPAlso"]),
];

static P_WEB_SSL: &[Param] = &[
    req_str("domain", "域名"),
    req_str("email", "ACME 账号邮箱"),
    choice("provider", "验证方式", &["http", "dnsAccount"]),
    opt_str("key_type", "密钥类型,默认 RSA2048"),
    opt_bool("auto_renew", "自动续期,默认 true"),
];

static P_COMPOSE_LIST: &[Param] = &[
    opt_str("name", "按名称过滤"),
    opt_bool("show_secret", "显示 .env 原值(默认脱敏)"),
];

static P_COMPOSE_INFO: &[Param] = &[
    req_str("name", "编排名"),
    opt_bool("show_secret", "显示 .env 原值(默认脱敏)"),
];

static P_COMPOSE_TEST: &[Param] = &[
    req_str("yaml", "docker-compose 完整内容"),
    opt_str("name", "编排名;省略时取 yaml 顶层 name:"),
];

static P_COMPOSE_CREATE: &[Param] = &[
    req_str("yaml", "docker-compose 完整内容"),
    opt_str("name", "编排名;省略时取 yaml 顶层 name:"),
    opt_str("env", ".env 内容"),
    opt_bool("force_pull", "强制拉取镜像,默认 true"),
];

static P_COMPOSE_UPDATE: &[Param] = &[
    req_str("name", "编排名"),
    req_str("yaml", "新的 docker-compose 主文件内容"),
    opt_str("env", "新的 .env 内容;省略则保留原 .env"),
    opt_bool("force_pull", "强制拉取镜像,默认 true"),
];

static P_COMPOSE_NAME: &[Param] = &[req_str("name", "编排名")];

static P_FW_LIST: &[Param] = &[
    choice("type", "规则类型", &["port", "address", "forward"]),
    opt_str("info", "按端口/地址关键字过滤"),
    choice("strategy", "按策略过滤", &["accept", "drop"]),
];

static P_FW_OPERATE: &[Param] = &[choice(
    "operation",
    "防火墙操作",
    &["start", "stop", "restart", "allow-ping", "ban-ping"],
)];

static P_FW_PORT_ADD: &[Param] = &[
    req_str("port", "端口,如 8080 或 8080-8090"),
    choice("protocol", "协议", &["tcp", "udp", "tcp/udp"]),
    choice("strategy", "策略", &["accept", "drop"]),
    opt_str("source", "来源地址,默认 Anywhere"),
    opt_str("desc", "备注"),
];

static P_FW_PORT_DEL: &[Param] = &[
    req_str("port", "端口"),
    choice("protocol", "协议,需与添加时一致", &["tcp", "udp", "tcp/udp"]),
    choice("strategy", "策略,需与添加时一致", &["accept", "drop"]),
    opt_str("source", "来源地址"),
];

static P_FW_IP_ADD: &[Param] = &[
    req_str("address", "IP 或网段,如 1.2.3.4 或 1.2.3.0/24"),
    choice("strategy", "策略", &["drop", "accept"]),
    opt_str("desc", "备注"),
];

static P_FW_IP_DEL: &[Param] = &[
    req_str("address", "IP 或网段"),
    choice("strategy", "策略", &["drop", "accept"]),
];

static P_FW_FWD: &[Param] = &[
    req_str("port", "监听端口"),
    req_str("to", "转发目标,格式 IP:端口"),
    choice("protocol", "协议", &["tcp", "udp", "tcp/udp"]),
    opt_str("interface", "网卡(可选)"),
];

static P_FW_FWD_DEL: &[Param] = &[
    req_str("port", "监听端口"),
    req_str("to", "转发目标,格式 IP:端口"),
    choice("protocol", "协议", &["tcp", "udp", "tcp/udp"]),
    opt_str("interface", "网卡(可选)"),
    opt_str("num", "规则编号(firewall.list type=forward 中的编号)"),
];

static P_FW_BATCH: &[Param] = &[
    req_strs("ports", "端口数组,如 [\"8080\",\"9090\"]"),
    choice("protocol", "协议", &["tcp", "udp", "tcp/udp"]),
    choice("strategy", "策略", &["accept", "drop"]),
    opt_str("source", "来源地址"),
    opt_str("desc", "备注"),
];

static P_FW_DOCKER_OPERATE: &[Param] = &[choice(
    "operation",
    "Docker 端口守护操作",
    &["init", "bind", "unbind"],
)];

static P_FW_DOCKER_APPLY: &[Param] = &[
    req_str("port", "宿主端口,如 8080 或 0.0.0.0:8080"),
    choice("protocol", "协议", &["tcp", "udp", "tcp/udp"]),
    opt_strs("sources", "来源 IP 列表;deny_all 时留空"),
    opt_str("desc", "备注"),
    choice("mode", "策略模式", &["allow_sources", "deny_sources", "deny_all"]),
];

static P_FW_UUID: &[Param] = &[req_str("uuid", "策略 UUID(firewall.docker.ports 中查看)")];

static P_KEY_LIST: &[Param] = &[
    opt_int("page", "页码,默认 1"),
    opt_int("page_size", "每页条数,默认 50"),
    opt_bool("include_revoked", "包含已吊销的 key"),
];

static P_KEY_CREATE: &[Param] = &[
    req_str("name", "key 名称"),
    req_str("ip_whitelist", "IP 白名单,必填(面板拒绝空白名单的 key)"),
    opt_str("description", "用途说明"),
    opt_int("validity_minutes", "时间戳校验窗口(分钟),0 = 不校验"),
    opt_str("expires_at", "过期时间(RFC3339);省略表示不过期"),
    opt_bool("allow_app_binding", "允许应用绑定"),
    opt_str("trusted_proxies", "可信代理(面板前置反代时填)"),
    opt_bool("show_secret", "返回明文 secret(只在创建时可得一次)"),
];

static P_KEY_REVOKE: &[Param] = &[
    req_str("id", "API Key 的 id"),
    opt_int("revision", "版本号;省略自动查最新"),
];

static P_API_ROUTES: &[Param] = &[opt_str("filter", "按路径 / 摘要 / 标签过滤")];

static P_API_DESCRIBE: &[Param] = &[
    req_str("method", "HTTP 方法,如 GET / POST"),
    req_str("path", "API 路径,可省略 /api/v2 前缀"),
];

static P_API_REQUEST: &[Param] = &[
    choice("method", "HTTP 方法", &["GET", "POST", "PUT", "DELETE"]),
    req_str("path", "API 路径,可省略 /api/v2 前缀"),
    opt_obj("body", "JSON 请求体"),
];

// ===================== 注册表 =====================

pub static TOOLS: &[ToolSpec] = &[
    // 观测
    ToolSpec { name: "system.health", domain: "system", summary: "检查凭据与面板连通性,返回面板版本", write: false, long_running: false, params: &[], run: tools::observe::health },
    ToolSpec { name: "dashboard.overview", domain: "dashboard", summary: "主机与面板概览:CPU、负载、内存、磁盘、高占用进程", write: false, long_running: false, params: P_DASHBOARD, run: tools::observe::dashboard_overview },
    ToolSpec { name: "dashboard.history", domain: "dashboard", summary: "监控历史序列(cpu / memory / load / io / network)", write: false, long_running: false, params: P_DASHBOARD_HISTORY, run: tools::observe::dashboard_history },
    ToolSpec { name: "logs.operation", domain: "logs", summary: "面板操作日志(含 API Key 调用)", write: false, long_running: false, params: P_LOGS_OP, run: tools::observe::logs_operation },
    ToolSpec { name: "logs.login", domain: "logs", summary: "面板登录日志", write: false, long_running: false, params: P_LOGS_LOGIN, run: tools::observe::logs_login },
    ToolSpec { name: "logs.tail", domain: "logs", summary: "按类别读系统日志或网站日志的尾部", write: false, long_running: false, params: P_LOGS_TAIL, run: tools::observe::logs_tail },
    ToolSpec { name: "cronjob.list", domain: "cronjob", summary: "列出计划任务", write: false, long_running: false, params: P_CRONJOB_LIST, run: tools::observe::cronjob_list },
    ToolSpec { name: "cronjob.records", domain: "cronjob", summary: "计划任务的执行记录,可附带日志", write: false, long_running: false, params: P_CRONJOB_RECORDS, run: tools::observe::cronjob_records },
    ToolSpec { name: "task.list", domain: "task", summary: "列表面板长任务", write: false, long_running: false, params: P_TASK_LIST, run: tools::observe::task_list },
    ToolSpec { name: "task.wait", domain: "task", summary: "阻塞等待任务到终态;超时返回 state=timeout", write: false, long_running: false, params: P_TASK_WAIT, run: tools::observe::task_wait },
    // 容器
    ToolSpec { name: "container.list", domain: "container", summary: "列出容器,带面板检测到的更新信息", write: false, long_running: false, params: P_CONTAINER_LIST, run: tools::container::list },
    ToolSpec { name: "container.updates", domain: "container", summary: "只列出有新版本的容器", write: false, long_running: false, params: &[], run: tools::container::updates },
    ToolSpec { name: "container.check", domain: "container", summary: "触发面板的镜像更新检测(异步)", write: false, long_running: false, params: &[], run: tools::container::check },
    ToolSpec { name: "container.status", domain: "container", summary: "Docker 服务状态、容器数量统计与资源上限", write: false, long_running: false, params: &[], run: tools::container::status },
    ToolSpec { name: "container.logs", domain: "container", summary: "读取容器日志", write: false, long_running: false, params: P_CONTAINER_LOGS, run: tools::container::logs },
    ToolSpec { name: "container.upgrade", domain: "container", summary: "force 升级容器,同镜像合并提交;返回 taskID", write: true, long_running: true, params: P_CONTAINER_UPGRADE, run: tools::container::upgrade },
    // 应用商店
    ToolSpec { name: "apps.list", domain: "apps", summary: "列出可安装应用", write: false, long_running: false, params: P_APPS_LIST, run: tools::apps::list },
    ToolSpec { name: "apps.tags", domain: "apps", summary: "列出应用分类标签", write: false, long_running: false, params: &[], run: tools::apps::tags },
    ToolSpec { name: "apps.info", domain: "apps", summary: "已安装应用详情,含数据库/Redis 连接信息", write: false, long_running: false, params: P_APPS_CONFIG, run: tools::apps::info },
    ToolSpec { name: "apps.config", domain: "apps", summary: "读取已安装应用的配置参数", write: false, long_running: false, params: P_APPS_CONFIG, run: tools::apps::config },
    ToolSpec { name: "apps.set_config", domain: "apps", summary: "修改已安装应用的配置(触发容器重建)", write: true, long_running: false, params: P_APPS_SET_CONFIG, run: tools::apps::set_config },
    ToolSpec { name: "apps.password", domain: "apps", summary: "修改 mysql / mariadb / redis 的密码", write: true, long_running: false, params: P_APPS_PASSWORD, run: tools::apps::password },
    ToolSpec { name: "apps.install", domain: "apps", summary: "安装应用;默认异步返回 taskID", write: true, long_running: true, params: P_APPS_INSTALL, run: tools::apps::install },
    // 数据库
    ToolSpec { name: "db.list", domain: "db", summary: "列出 MySQL/MariaDB 数据库", write: false, long_running: false, params: P_DB_LIST, run: tools::data::list },
    ToolSpec { name: "db.create", domain: "db", summary: "创建数据库", write: true, long_running: false, params: P_DB_CREATE, run: tools::data::create },
    ToolSpec { name: "db.delete", domain: "db", summary: "删除数据库;被引用时需 force", write: true, long_running: false, params: P_DB_DELETE, run: tools::data::delete },
    ToolSpec { name: "db.users", domain: "db", summary: "列出数据库用户", write: false, long_running: false, params: P_DB_USERS, run: tools::data::users },
    ToolSpec { name: "db.user.add", domain: "db", summary: "创建数据库用户", write: true, long_running: false, params: P_DB_USER_ADD, run: tools::data::user_add },
    ToolSpec { name: "db.user.delete", domain: "db", summary: "删除数据库用户", write: true, long_running: false, params: P_DB_USER_DEL, run: tools::data::user_delete },
    ToolSpec { name: "db.user.password", domain: "db", summary: "修改数据库用户密码", write: true, long_running: false, params: P_DB_USER_PASSWD, run: tools::data::user_password },
    ToolSpec { name: "db.root_password", domain: "db", summary: "修改 MySQL root 密码", write: true, long_running: false, params: P_DB_ROOT_PASSWD, run: tools::data::root_password },
    // Redis
    ToolSpec { name: "redis.list", domain: "redis", summary: "列出 Redis 实例", write: false, long_running: false, params: &[], run: tools::data::redis_list },
    ToolSpec { name: "redis.info", domain: "redis", summary: "Redis 实例状态与配置", write: false, long_running: false, params: P_REDIS_NAME, run: tools::data::redis_info },
    ToolSpec { name: "redis.config", domain: "redis", summary: "读取 Redis 配置", write: false, long_running: false, params: P_REDIS_NAME, run: tools::data::redis_config },
    ToolSpec { name: "redis.set_config", domain: "redis", summary: "修改 Redis 配置(timeout / maxclients / maxmemory)", write: true, long_running: false, params: P_REDIS_SET, run: tools::data::redis_set_config },
    ToolSpec { name: "redis.password", domain: "redis", summary: "修改 Redis 密码", write: true, long_running: false, params: P_REDIS_PASSWORD, run: tools::data::redis_password },
    // 网站
    ToolSpec { name: "web.list", domain: "web", summary: "列出所有网站", write: false, long_running: false, params: &[], run: tools::web::list },
    ToolSpec { name: "web.create", domain: "web", summary: "新建网站", write: true, long_running: false, params: P_WEB_CREATE, run: tools::web::create },
    ToolSpec { name: "web.config", domain: "web", summary: "读取网站的 nginx 配置", write: false, long_running: false, params: P_WEB_DOMAIN, run: tools::web::config },
    ToolSpec { name: "web.update_config", domain: "web", summary: "覆盖网站的 nginx 配置(保存后自动 reload)", write: true, long_running: false, params: P_WEB_UPDATE_CONFIG, run: tools::web::update_config },
    ToolSpec { name: "web.https", domain: "web", summary: "查看网站 HTTPS 状态", write: false, long_running: false, params: P_WEB_DOMAIN, run: tools::web::https },
    ToolSpec { name: "web.set_https", domain: "web", summary: "开启或关闭网站 HTTPS", write: true, long_running: false, params: P_WEB_HTTPS, run: tools::web::set_https },
    ToolSpec { name: "web.ssl", domain: "web", summary: "申请 Let's Encrypt 证书(异步)", write: true, long_running: true, params: P_WEB_SSL, run: tools::web::ssl },
    // 编排
    ToolSpec { name: "compose.list", domain: "compose", summary: "列出 Compose 编排", write: false, long_running: false, params: P_COMPOSE_LIST, run: tools::compose::list },
    ToolSpec { name: "compose.info", domain: "compose", summary: "编排详情:文件、容器、端口、环境变量", write: false, long_running: false, params: P_COMPOSE_INFO, run: tools::compose::info },
    ToolSpec { name: "compose.test", domain: "compose", summary: "新建前预检:名称、yaml 语法与重名(不落盘)", write: false, long_running: false, params: P_COMPOSE_TEST, run: tools::compose::test },
    ToolSpec { name: "compose.create", domain: "compose", summary: "用内联 yaml 新建编排(异步)", write: true, long_running: true, params: P_COMPOSE_CREATE, run: tools::compose::create },
    ToolSpec { name: "compose.update", domain: "compose", summary: "覆盖编排主文件并重建(异步)", write: true, long_running: true, params: P_COMPOSE_UPDATE, run: tools::compose::update },
    ToolSpec { name: "compose.up", domain: "compose", summary: "docker compose up -d", write: true, long_running: false, params: P_COMPOSE_NAME, run: tools::compose::up },
    ToolSpec { name: "compose.down", domain: "compose", summary: "docker compose down", write: true, long_running: false, params: P_COMPOSE_NAME, run: tools::compose::down },
    ToolSpec { name: "compose.restart", domain: "compose", summary: "docker compose restart", write: true, long_running: false, params: P_COMPOSE_NAME, run: tools::compose::restart },
    ToolSpec { name: "compose.stop", domain: "compose", summary: "docker compose stop", write: true, long_running: false, params: P_COMPOSE_NAME, run: tools::compose::stop },
    // 防火墙
    ToolSpec { name: "firewall.status", domain: "firewall", summary: "防火墙状态与后端设置", write: false, long_running: false, params: &[], run: tools::firewall::status },
    ToolSpec { name: "firewall.operate", domain: "firewall", summary: "启停 / 重启防火墙,Ping 开关", write: true, long_running: false, params: P_FW_OPERATE, run: tools::firewall::operate },
    ToolSpec { name: "firewall.list", domain: "firewall", summary: "列出防火墙规则(新旧 API 自动适配)", write: false, long_running: false, params: P_FW_LIST, run: tools::firewall::list },
    ToolSpec { name: "firewall.port.add", domain: "firewall", summary: "添加端口规则", write: true, long_running: false, params: P_FW_PORT_ADD, run: tools::firewall::port_add },
    ToolSpec { name: "firewall.port.delete", domain: "firewall", summary: "删除端口规则", write: true, long_running: false, params: P_FW_PORT_DEL, run: tools::firewall::port_delete },
    ToolSpec { name: "firewall.ip.add", domain: "firewall", summary: "添加 IP 规则", write: true, long_running: false, params: P_FW_IP_ADD, run: tools::firewall::ip_add },
    ToolSpec { name: "firewall.ip.delete", domain: "firewall", summary: "删除 IP 规则", write: true, long_running: false, params: P_FW_IP_DEL, run: tools::firewall::ip_delete },
    ToolSpec { name: "firewall.forward.add", domain: "firewall", summary: "添加端口转发", write: true, long_running: false, params: P_FW_FWD, run: tools::firewall::forward_add },
    ToolSpec { name: "firewall.forward.delete", domain: "firewall", summary: "删除端口转发", write: true, long_running: false, params: P_FW_FWD_DEL, run: tools::firewall::forward_delete },
    ToolSpec { name: "firewall.batch_add", domain: "firewall", summary: "批量放行端口", write: true, long_running: false, params: P_FW_BATCH, run: tools::firewall::batch_add },
    ToolSpec { name: "firewall.docker.status", domain: "firewall", summary: "Docker 端口守护状态", write: false, long_running: false, params: &[], run: tools::firewall::docker_status },
    ToolSpec { name: "firewall.docker.ports", domain: "firewall", summary: "列出 Docker 已发布端口与防护策略", write: false, long_running: false, params: &[], run: tools::firewall::docker_ports },
    ToolSpec { name: "firewall.docker.sync", domain: "firewall", summary: "同步 Docker 端口防护规则", write: true, long_running: false, params: &[], run: tools::firewall::docker_sync },
    ToolSpec { name: "firewall.docker.operate", domain: "firewall", summary: "Docker 端口守护的初始化 / 绑定 / 解绑", write: true, long_running: false, params: P_FW_DOCKER_OPERATE, run: tools::firewall::docker_operate },
    ToolSpec { name: "firewall.docker.apply", domain: "firewall", summary: "放行或拒绝已发布端口的来源", write: true, long_running: false, params: P_FW_DOCKER_APPLY, run: tools::firewall::docker_apply },
    ToolSpec { name: "firewall.docker.policy_delete", domain: "firewall", summary: "删除 Docker 端口防护策略", write: true, long_running: false, params: P_FW_UUID, run: tools::firewall::docker_policy_delete },
    // 兜底
    ToolSpec { name: "key.list", domain: "key", summary: "列出面板上的 API Key", write: false, long_running: false, params: P_KEY_LIST, run: tools::system::key_list },
    ToolSpec { name: "key.create", domain: "key", summary: "在面板上创建 API Key", write: true, long_running: false, params: P_KEY_CREATE, run: tools::system::key_create },
    ToolSpec { name: "key.revoke", domain: "key", summary: "吊销 API Key", write: true, long_running: false, params: P_KEY_REVOKE, run: tools::system::key_revoke },
    ToolSpec { name: "api.routes", domain: "api", summary: "面板 API 路由清单(内置 766 条 + 运行时 Swagger)", write: false, long_running: false, params: P_API_ROUTES, run: tools::system::api_routes },
    ToolSpec { name: "api.describe", domain: "api", summary: "查看指定 API 的定义与请求模型", write: false, long_running: false, params: P_API_DESCRIBE, run: tools::system::api_describe },
    ToolSpec { name: "api.request", domain: "api", summary: "直接调用任意面板 API(响应自动脱敏)", write: true, long_running: false, params: P_API_REQUEST, run: tools::system::api_request },
];

/// 按名字查找工具。
pub fn find(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// 所有域(按注册顺序去重)。
pub fn domains() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for tool in TOOLS {
        if !out.contains(&tool.domain) {
            out.push(tool.domain);
        }
    }
    out
}

/// 在写工具里做名称纠错:未知名字时给出最接近的候选。
pub fn suggestions(name: &str) -> Vec<&'static str> {
    let lower = name.to_ascii_lowercase();
    let mut hits: Vec<(usize, &'static str)> = TOOLS
        .iter()
        .map(|tool| {
            let score = common_prefix(&lower, tool.name);
            (score, tool.name)
        })
        .filter(|(score, _)| *score >= 3)
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    hits.into_iter().take(3).map(|(_, name)| name).collect()
}

fn common_prefix(a: &str, b: &str) -> usize {
    a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count()
}
