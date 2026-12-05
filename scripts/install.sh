#!/bin/sh
# 安装或卸载 fkChaoxing（Linux x86_64 / macOS Intel、Apple Silicon）。
#
# 安装：
#   curl -fsSL https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.sh -o /tmp/fk-install.sh
#   sh /tmp/fk-install.sh
#
# 卸载（同时清理预编译安装与 cargo install 版本，默认保留配置与数据）：
#   sh /tmp/fk-install.sh --uninstall
#   sh /tmp/fk-install.sh --uninstall --purge   # 同时删除系统配置与缓存目录
#
# 可选环境变量：
#   FKCHAOXING_INSTALL_DIR  安装目录（默认 ~/.local/bin）
#   FKCHAOXING_BASE_URL     下载地址前缀（默认 GitHub 最新 release）
#   FKCHAOXING_REPO         GitHub 仓库（默认 7z0423arsenova/fkChaoxing）

set -eu

REPO="${FKCHAOXING_REPO:-7z0423arsenova/fkChaoxing}"
BASE="${FKCHAOXING_BASE_URL:-https://github.com/${REPO}/releases/latest/download}"
INSTALL_DIR="${FKCHAOXING_INSTALL_DIR:-$HOME/.local/bin}"
BIN="fkChaoxing"
MODE="install"
PURGE=0

die() {
    printf '错误：%s\n' "$*" >&2
    exit 1
}

usage() {
    cat <<'EOF'
安装或卸载 fkChaoxing（Linux x86_64 / macOS Intel、Apple Silicon）。

用法：
  sh install.sh                       下载并安装最新预编译版本
  sh install.sh --uninstall           卸载预编译版本与 cargo install 版本（保留配置和数据）
  sh install.sh --uninstall --purge   卸载并同时删除系统配置与运行数据目录

可选环境变量：
  FKCHAOXING_INSTALL_DIR  安装目录（默认 ~/.local/bin）
  FKCHAOXING_BASE_URL     下载地址前缀（默认 GitHub 最新 release）
  FKCHAOXING_REPO         GitHub 仓库（默认 7z0423arsenova/fkChaoxing）
EOF
}

config_dir() {
    case "$(uname -s)" in
        Darwin) printf '%s/Library/Application Support/fkChaoxing' "$HOME" ;;
        *) printf '%s/fkChaoxing' "${XDG_CONFIG_HOME:-$HOME/.config}" ;;
    esac
}

uninstall() {
    removed=0
    if [ -e "$INSTALL_DIR/$BIN" ] || [ -L "$INSTALL_DIR/$BIN" ]; then
        rm -f "$INSTALL_DIR/$BIN"
        printf '已删除：%s\n' "$INSTALL_DIR/$BIN"
        removed=1
    fi
    if [ -L "$INSTALL_DIR/fk" ]; then
        target="$(readlink "$INSTALL_DIR/fk" 2>/dev/null || true)"
        case "$target" in
            *"$BIN")
                rm -f "$INSTALL_DIR/fk"
                printf '已删除短命令：%s\n' "$INSTALL_DIR/fk"
                removed=1
                ;;
        esac
    fi
    if command -v cargo >/dev/null 2>&1; then
        cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin/$BIN"
        if [ -e "$cargo_bin" ] || cargo install --list 2>/dev/null | grep -q '^fkchaoxing '; then
            if cargo uninstall fkchaoxing; then
                printf '已通过 cargo uninstall 移除 fkchaoxing\n'
                removed=1
            fi
        fi
    fi

    cfg_dir="$(config_dir)"
    if [ "$PURGE" -eq 1 ]; then
        if [ -d "$cfg_dir" ]; then
            rm -rf "$cfg_dir"
            printf '已删除配置与运行数据目录：%s\n' "$cfg_dir"
            removed=1
        fi
    elif [ -d "$cfg_dir" ]; then
        printf '\n已保留配置与运行数据目录：%s\n' "$cfg_dir"
        printf '如需一并删除（不可恢复），运行：\n  rm -rf "%s"\n' "$cfg_dir"
    fi

    if [ "$removed" -eq 0 ]; then
        printf '未在 %s 或 cargo 中发现已安装的 %s。\n' "$INSTALL_DIR" "$BIN"
    else
        printf '\n卸载完成。如果之前手动配置过 shell 别名（alias fk=fkChaoxing）或补全文件，请按需从 ~/.bashrc / ~/.zshrc 中移除。\n'
    fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        -h | --help)
            usage
            exit 0
            ;;
        --uninstall)
            MODE="uninstall"
            ;;
        --purge)
            PURGE=1
            ;;
        *)
            die "未知参数：$1（用 --help 查看用法）"
            ;;
    esac
    shift
done

if [ "$MODE" = "uninstall" ]; then
    uninstall
    exit 0
fi

if [ "$PURGE" -eq 1 ]; then
    die "--purge 只能和 --uninstall 一起使用"
fi

command -v curl >/dev/null 2>&1 || die "需要 curl"
command -v tar >/dev/null 2>&1 || die "需要 tar"

os="$(uname -s)"
arch="$(uname -m)"
case "$os" in
    Linux)
        case "$arch" in
            x86_64 | amd64) target="x86_64-unknown-linux-gnu" ;;
            *) die "暂不提供 ${arch} 的 Linux 预编译包；请用 cargo install --path . 从源码安装" ;;
        esac
        ;;
    Darwin)
        case "$arch" in
            arm64 | aarch64) target="aarch64-apple-darwin" ;;
            x86_64) target="x86_64-apple-darwin" ;;
            *) die "暂不提供 ${arch} 的 macOS 预编译包；请用 cargo install --path . 从源码安装" ;;
        esac
        ;;
    *)
        die "暂不支持 ${os}；Windows 请用 scripts/install.ps1，其他系统请从源码安装"
        ;;
esac

name="${BIN}-${target}"
asset="${name}.tar.gz"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM

printf '下载 %s/%s\n' "$BASE" "$asset"
curl -fsSL "$BASE/$asset" -o "$tmp/$asset" || die "下载失败：$BASE/$asset"
curl -fsSL "$BASE/SHA256SUMS" -o "$tmp/SHA256SUMS" || die "下载 SHA256SUMS 失败"

expected="$(awk -v name="$asset" '$2 == name { print $1; exit }' "$tmp/SHA256SUMS")"
[ -n "$expected" ] || die "SHA256SUMS 里没有 $asset"

if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "$tmp/$asset" | awk '{ print $1 }')"
elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "$tmp/$asset" | awk '{ print $1 }')"
else
    die "需要 sha256sum 或 shasum 来校验下载"
fi
[ "$actual" = "$expected" ] || die "校验失败：$asset 的 SHA256 不匹配"

tar -xzf "$tmp/$asset" -C "$tmp" || die "解压失败"
mkdir -p "$INSTALL_DIR"
install -m 0755 "$tmp/$name/$BIN" "$INSTALL_DIR/$BIN"
ln -sf "$INSTALL_DIR/$BIN" "$INSTALL_DIR/fk"

printf '\n已安装：%s\n' "$INSTALL_DIR/$BIN"
printf '短命令：%s\n' "$INSTALL_DIR/fk"
case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *)
        printf '\n%s 不在 PATH 里。把下面一行加入 ~/.bashrc 或 ~/.zshrc：\n' "$INSTALL_DIR"
        printf '  export PATH="%s:$PATH"\n' "$INSTALL_DIR"
        ;;
esac
printf '\n可以运行：\n  %s/fkChaoxing --help\n  %s/fk courses\n' "$INSTALL_DIR" "$INSTALL_DIR"
