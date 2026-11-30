#!/bin/sh
# 1panel-agent-cli 安装脚本
#
#   curl -fsSL https://github.com/lyzz0612/1panel-agent-cli/releases/latest/download/install.sh | sh
#
# 环境变量:
#   PANEL_VERSION      指定版本(如 2.0.1 或 v2.0.1),默认最新
#   PANEL_INSTALL_DIR  安装目录,默认 ~/.local/bin
#
# 重跑即升级(覆盖同一路径)。Windows 请用 npm 或 mise。
set -eu

REPO="lyzz0612/1panel-agent-cli"
BIN="1panel-agent-cli"

say() { printf '%s\n' "$*" >&2; }
fail() { say "错误: $*"; exit 1; }

need() { command -v "$1" >/dev/null 2>&1 || fail "缺少命令 $1"; }

detect_target() {
  os=$(uname -s)
  arch=$(uname -m)
  case "$os" in
    Linux)
      case "$arch" in
        x86_64 | amd64) echo "x86_64-unknown-linux-musl" ;;
        aarch64 | arm64) echo "aarch64-unknown-linux-musl" ;;
        *) fail "不支持的 Linux 架构: $arch" ;;
      esac ;;
    Darwin)
      case "$arch" in
        x86_64) echo "x86_64-apple-darwin" ;;
        arm64 | aarch64) echo "aarch64-apple-darwin" ;;
        *) fail "不支持的 macOS 架构: $arch" ;;
      esac ;;
    MINGW* | MSYS* | CYGWIN*)
      fail "Windows 请用: npm i -g @lyzz0612/1panel-agent-cli  或  mise use -g github:$REPO" ;;
    *) fail "不支持的系统: $os" ;;
  esac
}

download() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 3 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -O "$2" "$1"
  else
    fail "需要 curl 或 wget"
  fi
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    fail "需要 sha256sum 或 shasum 来校验下载"
  fi
}

main() {
  need tar
  need uname

  target=$(detect_target)
  asset="$BIN-$target.tar.gz"

  version="${PANEL_VERSION:-}"
  if [ -n "$version" ]; then
    version="v${version#v}"
    base="https://github.com/$REPO/releases/download/$version"
  else
    base="https://github.com/$REPO/releases/latest/download"
  fi

  dir="${PANEL_INSTALL_DIR:-$HOME/.local/bin}"
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT INT TERM

  say "下载 $base/$asset"
  download "$base/$asset" "$tmp/$asset"
  download "$base/SHA256SUMS" "$tmp/SHA256SUMS"

  expected=$(awk -v f="$asset" '$2 == f || $2 == "*"f {print $1}' "$tmp/SHA256SUMS")
  [ -n "$expected" ] || fail "SHA256SUMS 里没有 $asset"
  actual=$(sha256_of "$tmp/$asset")
  [ "$expected" = "$actual" ] || fail "校验失败: $asset 期望 $expected,实际 $actual"

  tar -xzf "$tmp/$asset" -C "$tmp"
  [ -f "$tmp/$BIN" ] || fail "归档里没有 $BIN"

  mkdir -p "$dir"
  # 先写临时文件再 mv:覆盖正在运行的旧版本也安全
  cp "$tmp/$BIN" "$dir/.$BIN.new"
  chmod 755 "$dir/.$BIN.new"
  mv -f "$dir/.$BIN.new" "$dir/$BIN"

  say "已安装: $dir/$BIN ($("$dir/$BIN" --version 2>/dev/null || echo '版本未知'))"
  case ":$PATH:" in
    *":$dir:"*) ;;
    *) say "提示: $dir 不在 PATH 中,请加入: export PATH=\"$dir:\$PATH\"" ;;
  esac
}

main "$@"
