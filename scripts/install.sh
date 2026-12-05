#!/bin/sh
# 安装 fkChaoxing 的预编译版本（Linux x86_64 / macOS Intel、Apple Silicon）。
#
# 用法：
#   curl -fsSL https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.sh -o /tmp/fk-install.sh
#   sh /tmp/fk-install.sh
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

die() {
    printf '错误：%s\n' "$*" >&2
    exit 1
}

case "${1:-}" in
    -h | --help)
        cat <<'EOF'
安装 fkChaoxing 的预编译版本（Linux x86_64 / macOS Intel、Apple Silicon）。

用法：
  curl -fsSL https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.sh -o /tmp/fk-install.sh
  sh /tmp/fk-install.sh

可选环境变量：
  FKCHAOXING_INSTALL_DIR  安装目录（默认 ~/.local/bin）
  FKCHAOXING_BASE_URL     下载地址前缀（默认 GitHub 最新 release）
  FKCHAOXING_REPO         GitHub 仓库（默认 7z0423arsenova/fkChaoxing）
EOF
        exit 0
        ;;
    '') ;;
    *) die "未知参数：$1（用 --help 查看用法）" ;;
esac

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
