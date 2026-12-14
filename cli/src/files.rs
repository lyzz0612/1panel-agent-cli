//! 面板主机文件读写(openspec panel-files)。
//!
//! 写操作都走面板的结构化接口:`files/save` 会记文件历史,`files/del` 进回收站,
//! 因此每次写都能用 `files log` / `files restore` 找回。

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

use crate::client::PanelClient;
use crate::commands::request;
use crate::logs::{fetch_pages, PageOptions};
use crate::output::{self, emit_json, human_bytes, short_time, str_of};
use crate::session::resolve;

fn client(profile: &str) -> Result<PanelClient> {
    let session = resolve(profile)?;
    PanelClient::from_session(&session)
}

/// 面板路径都是 Linux 绝对路径;拒绝相对路径,避免误操作到面板进程的工作目录。
fn remote(path: &str) -> Result<String> {
    let p = path.trim();
    if !p.starts_with('/') {
        return Err(anyhow!("远程路径必须是绝对路径(以 / 开头): {path:?}"));
    }

    if p.len() > 1 {
        return Ok(p.trim_end_matches('/').to_string());
    }
    Ok(p.to_string())
}

fn basename(path: &str) -> &str {
    path.rsplit('/').find(|s| !s.is_empty()).unwrap_or(path)
}

fn exists(client: &PanelClient, path: &str) -> Result<bool> {
    let v = request(client, "POST", "api/v2/files/check", Some(&json!({ "path": path })))?;
    Ok(v.as_bool().unwrap_or(false))
}

/// 取路径信息(可选展开目录)。面板 `files/search` 有两个坑:
/// - 路径不存在时回 200 + 空 `path`;
/// - 路径是文件时**静默返回它的父目录**。
///
/// 所以必须核对返回的 `path` 与请求一致;不一致时以 `files/content` 确认是文件。
/// 否则 `rm <文件>` 会把父目录删掉。
fn stat(client: &PanelClient, path: &str, body: Value) -> Result<Value> {
    let data = request(client, "POST", "api/v2/files/search", Some(&body)).map_err(|e| not_found_hint(e, path))?;
    let got = str_of(&data, "path");
    if got.is_empty() {
        return Err(anyhow!("路径不存在: {path}"));
    }

    if got == path {
        return Ok(data);
    }

    // 返回了别的路径:按文件取一次元信息(isDetail 不读内容)
    let info = request(client, "POST", "api/v2/files/content", Some(&json!({ "path": path, "isDetail": true })))
        .map_err(|e| not_found_hint(e, path))?;
    if str_of(&info, "path") != path {
        return Err(anyhow!("无法确认路径 {path}(面板返回了 {got})"));
    }
    Ok(info)
}

// ===================== 读 =====================

pub struct LsOptions {
    pub all: bool,
    pub long: bool,
    pub page: i64,
    pub page_size: i64,
    pub json: bool,
}

pub fn ls(profile: &str, path: &str, opts: &LsOptions) -> Result<()> {
    let path = remote(path)?;
    let client = client(profile)?;
    let body = json!({
        "path": path,
        "expand": true,
        "showHidden": opts.all,
        "page": opts.page,
        "pageSize": opts.page_size,
        "sortBy": "name",
        "sortOrder": "ascending",
    });
    let data = stat(&client, &path, body)?;

    // 传的是文件:面板返回文件自身
    if !data["isDir"].as_bool().unwrap_or(false) {
        return Err(anyhow!("{path} 是文件,不是目录。查看内容请用 `files read {path}`"));
    }

    let items = data["items"].as_array().cloned().unwrap_or_default();
    let total = data["itemTotal"].as_i64().unwrap_or(items.len() as i64);
    if opts.json {
        let slim: Vec<Value> = items.iter().map(slim_entry).collect();
        let mut doc = output::list_doc(slim, total);
        doc["path"] = json!(path);
        return emit_json(&doc);
    }

    if items.is_empty() {
        println!("(空目录)");
        return Ok(());
    }

    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|it| {
            let name = display_name(it);
            if !opts.long {
                return vec![name];
            }

            vec![
                format!("{}{}", if it["isDir"].as_bool().unwrap_or(false) { "d" } else { "-" }, str_of(it, "mode")),
                format!("{}:{}", str_of(it, "user"), str_of(it, "group")),
                if it["isDir"].as_bool().unwrap_or(false) { "-".into() } else { human_bytes(it["size"].as_f64().unwrap_or(0.0)) },
                short_time(str_of(it, "modTime")),
                name,
            ]
        })
        .collect();
    if opts.long {
        output::table(&["权限", "属主", "大小", "修改时间", "名称"], &rows);
    } else {
        for r in &rows {
            println!("{}", r[0]);
        }
    }

    let shown = items.len() as i64;
    if total > shown {
        eprintln!("(第 {} 页,本页 {shown} 项,共 {total} 项;用 --page 翻页)", opts.page);
    }
    Ok(())
}

fn display_name(it: &Value) -> String {
    let name = str_of(it, "name");
    if it["isSymlink"].as_bool().unwrap_or(false) {
        return format!("{name} -> {}", str_of(it, "linkPath"));
    }

    if it["isDir"].as_bool().unwrap_or(false) {
        return format!("{name}/");
    }
    name.to_string()
}

/// `--json` 只保留目录项的关键字段。
fn slim_entry(it: &Value) -> Value {
    json!({
        "name": it["name"],
        "path": it["path"],
        "isDir": it["isDir"],
        "isSymlink": it["isSymlink"],
        "linkPath": it["linkPath"],
        "size": it["size"],
        "mode": it["mode"],
        "user": it["user"],
        "group": it["group"],
        "modTime": it["modTime"],
    })
}

/// 面板对不存在的路径报 `ErrLinkPathNotFound` 一类本地化文本;统一翻成「路径不存在」。
fn not_found_hint(e: anyhow::Error, path: &str) -> anyhow::Error {
    let text = format!("{e:#}");
    let missing = ["不存在", "no such file", "not found", "找不到"].iter().any(|k| text.contains(k));
    if missing {
        return anyhow!("路径不存在: {path}\n{text}");
    }
    e
}

pub fn tree(profile: &str, path: &str, depth: u8, with_size: bool, all: bool, json_out: bool) -> Result<()> {
    if !(1..=2).contains(&depth) {
        return Err(anyhow!("--depth 只能是 1 或 2(面板一次最多展开 2 层;更深请对子目录再执行 files tree)"));
    }

    let path = remote(path)?;
    let client = client(profile)?;
    let body = json!({ "path": path, "expand": true, "showHidden": all, "page": 1, "pageSize": 1000 });
    let data = request(&client, "POST", "api/v2/files/tree", Some(&body))?;
    let Some(root) = data.as_array().and_then(|a| a.first()).cloned() else {
        return Err(anyhow!("路径不存在: {path}"));
    };

    let sizes: Vec<(String, i64)> = if with_size {
        request(&client, "POST", "api/v2/files/depth/size", Some(&json!({ "path": path })))?
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|s| (str_of(s, "path").to_string(), s["size"].as_i64().unwrap_or(0)))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    if json_out {
        let mut doc = prune(&root, depth);
        if with_size {
            doc["sizes"] = json!(sizes.iter().map(|(p, s)| json!({"path": p, "size": s})).collect::<Vec<_>>());
        }
        return emit_json(&doc);
    }

    println!("{}/", str_of(&root, "path"));
    let size_of = |p: &str| sizes.iter().find(|(sp, _)| sp == p).map(|(_, s)| *s);
    render_tree(&root, "", 1, depth, &size_of);
    Ok(())
}

/// 截到指定深度,去掉面板的随机 id。
fn prune(node: &Value, depth: u8) -> Value {
    let children: Vec<Value> = if depth == 0 {
        Vec::new()
    } else {
        node["children"]
            .as_array()
            .map(|c| c.iter().map(|ch| prune(ch, depth - 1)).collect())
            .unwrap_or_default()
    };
    json!({
        "name": node["name"],
        "path": node["path"],
        "isDir": node["isDir"],
        "children": children,
    })
}

fn render_tree(node: &Value, prefix: &str, level: u8, depth: u8, size_of: &dyn Fn(&str) -> Option<i64>) {
    let children = node["children"].as_array().cloned().unwrap_or_default();
    let last = children.len().saturating_sub(1);
    for (i, ch) in children.iter().enumerate() {
        let (branch, next) = if i == last { ("└── ", "    ") } else { ("├── ", "│   ") };
        let is_dir = ch["isDir"].as_bool().unwrap_or(false);
        let size = match size_of(str_of(ch, "path")) {
            Some(s) if level == 1 && is_dir => format!("  [{}]", human_bytes(s as f64)),
            _ => String::new(),
        };
        println!("{prefix}{branch}{}{}{size}", str_of(ch, "name"), if is_dir { "/" } else { "" });
        if is_dir && level < depth {
            render_tree(ch, &format!("{prefix}{next}"), level + 1, depth, size_of);
        }
    }
}

pub struct ReadOptions {
    pub lines: Option<String>,
    pub tail: Option<usize>,
    pub head: usize,
    pub out: Option<PathBuf>,
    pub json: bool,
}

/// 解析 `--lines A-B`(1 起,含两端);`A-` 表示到末尾。
fn parse_line_range(raw: &str) -> Result<(usize, Option<usize>)> {
    let bad = || anyhow!("--lines 格式应为 起-止,如 10-40 或 100-(到末尾)");
    let (a, b) = raw.split_once('-').ok_or_else(bad)?;
    let start: usize = a.trim().parse().map_err(|_| bad())?;
    if start == 0 {
        return Err(bad());
    }

    let end = match b.trim() {
        "" => None,
        s => Some(s.parse::<usize>().map_err(|_| bad())?),
    };
    if end.is_some_and(|e| e < start) {
        return Err(bad());
    }
    Ok((start, end))
}

/// 按选项从全文中截取 (起始行号, 行)。
fn select_lines<'a>(all: &'a [&'a str], opts: &ReadOptions) -> Result<(usize, Vec<&'a str>)> {
    if let Some(raw) = &opts.lines {
        let (start, end) = parse_line_range(raw)?;
        let end = end.unwrap_or(all.len()).min(all.len());
        if start > all.len() {
            return Ok((start, Vec::new()));
        }
        return Ok((start, all[start - 1..end].to_vec()));
    }

    if let Some(n) = opts.tail {
        let from = all.len().saturating_sub(n);
        return Ok((from + 1, all[from..].to_vec()));
    }

    Ok((1, all.iter().take(opts.head).copied().collect()))
}

pub fn read(profile: &str, path: &str, opts: &ReadOptions) -> Result<()> {
    let path = remote(path)?;
    let client = client(profile)?;

    // 全量落盘:走下载通路,保证字节一致
    if let Some(out) = &opts.out {
        let n = client.download_to(&path, out).map_err(|e| not_found_hint(e, &path))?;
        eprintln!("已保存 {path} → {}({})", out.display(), human_bytes(n as f64));
        return Ok(());
    }

    let data = request(&client, "POST", "api/v2/files/content", Some(&json!({ "path": path })))
        .map_err(|e| read_error_hint(e, &path))?;
    if data["isDir"].as_bool().unwrap_or(false) {
        return Err(anyhow!("{path} 是目录。列目录请用 `files ls {path}`"));
    }

    let content = str_of(&data, "content");
    let all: Vec<&str> = content.lines().collect();
    let (start, picked) = select_lines(&all, opts)?;

    if opts.json {
        return emit_json(&json!({
            "path": path,
            "size": data["size"],
            "totalLines": all.len(),
            "startLine": start,
            "lines": picked,
        }));
    }

    let width = (start + picked.len()).to_string().len().max(3);
    for (i, line) in picked.iter().enumerate() {
        println!("{:>width$}  {line}", start + i);
    }

    let shown_all = start == 1 && picked.len() == all.len();
    if !shown_all {
        eprintln!(
            "({path} 共 {} 行,显示第 {}-{} 行;全文用 --out <本地文件> 保存,或用 --lines / --tail 选范围)",
            all.len(),
            start,
            start + picked.len().saturating_sub(1)
        );
    }
    Ok(())
}

fn read_error_hint(e: anyhow::Error, path: &str) -> anyhow::Error {
    let text = format!("{e:#}");
    let binary = ["ErrFileCanNotRead", "无法读取", "不支持预览", "can not read", "cannot read", "not supported"]
        .iter()
        .any(|k| text.contains(k));
    if binary {
        return anyhow!("{path} 不是可直接显示的文本(二进制或设备文件)。请用 `files download {path}` 下载\n{text}");
    }

    let large = ["ErrFileToLarge", "过大", "too large"].iter().any(|k| text.contains(k));
    if large {
        return anyhow!("{path} 超过 10MB,面板不提供在线读取。请用 `files download {path}` 下载后查看\n{text}");
    }
    not_found_hint(e, path)
}

pub struct GrepOptions {
    pub recursive: bool,
    pub ignore_case: bool,
    pub word: bool,
    pub regex: bool,
    pub extensions: Vec<String>,
    pub max_files: i64,
    pub json: bool,
}

pub fn grep(profile: &str, pattern: &str, dir: &str, opts: &GrepOptions) -> Result<()> {
    let dir = remote(dir)?;
    let client = client(profile)?;
    let extensions: Vec<String> = opts
        .extensions
        .iter()
        .map(|e| if e.starts_with('.') { e.clone() } else { format!(".{e}") })
        .collect();
    let body = json!({
        "path": dir,
        "query": pattern,
        "containSub": opts.recursive,
        "matchCase": !opts.ignore_case,
        "wholeWord": opts.word,
        "useRegex": opts.regex,
        "extensions": extensions,
        "maxItems": opts.max_files,
    });
    let data = request(&client, "POST", "api/v2/files/ai-search", Some(&body)).map_err(|e| {
        let text = format!("{e:#}");
        if text.contains("目录不存在") || text.contains("ErrPathNotFound") {
            return anyhow!("{dir} 不存在或不是目录。files grep 的搜索范围必须是目录\n{text}");
        }
        e
    })?;

    let hits = data["hits"].as_array().cloned().unwrap_or_default();
    let scanned = data["contentScannedFiles"].as_i64().unwrap_or(0);
    let truncated = data["truncated"].as_bool().unwrap_or(false) || data["contentHitsTruncated"].as_bool().unwrap_or(false);

    if opts.json {
        let total = hits.len() as i64;
        let mut doc = output::list_doc(hits, total);
        doc["scannedFiles"] = json!(scanned);
        doc["truncated"] = json!(truncated);
        return emit_json(&doc);
    }

    for h in &hits {
        println!("{}:{}: {}", str_of(h, "path"), h["line"].as_i64().unwrap_or(0), str_of(h, "text"));
    }
    if hits.is_empty() {
        eprintln!("(未找到匹配;扫描 {scanned} 个文件{})", if opts.recursive { "" } else { ",未包含子目录,可加 -r" });
    } else {
        eprintln!("({} 处匹配,扫描 {scanned} 个文件)", hits.len());
    }
    if truncated {
        eprintln!("提示: 结果或扫描范围被截断,可缩小目录、加 --ext 过滤或调大 --max-files");
    }
    Ok(())
}

pub fn download(profile: &str, path: &str, local: Option<&Path>) -> Result<()> {
    let path = remote(path)?;
    let target = match local {
        Some(p) if p.is_dir() => p.join(basename(&path)),
        Some(p) => p.to_path_buf(),
        None => PathBuf::from(basename(&path)),
    };
    let client = client(profile)?;
    let n = client.download_to(&path, &target).map_err(|e| not_found_hint(e, &path))?;
    println!("已下载 {path} → {}({})", target.display(), human_bytes(n as f64));
    Ok(())
}

// ===================== 写 =====================

/// 写入后取「回到写入前」的历史记录。面板存的是写之前的内容。
fn latest_save_history(client: &PanelClient, path: &str) -> Option<Value> {
    let body = json!({ "page": 1, "pageSize": 1, "scope": "current", "path": path, "operation": "save" });
    let data = request(client, "POST", "api/v2/files/history/search", Some(&body)).ok()?;
    data["items"].as_array()?.first().cloned()
}

pub fn write(profile: &str, path: &str, file: &str, create: bool) -> Result<()> {
    let path = remote(path)?;
    // 先读本地内容,坏文件不发任何请求
    let content = crate::payload::read_text(file)?;
    let client = client(profile)?;

    let existed = exists(&client, &path)?;
    if !existed && !create {
        return Err(anyhow!("{path} 不存在。要新建文件请加 --create"));
    }

    if !existed {
        request(&client, "POST", "api/v2/files", Some(&json!({ "path": path, "isDir": false })))?;
    }

    let before = if existed { latest_save_history(&client, &path).map(|h| h["id"].clone()) } else { None };
    request(&client, "POST", "api/v2/files/save", Some(&json!({ "path": path, "content": content })))?;
    println!(
        "已写入 {path}({}{})",
        human_bytes(content.len() as f64),
        if existed { "" } else { ",新建" }
    );

    if !existed {
        return Ok(());
    }

    // 有新的 save 记录才说明面板记下了写入前的版本
    match latest_save_history(&client, &path) {
        Some(h) if Some(&h["id"]) != before.as_ref() => {
            println!("回滚到写入前: 1panel-agent-cli files restore {}", h["id"]);
        }
        _ => eprintln!("提示: 本次没有产生文件历史(内容与原文件相同,或面板关闭了文件历史),无法用 files restore 回到写入前"),
    }
    Ok(())
}

pub fn upload(profile: &str, local: &Path, remote_dir: &str) -> Result<()> {
    let dir = remote(remote_dir)?;
    if !local.is_file() {
        return Err(anyhow!("本地文件不存在或不是文件: {}", local.display()));
    }

    let client = client(profile)?;
    let resp = client.upload_file(&dir, local, true)?;
    let status = resp.status().as_u16();
    let text = resp.text().unwrap_or_default();
    let ok = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["code"].as_i64()) == Some(200);
    if !ok {
        return Err(crate::commands::panel_error(status, &text, "api/v2/files/upload"));
    }

    let name = local.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = std::fs::metadata(local).map(|m| m.len()).unwrap_or(0);
    println!("已上传 {} → {dir}/{name}({})", local.display(), human_bytes(size as f64));
    Ok(())
}

pub fn mkdir(profile: &str, path: &str) -> Result<()> {
    let path = remote(path)?;
    let client = client(profile)?;
    if exists(&client, &path)? {
        println!("已存在: {path}");
        return Ok(());
    }

    request(&client, "POST", "api/v2/files", Some(&json!({ "path": path, "isDir": true })))?;
    println!("已创建目录 {path}");
    Ok(())
}

pub fn mv(profile: &str, src: &str, dst: &str) -> Result<()> {
    let src = remote(src)?;
    let dst = remote(dst)?;
    let client = client(profile)?;
    if !exists(&client, &src)? {
        return Err(anyhow!("源路径不存在: {src}"));
    }

    if exists(&client, &dst)? {
        return Err(anyhow!("目标已存在: {dst}(不会覆盖;请先换个名字或删掉目标)"));
    }

    request(&client, "POST", "api/v2/files/rename", Some(&json!({ "oldName": src, "newName": dst })))?;
    println!("已移动 {src} → {dst}");
    Ok(())
}

pub fn rm(profile: &str, paths: &[String], force: bool) -> Result<()> {
    let client = client(profile)?;
    let recycle = request(&client, "GET", "api/v2/files/recycle/status", None)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    let recycle_on = recycle == "Enable";
    if !recycle_on && !force {
        return Err(anyhow!("面板回收站已关闭,删除将不可恢复。确认要永久删除请加 --force"));
    }

    // 先全部校验,避免删到一半才发现后面的路径有问题
    let mut targets = Vec::new();
    for p in paths {
        let p = remote(p)?;
        if p == "/" {
            return Err(anyhow!("拒绝删除根目录"));
        }

        let info = stat(&client, &p, json!({ "path": p, "expand": false }))?;
        targets.push((p, info["isDir"].as_bool().unwrap_or(false)));
    }

    for (p, is_dir) in &targets {
        request(&client, "POST", "api/v2/files/del", Some(&json!({ "path": p, "isDir": is_dir, "forceDelete": false })))?;
        let kind = if *is_dir { "目录" } else { "文件" };
        if recycle_on {
            println!("已移入回收站: {p}({kind})");
        } else {
            println!("已永久删除: {p}({kind})");
        }
    }
    if recycle_on {
        eprintln!("可在面板「文件 → 回收站」恢复");
    }
    Ok(())
}

// ===================== 历史与回滚 =====================

pub fn log(profile: &str, path: Option<&str>, page: &PageOptions, json_out: bool) -> Result<()> {
    let client = client(profile)?;
    let base = match path {
        Some(p) => json!({ "scope": "current", "path": remote(p)? }),
        None => json!({ "scope": "all" }),
    };
    let (items, total, _) = fetch_pages(&client, "api/v2/files/history/search", &base, page)?;

    if json_out {
        return emit_json(&output::list_doc(items, total));
    }

    if items.is_empty() {
        println!("(没有文件历史{})", if path.is_some() { ";该文件可能未通过面板编辑过,或面板关闭了文件历史" } else { "" });
        return Ok(());
    }

    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|h| {
            let op = str_of(h, "operation");
            let detail = match op {
                "rename" | "move" => format!("{} → {}", str_of(h, "sourcePath"), str_of(h, "targetPath")),
                _ => str_of(h, "currentPath").to_string(),
            };
            vec![
                h["id"].as_i64().unwrap_or(0).to_string(),
                short_time(str_of(h, "createdAt")),
                op_label(op).to_string(),
                human_bytes(h["contentSize"].as_f64().unwrap_or(0.0)),
                detail,
            ]
        })
        .collect();
    output::table(&["ID", "时间", "操作", "大小", "路径"], &rows);
    println!("\n共 {total} 条。每条记录保存的是该次操作之前的内容;`files show <ID>` 查看,`files restore <ID>` 恢复");
    Ok(())
}

fn op_label(op: &str) -> &str {
    match op {
        "save" => "保存",
        "restore" => "恢复",
        "rename" => "改名",
        "move" => "移动",
        other => other,
    }
}

pub fn show(profile: &str, id: u64, json_out: bool) -> Result<()> {
    let client = client(profile)?;
    let data = request(&client, "POST", "api/v2/files/history/content", Some(&json!({ "id": id })))
        .map_err(|e| history_id_hint(e, id))?;

    if json_out {
        return emit_json(&json!({
            "id": data["id"],
            "path": data["path"],
            "currentPath": data["currentPath"],
            "operation": data["operation"],
            "createdAt": data["createdAt"],
            "content": data["content"],
        }));
    }

    eprintln!(
        "(历史 {id}:{} {} 之前的内容,当前位置 {})",
        short_time(str_of(&data, "createdAt")),
        op_label(str_of(&data, "operation")),
        str_of(&data, "currentPath")
    );
    print!("{}", str_of(&data, "content"));
    if !str_of(&data, "content").ends_with('\n') {
        println!();
    }
    Ok(())
}

pub fn restore(profile: &str, id: u64) -> Result<()> {
    let client = client(profile)?;
    let data = request(&client, "POST", "api/v2/files/history/restore", Some(&json!({ "id": id })))
        .map_err(|e| history_id_hint(e, id))?;
    println!("已恢复 {} 到历史 {id} 的内容", str_of(&data, "path"));
    eprintln!("恢复前的内容也记入了文件历史,可用 `files log {}` 找回", str_of(&data, "path"));
    Ok(())
}

fn history_id_hint(e: anyhow::Error, id: u64) -> anyhow::Error {
    let text = format!("{e:#}");
    if text.contains("record not found") || text.contains("记录不存在") {
        return anyhow!("历史记录 {id} 不存在。用 `files log <路径>` 查看可用的记录\n{text}");
    }

    if text.contains("参数错误") || text.contains("ErrInvalidParams") {
        return anyhow!("历史记录 {id} 不是内容版本(改名/移动记录无法恢复,只能恢复「保存」「恢复」记录)\n{text}");
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_paths_must_be_absolute() {
        assert_eq!(remote("/opt/app/").unwrap(), "/opt/app");
        assert_eq!(remote("/").unwrap(), "/");
        assert!(remote("opt/app").is_err());
        assert!(remote("C:\\x").is_err());
        assert_eq!(basename("/opt/app/a.yml"), "a.yml");
    }

    #[test]
    fn line_ranges() {
        assert_eq!(parse_line_range("10-40").unwrap(), (10, Some(40)));
        assert_eq!(parse_line_range("5-").unwrap(), (5, None));
        assert!(parse_line_range("0-3").is_err());
        assert!(parse_line_range("9-3").is_err());
        assert!(parse_line_range("abc").is_err());
    }

    fn opts(lines: Option<&str>, tail: Option<usize>, head: usize) -> ReadOptions {
        ReadOptions { lines: lines.map(str::to_string), tail, head, out: None, json: false }
    }

    #[test]
    fn line_selection() {
        let all = ["a", "b", "c", "d", "e"];
        assert_eq!(select_lines(&all, &opts(Some("2-3"), None, 200)).unwrap(), (2, vec!["b", "c"]));
        assert_eq!(select_lines(&all, &opts(Some("4-"), None, 200)).unwrap(), (4, vec!["d", "e"]));
        assert_eq!(select_lines(&all, &opts(Some("3-99"), None, 200)).unwrap(), (3, vec!["c", "d", "e"]));
        assert_eq!(select_lines(&all, &opts(Some("9-10"), None, 200)).unwrap().1.len(), 0);
        assert_eq!(select_lines(&all, &opts(None, Some(2), 200)).unwrap(), (4, vec!["d", "e"]));
        assert_eq!(select_lines(&all, &opts(None, None, 2)).unwrap(), (1, vec!["a", "b"]));
    }

    #[test]
    fn tree_prune_limits_depth() {
        let node = json!({"name":"r","path":"/r","isDir":true,"id":"x","children":[
            {"name":"a","path":"/r/a","isDir":true,"children":[{"name":"b","path":"/r/a/b","isDir":false,"children":null}]}
        ]});
        let one = prune(&node, 1);
        assert_eq!(one["children"][0]["name"], "a");
        assert_eq!(one["children"][0]["children"], json!([]));
        assert!(one.get("id").is_none());
        let two = prune(&node, 2);
        assert_eq!(two["children"][0]["children"][0]["name"], "b");
    }

    #[test]
    fn history_error_hints() {
        let e = history_id_hint(anyhow!("面板返回错误 (code=500): record not found"), 9).to_string();
        assert!(e.contains("不存在"), "{e}");
        let e = history_id_hint(anyhow!("参数错误"), 9).to_string();
        assert!(e.contains("不是内容版本"), "{e}");
    }
}
