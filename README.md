# :computer: fkChaoxing · 超星学习通任务工具

> 超星学习通 Rust 命令行工具，支持课程登录、章节任务、作业导出与提交及题库答题。首次使用建议从[命令行教程](docs/cli.md)开始。核心尚未用真实课程做端到端验证。

Linux、macOS 和 Windows 的构建与测试由 [CI](.github/workflows/main.yml) 分别检查。

## 功能

- 课程登录、章节任务：视频、音频、文档、阅读、直播和章节检测答题。
- 题库答题：支持多个题库按顺序回退，也可以接入兼容 OpenAI 接口的大模型或本机 Ollama。
- 作业题目导出与提交：读取作业列表和题目，导出 Markdown/JSON；可用题库/大模型或手写答案生成作答，确认后提交（默认只预览，不提交）。
- 可选 ddddocr：自动识别学习通反爬图片验证码，默认关闭。

## 快速开始

先按[安装教程](docs/install.md)准备 Rust 1.85 或更新版本，然后在项目根目录编译：

```sh
cargo build --release
```

复制[精简配置模板](template.ini)为 `config.ini` 并填写账号后，可先列出课程再开始学习。完整的编译、列出课程、运行指定课程、单题查询、作业导出与提交命令见[命令行教程](docs/cli.md)。

如果已经用浏览器真实播放过、想把抓到的进度报文按顺序补发，可以使用 `replay` 子命令，步骤见同一篇教程的「抓包重放音频/视频进度」。

## 配置

配置文件使用 UTF-8 INI 格式，模板见 [`template.ini`](template.ini)。常用设置包括：

- `[common]`：账号、课程 ID、倍速、并发章节数、章节检测答题开关。
- `[tiku]`：题库类型、自动提交、覆盖率，以及 AI 接口或本机 Ollama。
- `[captcha]`：可选的 ddddocr 验证码识别。

需要自动识别学习通反爬图片验证码时，先安装 [ddddocr](https://pypi.org/project/ddddocr/)：

```sh
python -m pip install ddddocr
```

然后在 `config.ini` 中开启：

```ini
[captcha]
enabled = true
; 可选：指定 Python 解释器；留空自动尝试 python3、python
; python = python3
; max_retries = 6
; delay = 5
```

ddddocr 只处理图片字符验证码，滑块、人脸等验证仍需在浏览器完成。

## 清理与卸载

清理前先退出程序，确认没有正在运行的学习任务。

### 源码与运行数据

如果不再需要，直接删除项目目录即可。想保留源码但清理构建产物和运行数据，在项目根目录执行：

```sh
cargo clean
rm -rf config.ini config.local.ini cookies.txt cache.json \
  fkChaoxing.log* verification-*.html
```

`cargo clean` 只删除 Rust 构建产物；`config.ini`、`cookies.txt` 等文件包含账号和会话信息，删除后不可恢复。

### ddddocr（可选）

如果 ddddocr 装在独立虚拟环境里，直接删除虚拟环境目录即可。例如：

```sh
rm -rf ~/.local/share/fkChaoxing/ddddocr-venv
```

如果装在系统 Python 中：

```sh
python -m pip uninstall ddddocr
```

不需要为了卸载 ddddocr 一并删除 numpy、onnxruntime、opencv 等公共依赖，除非你确认其他程序也不再使用它们。

## 参考项目与致谢

本项目在整体架构、任务流程和部分实现设计上参考了 [Samueli924/chaoxing](https://github.com/Samueli924/chaoxing)（GPL-3.0）。`resource/font_map_table.json` 字体映射数据集也来自该项目，用于解析学习通的加密字体。

感谢原作者及所有贡献者。本项目是独立的 Rust 实现，不是该项目的官方分支；两处实现存在差异时，以本仓库代码为准。第三方来源说明见 [`NOTICE`](NOTICE)。

## 版权与许可

- 代码遵循 [GPL-3.0 License](LICENSE) 协议。禁止**使用本代码或者修改/换皮进行商业盈利**；基于本代码的项目也必须同样遵守 [GPL-3.0 License](LICENSE) 协议。
- 本代码用于**学习架构和个人练习使用**。
- 他人或组织使用本代码进行任何**违法行为**都和作者本人无关。

许可证全文见 [LICENSE](LICENSE)。
