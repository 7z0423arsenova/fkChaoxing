# 源码运行前：安装 Rust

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

## 安装 Python 与 ddddocr（可选）

需要自动识别学习通反爬图片验证码时，再安装 Python 3.9 或更新版本和 ddddocr：

```sh
python -m pip install ddddocr
```

ddddocr 完全在本机离线运行，不需要 API Key。安装后在 `config.ini` 中设置 `[captcha] enabled = true`。如果 `python` 不在 `PATH`，用 `[captcha] python` 指定解释器路径。滑块、人脸等验证仍需在浏览器完成。

装好后回到[命令行教程](cli.md)继续。
