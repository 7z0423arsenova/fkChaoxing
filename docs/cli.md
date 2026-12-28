# fkChaoxing 使用教程与命令文档

本教程分为两部分，按需跳转：

- **[第一部分：新手直接上手](#第一部分新手直接上手)** — 5 分钟从安装到跑通刷课、作业、考试。
- **[第二部分：命令与配置文档](#第二部分命令与配置文档)** — 所有子命令参数、`config.ini` 完整字段、大模型协议与预设速查。

支持 Linux x86_64、macOS（Intel / Apple Silicon）和 Windows x86_64。

---

# 第一部分：新手直接上手

如果你只是想尽快用起来，按下面 4 步做就行；进阶参数放到第二部分按需查。

## 第 1 步：安装

推荐直接用预编译安装脚本（**不需要装 Rust**，会自动安装 `fkChaoxing` 和短命令 `fk`）：

Linux / macOS：

```sh
curl -fsSL https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.sh -o /tmp/fk-install.sh
sh /tmp/fk-install.sh
```

Windows PowerShell：

```powershell
# PowerShell 5.1 若报 TLS 错误，先执行这一行
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

irm https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.ps1 -OutFile $env:TEMP\fk-install.ps1
powershell -ExecutionPolicy Bypass -File $env:TEMP\fk-install.ps1
```

验证安装成功（重新打开终端后执行）：

```sh
fk --version
```

> 需要从源码编译、手动下载压缩包或卸载，见[安装与卸载教程](install.md)。后面的示例统一用短命令 `fk`（等价于 `fkChaoxing`）。

## 第 2 步：准备配置文件 `config.ini`

程序只需要一个 `config.ini` 文件。建议直接放到**系统配置目录**，以后在任意目录下运行 `fk` 都能自动找到，不用每次传 `-c`：

- Linux：`~/.config/fkChaoxing/config.ini`
- macOS：`~/Library/Application Support/fkChaoxing/config.ini`
- Windows：`%APPDATA%\fkChaoxing\config.ini`

如果你在源码仓库里，也可以直接把 [`template.ini`](../template.ini) 复制一份过去：

```sh
# Linux
mkdir -p ~/.config/fkChaoxing
cp template.ini ~/.config/fkChaoxing/config.ini
```

```powershell
# Windows PowerShell
New-Item -ItemType Directory -Force "$env:APPDATA\fkChaoxing" | Out-Null
Copy-Item template.ini "$env:APPDATA\fkChaoxing\config.ini"
```

### 最少必填内容

打开 `config.ini`，填好你的学习通手机号和密码就能开始刷课：

```ini
[common]
use_cookies = false
username = 13800000000
password = 你的密码
```

先测试一下登录是否正常：

```sh
fk courses
```

能打印出你的课程列表（**课程 ID、班级 ID、课程名**），就说明账号配置好了。

## 第 3 步：按需开启自动答题与验证码（可选）

如果只刷视频、音频、文档和阅读，**这一步可以跳过**；需要自动做章节检测、作业或考试时，再往 `config.ini` 里加上 `[tiku]`。

### 方案 A：免费公开题库（最省事，无需 Key）

```ini
[tiku]
provider = TikuGo
submit = false
cover_rate = 0.8
```

> `submit = false` 表示只保存答案、不自动提交章节检测；确认正确率满意后再改成 `true`。

### 方案 B：免费题库 + 免费大模型兜底（推荐）

题库没搜到时，自动交给大模型回答。下面任选一种接入方式：

**1. 智谱 GLM-4-Flash（国内直连、官方免费）**
到 `open.bigmodel.cn` 申请完整 API Key（注意格式包含中间的 `.`）：

```ini
[tiku]
provider = TikuGo,AI
submit = false
cover_rate = 0.8
llm_preset = zhipu
key = 你的智谱完整APIKey
model = glm-4-flash
```

**2. DeepSeek 官方 API（可与本机 Ollama / 题库并存回退）**

```ini
[tiku]
provider = TikuGo,DeepSeek
submit = false
cover_rate = 0.8
deepseek_key = 你的DeepSeekKey
; deepseek_model = deepseek-chat
```

**3. 本机 Ollama（完全离线免费）**

```ini
[tiku]
provider = TikuGo,AI
submit = false
cover_rate = 0.8
llm_preset = ollama
model = qwen3:4b-instruct
```

**4. Google Gemini 原生 API（需代理，AI Studio 有免费 Flash 额度）**

```ini
[tiku]
provider = TikuGo,AI
submit = false
cover_rate = 0.8
llm_preset = gemini
key = 你的GeminiKey
model = gemini-2.5-flash
http_proxy = http://127.0.0.1:7890
```

配好后，用一条 `ask` 命令马上验证（不用进课程）：

```sh
fk ask "中国的首都是哪里？" -o "A. 上海" -o "B. 北京"
```

输出 `北京` 即说明题库/大模型已连通。

### 开启内置图片验证码识别（可选）

遇到学习通反爬图片字符验证码时，打开即可自动识别（模型已内置，不用装 Python）：

```ini
[captcha]
enabled = true
```

> 内置 OCR 只处理图片字符验证码；滑块、人脸验证仍需在浏览器完成。

## 第 4 步：四个常见场景直接用

### 场景 1：刷课（视频 / 音频 / 文档 / 阅读 / 章节检测）

最简单的方式是直接运行：

```sh
fk study
```

终端会列出你的全部课程，输入序号（如 `1,2`）、课程 ID，或者直接回车选全部即可开始。

也可以把常用课程 ID 写进 `config.ini` 的 `[common] course_list = 课程ID1,课程ID2`。

### 场景 2：导出作业 & 预览答案

默认**只读不提交**，放心跑：

```sh
# 导出作业到 homework/ 目录
fk homework --course-ids 课程ID

# 用题库/大模型生成答案预览（仍不提交）
fk homework --course-ids 课程ID --auto
```

检查完 `homework/xxx-answers.json` 确认无误后，再加 `--submit` 提交：

```sh
fk homework --course-ids 课程ID --work-id 作业ID \
  --answers homework/xxx-answers.json --submit
```

### 场景 3：正式考试抓取与暂存

考试接口默认**只导出试卷，不改动任何作答**；加上 `--save` 后会逐题暂存（`tempSave=true`），**默认不主动交卷**（挂到自然时间结束自动收卷）：

```sh
# 方式一（推荐）：按课程 ID 自动发现未完成考试并逐题暂存
fk exam --course-ids 课程ID --auto --save

# 方式二：浏览器进入考试页后，复制地址栏完整 URL（用引号包起来）
fk exam "https://mooc1.chaoxing.com/exam-ans/exam/test/reVersionTestStartNew?..." --auto --save
```

> 建议先不加 `--save` 跑一次导出试卷和答案预览；如果进入考试需要滑块验证码，先在浏览器通过验证进入考试页，再复制地址栏 URL 用方式二继续。

### 场景 4：新手常见报错一眼排查

| 现象 | 原因与处理 |
| --- | --- |
| `找不到配置文件` | 把 `config.ini` 放到系统配置目录，或回到 `config.ini` 所在目录运行，或加 `-c path/to/config.ini` |
| `登录失败` / 安全验证 | 先跑 `fk courses` 验证账号密码；触发字符验证码时在 `config.ini` 开启 `[captcha] enabled = true`；滑块/人脸需在浏览器完成 |
| 考试报 `考试页面没有访问权限` | 检查登录账号是否与浏览器一致、考试是否已交卷或 `enc` 过期；优先改用 `fk exam --course-ids 课程ID` 重新拉取最新链接 |
| 视频进度不确认 / `HTTP 403` | 降低倍速和并发重试：`fk study -s 1 -j 1` |
| 章节检测全部跳过 | 检查 `[tiku] provider` 是否为空，或 `[common] work_enabled` 是否设成了 `false` |

---

# 第二部分：命令与配置文档

本部分面向查阅参数、组合脚本与深度自定义配置的用户。

## 一、全局参数与运行机制

### 1. 全局参数

以下参数可放在子命令前或子命令后：

| 参数 | 说明 |
| --- | --- |
| `-c, --config FILE` | 指定配置文件路径 |
| `-v` / `-vv`（别名 `--debug`） | 提高终端日志级别：`-v` 为 DEBUG，`-vv` 为 TRACE |
| `-h, --help` | 查看当前命令帮助 |
| `-V, --version` | 查看程序版本号 |

在交互式终端不带子命令运行 `fkChaoxing` 会直接输出帮助信息。

### 2. 配置文件查找顺序

按优先级从高到低查找，命中即停：

1. 命令行 `-c` / `--config` 指定路径
2. 环境变量 `FKCHAOXING_CONFIG`
3. 当前工作目录 `./config.ini`
4. 可执行文件同目录 `config.ini`
5. 系统配置目录：
   - Linux：`$XDG_CONFIG_HOME/fkChaoxing/config.ini`（默认 `~/.config/fkChaoxing/config.ini`）
   - macOS：`~/Library/Application Support/fkChaoxing/config.ini`
   - Windows：`%APPDATA%\fkChaoxing\config.ini`

运行数据文件（`cookies.txt`、`cache.json`、`fkChaoxing.log`）统一存放在**生效的 `config.ini` 同目录**。

### 3. 日志与退出码

- 终端日志默认仅输出 INFO 及以上；同目录 `fkChaoxing.log` 始终记录 TRACE 级完整日志（超过 10 MB 自动轮转）。
- 退出码：`0` 正常结束；`1` 运行失败；`2` 命令行参数错误。

---

## 二、子命令参考

### 2.1 `courses`：列出课程

```sh
fkChaoxing courses [--json]
```

| 参数 | 说明 |
| --- | --- |
| `--json` | 输出 JSON 数组（含 `courseId`、`clazzId`、`cpi`、`title`、`teacher`、`desc` 等字段） |

默认输出为制表符分隔的三列：`courseId<TAB>clazzId<TAB>title`。

---

### 2.2 `study`：刷课与章节检测

```sh
fkChaoxing study [选项]
```

所有选项均可临时覆盖 `config.ini` 中的对应配置：

| 参数 | 默认 | 说明 |
| --- | --- | --- |
| `--course-ids IDS` | 读 `course_list` | 课程 ID 列表，英文逗号分隔；都未设置时终端交互选择 |
| `-s, --speed N` | `1` | 视频播放倍速，范围 `1`～`2` |
| `-j, --jobs N` | `4` | 同时处理的章节数（同一章节内的任务点仍按顺序执行） |
| `--instant-complete true\|false` | `true` | 先尝试直接上报进度到结尾；失败自动回退正常播放 |
| `--work-enabled true\|false` | `true` | 是否做章节检测答题 |
| `--work-prefetch-enabled true\|false` | `false` | 播放音视频时提前在后台查询后续章节检测答案 |
| `--submit true\|false` | 读 `[tiku] submit` | 达到覆盖率后是否自动提交章节检测 |
| `--cover-rate 0..1` | `0.8` | 自动提交所需的最低题库覆盖率 |
| `-a, --notopen-action retry\|ask\|continue` | `retry` | 遇到未开放章节时的动作：重试 / 询问 / 跳过 |
| `--retry-interval SEC` | `1.0` | 失败或未开放章节的重试等待秒数 |
| `--use-cookies` | `false` | 优先使用 `cookies.txt` 登录 |
| `-u, --username USER` | — | 临时覆盖账号 |
| `-p, --password PASS` | — | 临时覆盖密码 |

示例：

```sh
# 1.5 倍速、2 并发，严格按播放进度上报
fkChaoxing study --course-ids 123456789 -s 1.5 -j 2 --instant-complete false

# 只刷视频和文档，不做章节检测，遇到未开放章节直接跳过
fkChaoxing study --course-ids 123456789 --work-enabled false -a continue
```

---

### 2.3 `homework`：作业导出、预览与提交

**别名**：`hw`、`works`。默认只导出题目，不提交。

```sh
fkChaoxing homework [选项]
```

| 参数 | 默认 | 说明 |
| --- | --- | --- |
| `--course-ids IDS` | 读 `course_list` | 课程 ID 列表，逗号分隔；为空时交互选择 |
| `--work-id ID` | 全部 | 只处理指定作业 ID |
| `-o, --out DIR` | `homework` | 输出目录 |
| `--json` | `false` | 同时输出同名 JSON 题目文件 |
| `--auto` | `false` | 用题库/大模型生成答案（不加 `--submit` 时仅预览） |
| `--answers FILE` | — | 从答案 JSON 文件读取作答（`workId -> questionId -> 答案`） |
| `--dry-run` | `false` | 只构建提交表单并校验，不发请求 |
| `--submit` | `false` | 真正提交作业（会消耗作答次数） |
| `--yes` | `false` | 跳过交互确认（非交互环境提交必需，慎用） |

推荐工作流：

```sh
# 1. 导出题目与答案模板
fkChaoxing hw --course-ids 123456789 --json

# 2. 用题库/大模型预填答案（不提交）
fkChaoxing hw --course-ids 123456789 --auto

# 3. 人工核对 homework/xxx-answers.json 后 dry-run 检查
fkChaoxing hw --course-ids 123456789 --work-id 57600508 \
  --answers homework/xxx-answers.json --dry-run

# 4. 确认无误后提交
fkChaoxing hw --course-ids 123456789 --work-id 57600508 \
  --answers homework/xxx-answers.json --submit
```

答案 JSON 值格式：
- 单选：`"C"`（程序会按页面显示字母映射到打乱后的底层值）
- 多选：`"ABD"`、`"A,B,D"` 或 `["A", "B", "D"]`
- 判断：`"对"` / `"错"`、`"true"` / `"false"` 或 `"A"` / `"B"`
- 填空：按空顺序写字符串数组 `["空1", "空2"]`
- 简答：写字符串

> 代码题、连线题等特殊题型不支持自动提交。

---

### 2.4 `exam`：正式考试抓取、暂存与交卷

**别名**：`kaoshi`。默认只导出试卷与答案模板，不改动任何作答。

```sh
fkChaoxing exam [URL] [选项]
```

| 参数 | 默认 | 说明 |
| --- | --- | --- |
| `URL`（位置参数） | — | 已进入考试页面的完整地址栏 URL（与 `--course-ids` 二选一；粘贴折行引入的空白会自动剔除） |
| `--course-ids IDS` | — | 自动发现指定课程的未完成考试并领取进入（逗号分隔） |
| `-o, --out DIR` | `exam` | 输出目录 |
| `--json` | `false` | 同时输出同名 JSON 试卷 |
| `--auto` | `false` | 用题库/大模型自动作答（不加 `--save` / `--submit` 时仅生成预览） |
| `--answers FILE` | — | 从答案 JSON 读取作答（支持 `{"answers": {questionId: 答案}}` 或直接 `{questionId: 答案}`） |
| `--save` | `false` | 逐题暂存答案（`tempSave=true`），**不交卷**，考试挂到自然时间结束自动收卷 |
| `--submit` | `false` | 逐题暂存后主动交卷（`tempSave=false`，结束后不可再修改） |
| `--dry-run` | `false` | 只构建提交表单并校验，不发请求 |
| `--yes` | `false` | 跳过交互确认（非交互环境暂存/交卷必需，慎用） |

推荐工作流：

```sh
# 1. 自动发现考试并导出预览（不暂存）
fkChaoxing exam --course-ids 123456789 --auto --json

# 2. 人工修改 exam/xxx-answers.json 后先 dry-run
fkChaoxing exam "进入考试的完整URL" --answers exam/xxx-answers.json --dry-run

# 3. 逐题暂存（不交卷）
fkChaoxing exam "进入考试的完整URL" --answers exam/xxx-answers.json --save
```

说明：
- 选项顺序会被学习通打乱，程序会自动按页面显示映射到底层提交值。
- 已有已保存答案的题目默认跳过不覆盖；连线、排序、阅读理解等特殊题型会跳过并在日志提示。
- 若 `--course-ids` 领取考试时触发滑块验证码，请先在浏览器完成验证进入考试页，再复制地址栏 URL 传给 `fkChaoxing exam "URL"`。

---

### 2.5 `ask`：单题测试题库与大模型

绕过本地答案缓存（除非指定 `--use-cache`），直接测试 `[tiku]` 配置是否可用。

```sh
fkChaoxing ask <题目> [选项]
```

| 参数 | 默认 | 说明 |
| --- | --- | --- |
| `<题目>` | 必填 | 题干文本 |
| `-t, --type TYPE` | `single` | 题型：`single`、`multiple`、`judgement`、`completion`、`short` |
| `-o, --option OPT` | — | 选项内容，可多次指定 |
| `--course NAME` | — | 课程名，作为大模型上下文 |
| `--use-cache` | `false` | 允许命中本地 `cache.json` 缓存 |

示例：

```sh
fkChaoxing ask "中国的首都是哪里？" -t single -o "A. 上海" -o "B. 北京"
fkChaoxing ask "太阳从西边升起。" -t judgement
```

---

### 2.6 `completions`：生成 Shell 补全脚本

支持 `bash`、`zsh`、`fish`、`powershell`、`elvish`（不需要 `config.ini`）：

```sh
# bash
fkChaoxing completions bash > ~/.local/share/bash-completion/completions/fkChaoxing

# zsh
fkChaoxing completions zsh > ~/.zfunc/_fkChaoxing

# fish
fkChaoxing completions fish > ~/.config/fish/completions/fkChaoxing.fish

# PowerShell
fkChaoxing completions powershell | Out-String | Invoke-Expression
```

---

## 三、`config.ini` 完整配置参考

文件编码为 UTF-8，节名与键名区分大小写，`%` 无需转义，注释以 `;` 或 `#` 开头。精简模板见 [`template.ini`](../template.ini)。

### 3.1 `[common]` — 登录与刷课

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `use_cookies` | `false` | `true` 时优先复用 `cookies.txt` 会话 |
| `username` | 空 | 学习通手机号账号 |
| `password` | 空 | 登录密码 |
| `course_list` | 空 | 默认处理的课程 ID，英文/中文逗号分隔 |
| `speed` | `1` | 视频播放倍速（`1`～`2`） |
| `jobs` | `4` | 并发处理的章节数 |
| `notopen_action` | `retry` | 未开放章节行为：`retry` / `ask` / `continue` |
| `retry_interval` | `1.0` | 失败或未开放章节的重试间隔（秒） |
| `work_enabled` | `true` | 是否启用章节检测答题 |
| `instant_complete` | `true` | 是否先尝试直接上报到结尾 |
| `work_prefetch_enabled` | `false` | 播放媒体时是否提前查询章节检测答案 |
| `work_redo_enabled` | `false` | 章节检测未满分时是否启用重做 |
| `work_max_retries` | `3` | 章节检测最大重试次数 |

### 3.2 `[tiku]` — 题库与回退链

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `provider` | 空 | 题库名称，支持英文逗号分隔多题库按顺序回退，例如 `TikuGo,DeepSeek,AI` |
| `submit` | `false` | 章节检测达到覆盖率后是否自动提交 |
| `cover_rate` | `0.8` | 自动提交所需最低覆盖率（`0`～`1`） |
| `delay` | `0` | 题目间查询等待秒数 |
| `true_list` | `正确,对,√,是` | 判断题“正确”匹配词列表 |
| `false_list` | `错误,错,×,否,不对,不正确` | 判断题“错误”匹配词列表 |
| `check_llm_connection` | `true` | `study` 启动前是否先探测大模型连通性 |

**可用 `provider` 列表（区分大小写）**：

| provider | 说明 | 专属配置项 |
| --- | --- | --- |
| `TikuGo` | 公开免费 GO 题题库 | `go_authorization`（留空即可）、`go_min_interval`（默认 `1.0`）、`go_retry_times`（默认 `3`）、`go_retry_backoff`（默认 `1.2`） |
| `TikuYanxi` | 言溪题库 | `tokens`（逗号分隔） |
| `TikuAdapter` | 自建 TikuAdapter | `url`（服务地址，如 `http://127.0.0.1:8080`） |
| `DeepSeek` | DeepSeek 独立题库（可与 `AI` 并存回退） | `deepseek_key`（必填）、`deepseek_model`（默认 `deepseek-chat`）、`deepseek_endpoint`（默认官方地址）、`deepseek_api`（默认 `openai`，也可填 `anthropic`） |
| `AI` / `LLM` | 通用大模型（支持 4 种原生协议与全部预设） | 见下方 3.3 节 |

### 3.3 大模型协议（`llm_api`）、预设（`llm_preset`）与高级选项

**基础连接项（`provider = AI` 使用）**：

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `llm_preset` | 空 | 服务商预设名，设置后自动填充 `endpoint` 和 `llm_api` |
| `llm_api` | 随预设或 `openai` | 接口协议：`openai`、`openai-responses`、`anthropic`、`gemini` |
| `endpoint` | 随预设 | 接口基础地址（程序会自动补全 `/chat/completions`、`/responses`、`/v1/messages` 或 `/v1beta/models/{model}:generateContent`） |
| `key` | 空 | API Key（本机服务可留空） |
| `model` | 必填 | 模型名称 |
| `http_proxy` | 空 | HTTP/HTTPS 代理（对 `AI` 和 `DeepSeek` 生效；本机地址默认直连） |

**内置预设一览（`llm_preset`，不区分大小写）**：

| 预设名 | 别名 | 协议 | 默认端点 |
| --- | --- | --- | --- |
| `deepseek` | `deepseek-ai` | `openai` | `https://api.deepseek.com/v1` |
| `openai` | `gpt` | `openai` | `https://api.openai.com/v1` |
| `openai-responses` | `responses` | `openai-responses` | `https://api.openai.com/v1` |
| `anthropic` | `claude` | `anthropic` | `https://api.anthropic.com` |
| `gemini` | `google`, `gemini-native` | `gemini` | `https://generativelanguage.googleapis.com/v1beta` |
| `gemini-openai` | — | `openai` | `https://generativelanguage.googleapis.com/v1beta/openai` |
| `zhipu` | `glm`, `bigmodel` | `openai` | `https://open.bigmodel.cn/api/paas/v4` |
| `siliconflow` | `硅基流动` | `openai` | `https://api.siliconflow.cn/v1` |
| `moonshot` | `kimi` | `openai` | `https://api.moonshot.cn/v1` |
| `qwen` | `dashscope`, `bailian`, `aliyun` | `openai` | `https://dashscope.aliyuncs.com/compatible-mode/v1` |
| `doubao` | `ark`, `volcengine` | `openai` | `https://ark.cn-beijing.volces.com/api/v3` |
| `openrouter` | — | `openai` | `https://openrouter.ai/api/v1` |
| `ollama` | — | `openai` | `http://127.0.0.1:11434/v1`（无需 Key） |
| `lmstudio` | `lm-studio` | `openai` | `http://127.0.0.1:1234/v1`（无需 Key） |

**大模型高级参数（对 `AI` 和 `DeepSeek` 均生效）**：

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `llm_temperature` | 省略 | 采样温度 |
| `llm_top_p` | 省略 | Top-P 采样 |
| `llm_max_tokens` | 省略（Anthropic 默认 `2048`） | 最大输出 token 数 |
| `llm_timeout` | `120` | 单次请求超时秒数 |
| `llm_retries` | `2` | 超时 / 429 / 5xx 自动重试次数（最大 `10`） |
| `min_interval_seconds` | `3.0` | 相邻两次大模型请求的最小间隔秒数 |
| `llm_concurrency` | `1` | 大模型并发请求数（`1`～`32`） |
| `llm_json_mode` | `false` | 强制要求服务端返回 JSON 格式 |
| `llm_vision` | `false` | 是否下载题目中的图片并传给多模态模型 |
| `llm_course_context` | `true` | 是否在提示词中附带当前课程名 |
| `llm_system_prompt` | 空 | 追加的自定义系统提示词 |
| `llm_extra_body` | 空 | 追加到请求体的 JSON 对象（如 `{"thinking":{"type":"disabled"}}`；Gemini 下会与 `generationConfig` 合并） |
| `llm_extra_headers` | 空 | 追加的自定义请求头 JSON 对象（如 `{"X-Title":"fkChaoxing"}`） |

### 3.4 `[captcha]` — 内置 OCR 图片验证码

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `enabled` | `false` | 是否启用内置 OCR 自动识别图片字符验证码 |
| `max_retries` | `6` | 单次拦截最多重试识别次数（`1`～`20`） |
| `delay` | `5` | 每次识别前的等待秒数 |
| `timeout` | `30` | 单次识别超时秒数 |
| `endpoint` | `https://mooc1-api.chaoxing.com` | 验证码接口域名，通常无需修改 |

---

## 四、安全与合规

- `config.ini`、`cookies.txt`、`cache.json`、`fkChaoxing.log`、`verification-*.html` 和 `.har` 抓包文件均包含账号、会话或 API Key，**切勿提交到 Git 或发给他人**。
- 仅用于本人账号学习与研究，请遵守学校及平台相关规定。
- 自动答题无法保证 100% 正确率，重要作业和正式考试请先预览并人工核对。
- 倍速与并发不宜设置过高；触发风控时请先降低 `-s` 与 `-j` 重试。
