//! 内容型入参与输出落盘(openspec cli-payload-input)。
//!
//! 大段内容一律从文件或 stdin 读,不经过命令行参数:避免 shell 吞引号、
//! 命令行长度上限与多行文本被改写。

use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// 读内容文件:`-` 表示 stdin;剥 UTF-8 BOM;必须是合法 UTF-8。
pub fn read_text(path: &str) -> Result<String> {
    let bytes = read_bytes(path)?;
    decode_text(bytes, path)
}

fn read_bytes(path: &str) -> Result<Vec<u8>> {
    if path == "-" {
        let mut buf = Vec::new();
        std::io::stdin().read_to_end(&mut buf).context("读取 stdin 失败")?;
        return Ok(buf);
    }

    let p = Path::new(path);
    if !p.exists() {
        return Err(anyhow!("文件不存在: {path}"));
    }

    if p.is_dir() {
        return Err(anyhow!("需要文件,但 {path} 是目录"));
    }

    fs::read(p).with_context(|| format!("读取文件失败: {path}"))
}

fn decode_text(bytes: Vec<u8>, label: &str) -> Result<String> {
    let bytes = match bytes.strip_prefix(BOM) {
        Some(rest) => rest.to_vec(),
        None => bytes,
    };
    String::from_utf8(bytes).map_err(|e| {
        anyhow!(
            "{} 不是合法的 UTF-8 文本(第 {} 字节处),请先转成 UTF-8 再传入",
            if label == "-" { "stdin" } else { label },
            e.utf8_error().valid_up_to()
        )
    })
}

/// 读 JSON 请求体文件,本地校验;错误带行列号。
pub fn read_json(path: &str) -> Result<Value> {
    let text = read_text(path)?;
    parse_json(&text, path)
}

fn parse_json(text: &str, label: &str) -> Result<Value> {
    serde_json::from_str(text).map_err(|e| {
        anyhow!(
            "{label} 不是合法的 JSON: 第 {} 行第 {} 列: {e}",
            e.line(),
            e.column()
        )
    })
}

/// 解析 `--body` 字面值;对 `@file` 写法给出改用 `--body-file` 的提示。
pub fn parse_body_literal(raw: &str) -> Result<Value> {
    serde_json::from_str(raw).map_err(|e| {
        let hint = if raw.trim_start().starts_with('@') {
            "\n不支持 `@文件` 写法(PowerShell 会把 @ 当作语法),请改用 --body-file <路径>"
        } else {
            "\nPowerShell 等 shell 可能吞掉引号;内容较长或含引号时请改用 --body-file <路径>"
        };
        anyhow!("--body 不是合法的 JSON: {e}{hint}")
    })
}

/// 本地落盘的前置检查:父目录必须存在(不替用户建目录)。
pub fn ensure_parent(path: &Path) -> Result<()> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => return Ok(()),
    };
    if !parent.is_dir() {
        return Err(anyhow!("目标目录不存在: {}", parent.display()));
    }
    Ok(())
}

pub fn tmp_path(path: &Path) -> std::path::PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".part");
    std::path::PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("pac-payload-{}-{name}", std::process::id()))
    }

    #[test]
    fn strips_bom_and_accepts_empty() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFkey: v".to_vec(), "f").unwrap(), "key: v");
        assert_eq!(decode_text(Vec::new(), "f").unwrap(), "");
    }

    #[test]
    fn rejects_invalid_utf8_with_path() {
        let e = decode_text(vec![b'a', 0xFF, b'b'], "./x.yml").unwrap_err().to_string();
        assert!(e.contains("./x.yml") && e.contains("UTF-8") && e.contains("第 1 字节"), "{e}");
    }

    #[test]
    fn json_errors_carry_line_and_column() {
        let e = parse_json("{\n  \"a\": 1,\n  oops\n}", "req.json").unwrap_err().to_string();
        assert!(e.contains("req.json") && e.contains("第 3 行"), "{e}");
        assert_eq!(parse_json("{\"a\":1}", "x").unwrap()["a"], 1);
    }

    #[test]
    fn at_file_syntax_gets_hint() {
        let e = parse_body_literal("@req.json").unwrap_err().to_string();
        assert!(e.contains("--body-file"), "{e}");
        assert!(parse_body_literal("{\"page\":1}").is_ok());
    }

    #[test]
    fn missing_and_directory_inputs_fail_early() {
        let missing = tmp("missing.txt");
        let e = read_text(missing.to_str().unwrap()).unwrap_err().to_string();
        assert!(e.contains("不存在"), "{e}");
        let e = read_text(std::env::temp_dir().to_str().unwrap()).unwrap_err().to_string();
        assert!(e.contains("目录"), "{e}");
    }

    #[test]
    fn parent_dir_must_exist() {
        assert!(ensure_parent(Path::new("local.txt")).is_ok());
        assert!(ensure_parent(&std::env::temp_dir().join("x.txt")).is_ok());
        let orphan = tmp("no-such-dir").join("f.txt");
        assert!(ensure_parent(&orphan).unwrap_err().to_string().contains("目录不存在"));
    }
}
