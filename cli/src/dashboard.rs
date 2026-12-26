//! 主机与面板概览(openspec panel-observability)。
//!
//! `dashboard` 一次聚合四个只读请求;任一失败只把该段标为不可用。
//! `dashboard history` 读监控序列,`param` 取值按面板 `MonitorSearch` 枚举。

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};

use crate::client::PanelClient;
use crate::commands::request;
use crate::output::{self, emit_json, human_bytes, short_time, str_of};
use crate::session::resolve;

const TOP_N: usize = 3;

fn client(profile: &str) -> Result<PanelClient> {
    let session = resolve(profile)?;
    PanelClient::from_session(&session)
}

/// 四段数据各自的结果;失败时保存错误文本。
struct Sections {
    os: Result<Value>,
    current: Result<Value>,
    top_cpu: Result<Value>,
    top_mem: Result<Value>,
}

impl Sections {
    fn all_failed(&self) -> bool {
        self.os.is_err() && self.current.is_err() && self.top_cpu.is_err() && self.top_mem.is_err()
    }
}

fn fetch(client: &PanelClient, io: &str, net: &str) -> Sections {
    let seg = |s: &str| percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string();
    Sections {
        os: request(client, "GET", "api/v2/dashboard/base/os", None),
        current: request(
            client,
            "GET",
            &format!("api/v2/dashboard/current/{}/{}", seg(io), seg(net)),
            None,
        ),
        top_cpu: request(client, "GET", "api/v2/dashboard/current/top/cpu", None),
        top_mem: request(client, "GET", "api/v2/dashboard/current/top/mem", None),
    }
}

fn top(v: &Value) -> Vec<Value> {
    v.as_array()
        .map(|a| a.iter().take(TOP_N).cloned().collect())
        .unwrap_or_default()
}

/// 把四段结果拼成结构化文档;失败段写成 `{"error": "..."}`。
fn build_doc(s: &Sections) -> Value {
    let mut doc = Map::new();
    let mut put = |key: &str, r: &Result<Value>, f: &dyn Fn(&Value) -> Value| {
        let v = match r {
            Ok(v) => f(v),
            Err(e) => json!({ "error": format!("{e:#}") }),
        };
        doc.insert(key.to_string(), v);
    };

    put("os", &s.os, &|v| v.clone());
    put("current", &s.current, &|v| {
        json!({
            "cpuTotal": v["cpuTotal"],
            "cpuUsedPercent": v["cpuUsedPercent"],
            "load1": v["load1"],
            "load5": v["load5"],
            "load15": v["load15"],
            "loadUsagePercent": v["loadUsagePercent"],
            "memoryTotal": v["memoryTotal"],
            "memoryUsed": v["memoryUsed"],
            "memoryAvailable": v["memoryAvailable"],
            "memoryUsedPercent": v["memoryUsedPercent"],
            "swapMemoryTotal": v["swapMemoryTotal"],
            "swapMemoryUsedPercent": v["swapMemoryUsedPercent"],
            "procs": v["procs"],
            "uptime": v["uptime"],
            "timeSinceUptime": v["timeSinceUptime"],
            "disks": v["diskData"],
        })
    });
    put("topCpu", &s.top_cpu, &|v| Value::Array(top(v)));
    put("topMem", &s.top_mem, &|v| Value::Array(top(v)));
    Value::Object(doc)
}

pub fn show(profile: &str, io: &str, net: &str, json_out: bool) -> Result<()> {
    let client = client(profile)?;
    let sections = fetch(&client, io, net);

    // 全部失败才算命令失败
    if sections.all_failed() {
        let e = sections.os.err().map(|e| format!("{e:#}")).unwrap_or_default();
        return Err(anyhow!("概览数据全部获取失败:\n{e}"));
    }

    let doc = build_doc(&sections);
    if json_out {
        return emit_json(&doc);
    }

    print_human(&doc);
    Ok(())
}

fn f64_of(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

// ===================== MCP 复用入口 =====================

/// 概览文档(与 `dashboard --json` 同一份结构),失败段写成 `{"error": "..."}`。
pub(crate) fn overview_doc(client: &PanelClient, io: &str, net: &str) -> Result<Value> {
    let sections = fetch(client, io, net);
    if sections.all_failed() {
        let e = sections.os.err().map(|e| format!("{e:#}")).unwrap_or_default();
        return Err(anyhow!("概览数据全部获取失败:\n{e}"));
    }
    Ok(build_doc(&sections))
}

/// 监控历史序列(与 `dashboard history --json` 同一份结构)。
pub(crate) fn history_doc(
    client: &PanelClient,
    range: &str,
    param: &str,
    io: &str,
    net: &str,
) -> Result<Value> {
    let param = param.trim().to_lowercase();
    if !PARAMS.contains(&param.as_str()) {
        return Err(anyhow!("param 只能是 {}", PARAMS.join(" / ")));
    }

    let (start, end) = output::parse_range(range, output::now_unix())?;
    let body = json!({
        "param": param,
        "io": io,
        "network": net,
        "startTime": start,
        "endTime": end,
    });
    let data = request(client, "POST", "api/v2/hosts/monitor/search", Some(&body))?;
    let groups = data.as_array().cloned().unwrap_or_default();

    let mut points: Vec<Value> = Vec::new();
    for (group, cols) in columns(&param) {
        let Some(g) = groups.iter().find(|g| str_of(g, "param") == *group) else {
            continue;
        };
        let values = g["value"].as_array().cloned().unwrap_or_default();
        for (i, v) in values.iter().enumerate() {
            if points.len() <= i {
                points.push(json!({ "time": v["createdAt"] }));
            }
            for c in *cols {
                let key = if *group == "base" { c.to_string() } else { format!("{group}.{c}") };
                points[i][key] = v[*c].clone();
            }
        }
    }

    let total = points.len() as i64;
    let mut doc = output::list_doc(points, total);
    doc["param"] = json!(param);
    doc["startTime"] = json!(start);
    doc["endTime"] = json!(end);
    Ok(doc)
}

fn print_human(doc: &Value) {
    let unavailable = |v: &Value| v.get("error").and_then(Value::as_str).map(str::to_string);

    println!("== 主机 ==");
    let os = &doc["os"];
    match unavailable(os) {
        Some(e) => println!("  (不可用: {e})"),
        None => {
            println!("  系统    {} ({}/{})", str_of(os, "prettyDistro"), str_of(os, "os"), str_of(os, "kernelArch"));
            println!("  内核    {}", str_of(os, "kernelVersion"));
        }
    }

    println!("\n== 当前负载 ==");
    let cur = &doc["current"];
    match unavailable(cur) {
        Some(e) => println!("  (不可用: {e})"),
        None => {
            println!(
                "  CPU     {:.1}%  ({} 核)",
                f64_of(&cur["cpuUsedPercent"]),
                cur["cpuTotal"].as_i64().unwrap_or(0)
            );
            println!(
                "  负载    {:.2} / {:.2} / {:.2}  (1/5/15 分钟,占用 {:.1}%)",
                f64_of(&cur["load1"]),
                f64_of(&cur["load5"]),
                f64_of(&cur["load15"]),
                f64_of(&cur["loadUsagePercent"])
            );
            println!(
                "  内存    {:.1}%  ({} / {},可用 {})",
                f64_of(&cur["memoryUsedPercent"]),
                human_bytes(f64_of(&cur["memoryUsed"])),
                human_bytes(f64_of(&cur["memoryTotal"])),
                human_bytes(f64_of(&cur["memoryAvailable"]))
            );
            if f64_of(&cur["swapMemoryTotal"]) > 0.0 {
                println!(
                    "  Swap    {:.1}%  (共 {})",
                    f64_of(&cur["swapMemoryUsedPercent"]),
                    human_bytes(f64_of(&cur["swapMemoryTotal"]))
                );
            }
            println!(
                "  进程    {}    运行时长 {} 天(自 {})",
                cur["procs"].as_i64().unwrap_or(0),
                cur["uptime"].as_i64().unwrap_or(0) / 86400,
                str_of(cur, "timeSinceUptime")
            );

            let disks: Vec<Vec<String>> = cur["disks"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|d| {
                            vec![
                                format!("  {}", str_of(d, "path")),
                                str_of(d, "type").to_string(),
                                format!("{:.1}%", f64_of(&d["usedPercent"])),
                                format!("{} / {}", human_bytes(f64_of(&d["used"])), human_bytes(f64_of(&d["total"]))),
                            ]
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !disks.is_empty() {
                println!();
                output::table(&["  磁盘", "类型", "已用", "容量"], &disks);
            }
        }
    }

    for (title, key) in [("占用 CPU 最高的进程", "topCpu"), ("占用内存最高的进程", "topMem")] {
        println!("\n== {title} ==");
        let v = &doc[key];
        if let Some(e) = unavailable(v) {
            println!("  (不可用: {e})");
            continue;
        }

        let rows: Vec<Vec<String>> = v
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|p| {
                        vec![
                            format!("  {}", p["pid"].as_i64().unwrap_or(0)),
                            format!("{:.1}%", f64_of(&p["percent"])),
                            human_bytes(f64_of(&p["memory"])),
                            str_of(p, "user").to_string(),
                            output::truncate(str_of(p, "cmd"), 60),
                        ]
                    })
                    .collect()
            })
            .unwrap_or_default();
        output::table(&["  PID", "占比", "内存", "用户", "命令"], &rows);
    }
}

// ===================== 历史监控 =====================

/// 面板 `MonitorSearch.param` 的合法值。
const PARAMS: [&str; 6] = ["all", "cpu", "memory", "load", "io", "network"];

/// 每个 param 在返回值中对应的分组与要输出的列。
fn columns(param: &str) -> &'static [(&'static str, &'static [&'static str])] {
    match param {
        "cpu" => &[("base", &["cpu"])],
        "memory" => &[("base", &["memory"])],
        "load" => &[("base", &["cpuLoad1", "cpuLoad5", "cpuLoad15", "loadUsage"])],
        "io" => &[("io", &["read", "write", "count", "time"])],
        "network" => &[("network", &["up", "down"])],
        _ => &[
            ("base", &["cpu", "memory", "cpuLoad1", "loadUsage"]),
            ("io", &["read", "write"]),
            ("network", &["up", "down"]),
        ],
    }
}

pub struct HistoryOptions {
    pub range: String,
    pub param: String,
    pub io: String,
    pub net: String,
    pub json: bool,
}

pub fn history(profile: &str, opts: &HistoryOptions) -> Result<()> {
    let param = opts.param.trim().to_lowercase();
    if !PARAMS.contains(&param.as_str()) {
        return Err(anyhow!("--param 只能是 {}", PARAMS.join(" / ")));
    }

    let (start, end) = output::parse_range(&opts.range, output::now_unix())?;
    let client = client(profile)?;
    let body = json!({
        "param": param,
        "io": opts.io,
        "network": opts.net,
        "startTime": start,
        "endTime": end,
    });
    let data = request(&client, "POST", "api/v2/hosts/monitor/search", Some(&body))?;
    let groups = data.as_array().cloned().unwrap_or_default();

    // 按 param 抽列:每个采样点一行
    let mut points: Vec<Value> = Vec::new();
    let mut headers: Vec<String> = vec!["time".to_string()];
    for (group, cols) in columns(&param) {
        let Some(g) = groups.iter().find(|g| str_of(g, "param") == *group) else {
            continue;
        };
        for c in *cols {
            headers.push(if *group == "base" { c.to_string() } else { format!("{group}.{c}") });
        }
        let values = g["value"].as_array().cloned().unwrap_or_default();
        for (i, v) in values.iter().enumerate() {
            if points.len() <= i {
                points.push(json!({ "time": v["createdAt"] }));
            }
            for c in *cols {
                let key = if *group == "base" { c.to_string() } else { format!("{group}.{c}") };
                points[i][key] = v[*c].clone();
            }
        }
    }

    if opts.json {
        let total = points.len() as i64;
        let mut doc = output::list_doc(points, total);
        doc["param"] = json!(param);
        doc["startTime"] = json!(start);
        doc["endTime"] = json!(end);
        return emit_json(&doc);
    }

    if points.is_empty() {
        println!("({start} ~ {end} 没有监控数据。面板的监控可能未开启,或采样间隔大于该时间范围)");
        return Ok(());
    }

    let rows: Vec<Vec<String>> = points
        .iter()
        .map(|p| {
            headers
                .iter()
                .map(|h| match &p[h] {
                    Value::String(s) if h == "time" => short_time(s),
                    Value::Number(n) => match n.as_f64() {
                        Some(f) if f.fract() != 0.0 => format!("{f:.2}"),
                        _ => n.to_string(),
                    },
                    Value::Null => "-".to_string(),
                    other => other.to_string(),
                })
                .collect()
        })
        .collect();
    let header_refs: Vec<&str> = headers.iter().map(String::as_str).collect();
    output::table(&header_refs, &rows);
    println!("\n共 {} 个采样点({start} ~ {end})", points.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_marks_failed_sections_only() {
        let s = Sections {
            os: Ok(json!({"os": "linux"})),
            current: Err(anyhow!("boom")),
            top_cpu: Ok(json!([{"pid": 1}, {"pid": 2}, {"pid": 3}, {"pid": 4}])),
            top_mem: Ok(json!([])),
        };
        assert!(!s.all_failed());
        let doc = build_doc(&s);
        assert_eq!(doc["os"]["os"], "linux");
        assert_eq!(doc["current"]["error"], "boom");
        assert_eq!(doc["topCpu"].as_array().unwrap().len(), TOP_N);
        assert_eq!(doc["topMem"], json!([]));
    }

    #[test]
    fn all_failed_detected() {
        let s = Sections {
            os: Err(anyhow!("a")),
            current: Err(anyhow!("b")),
            top_cpu: Err(anyhow!("c")),
            top_mem: Err(anyhow!("d")),
        };
        assert!(s.all_failed());
    }

    #[test]
    fn every_param_has_columns() {
        for p in PARAMS {
            assert!(!columns(p).is_empty(), "{p}");
        }
    }
}
