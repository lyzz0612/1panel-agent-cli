#!/usr/bin/env bash
# 1panel-agent-cli 云环境安装 + profile 配置脚本
#
# 用法:
#   PANEL_URL=https://panel.example.com:41394 \
#   PANEL_API_KEY=xxxx \
#   bash install-1panel-agent-cli.sh
#
# 必填环境变量:
#   PANEL_URL        面板地址(优先);兼容 ONEPANEL_URL。可带安全入口路径,会被 CLI 去掉
#   PANEL_API_KEY    API Key 明文(优先);兼容 ONEPANEL_API_KEY。建议放「敏感变量」
#
# 可选环境变量:
#   ONEPANEL_PROFILE       profile 名,默认 default
#   ONEPANEL_VERSION       固定版本,如 2.1.2(兼容 PANEL_VERSION);默认最新
#   ONEPANEL_INSTALL_DIR   安装目录(兼容 PANEL_INSTALL_DIR);默认 /usr/local/bin(可写时)否则 ~/.local/bin
#   ONEPANEL_SOURCE_DIR    cargo 回退构建时的仓库根目录(含 cli/Cargo.toml)
#   ONEPANEL_FORCE_INSTALL 1 = 即使已安装也重新下载/构建
#   ONEPANEL_VERIFY        0 = 跳过安装后的在线只读自检(doctor)
#   PANEL_KEY_ID / PANEL_KEY_SIGN / PANEL_INSECURE / PANEL_NODE / PANEL_LANGUAGE
#                          与 CLI 同名,提供时一并写入 profile
#
# 行为:优先下载 GitHub Release 对应平台的 tar.gz 并按 SHA256SUMS 校验;
#       下载或校验失败时回退 cargo build --release --locked(构建产物放临时目录,不污染仓库)。
#       配置通过 CLI 的 `config set` 写入 ~/.config/1panel-agent-cli/<profile>.json(0600)。
#       脚本幂等:重复执行只会覆盖同样的值;已安装且版本匹配时跳过下载。
#       API Key 只经 stdin 传给 CLI,不打印、不落日志。
set -euo pipefail
umask 077

REPO="lyzz0612/1panel-agent-cli"
BIN="1panel-agent-cli"
SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" 2>/dev/null && pwd) || SCRIPT_DIR=$(pwd)

log() { printf '[%s] %s\n' "$BIN" "$*" >&2; }
warn() { printf '[%s] 警告: %s\n' "$BIN" "$*" >&2; }
die() {
  printf '[%s] 错误: %s\n' "$BIN" "$*" >&2
  exit 1
}

TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/1panel-agent-cli.XXXXXX") || die "无法创建临时目录"
cleanup() { rm -rf "$TMP_DIR"; }
trap cleanup EXIT
trap 'cleanup; exit 130' INT TERM

# ---------------------------------------------------------------- 参数解析

[ -n "${HOME:-}" ] || die "HOME 未设置,无法确定配置目录"

PANEL_URL_VALUE="${PANEL_URL:-}"
[ -n "$PANEL_URL_VALUE" ] || PANEL_URL_VALUE="${ONEPANEL_URL:-}"
API_KEY_VALUE="${PANEL_API_KEY:-}"
[ -n "$API_KEY_VALUE" ] || API_KEY_VALUE="${ONEPANEL_API_KEY:-}"

KEY_ID_VALUE="${PANEL_KEY_ID:-${ONEPANEL_KEY_ID:-}}"
SIGN_VALUE="${PANEL_KEY_SIGN:-${ONEPANEL_KEY_SIGN:-}}"
INSECURE_VALUE="${PANEL_INSECURE:-${ONEPANEL_INSECURE:-}}"
NODE_VALUE="${PANEL_NODE:-${ONEPANEL_NODE:-}}"
LANGUAGE_VALUE="${PANEL_LANGUAGE:-${ONEPANEL_LANGUAGE:-}}"

PROFILE="${ONEPANEL_PROFILE:-default}"
[ -n "${PROFILE//[[:space:]]/}" ] || PROFILE="default"
case "$PROFILE" in
  */* | *\\*) die "ONEPANEL_PROFILE 不能包含 / 或 \\: $PROFILE" ;;
esac

VERSION_RAW="${ONEPANEL_VERSION:-${PANEL_VERSION:-}}"
VERSION=""
[ -n "$VERSION_RAW" ] && VERSION="v${VERSION_RAW#v}"

INSTALL_DIR="${ONEPANEL_INSTALL_DIR:-${PANEL_INSTALL_DIR:-}}"
if [ -z "$INSTALL_DIR" ]; then
  if [ -w /usr/local/bin ] 2>/dev/null; then
    INSTALL_DIR=/usr/local/bin
  else
    INSTALL_DIR="$HOME/.local/bin"
  fi
fi

FORCE_INSTALL="${ONEPANEL_FORCE_INSTALL:-0}"
VERIFY="${ONEPANEL_VERIFY:-1}"

[ -n "$PANEL_URL_VALUE" ] || die "缺少面板地址。请设置环境变量 PANEL_URL(或 ONEPANEL_URL),例如 https://panel.example.com:41394"
[ -n "$API_KEY_VALUE" ] || die "缺少 API Key。请设置敏感变量 PANEL_API_KEY(或 ONEPANEL_API_KEY)"

# ---------------------------------------------------------------- 安装

detect_target() {
  local os arch
  os=$(uname -s 2>/dev/null || echo unknown)
  arch=$(uname -m 2>/dev/null || echo unknown)
  case "$os" in
    Linux)
      case "$arch" in
        x86_64 | amd64) echo "x86_64-unknown-linux-musl" ;;
        aarch64 | arm64) echo "aarch64-unknown-linux-musl" ;;
        *)
          warn "不支持的 Linux 架构: $arch"
          return 1
          ;;
      esac
      ;;
    Darwin)
      case "$arch" in
        x86_64) echo "x86_64-apple-darwin" ;;
        arm64 | aarch64) echo "aarch64-apple-darwin" ;;
        *)
          warn "不支持的 macOS 架构: $arch"
          return 1
          ;;
      esac
      ;;
    MINGW* | MSYS* | CYGWIN* | Windows_NT)
      warn "Windows 请改用 npm: npm i -g @lyzz0612/1panel-agent-cli"
      return 1
      ;;
    *)
      warn "不支持的系统: $os"
      return 1
      ;;
  esac
}

fetch() {
  local url=$1 out=$2
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 2 --connect-timeout 15 --max-time 300 -o "$out" "$url"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -O "$out" "$url"
  else
    warn "需要 curl 或 wget 才能下载"
    return 1
  fi
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    return 1
  fi
}

place_binary() {
  local src=$1
  [ -f "$src" ] || {
    warn "找不到待安装的二进制: $src"
    return 1
  }
  if ! mkdir -p "$INSTALL_DIR" 2>/dev/null || [ ! -w "$INSTALL_DIR" ]; then
    warn "安装目录不可写: $INSTALL_DIR(可用 ONEPANEL_INSTALL_DIR 指定其他可写目录)"
    return 1
  fi
  cp -f "$src" "$INSTALL_DIR/.$BIN.new" || return 1
  chmod 755 "$INSTALL_DIR/.$BIN.new" || return 1
  mv -f "$INSTALL_DIR/.$BIN.new" "$INSTALL_DIR/$BIN" || return 1
  chmod 755 "$INSTALL_DIR/$BIN" || return 1
}

install_from_release() {
  local target asset base expected actual
  target=$(detect_target) || return 1
  asset="$BIN-$target.tar.gz"
  if [ -n "$VERSION" ]; then
    base="https://github.com/$REPO/releases/download/$VERSION"
  else
    base="https://github.com/$REPO/releases/latest/download"
  fi

  log "下载 $base/$asset"
  fetch "$base/$asset" "$TMP_DIR/$asset" || {
    warn "预编译产物下载失败"
    return 1
  }
  fetch "$base/SHA256SUMS" "$TMP_DIR/SHA256SUMS" || {
    warn "SHA256SUMS 下载失败,无法校验"
    return 1
  }

  expected=$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1; exit }' "$TMP_DIR/SHA256SUMS")
  [ -n "$expected" ] || {
    warn "SHA256SUMS 中没有 $asset"
    return 1
  }
  actual=$(sha256_of "$TMP_DIR/$asset") || {
    warn "缺少 sha256sum / shasum,无法校验下载"
    return 1
  }
  [ "$expected" = "$actual" ] || {
    warn "SHA256 校验失败(期望 $expected,实际 $actual)"
    return 1
  }

  tar -xzf "$TMP_DIR/$asset" -C "$TMP_DIR" || {
    warn "解压失败: $asset"
    return 1
  }
  place_binary "$TMP_DIR/$BIN"
}

find_source_dir() {
  local root candidate
  root="${ONEPANEL_SOURCE_DIR:-}"
  if [ -n "$root" ]; then
    if [ -f "$root/cli/Cargo.toml" ]; then
      echo "$root/cli"
      return 0
    fi
    if [ -f "$root/Cargo.toml" ]; then
      echo "$root"
      return 0
    fi
    return 1
  fi
  for candidate in "$SCRIPT_DIR/cli" "$SCRIPT_DIR"/*/cli; do
    if [ -f "$candidate/Cargo.toml" ] &&
      grep -q '^name *= *"panel_agent_cli"' "$candidate/Cargo.toml" 2>/dev/null; then
      echo "$candidate"
      return 0
    fi
  done
  return 1
}

clone_source() {
  local dest="$TMP_DIR/src"
  command -v git >/dev/null 2>&1 || {
    warn "未安装 git,无法拉取源码"
    return 1
  }
  log "克隆 $REPO 源码用于构建"
  git clone --depth 1 "https://github.com/$REPO.git" "$dest" >"$TMP_DIR/clone.log" 2>&1 || {
    warn "git clone 失败:"
    tail -n 5 "$TMP_DIR/clone.log" >&2 || true
    return 1
  }
  [ -f "$dest/cli/Cargo.toml" ] || {
    warn "仓库里没有 cli/Cargo.toml"
    return 1
  }
  echo "$dest/cli"
}

install_from_source() {
  local src manifest built
  command -v cargo >/dev/null 2>&1 || {
    warn "未安装 cargo(Rust 工具链),无法回退源码构建"
    return 1
  }
  if src=$(find_source_dir); then
    :
  elif src=$(clone_source); then
    :
  else
    return 1
  fi

  manifest="$src/Cargo.toml"
  log "从源码构建: cargo build --release --locked ($manifest)"
  # 构建目录放临时目录,不在仓库里留下 target/
  if ! cargo build --release --locked --manifest-path "$manifest" --target-dir "$TMP_DIR/target" \
    >"$TMP_DIR/build.log" 2>&1; then
    warn "cargo 构建失败,最后 20 行日志:"
    tail -n 20 "$TMP_DIR/build.log" >&2 || true
    return 1
  fi
  built="$TMP_DIR/target/release/$BIN"
  [ -x "$built" ] || {
    warn "构建产物不存在: $built"
    return 1
  }
  place_binary "$built"
}

binary_version() { "$1" --version 2>/dev/null | head -n 1 || true; }

version_matches() {
  local current=$1
  [ -n "$current" ] || return 1
  [ -n "$VERSION" ] || return 0
  [ "$current" = "$BIN ${VERSION#v}" ]
}

CLI_BIN="$INSTALL_DIR/$BIN"
need_install=1
if [ "$FORCE_INSTALL" = "1" ]; then
  log "ONEPANEL_FORCE_INSTALL=1,强制重新安装"
elif [ -x "$CLI_BIN" ]; then
  current=$(binary_version "$CLI_BIN")
  if version_matches "$current"; then
    need_install=0
    log "已安装 $current,跳过下载($CLI_BIN)"
  fi
elif command -v "$BIN" >/dev/null 2>&1; then
  found=$(command -v "$BIN")
  current=$(binary_version "$found")
  if version_matches "$current"; then
    CLI_BIN="$found"
    need_install=0
    log "PATH 中已有 $current,跳过下载($found)"
  fi
fi

if [ "$need_install" = "1" ]; then
  if install_from_release; then
    :
  else
    warn "预编译产物不可用,回退到 cargo 构建"
    install_from_source ||
      die "安装失败:预编译下载与 cargo 构建均不可用。请检查网络/代理,或安装 Rust 工具链后重试,或用 ONEPANEL_SOURCE_DIR 指向仓库根目录"
  fi
  [ -x "$CLI_BIN" ] || die "安装后仍找不到可执行文件: $CLI_BIN"
  installed=$(binary_version "$CLI_BIN")
  [ -n "$installed" ] || die "$CLI_BIN 无法执行(可能是平台/架构不匹配)"
  log "已安装: $installed ($CLI_BIN)"
fi

ensure_path() {
  local dir=$1 rc changed=0
  case ":$PATH:" in
    *":$dir:"*) return 0 ;;
  esac
  export PATH="$dir:$PATH"
  for rc in "$HOME/.profile" "$HOME/.bashrc"; do
    if [ ! -f "$rc" ]; then
      # 只创建 ~/.profile(登录 shell 会读),不凭空造 .bashrc
      [ "$rc" = "$HOME/.profile" ] || continue
      : >"$rc" 2>/dev/null || continue
    fi
    if grep -qF '1panel-agent-cli:path' "$rc" 2>/dev/null &&
      grep -qF "$dir" "$rc" 2>/dev/null; then
      continue
    fi
    {
      printf '\n# 1panel-agent-cli:path\n'
      printf 'case ":$PATH:" in *":%s:"*) ;; *) export PATH="%s:$PATH" ;; esac\n' "$dir" "$dir"
    } >>"$rc" 2>/dev/null && changed=1
  done
  [ "$changed" = "1" ] && log "已把 $dir 写进 PATH 配置(~/.profile / ~/.bashrc)"
  return 0
}

[ "$CLI_BIN" = "$INSTALL_DIR/$BIN" ] && ensure_path "$INSTALL_DIR"

# ---------------------------------------------------------------- 写 profile

CONFIG_DIR="$HOME/.config/1panel-agent-cli"
PROFILE_FILE="$CONFIG_DIR/$PROFILE.json"
mkdir -p "$CONFIG_DIR" || die "无法创建配置目录: $CONFIG_DIR"
chmod 700 "$CONFIG_DIR" 2>/dev/null || true

log "写入 profile \"$PROFILE\" -> $PROFILE_FILE"

set_cfg() {
  local key=$1
  shift
  "$CLI_BIN" --profile "$PROFILE" config set "$key" "$@" >/dev/null ||
    die "写入配置项 $key 失败(profile $PROFILE)"
}

# 先写非敏感项,最后写 key:前面的校验失败时不会留下半套凭据
set_cfg url "$PANEL_URL_VALUE"
[ -n "$KEY_ID_VALUE" ] && set_cfg key-id "$KEY_ID_VALUE"
[ -n "$SIGN_VALUE" ] && set_cfg sign "$SIGN_VALUE"
[ -n "$INSECURE_VALUE" ] && set_cfg insecure "$INSECURE_VALUE"
[ -n "$NODE_VALUE" ] && set_cfg node "$NODE_VALUE"
[ -n "$LANGUAGE_VALUE" ] && set_cfg language "$LANGUAGE_VALUE"

# API Key 只走 stdin,不进命令行参数、不进 shell 历史、不进日志
printf '%s' "$API_KEY_VALUE" | "$CLI_BIN" --profile "$PROFILE" config set key - >/dev/null ||
  die "写入 API Key 失败(profile $PROFILE)"

[ -f "$PROFILE_FILE" ] || die "配置未生成: $PROFILE_FILE(检查 $CLI_BIN 是否为可用的 1panel-agent-cli)"
chmod 600 "$PROFILE_FILE" 2>/dev/null || warn "无法把 $PROFILE_FILE 权限收紧为 0600"
PERM=$(stat -c %a "$PROFILE_FILE" 2>/dev/null || stat -f %Lp "$PROFILE_FILE" 2>/dev/null || true)
case "$PERM" in
  600) ;;
  "") warn "无法读取 $PROFILE_FILE 的权限,请自行确认其为 600" ;;
  *) warn "配置文件权限为 $PERM,建议 chmod 600 $PROFILE_FILE" ;;
esac

# 离线核对:config show 会把 API Key 显示为掩码,并把每项来源标出来
"$CLI_BIN" --profile "$PROFILE" config show >"$TMP_DIR/show.out" 2>&1 ||
  die "读取 profile 失败: $PROFILE"
cat "$TMP_DIR/show.out" >&2
grep -Eq '^[[:space:]]+url[[:space:]]+https?://' "$TMP_DIR/show.out" ||
  die "配置里没有读到有效的面板地址,请检查上面的 config show 输出"

# ---------------------------------------------------------------- 在线只读自检

if [ "$VERIFY" = "0" ]; then
  log "已跳过在线验证(ONEPANEL_VERIFY=0)"
else
  log "在线只读自检: $BIN --profile $PROFILE doctor"
  if command -v timeout >/dev/null 2>&1; then
    timeout 60 "$CLI_BIN" --profile "$PROFILE" doctor >"$TMP_DIR/doctor.out" 2>&1 || true
  else
    "$CLI_BIN" --profile "$PROFILE" doctor >"$TMP_DIR/doctor.out" 2>&1 || true
  fi
  cat "$TMP_DIR/doctor.out" >&2
  if grep -q '环境检查全部通过' "$TMP_DIR/doctor.out"; then
    log "验证通过:面板地址、API Key 与版本兼容性均正常"
  else
    warn "在线验证未通过(profile 已保存,修正后可重跑本脚本或 $BIN --profile $PROFILE doctor)"
    warn "常见原因:面板地址/端口不可达、API Key 无效或 IP 白名单未放行、自签名 HTTPS 需设 PANEL_INSECURE=true"
  fi
fi

log "完成"
log "  二进制: $CLI_BIN ($(binary_version "$CLI_BIN"))"
log "  profile: $PROFILE -> $PROFILE_FILE (权限 ${PERM:-未知})"
