# 命令行使用教程（v0.2）

本教程对应 **fkChaoxing 0.2.0**。第一次用，建议先看第 1～3 节；后面的命令详解可以按需查。

支持 Linux x86_64、macOS（Intel / Apple Silicon）和 Windows x86_64。

## 1. 安装

### 1.1 预编译包（推荐，不需要 Rust）

Linux / macOS：

```sh
curl -fsSL https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.sh -o /tmp/fk-install.sh
sh /tmp/fk-install.sh
```

Windows（PowerShell）：

```powershell
# PowerShell 5.1 如果报 TLS 错误，先执行这一行
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

irm https://raw.githubusercontent.com/7z0423arsenova/fkChaoxing/HEAD/scripts/install.ps1 -OutFile $env:TEMP\fk-install.ps1
powershell -ExecutionPolicy Bypass -File $env:TEMP\fk-install.ps1
```

也可以到 [Releases](https://github.com/7z0423arsenova/fkChaoxing/releases) 手动下载压缩包。安装细节见[安装教程](install.md)。

### 1.2 从源码安装

需要 Rust 1.85 或更新版本：

```sh
cargo install --path . --locked
```

装完程序在 `~/.cargo/bin`（Windows 是 `%USERPROFILE%\.cargo\bin`）。验证版本：

```sh
fkChaoxing --version
# fkChaoxing 0.2.0
```

### 1.3 加一个短命令

```sh
# bash / zsh：写入 ~/.bashrc 或 ~/.zshrc
alias fk=fkChaoxing
```

```powershell
# PowerShell：写入 $PROFILE
Set-Alias fk fkChaoxing
```

后面的命令都可以把 `fkChaoxing` 换成 `fk`。

## 2. 配置

### 2.1 配置文件放在哪

程序按以下顺序找 `config.ini`：

1. `-c` / `--config` 指定的文件；
2. 环境变量 `FKCHAOXING_CONFIG`；
3. 当前目录的 `config.ini`；
4. 可执行文件所在目录；
5. 系统配置目录：
   - Linux：`~/.config/fkChaoxing/config.ini`
   - macOS：`~/Library/Application Support/fkChaoxing/config.ini`
   - Windows：`%APPDATA%\fkChaoxing\config.ini`

`cookies.txt`、`cache.json` 和 `fkChaoxing.log` 都放在配置文件同目录。把配置放到系统配置目录后，在任何目录运行都会复用同一份会话。

第一次使用，把 [`template.ini`](../template.ini) 复制过去：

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

也可以继续放在项目目录，运行 `fkChaoxing -c config.ini ...`。

### 2.2 最少配置

至少填写账号密码：

```ini
[common]
use_cookies = false
username = 13800000000
password = 你的密码
```

`use_cookies = false` 表示用账号密码登录；`true` 表示优先使用 `cookies.txt` 里的会话。

### 2.3 固定课程

把课程 ID 写进配置，之后 `fkChaoxing study` 不用再传 `--course-ids`：

```ini
[common]
course_list = 123456789,123456790
```

课程 ID 用 `fkChaoxing courses` 查。没配置也没传参时，程序会在终端里列出课程让你选。

### 2.4 题库（可选）

不配置题库也能刷视频、文档、阅读；章节检测会跳过。需要自动答题时再配。

公开题库 GO 题不需要 Token：

```ini
[tiku]
provider = TikuGo
submit = false
cover_rate = 0.8
```

DeepSeek 官方 API（推荐，可单独使用或与题库 / 本机 Ollama 回退组合）：

```ini
[tiku]
provider = TikuGo,DeepSeek
deepseek_key = 你的 DeepSeek API Key
; deepseek_model = deepseek-chat    ; 默认 deepseek-chat，也可改 deepseek-reasoner
```

如果同时想保留本机 Ollama 作为兜底，直接写 `provider = TikuGo,DeepSeek,AI` 即可，两者配置互不冲突。

通用 `AI` 题库支持四种原生协议（`llm_api`）：`openai`、`openai-responses`、`anthropic`、`gemini`，并内置了 `deepseek`（别名 `deepseek-ai`）、`openai`、`openai-responses`、`anthropic`、`gemini`（原生 `generateContent`）、`gemini-openai`、`siliconflow`、`moonshot`/`kimi`、`zhipu`/`glm`、`qwen`、`doubao`、`openrouter`、`ollama`、`lmstudio` 等预设：

```ini
; Google Gemini 原生协议
[tiku]
provider = TikuGo,AI
llm_preset = gemini
key = 你的 Gemini API Key
model = gemini-2.5-flash
```

```ini
; OpenAI Responses API
[tiku]
provider = TikuGo,AI
llm_preset = openai-responses
key = 你的 OpenAI API Key
model = gpt-5
```

```ini
; 自定义中转 / OpenAI 兼容接口
[tiku]
provider = TikuGo,AI
endpoint = https://example.com/v1
key = 你的 key
model = 模型名
```

本机 Ollama：

```ini
[tiku]
provider = AI
llm_preset = ollama
model = qwen3:4b-instruct
```

自建 TikuAdapter：

```ini
[tiku]
provider = TikuAdapter
url = http://127.0.0.1:8080
```

`submit = false` 表示只保存答案、不自动提交章节检测；确认题库质量后再改 `true`。

### 2.5 验证码（可选）

学习通偶尔返回图片验证码。开启内置 OCR 后自动识别并重发原请求：

```ini
[captcha]
enabled = true
; max_retries = 6
; delay = 5
```

模型已经编进二进制，不需要 Python、ddddocr 或联网下载。它只处理图片字符验证码；滑块、人脸验证仍要在浏览器完成。

## 3. 最短流程

```sh
fkChaoxing              # 无参数：显示菜单
fkChaoxing courses      # 列课程，拿课程 ID
fkChaoxing study        # 刷课（用 course_list，或现场选）
fkChaoxing homework     # 导出作业（默认不提交）
```

无参数菜单：

```
1) 列出课程
2) 开始学习
3) 导出作业
4) 查看帮助
0) 退出
```

`study` / `homework` 没指定课程时，会打印：

```
1. 课程一（课程 ID 123）
2. 课程二（课程 ID 456）
输入序号或课程 ID，逗号分隔；留空=全部：
```

输入 `1,2`、课程 ID，或者直接回车选全部。

## 4. 命令详解

### 4.1 courses

```sh
fkChaoxing courses
```

每行是：**课程 ID、班级 ID、课程名**。

```sh
fkChaoxing courses --json
```

输出 JSON，字段包括 `courseId`、`clazzId`、`cpi`、`title`、`teacher`、`desc` 等，方便脚本处理。

### 4.2 study

```sh
fkChaoxing study
fkChaoxing study --course-ids 123456789
fkChaoxing study --course-ids 123456789,123456790
```

常用参数：

| 参数 | 说明 |
| --- | --- |
| `--course-ids IDS` | 要学习的课程 ID，英文逗号分隔；不传则用 `course_list` 或现场选 |
| `-s, --speed N` | 视频倍速，范围 1～2，默认 1 |
| `-j, --jobs N` | 同时处理的章节数，默认 4 |
| `--instant-complete true/false` | 先尝试直接把进度上报到结尾；默认 true |
| `--work-enabled true/false` | 是否做章节检测答题；默认 true |
| `--work-prefetch-enabled true/false` | 视频播放时提前查后续答案；默认 false |
| `--submit true/false` | 达到覆盖率后是否自动提交章节检测；默认取 `[tiku] submit` |
| `--cover-rate 0～1` | 自动提交所需的最低题库覆盖率；默认 0.8 |
| `-a, --notopen-action retry/ask/continue` | 遇到未开放章节：重试 / 询问 / 跳过 |
| `--retry-interval 秒` | 失败或未开放章节的重试等待；默认 1.0 |
| `--add-learning-count` | 刷完任务点后增加章节学习次数 |
| `--target-count N` | 章节学习次数目标，默认 100 |
| `--use-cookies` | 用 `cookies.txt` 登录 |
| `-u, --username` / `-p, --password` | 临时覆盖配置里的账号密码 |

例子：

```sh
# 1.5 倍速、同时 2 个章节，严格按播放进度上报
fkChaoxing study --course-ids 123456789 -s 1.5 -j 2 --instant-complete false

# 只刷视频，不做章节检测
fkChaoxing study --course-ids 123456789 --work-enabled false

# 未开放章节直接跳过
fkChaoxing study --course-ids 123456789 -a continue
```

默认会先尝试“拖到结尾”上报，服务器确认后立即完成；失败会自动回退到正常播放。想严格按播放进度走，用 `--instant-complete false`。

### 4.3 homework

默认**只导出、不提交**。

```sh
fkChaoxing homework --course-ids 123456789
```

默认写到 `homework/课程名.md`。加 `--json` 同时输出同名 JSON：

```sh
fkChaoxing homework --course-ids 123456789 --json
```

其他参数：

| 参数 | 说明 |
| --- | --- |
| `--course-ids IDS` | 要处理的课程；不传则用 `course_list` 或现场选 |
| `--work-id ID` | 只处理指定作业 |
| `-o, --out DIR` | 输出目录，默认 `homework` |
| `--json` | 同时输出 JSON |
| `--auto` | 用题库/大模型生成答案预览（需要先配置 `[tiku]`） |
| `--answers FILE` | 从答案 JSON 读取作答 |
| `--dry-run` | 只构建提交表单并检查，不发请求 |
| `--submit` | 真正提交；默认不提交 |
| `--yes` | 非交互环境跳过确认（危险） |

推荐流程：

```sh
# 1. 导出题目
fkChaoxing homework --course-ids 123456789 --json

# 2. 生成答案预览（不提交）
fkChaoxing homework --course-ids 123456789 --auto

# 3. 人工修改 homework/xxx-answers.json 后，先 dry-run
fkChaoxing homework --course-ids 123456789 \
  --work-id 57600508 \
  --answers homework/xxx-answers.json --dry-run

# 4. 确认无误再提交
fkChaoxing homework --course-ids 123456789 \
  --work-id 57600508 \
  --answers homework/xxx-answers.json --submit
```

答案 JSON 里 `answers` 的值：

- 单选：`"C"`；
- 多选：`"ABD"`、`"A,B,D"` 或数组；
- 判断：`"对"`/`"错"`、`"true"`/`"false"` 或 `"A"`/`"B"`；
- 填空：按空顺序写数组；
- 简答：写字符串。

自动提交会消耗作答次数，部分课程只能交一次；**先预览、人工核对**。代码题、连线题等特殊题型不支持自动提交。

### 4.4 ask

只测题库/大模型，不跑课程：

```sh
fkChaoxing ask "中国的首都是哪里？" -t single -o "A. 上海" -o "B. 北京"
```

| 参数 | 说明 |
| --- | --- |
| `-t, --type` | `single`、`multiple`、`judgement`、`completion`、`short`，默认 `single` |
| `-o, --option` | 选项，可以重复写 |
| `--course` | 课程名，作为大模型上下文 |
| `--use-cache` | 允许命中本地答案缓存（默认绕过缓存） |

### 4.5 replay：抓包重放媒体进度

适合任务已经播放过但没被确认完成，或者想用一份浏览器抓包补发进度。

1. 浏览器打开学习通任务页，F12 → Network，过滤 `multimedia/log`；
2. 从头播放目标音频/视频；
3. 播放到结尾后，右键 → “Save all as HAR with content”，保存为 `capture.har`。

先预览：

```sh
fkChaoxing replay capture.har --dry-run
fkChaoxing replay capture.har --media audio --dry-run
```

真实重放：

```sh
fkChaoxing replay capture.har --media audio
```

常用参数：

| 参数 | 说明 |
| --- | --- |
| `--media all/audio/video` | 只重放指定类型，默认 `all` |
| `--delay-ms N` | 相邻报文间隔，默认 2000 ms |
| `--limit N` | 最多发送 N 条 |
| `--object-id` / `--jobid` | 只重放指定任务 |
| `--cookies FILE` | 指定 `cookies.txt`；默认用配置同目录 |
| `--login` | 用配置账号密码重新登录并刷新 cookies |
| `--use-capture-cookies` | 强制使用 HAR 里的 Cookie |
| `--keep-captured-t` | 保留抓包里的 `_t`（默认刷新为当前时间） |
| `--stop-on-passed true/false` | 收到 `isPassed=true` 后停止，默认 true |
| `--continue-on-error` | 单条失败后继续 |
| `--allow-incomplete` | 服务器最后没确认完成也返回成功 |

注意：

- `enc` 和 `playingTime`/`duration` 绑定，不能改；改了会签名不一致。
- 服务器可能检查真实时间间隔；被拒时调大 `--delay-ms`，或直接用 `study` 正常播放。
- HAR 里有 Cookie 和课程参数，不要分享或提交。

### 4.6 completions：补全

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

可选 `bash`、`zsh`、`fish`、`powershell`、`elvish`。

### 4.7 exam：正式考试抓取与暂存

学习通的“考试”和“作业”是两套独立接口。考试逐题加载，提交接口靠 `tempSave` 区分暂存与交卷；`exam` 子命令**只用 `tempSave=true`，永不交卷**，考试会挂到自然时间结束自动收卷。

两种用法：手动传 URL，或 `--course-ids` 自动发现考试。

**方式一：自动发现考试**（推荐）

```sh
fkChaoxing exam --course-ids 123456789 --auto --save
```

程序会登录 → 拉课程列表 → 进课程主页 → 请求考试列表 → 筛出未完成的考试 → 自动进入并逐题作答暂存。

**方式二：手动传 URL**

```sh
fkChaoxing exam "https://mooc1.chaoxing.com/exam-ans/exam/test/reVersionTestStartNew?..." --json
```

默认只导出试卷到 `exam/考试名.md`（含答案模板 `-answers.json`），不修改任何作答。

| 参数 | 说明 |
| --- | --- |
| `URL`（位置参数） | 进入考试页面的完整 URL（与 `--course-ids` 二选一） |
| `--course-ids IDS` | 自动发现并作答指定课程的考试（逗号分隔） |
| `-o, --out DIR` | 输出目录，默认 `exam` |
| `--json` | 同时输出同名 JSON |
| `--auto` | 用题库/大模型自动作答；不加 `--save` 时只生成答案预览 |
| `--answers FILE` | 从答案 JSON 读取作答（questionId -> 答案） |
| `--save` | 真正逐题暂存答案（tempSave=true，不交卷） |
| `--submit` | 逐题暂存后主动交卷（tempSave=false，结束考试）；默认不交卷 |
| `--dry-run` | 只构建提交表单并检查，不发请求 |
| `--yes` | 非交互环境跳过确认（危险） |

推荐流程：

```sh
# 1. 抓试卷导出
fkChaoxing exam "URL" --json

# 2. 自动生成答案预览（不暂存）
fkChaoxing exam "URL" --auto

# 3. 人工核对 exam/xxx-answers.json 后，先 dry-run
fkChaoxing exam "URL" --answers exam/xxx-answers.json --dry-run

# 4. 确认无误再逐题暂存（不交卷）
fkChaoxing exam "URL" --answers exam/xxx-answers.json --save
```

答案 JSON 里 `answers` 的值：单选填 `"C"`、多选填 `"ABD"`、判断填 `"对"`/`"错"`（或 `true`/`false`）、填空按空写数组、简答写字符串。选项顺序会被学习通打乱，程序会按页面实际映射到底层值。

连线、排序、阅读理解等特殊题型不支持自动作答，会跳过并在日志里提示。暂存只提交有答案的题，缺失的题保持原状。

## 5. 配置项速查

完整注释见 [`template.ini`](../template.ini)。

| 节 | 键 | 默认 | 说明 |
| --- | --- | --- | --- |
| `[common]` | `use_cookies` | `false` | 优先用 cookies.txt 登录 |
| | `username` / `password` | 空 | 学习通账号密码 |
| | `course_list` | 空 | 默认课程 ID，逗号分隔 |
| | `speed` | `1` | 视频倍速 1～2 |
| | `jobs` | `4` | 同时处理的章节数 |
| | `work_enabled` | `true` | 是否做章节检测 |
| | `instant_complete` | `true` | 先尝试直接上报到结尾 |
| | `work_prefetch_enabled` | `false` | 提前查后续答案 |
| `[tiku]` | `provider` | 空 | `TikuGo`、`DeepSeek`、`AI`、`TikuAdapter`、`TikuYanxi` 或组合 |
| | `submit` | `false` | 是否自动提交章节检测 |
| | `cover_rate` | `0.8` | 自动提交所需覆盖率 |
| | `delay` | `0` | 题目间等待秒数 |
| `[captcha]` | `enabled` | `false` | 是否启用内置 OCR |
| | `max_retries` | `6` | 单次验证最多识别几次 |
| | `delay` | `5` | 每次识别前等待秒数 |
| | `timeout` | `30` | 单次识别超时秒数 |

## 6. 日志、退出码和排错

- 默认只输出重要信息；`-v` 开 DEBUG，`-vv` 开 TRACE。
- 终端日志之外，还会写 `fkChaoxing.log`（配置文件同目录，TRACE 级别，超过 10 MB 自动轮转）。
- 退出码：`0` 成功，`1` 运行失败，`2` 命令行参数错误。

常见问题：

**找不到配置文件**

按提示把 `template.ini` 复制到对应系统配置目录，或者用 `-c` 指定。

**登录失败**

先用 `fkChaoxing courses` 确认账号密码；如果触发滑块/人脸验证，需要在浏览器里完成，图片字符验证码才由内置 OCR 处理。

**遇到验证码/安全验证**

开启 `[captcha] enabled = true`。程序会保存 `verification-<pid>-<时间>.html`，里面可能包含会话信息，不要分享。

**视频进度不确认 / HTTP 403**

先用 `-s 1 -j 1` 降低速度重试；403 时程序会刷新 `dtoken`、必要时自动重登并切换 `rt`。

**章节检测没有答案**

确认 `[tiku] provider` 配好了；`provider` 为空时只刷视频，不做章节检测。

## 7. 安全与合规

- `config.ini`、`cookies.txt`、`cache.json`、`fkChaoxing.log` 可能包含账号、会话和课程信息，不要提交到 Git，也不要发给他人。
- 只操作自己的账号，遵守学校和平台规则。
- 自动答题的正确率无法保证；重要作业/测验请人工核对。
- 倍速和并发不要开得过高；遇到风控先用低倍速、低并发重试。
