# :computer: fkChaoxing · 超星学习通任务工具

> 超星学习通 Rust 命令行工具，支持课程登录、章节任务、作业/考试导出与提交及多协议大模型答题。首次使用请先看[**新手直接上手**](docs/cli.md#第一部分新手直接上手)，查参数看[**命令与配置文档**](docs/cli.md#第二部分命令与配置文档)。

Linux、macOS 和 Windows 的构建与测试由 [CI](.github/workflows/main.yml) 分别检查。不想装 Rust 的话，可以直接用 [Releases](https://github.com/7z0423arsenova/fkChaoxing/releases) 里的预编译包，或运行 `scripts/install.sh` / `scripts/install.ps1`（见[安装教程](docs/install.md)）。

## 功能

- 课程登录、章节任务：视频、音频、文档、阅读、直播和章节检测答题。
- 题库答题：支持多题库按顺序回退，内置 OpenAI / OpenAI Responses / Anthropic / Gemini 四种原生大模型协议，提供 DeepSeek、智谱、硅基流动、Ollama 等预设。
- 作业题目导出与提交：读取作业列表和题目，导出 Markdown/JSON；可用题库/大模型或手写答案生成作答，确认后提交（默认只预览，不提交）。
- 正式考试抓取与暂存：读取考试试卷（逐题），导出 Markdown/JSON；可用题库/大模型或手写答案，逐题暂存（tempSave，永不交卷，等自然时间结束自动收卷）。
- 可选内置 OCR：自动识别学习通反爬图片验证码，默认关闭；模型随二进制提供，无需安装 Python。

## 快速开始

先按[安装教程](docs/install.md)准备 Rust 1.85 或更新版本，然后在项目根目录安装到 PATH：

```sh
cargo install --path . --locked
```

复制[精简配置模板](template.ini)为 `config.ini` 并填写账号后，直接运行即可：

```sh
fkChaoxing courses
fkChaoxing study
```

`study` / `homework` 没指定课程时会在终端里列出课程让你选。新手一步步配置请看[新手直接上手](docs/cli.md#第一部分新手直接上手)，完整的子命令与配置项速查见[命令与配置文档](docs/cli.md#第二部分命令与配置文档)。

## 配置

配置文件使用 UTF-8 INI 格式，模板见 [`template.ini`](template.ini)。默认会查找当前目录 `config.ini`、可执行文件目录和系统配置目录，具体路径见[命令行教程](docs/cli.md)。常用设置包括：

- `[common]`：账号、课程 ID、倍速、并发章节数、章节检测答题开关。
- `[tiku]`：题库类型、自动提交、覆盖率，以及 AI 接口或本机 Ollama。
- `[captcha]`：可选的内置 OCR 验证码识别。

需要自动识别学习通反爬图片验证码时，在 `config.ini` 中开启即可：

```ini
[captcha]
enabled = true
; max_retries = 6
; delay = 5
```

识别模型（ddddocr 的 `common_old.onnx`）已经编进二进制，不需要安装 Python、ddddocr 或其他依赖，也不会联网下载模型。它只处理图片字符验证码，滑块、人脸等验证仍需在浏览器完成。

## 清理与卸载

卸载前先退出程序，确认没有正在运行的学习任务。

### 一键卸载（同时支持预编译安装与 `cargo install`）

Linux / macOS（若本地已有仓库，可直接运行 `sh scripts/install.sh --uninstall`）：

```sh
curl -fsSL https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.sh -o /tmp/fk-install.sh
sh /tmp/fk-install.sh --uninstall
```

Windows PowerShell（若本地已有仓库，可直接运行 `powershell -ExecutionPolicy Bypass -File scripts/install.ps1 -Uninstall`）：

```powershell
irm https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.ps1 -OutFile $env:TEMP\fk-install.ps1
powershell -ExecutionPolicy Bypass -File $env:TEMP\fk-install.ps1 -Uninstall
```

脚本会自动移除预编译二进制（含短命令 `fk` / `fk.cmd` 与 Windows 用户 PATH 记录）以及 `cargo install` 安装的 `fkchaoxing`，**默认保留配置和运行数据**。如需连同系统配置目录一起删除（不可恢复），在上面命令末尾加上 `--purge`（Linux/macOS）或 `-Purge`（Windows）。

### 手动卸载

Linux / macOS：

```sh
rm -f ~/.local/bin/fkChaoxing ~/.local/bin/fk
cargo uninstall fkchaoxing 2>/dev/null || true
# 如需删除系统配置与缓存目录（不可恢复）：
rm -rf ~/.config/fkChaoxing ~/Library/Application\ Support/fkChaoxing
```

Windows PowerShell：

```powershell
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\fkChaoxing\bin" -ErrorAction SilentlyContinue
cargo uninstall fkchaoxing 2>$null
# 如需删除系统配置与缓存目录（不可恢复）：
Remove-Item -Recurse -Force "$env:APPDATA\fkChaoxing" -ErrorAction SilentlyContinue
```

如果之前手动在 `~/.bashrc`、`~/.zshrc` 或 PowerShell `$PROFILE` 里添加过 `alias fk=fkChaoxing`、`Set-Alias fk fkChaoxing` 或命令补全脚本，按需删掉对应行即可。

### 源码与当前目录运行数据

如果不再需要，直接删除项目目录即可。想保留源码但清理构建产物和当前目录的运行数据，在项目根目录执行：

```sh
cargo clean
rm -rf config.ini config.local.ini cookies.txt cache.json \
  fkChaoxing.log* verification-*.html
```

`cargo clean` 只删除 Rust 构建产物；`config.ini`、`cookies.txt` 等文件包含账号和会话信息，删除后不可恢复。

## 参考项目与致谢

本项目在整体架构、任务流程和部分实现设计上参考了 [Samueli924/chaoxing](https://github.com/Samueli924/chaoxing)（GPL-3.0）。`resource/font_map_table.json` 字体映射数据集也来自该项目，用于解析学习通的加密字体。

感谢原作者及所有贡献者。本项目是独立的 Rust 实现，不是该项目的官方分支；两处实现存在差异时，以本仓库代码为准。第三方来源说明见 [`NOTICE`](NOTICE)。

## 版权与许可

- 代码遵循 [GPL-3.0 License](LICENSE) 协议。禁止**使用本代码或者修改/换皮进行商业盈利**；基于本代码的项目也必须同样遵守 [GPL-3.0 License](LICENSE) 协议。
- 本代码用于**学习架构和个人练习使用**。
- 他人或组织使用本代码进行任何**违法行为**都和作者本人无关。

许可证全文见 [LICENSE](LICENSE)。
