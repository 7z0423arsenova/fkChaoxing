# 发布流程

发布由 [`.github/workflows/release.yml`](../.github/workflows/release.yml) 自动完成，不需要本地打包。

## 1. 改版本号

```sh
# Cargo.toml
version = "0.2.0"
```

提交后打 tag，tag 必须和 `Cargo.toml` 的 `version` 一致（工作流会检查）：

```sh
git tag v0.2.0
git push origin v0.2.0
```

推送 tag 后，GitHub Actions 会：

1. 检查 `v0.2.0` 与 `Cargo.toml` 的 `version`；
2. 并行构建 4 个目标；
3. 打包并生成 `SHA256SUMS`；
4. 创建 GitHub Release 并上传所有文件。

## 2. 产物

| 平台 | 文件 |
| --- | --- |
| Linux x86_64（glibc） | `fkChaoxing-x86_64-unknown-linux-gnu.tar.gz` |
| macOS Intel | `fkChaoxing-x86_64-apple-darwin.tar.gz` |
| macOS Apple Silicon | `fkChaoxing-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `fkChaoxing-x86_64-pc-windows-msvc.zip` |
| 校验和 | `SHA256SUMS` |

压缩包里有可执行文件、`template.ini`、`NOTICE`、`LICENSE` 和 `README.md`。

## 3. 安装

`scripts/install.sh` 和 `scripts/install.ps1` 都用 `releases/latest/download/<固定文件名>`，所以 asset 名字不要改：

```sh
curl -fsSL https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.sh -o /tmp/fk-install.sh
sh /tmp/fk-install.sh
```

```powershell
irm https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.ps1 -OutFile $env:TEMP\fk-install.ps1
powershell -ExecutionPolicy Bypass -File $env:TEMP\fk-install.ps1
```

脚本会校验 `SHA256SUMS`。`FKCHAOXING_INSTALL_DIR` 可以改安装目录；`FKCHAOXING_BASE_URL` 可以指向镜像或本地测试服务器。

## 4. 排错

- **版本不一致**：修改 `Cargo.toml` 的 `version` 后重新打 tag；不要复用已经推送过的 tag。
- **只想重跑构建**：在 Actions 里对失败的 job 点 “Re-run jobs”。
- **macOS 交叉编译**：两个 macOS 目标都在 `macos-latest` 上构建，x86_64 是从当前架构交叉编译的；如果未来 runner 只保留一种架构，workflow 里仍可只改 `runs-on`。
- **Linux 兼容性**：用 `ubuntu-22.04` 构建，生成的二进制要求 glibc 2.35 及以上。
- **release 权限**：workflow 已设置 `permissions: contents: write`；如果仓库禁止 Actions 创建 release，需要在仓库设置里放开。
