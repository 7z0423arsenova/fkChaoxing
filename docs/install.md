# 安装 fkChaoxing

## 直接下载预编译版本（推荐，不需要 Rust）

Linux（x86_64）或 macOS（Intel / Apple Silicon）：

```sh
curl -fsSL https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.sh -o /tmp/fk-install.sh
sh /tmp/fk-install.sh
```

脚本会从 GitHub 最新 release 下载对应平台的压缩包，校验 `SHA256SUMS`，装到 `~/.local/bin`，并创建一个 `fk` 短命令。想换目录：

```sh
FKCHAOXING_INSTALL_DIR="$HOME/bin" sh /tmp/fk-install.sh
```

Windows（x86_64）在 PowerShell 里执行：

```powershell
# Windows PowerShell 5.1 如果报 TLS 错误，先执行这一行
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

irm https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.ps1 -OutFile $env:TEMP\fk-install.ps1
powershell -ExecutionPolicy Bypass -File $env:TEMP\fk-install.ps1
```

脚本会装到 `%LOCALAPPDATA%\fkChaoxing\bin`，创建 `fk.cmd`，并把这个目录加入用户 PATH。也可以直接到 [Releases](https://github.com/7z0423arsenova/fkChaoxing/releases) 下载 zip/tar.gz 手动解压。

预编译包目前覆盖：Linux x86_64、macOS x86_64 / aarch64、Windows x86_64。其他平台请从源码安装。

## 从源码安装

从源码编译和运行本项目需要 **Rust 1.85 或更新版本**（见 `Cargo.toml`）。

## 安装 Rust

Linux 或 macOS 打开终端，运行 [Rust 官方安装命令](https://rust-lang.org/tools/install)：

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

按安装程序提示完成后，重新打开终端。Windows 请到 [Rust 安装页](https://rust-lang.org/tools/install) 下载适合电脑架构的 `rustup-init.exe` 并运行；如果提示安装 Visual Studio C++ Build Tools，请按提示安装，然后重新打开 PowerShell。macOS 如果编译时报缺少链接器，可运行 `xcode-select --install` 安装命令行工具；Linux 遇到相同问题时按发行版说明安装 C 编译器。

检查版本：

```sh
rustc --version
cargo --version
```

## 安装到 PATH

在项目根目录执行：

```sh
cargo install --path . --locked
```

程序会装到 `~/.cargo/bin`（Windows 是 `%USERPROFILE%\.cargo\bin`），重新打开终端后可以直接运行 `fkChaoxing`。

想再短一点，可以加一个别名：

```sh
# bash / zsh：写入 ~/.bashrc 或 ~/.zshrc
alias fk=fkChaoxing
```

```powershell
# PowerShell：写入 $PROFILE
Set-Alias fk fkChaoxing
```

之后 `fk courses`、`fk study`、`fk hw` 就能用。不想装到 PATH 也可以继续用 `cargo build --release`，产物在 `./target/release/fkChaoxing`。

配置文件默认会依次查找：当前目录 `config.ini`、可执行文件目录、系统配置目录（Linux `~/.config/fkChaoxing/`，macOS `~/Library/Application Support/fkChaoxing/`，Windows `%APPDATA%\fkChaoxing\`）。放在这些位置就不用每次写 `-c`。

## 验证码识别（可选）

需要自动识别学习通反爬图片验证码时，不需要额外安装：识别模型已经编进程序，也不会联网下载。在 `config.ini` 中设置 `[captcha] enabled = true` 即可。它只处理图片字符验证码，滑块、人脸等验证仍需在浏览器完成。

## 卸载

卸载前先退出正在运行的任务。不管是预编译安装还是 `cargo install --path .` 安装，都可以用安装脚本一键卸载（默认保留配置与运行数据）：

Linux / macOS：

```sh
curl -fsSL https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.sh -o /tmp/fk-install.sh
sh /tmp/fk-install.sh --uninstall
```

Windows PowerShell：

```powershell
irm https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.ps1 -OutFile $env:TEMP\fk-install.ps1
powershell -ExecutionPolicy Bypass -File $env:TEMP\fk-install.ps1 -Uninstall
```

如果本地有仓库，可以直接执行 `sh scripts/install.sh --uninstall` 或 `powershell -ExecutionPolicy Bypass -File scripts/install.ps1 -Uninstall`。如需连同系统配置目录（`config.ini`、`cookies.txt`、`cache.json`、日志）一起清空，加上 `--purge`（Linux/macOS）或 `-Purge`（Windows）。

手动卸载命令见 [README 的「清理与卸载」](../README.md#清理与卸载)。

装好后回到[命令行教程](cli.md)继续。
