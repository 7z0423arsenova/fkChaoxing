//! 课程作业导出：只读取作业列表和题目，不提交、不修改任何作答。
//!
//! 学习通的作业入口比章节任务多一层课程中间页：
//! 1. `visit/stucoursemiddle` 302 到 `mooc2-ans/mycourse/stu`，页面里带
//!    `enc/workEnc/openc/t`；
//! 2. 用这些参数请求 `mooc2/work/list`；
//! 3. 列表里的 `data` 属性就是作业详情页 `mooc2/work/task` 的直链。

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use serde::Serialize;
use tracing::{info, warn};

use crate::client::ChaoxingClient;
use crate::console;
use crate::font::FontDecoder;
use crate::http::{snippet, verification_required};
use crate::models::{Course, Question, QuestionType};
use crate::tiku::{QueryContext, Tiku, matching};

macro_rules! selector {
    ($name:ident, $css:expr) => {
        static $name: LazyLock<Selector> =
            LazyLock::new(|| Selector::parse($css).expect("valid selector"));
    };
}

selector!(INPUT, "input");
selector!(TEXTAREA, "textarea");
selector!(WORK_ITEM, "div.bottomList > ul > li");
selector!(WORK_TITLE, "p.overHidden2");
selector!(WORK_STATUS, "p.status");
selector!(WORK_TIME, "div.time");
selector!(WORK_DETAIL_TITLE, "h2.mark_title");
selector!(WORK_INFO_SPAN, "div.infoHead span");
selector!(WORK_INFO_TIME, "div.infoHead p");
selector!(SUBMIT_FORM, "form#submitForm");
selector!(QUESTION, "div.singleQuesId");
selector!(QUESTION_TITLE, "h3.mark_name");
selector!(TYPE_LABEL, "span.colorShallow");
selector!(OPTION_ROW, "div.answerBg");
selector!(OPTION_LABEL, "span[class*='num_option']");
selector!(OPTION_TEXT, "div.answer_p");

static WORK_ID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[?&]workId=(\d+)").unwrap());
static QUESTION_NO_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"题目\s*(\d+)").unwrap());
static LEADING_NUMBER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\d+\s*[.、．]\s*").unwrap());
static TYPE_MARK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[（(]\s*(单选题|多选题|判断题|填空题|简答题)\s*[)）]").unwrap());
static HTML_TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]+>").unwrap());
static BLANK_LINES_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").unwrap());

/// 作业列表中的一条记录。
#[derive(Debug, Clone, Serialize)]
pub struct HomeworkItem {
    pub work_id: String,
    pub title: String,
    pub status: String,
    /// 列表页显示的剩余时间/截止提示，例如“剩余20小时14分钟”。
    pub time: String,
    /// 作业详情页直链，已带独立 `enc`。
    pub url: String,
}

/// 作业详情页的公共信息与题目。
#[derive(Debug, Clone, Default, Serialize)]
pub struct HomeworkDetail {
    pub title: String,
    pub question_count: String,
    pub full_score: String,
    pub answer_window: String,
    pub questions: Vec<HomeworkQuestion>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct HomeworkQuestion {
    /// 题目在后端表单里的 id，提交答案时用它拼 `answer<id>`。
    pub id: String,
    /// 题号，比如 `1`。
    pub number: String,
    /// 单选题、多选题、判断题、填空题、简答题。
    pub kind: String,
    /// 原始题型代码（0 单选、1 多选、2 填空、3 判断、4 简答）。
    pub type_code: String,
    /// 题干，图片会写成 Markdown 图片链接。
    pub title: String,
    pub options: Vec<HomeworkOption>,
    /// 填空题的空数（来自 `tiankongsize<id>`）。
    #[serde(skip)]
    pub blank_count: usize,
    /// 页面上已保存的草稿/作答；未作答时为空。
    pub saved_answer: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct HomeworkOption {
    /// 页面实际显示的选项字母（学习通会打乱顺序，和底层 data 不一定一致）。
    pub label: String,
    /// 提交表单时真正要填的值（`data` 属性；判断题是 `true/false`）。
    pub value: String,
    pub text: String,
}

/// 作业详情页里的提交表单。答案字段会在提交前覆盖。
#[derive(Debug, Clone, Default)]
pub struct WorkForm {
    pub action: String,
    pub method: String,
    pub fields: Vec<(String, String)>,
}

impl WorkForm {
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        match self.fields.iter_mut().find(|(name, _)| *name == key) {
            Some(entry) => entry.1 = value,
            None => self.fields.push((key, value)),
        }
    }
}

/// 一份作业的完整页面：展示信息 + 可提交表单。
#[derive(Debug, Clone, Default)]
pub struct WorkPage {
    pub detail: HomeworkDetail,
    pub form: WorkForm,
}

/// 用户/题库给出的答案。选择题是选项字母或判定词，填空题可以用多个空。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerValue {
    Text(String),
    List(Vec<String>),
}

impl AnswerValue {
    fn as_text(&self) -> String {
        match self {
            Self::Text(value) => value.clone(),
            Self::List(values) => values.join("|"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct MiddleTokens {
    pub(crate) enc: String,
    pub(crate) work_enc: String,
    pub(crate) openc: String,
    pub(crate) t: String,
    pub(crate) cpi: String,
}

/// 作业导出/提交的运行选项。
pub struct RunOptions<'a> {
    pub out: &'a Path,
    pub only_work: Option<&'a str>,
    pub as_json: bool,
    /// 手动答案文件（workId -> questionId -> 答案）。
    pub answers: Option<&'a Path>,
    /// 用题库/大模型自动作答。
    pub auto: bool,
    /// 真正提交；默认只导出和预览。
    pub submit: bool,
    /// 只构建提交表单并检查，不发请求。
    pub dry_run: bool,
    /// 跳过交互确认。
    pub yes: bool,
    pub query_delay: f64,
}

/// 导出作业；给定答案来源时可预览并提交。
pub async fn run(
    client: &ChaoxingClient,
    tiku: Option<&Tiku>,
    courses: &[Course],
    options: &RunOptions<'_>,
) -> Result<usize> {
    if (options.submit || options.dry_run) && options.answers.is_none() && !options.auto {
        bail!("--submit/--dry-run 需要同时提供 --answers 或 --auto");
    }
    if options.auto && tiku.is_none() {
        bail!("--auto 需要可用题库；请先在 [tiku] 中配置 provider");
    }
    let book = match options.answers {
        Some(path) => Some(load_answer_book(path)?),
        None => None,
    };
    std::fs::create_dir_all(options.out)
        .with_context(|| format!("创建输出目录失败：{}", options.out.display()))?;
    let mut used_names = HashSet::new();
    let mut exported = 0usize;

    for course in courses {
        info!("读取作业：{}", course.title);
        let tokens = match middle_tokens(client, course).await {
            Ok(tokens) => tokens,
            Err(error) => {
                warn!("读取课程中间页失败：{}：{error:#}", course.title);
                continue;
            }
        };
        let list_html = match fetch_work_list(client, course, &tokens).await {
            Ok(html) => html,
            Err(error) => {
                warn!("读取作业列表失败：{}：{error:#}", course.title);
                continue;
            }
        };
        let mut items = parse_homework_list(&list_html);
        if let Some(work_id) = options.only_work {
            items.retain(|item| item.work_id == work_id);
        }
        if items.is_empty() {
            warn!(
                "{} 没有找到{}作业",
                course.title,
                options.only_work.map(|_| "指定").unwrap_or("")
            );
            continue;
        }

        let mut entries = Vec::new();
        for item in items {
            let html = match fetch_work_page(client, &item.url).await {
                Ok(html) => html,
                Err(error) => {
                    warn!("  读取作业详情失败：{}：{error:#}", item.title);
                    continue;
                }
            };
            let page = parse_work_page(&html);
            let mut detail = page.detail.clone();
            if detail.title.trim().is_empty() {
                detail.title = item.title.clone();
            }
            info!(
                "  {}：{} 题{}",
                detail.title,
                detail.questions.len(),
                if detail.full_score.is_empty() {
                    String::new()
                } else {
                    format!("，满分 {}", detail.full_score)
                }
            );

            let mut answers = book
                .as_ref()
                .and_then(|book| book.answers_for(&item.work_id))
                .cloned()
                .unwrap_or_default();
            if options.auto {
                let Some(tiku) = tiku else {
                    bail!("--auto 需要可用题库");
                };
                let generated = auto_answers(tiku, course, &page, options.query_delay).await?;
                for (qid, value) in generated {
                    answers.entry(qid).or_insert(value);
                }
            }

            let entry = WorkEntry {
                item,
                detail,
                answers,
            };
            if !entry.answers.is_empty() {
                println!("{}", answer_preview(&entry));
            }
            if options.submit || options.dry_run {
                let missing = missing_answers(&entry);
                if !missing.is_empty() {
                    warn!(
                        "  跳过提交：{} 还有 {} 题没有答案（{}）",
                        entry.detail.title,
                        missing.len(),
                        missing.join("、")
                    );
                } else if options.dry_run {
                    match build_form_fields(&page, &entry.answers) {
                        Ok(fields) => println!(
                            "  dry-run：{} 表单可提交（{} 个字段），未发送",
                            entry.detail.title,
                            fields.len()
                        ),
                        Err(error) => {
                            warn!("  dry-run 构建表单失败：{}：{error:#}", entry.detail.title)
                        }
                    }
                } else if confirm_submit(&entry.detail.title, options.yes).await? {
                    match submit_work(client, course, &page, &entry.answers, &entry.item.url).await
                    {
                        Ok(result) => {
                            let msg = result
                                .get("msg")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("已提交");
                            println!("  提交成功：{}：{msg}", entry.detail.title);
                        }
                        Err(error) => warn!("  提交失败：{}：{error:#}", entry.detail.title),
                    }
                } else {
                    println!("  已跳过提交：{}", entry.detail.title);
                }
            }
            entries.push(entry);
        }
        if entries.is_empty() {
            continue;
        }

        let base = unique_file_stem(
            &sanitize_filename(&course.title),
            &course.clazz_id,
            &mut used_names,
        );
        let markdown_path = options.out.join(format!("{base}.md"));
        let markdown = render_markdown(course, &entries);
        std::fs::write(&markdown_path, markdown)
            .with_context(|| format!("写入作业文件失败：{}", markdown_path.display()))?;
        println!(
            "{}：{} 份作业 -> {}",
            course.title,
            entries.len(),
            markdown_path.display()
        );

        if entries.iter().any(|entry| !entry.answers.is_empty()) {
            let answers_path = options.out.join(format!("{base}-answers.json"));
            let answers = answer_book_json(&entries);
            std::fs::write(
                &answers_path,
                serde_json::to_string_pretty(&answers).context("序列化答案文件失败")?,
            )
            .with_context(|| format!("写入答案文件失败：{}", answers_path.display()))?;
            println!("  答案文件 -> {}", answers_path.display());
        }

        if options.as_json {
            let json_path = options.out.join(format!("{base}.json"));
            let json = serde_json::to_string_pretty(&serde_json::json!({
                "course_id": course.course_id,
                "clazz_id": course.clazz_id,
                "title": course.title,
                "works": entries.iter().map(|entry| serde_json::json!({
                    "work_id": entry.item.work_id,
                    "list_title": entry.item.title,
                    "status": entry.item.status,
                    "time": entry.item.time,
                    "detail": entry.detail,
                })).collect::<Vec<_>>(),
            }))
            .context("序列化作业 JSON 失败")?;
            std::fs::write(&json_path, json)
                .with_context(|| format!("写入 JSON 失败：{}", json_path.display()))?;
            println!("  JSON -> {}", json_path.display());
        }

        exported += entries.len();
    }

    if exported == 0 {
        bail!("没有导出任何作业；请检查课程 ID、登录状态或作业是否已开放");
    }
    Ok(exported)
}

struct WorkEntry {
    item: HomeworkItem,
    detail: HomeworkDetail,
    answers: HashMap<String, AnswerValue>,
}

fn missing_answers(entry: &WorkEntry) -> Vec<String> {
    entry
        .detail
        .questions
        .iter()
        .filter(|question| entry.answers.get(&question.id).is_none_or(answer_is_empty))
        .map(|question| question.number.clone())
        .collect()
}

fn answer_is_empty(value: &AnswerValue) -> bool {
    match value {
        AnswerValue::Text(text) => text.trim().is_empty(),
        AnswerValue::List(values) => values.iter().all(|value| value.trim().is_empty()),
    }
}

fn answer_book_json(entries: &[WorkEntry]) -> serde_json::Value {
    let mut works = serde_json::Map::new();
    for entry in entries {
        let mut answers = serde_json::Map::new();
        let mut questions = serde_json::Map::new();
        for question in &entry.detail.questions {
            let value = entry
                .answers
                .get(&question.id)
                .map(answer_to_json)
                .unwrap_or_else(|| serde_json::Value::String(String::new()));
            answers.insert(question.id.clone(), value);
            questions.insert(
                question.id.clone(),
                serde_json::Value::String(format!(
                    "{}. {} {}",
                    question.number, question.kind, question.title
                )),
            );
        }
        let mut work = serde_json::Map::new();
        work.insert(
            "title".to_owned(),
            serde_json::Value::String(entry.detail.title.clone()),
        );
        work.insert("answers".to_owned(), serde_json::Value::Object(answers));
        work.insert("questions".to_owned(), serde_json::Value::Object(questions));
        works.insert(entry.item.work_id.clone(), serde_json::Value::Object(work));
    }
    serde_json::Value::Object(works)
}

fn answer_to_json(value: &AnswerValue) -> serde_json::Value {
    match value {
        AnswerValue::Text(text) => serde_json::Value::String(text.clone()),
        AnswerValue::List(values) => serde_json::Value::Array(
            values
                .iter()
                .map(|value| serde_json::Value::String(value.clone()))
                .collect(),
        ),
    }
}

/// 有些 AI 题库会把答案包成 `{"answer": ["..."]}`，导出前拆开。
fn clean_answer_payload(answer: &str) -> String {
    let trimmed = answer.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        return trimmed.to_owned();
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return trimmed.to_owned();
    };
    if let Some(items) = value.get("answer").and_then(serde_json::Value::as_array) {
        let text: Vec<String> = items
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect();
        if !text.is_empty() {
            return text.join("\n");
        }
    }
    trimmed.to_owned()
}

fn answer_preview(entry: &WorkEntry) -> String {
    let mut out = format!("  {}：\n", entry.detail.title);
    for question in &entry.detail.questions {
        let answer = entry
            .answers
            .get(&question.id)
            .map(AnswerValue::as_text)
            .unwrap_or_default();
        let display = if answer.is_empty() {
            "（缺）".to_owned()
        } else {
            display_answer(question, &answer)
        };
        out.push_str(&format!(
            "    {}. {} -> {}\n",
            question.number, question.kind, display
        ));
    }
    out
}

fn display_answer(question: &HomeworkQuestion, raw: &str) -> String {
    if question.options.is_empty() {
        return raw.to_owned();
    }
    let mut parts = Vec::new();
    for item in split_choice_items(raw) {
        if let Some(option) = find_option(question, &item) {
            let text: String = option.text.chars().take(40).collect();
            let suffix = if option.text.chars().count() > 40 {
                "…"
            } else {
                ""
            };
            parts.push(format!("{}. {text}{suffix}", option.label));
        } else {
            parts.push(item);
        }
    }
    if parts.is_empty() {
        raw.to_owned()
    } else {
        parts.join("；")
    }
}

async fn confirm_submit(title: &str, yes: bool) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    if !console::stdin_is_interactive() {
        bail!("非交互环境提交作业需要加 --yes（建议先不加 --submit 预览一次）");
    }
    let answer = console::CONSOLE
        .prompt(format!("确认提交《{title}》？[y/N] "))
        .await;
    Ok(answer.is_some_and(|answer| {
        matches!(
            answer.trim().to_ascii_lowercase().as_str(),
            "y" | "yes" | "是"
        )
    }))
}

struct AnswerBook {
    nested: HashMap<String, HashMap<String, AnswerValue>>,
    flat: Option<HashMap<String, AnswerValue>>,
}

impl AnswerBook {
    fn answers_for(&self, work_id: &str) -> Option<&HashMap<String, AnswerValue>> {
        if let Some(flat) = &self.flat {
            Some(flat)
        } else {
            self.nested.get(work_id)
        }
    }
}

fn load_answer_book(path: &Path) -> Result<AnswerBook> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("读取答案文件失败：{}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text).context("答案文件不是合法 JSON")?;
    let object = value
        .as_object()
        .ok_or_else(|| anyhow!("答案文件必须是 JSON 对象"))?;
    let nested = object.values().any(serde_json::Value::is_object);
    if nested {
        let mut works = HashMap::new();
        for (work_id, questions) in object {
            let Some(questions) = questions.as_object() else {
                continue;
            };
            // 新格式把答案放在 `answers` 下，旁边带 `questions` 方便人工对照；
            // 旧格式直接把 questionId 作为 key。
            let source = questions
                .get("answers")
                .and_then(serde_json::Value::as_object)
                .unwrap_or(questions);
            let mut answers = HashMap::new();
            for (qid, value) in source {
                if qid == "title" || qid == "questions" {
                    continue;
                }
                if let Some(value) = parse_answer_value(value) {
                    answers.insert(qid.clone(), value);
                }
            }
            works.insert(work_id.clone(), answers);
        }
        Ok(AnswerBook {
            nested: works,
            flat: None,
        })
    } else {
        let mut answers = HashMap::new();
        for (qid, value) in object {
            if let Some(value) = parse_answer_value(value) {
                answers.insert(qid.clone(), value);
            }
        }
        Ok(AnswerBook {
            nested: HashMap::new(),
            flat: Some(answers),
        })
    }
}

fn parse_answer_value(value: &serde_json::Value) -> Option<AnswerValue> {
    match value {
        serde_json::Value::String(text) => Some(AnswerValue::Text(text.clone())),
        serde_json::Value::Number(number) => Some(AnswerValue::Text(number.to_string())),
        serde_json::Value::Bool(flag) => Some(AnswerValue::Text(flag.to_string())),
        serde_json::Value::Array(items) => {
            let values: Vec<String> = items
                .iter()
                .filter_map(|item| match item {
                    serde_json::Value::String(text) => Some(text.clone()),
                    serde_json::Value::Number(number) => Some(number.to_string()),
                    serde_json::Value::Bool(flag) => Some(flag.to_string()),
                    _ => None,
                })
                .collect();
            (!values.is_empty()).then_some(AnswerValue::List(values))
        }
        _ => None,
    }
}

async fn auto_answers(
    tiku: &Tiku,
    course: &Course,
    page: &WorkPage,
    delay: f64,
) -> Result<HashMap<String, AnswerValue>> {
    let mut questions: Vec<Question> = page
        .detail
        .questions
        .iter()
        .map(|question| Question {
            id: question.id.clone(),
            title: question.title.clone(),
            options: question
                .options
                .iter()
                .map(|option| format!("{}. {}", option.label, option.text))
                .collect::<Vec<_>>()
                .join("\n"),
            q_type: QuestionType::from_code(&question.type_code),
            type_code: question.type_code.clone(),
        })
        .collect();
    if questions.is_empty() {
        return Ok(HashMap::new());
    }
    let answers = tiku
        .query_all(
            &mut questions,
            &QueryContext {
                course: Some(&course.title),
                delay,
                ..Default::default()
            },
        )
        .await;
    let mut out = HashMap::new();
    for (question, answer) in questions.iter().zip(answers) {
        let Some(answer) = answer else {
            continue;
        };
        let answer = clean_answer_payload(&answer);
        let resolved = matching::resolve_answer(question, &answer, &tiku.settings);
        if resolved.is_empty() {
            warn!("第 {} 题答案无法匹配选项，已跳过", question.id);
            continue;
        }
        out.insert(question.id.clone(), AnswerValue::Text(resolved));
    }
    Ok(out)
}

fn build_form_fields(
    page: &WorkPage,
    answers: &HashMap<String, AnswerValue>,
) -> Result<Vec<(String, String)>> {
    let mut form = page.form.clone();
    if form.action.trim().is_empty() {
        bail!("作业页面没有可提交的表单");
    }
    let qids: Vec<&str> = page
        .detail
        .questions
        .iter()
        .map(|question| question.id.as_str())
        .collect();
    form.set("answerwqbid", format!("{},", qids.join(",")));
    form.set("pyFlag", "");
    for question in &page.detail.questions {
        let Some(answer) = answers.get(&question.id) else {
            bail!("缺少第 {} 题答案", question.number);
        };
        for (name, value) in resolve_fields(question, answer)? {
            form.set(name, value);
        }
        form.set(format!("answertype{}", question.id), &question.type_code);
    }
    Ok(form.fields)
}

fn resolve_fields(
    question: &HomeworkQuestion,
    answer: &AnswerValue,
) -> Result<Vec<(String, String)>> {
    let answer_name = format!("answer{}", question.id);
    match question.type_code.as_str() {
        "0" => Ok(vec![(
            answer_name,
            choice_value(question, &answer.as_text(), false)?,
        )]),
        "1" => Ok(vec![(
            answer_name,
            choice_value(question, &answer.as_text(), true)?,
        )]),
        "3" => {
            let text = answer.as_text();
            let option = find_option(question, &text)
                .ok_or_else(|| anyhow!("第 {} 题找不到判定选项：{text}", question.number))?;
            Ok(vec![(answer_name, option.value.clone())])
        }
        "2" => {
            let blanks = match answer {
                AnswerValue::List(values) => values.clone(),
                AnswerValue::Text(text) => split_blanks(text),
            };
            let count = if question.blank_count > 0 {
                question.blank_count
            } else {
                blanks.len()
            };
            if blanks.len() < count {
                bail!(
                    "第 {} 题需要 {count} 个填空答案，实际只有 {}",
                    question.number,
                    blanks.len()
                );
            }
            Ok((1..=count)
                .map(|index| {
                    (
                        format!("answerEditor{}{}", question.id, index),
                        blanks[index - 1].clone(),
                    )
                })
                .collect())
        }
        "4" => Ok(vec![(answer_name, answer.as_text())]),
        code => bail!(
            "第 {} 题题型 {} 暂不支持自动提交",
            question.number,
            if code.is_empty() {
                &question.kind
            } else {
                code
            }
        ),
    }
}

fn choice_value(question: &HomeworkQuestion, raw: &str, multiple: bool) -> Result<String> {
    if multiple {
        let mut values = Vec::new();
        for item in split_choice_items(raw) {
            let option = find_option(question, &item)
                .ok_or_else(|| anyhow!("第 {} 题找不到选项：{item}", question.number))?;
            values.push(option.value.clone());
        }
        values.sort();
        values.dedup();
        if values.is_empty() {
            bail!("第 {} 题没有有效选项", question.number);
        }
        Ok(values.concat())
    } else {
        let option = find_option(question, raw)
            .ok_or_else(|| anyhow!("第 {} 题找不到选项：{raw}", question.number))?;
        Ok(option.value.clone())
    }
}

fn find_option<'a>(question: &'a HomeworkQuestion, raw: &str) -> Option<&'a HomeworkOption> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let stripped = matching::strip_option_prefix(raw);
    // 先按页面显示的字母匹配，再匹配 data 值和选项文本。不能把三者放在同一个
    // `find` 条件里：多选的底层字母可能和另一个选项的显示字母相同。
    for option in &question.options {
        if option.label.eq_ignore_ascii_case(raw) {
            return Some(option);
        }
    }
    for option in &question.options {
        if option.value.eq_ignore_ascii_case(raw) {
            return Some(option);
        }
    }
    for option in &question.options {
        if option.text.eq_ignore_ascii_case(raw) || option.text.eq_ignore_ascii_case(&stripped) {
            return Some(option);
        }
    }
    question.options.iter().find(|option| {
        option.label.eq_ignore_ascii_case(&stripped) || option.value.eq_ignore_ascii_case(&stripped)
    })
}

fn split_choice_items(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    for &sep in crate::tiku::check::MULTI_SEPARATORS {
        if trimmed.contains(sep) {
            return trimmed
                .split(sep)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }
    let separators = [',', '，', '、', ';', '；', '/', '|', '#', ' ', '\n', '\t'];
    if trimmed.chars().any(|ch| separators.contains(&ch)) {
        return trimmed
            .split(|ch: char| separators.contains(&ch))
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect();
    }
    if trimmed.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return trimmed.chars().map(|ch| ch.to_string()).collect();
    }
    vec![trimmed.to_owned()]
}

fn split_blanks(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    for &sep in crate::tiku::check::MULTI_SEPARATORS {
        if trimmed.contains(sep) {
            return trimmed
                .split(sep)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }
    for separator in ['|', '#', '；', ';', '\n'] {
        if trimmed.contains(separator) {
            return trimmed
                .split(separator)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }
    vec![trimmed.to_owned()]
}

async fn validate_work(client: &ChaoxingClient, course: &Course, referer: &str) -> Result<()> {
    let base = client.endpoints.mooc1.trim_end_matches('/');
    let url = format!("{base}/mooc-ans/work/validate");
    let body = match client
        .fetch_text(
            client
                .http
                .client
                .get(&url)
                .header(reqwest::header::REFERER, referer)
                .query(&[
                    ("courseId", course.course_id.as_str()),
                    ("classId", course.clazz_id.as_str()),
                    ("cpi", course.cpi.as_str()),
                ]),
        )
        .await
    {
        Ok(body) => body,
        Err(error) => {
            warn!("提交前校验失败，继续尝试提交：{error:#}");
            return Ok(());
        }
    };
    let Ok(data) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Ok(());
    };
    let status = data.get("status").and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
    });
    match status {
        Some(1) => bail!("账号状态异常，请重新登录后再提交"),
        Some(2) => bail!("提交作业需要验证码，请先在浏览器完成验证或手动提交"),
        _ => Ok(()),
    }
}

async fn submit_work(
    client: &ChaoxingClient,
    course: &Course,
    page: &WorkPage,
    answers: &HashMap<String, AnswerValue>,
    referer: &str,
) -> Result<serde_json::Value> {
    if !page.form.method.is_empty() && page.form.method != "post" {
        bail!("作业提交表单不是 POST，暂不支持");
    }
    validate_work(client, course, referer).await?;
    let fields = build_form_fields(page, answers)?;
    let base = client.endpoints.mooc1.trim_end_matches('/');
    let action = page.form.action.trim();
    if action.is_empty() {
        bail!("作业页面没有提交表单");
    }
    let url = if action.starts_with("http") {
        action.to_owned()
    } else {
        format!("{base}{action}")
    };
    let separator = if url.contains('?') { '&' } else { '?' };
    let url = format!("{url}{separator}ua=pc&formType=post&saveStatus=1&version=1");
    let fetched = client
        .fetch(
            client
                .http
                .client
                .post(&url)
                .header(reqwest::header::REFERER, referer)
                .header("X-Requested-With", "XMLHttpRequest")
                .form(&fields),
        )
        .await
        .context("提交作业请求失败")?;
    if let Some(error) = verification_required(&fetched.url, &fetched.body) {
        return Err(error);
    }
    if fetched.status == reqwest::StatusCode::FORBIDDEN {
        bail!("提交作业被拒绝（HTTP 403）");
    }
    if !fetched.status.is_success() {
        bail!("提交作业失败：HTTP {}", fetched.status);
    }
    let data: serde_json::Value = serde_json::from_str(&fetched.body)
        .with_context(|| format!("提交作业返回非 JSON：{}", snippet(&fetched.body, 200)))?;
    if data.get("status").and_then(serde_json::Value::as_bool) != Some(true) {
        bail!(
            "提交失败：{}",
            data.get("msg")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("服务器未返回成功状态")
        );
    }
    Ok(data)
}

pub(crate) async fn middle_tokens(
    client: &ChaoxingClient,
    course: &Course,
) -> Result<MiddleTokens> {
    let base = client.endpoints.mooc1.trim_end_matches('/');
    let referer = format!(
        "{}/mooc2-ans/visit/interaction",
        client.endpoints.mooc2.trim_end_matches('/')
    );
    client.wait_request().await;
    let response = client
        .http
        .no_redirect_client()?
        .get(format!("{base}/visit/stucoursemiddle"))
        .header(reqwest::header::REFERER, &referer)
        .query(&[
            ("courseid", course.course_id.as_str()),
            ("clazzid", course.clazz_id.as_str()),
            ("cpi", course.cpi.as_str()),
            ("ismooc2", "1"),
            ("v", "2"),
        ])
        .send()
        .await
        .context("请求课程中间页失败")?;
    let status = response.status();
    let html = if status.is_redirection() {
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| anyhow!("课程中间页缺少跳转地址"))?;
        let target = absolute_url(base, location);
        client
            .fetch_text(
                client
                    .http
                    .client
                    .get(&target)
                    .header(reqwest::header::REFERER, &referer),
            )
            .await
            .context("读取课程主页失败")?
    } else if status.is_success() {
        response.text().await.context("读取课程中间页失败")?
    } else {
        bail!("读取课程中间页失败：HTTP {status}");
    };

    if let Some(error) = verification_required(base, &html) {
        return Err(error);
    }
    let doc = Html::parse_document(&html);
    let field = |id: &str| hidden_value(&doc, id);
    let Some(enc) = field("enc") else {
        bail!(
            "课程主页缺少 enc，可能登录失效或被重定向；响应片段：{}",
            snippet(&html, 160)
        );
    };
    let Some(work_enc) = field("workEnc") else {
        bail!("课程主页缺少 workEnc；响应片段：{}", snippet(&html, 160));
    };
    Ok(MiddleTokens {
        enc,
        work_enc,
        openc: field("openc").unwrap_or_default(),
        t: field("t").unwrap_or_else(now_ms),
        cpi: field("cpi").unwrap_or_else(|| course.cpi.clone()),
    })
}

async fn fetch_work_list(
    client: &ChaoxingClient,
    course: &Course,
    tokens: &MiddleTokens,
) -> Result<String> {
    let base = client.endpoints.mooc1.trim_end_matches('/');
    let referer = format!(
        "{base}/mooc-ans/mycourse/stu?courseid={}&clazzid={}&cpi={}",
        course.course_id, course.clazz_id, course.cpi
    );
    let url = format!("{base}/mooc2/work/list");
    let html = client
        .fetch_text(
            client
                .http
                .client
                .get(&url)
                .header(reqwest::header::REFERER, &referer)
                .query(&[
                    ("courseId", course.course_id.as_str()),
                    ("classId", course.clazz_id.as_str()),
                    ("cpi", tokens.cpi.as_str()),
                    ("ut", "s"),
                    ("openc", tokens.openc.as_str()),
                    ("enc", tokens.work_enc.as_str()),
                    ("t", tokens.t.as_str()),
                    ("stuenc", tokens.enc.as_str()),
                    ("isdisplaytable", "2"),
                ]),
        )
        .await
        .context("读取作业列表失败")?;
    if let Some(error) = verification_required(&url, &html) {
        return Err(error);
    }
    if html.contains("无权限") || html.contains("您长时间没有操作") {
        bail!("作业列表没有访问权限；响应片段：{}", snippet(&html, 200));
    }
    Ok(html)
}

async fn fetch_work_page(client: &ChaoxingClient, url: &str) -> Result<String> {
    let html = client
        .fetch_text(client.http.client.get(url))
        .await
        .context("读取作业详情失败")?;
    if let Some(error) = verification_required(url, &html) {
        return Err(error);
    }
    if html.contains("无权限") {
        bail!("作业详情没有访问权限；响应片段：{}", snippet(&html, 200));
    }
    Ok(html)
}

/// 解析作业列表页（`mooc2/work/list`）。
pub fn parse_homework_list(html: &str) -> Vec<HomeworkItem> {
    let doc = Html::parse_document(html);
    let mut items = Vec::new();
    for li in doc.select(&WORK_ITEM) {
        let Some(url) = attr(&li, "data").map(str::to_owned) else {
            continue;
        };
        let title = first(&li, &WORK_TITLE)
            .map(|el| text_of(&el))
            .unwrap_or_default()
            .trim()
            .to_owned();
        let aria_title = attr(&li, "aria-label")
            .and_then(|label| label.split(';').next())
            .unwrap_or_default()
            .trim()
            .to_owned();
        items.push(HomeworkItem {
            work_id: WORK_ID_RE
                .captures(&url)
                .map(|c| c[1].to_owned())
                .unwrap_or_default(),
            title: if title.is_empty() { aria_title } else { title },
            status: first(&li, &WORK_STATUS)
                .map(|el| text_of(&el))
                .unwrap_or_default()
                .trim()
                .to_owned(),
            time: first(&li, &WORK_TIME)
                .map(|el| text_of(&el))
                .unwrap_or_default()
                .trim()
                .to_owned(),
            url,
        });
    }
    items
}

/// 解析作业详情页（`mooc2/work/task`），同时提取提交表单。
pub fn parse_work_page(html: &str) -> WorkPage {
    WorkPage {
        detail: parse_homework_detail(html),
        form: parse_work_form(html),
    }
}

/// 解析作业详情页（`mooc2/work/task`）。
pub fn parse_homework_detail(html: &str) -> HomeworkDetail {
    let doc = Html::parse_document(html);
    let decoder = FontDecoder::from_html(&doc).ok().flatten();
    let mut detail = HomeworkDetail {
        title: first_doc(&doc, &WORK_DETAIL_TITLE)
            .map(|el| text_of(&el))
            .unwrap_or_default()
            .trim()
            .to_owned(),
        ..Default::default()
    };
    for span in doc.select(&WORK_INFO_SPAN) {
        let text = text_of(&span);
        if let Some(value) = after_label(&text, "题量") {
            detail.question_count = value;
        } else if let Some(value) = after_label(&text, "满分") {
            detail.full_score = value;
        }
    }
    if let Some(time) = first_doc(&doc, &WORK_INFO_TIME) {
        let text = text_of(&time);
        detail.answer_window = after_label(&text, "作答时间").unwrap_or_else(|| clean_text(&text));
    }
    for (index, div) in doc.select(&QUESTION).enumerate() {
        let id = attr(&div, "data").unwrap_or_default().to_owned();
        let kind = attr(&div, "typeName")
            .map(str::to_owned)
            .or_else(|| {
                first(&div, &TYPE_LABEL).map(|label| {
                    text_of(&label)
                        .trim()
                        .trim_matches(['(', ')', '（', '）'])
                        .to_owned()
                })
            })
            .unwrap_or_default();
        let number = attr(&div, "aria-label")
            .and_then(|label| QUESTION_NO_RE.captures(label))
            .map(|c| c[1].to_owned())
            .unwrap_or_else(|| (index + 1).to_string());
        let title = first(&div, &QUESTION_TITLE)
            .map(|el| clean_title(&extract_rich(&el, decoder.as_ref())))
            .unwrap_or_default();
        let type_code = named_value(&div, &format!("answertype{id}"))
            .unwrap_or_else(|| type_code_from_kind(&kind));
        let blank_count = named_value(&div, &format!("tiankongsize{id}"))
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let options = div
            .select(&OPTION_ROW)
            .map(|row| {
                let label = first(&row, &OPTION_LABEL)
                    .map(|el| text_of(&el).trim().to_owned())
                    .unwrap_or_default();
                let value = first(&row, &OPTION_LABEL)
                    .and_then(|el| attr(&el, "data"))
                    .map(str::to_owned)
                    .unwrap_or_else(|| label.clone());
                HomeworkOption {
                    label,
                    value,
                    text: first(&row, &OPTION_TEXT)
                        .map(|el| one_line(&extract_rich(&el, decoder.as_ref())))
                        .unwrap_or_default(),
                }
            })
            .filter(|option| !option.label.is_empty() || !option.text.is_empty())
            .collect();
        let saved_answer = saved_answers(&div, &id);
        detail.questions.push(HomeworkQuestion {
            id,
            number,
            kind,
            type_code,
            title,
            options,
            blank_count,
            saved_answer,
        });
    }
    detail
}

/// 解析作业详情页的 `form#submitForm`，保留所有隐藏字段和输入框。
pub fn parse_work_form(html: &str) -> WorkForm {
    let doc = Html::parse_document(html);
    let Some(form) = doc.select(&SUBMIT_FORM).next() else {
        return WorkForm::default();
    };
    let mut work = WorkForm {
        action: attr(&form, "action").unwrap_or_default().to_owned(),
        method: attr(&form, "method").unwrap_or("post").to_ascii_lowercase(),
        fields: Vec::new(),
    };
    for input in form.select(&INPUT) {
        let Some(name) = attr(&input, "name").filter(|name| !name.is_empty()) else {
            continue;
        };
        work.set(name, attr(&input, "value").unwrap_or_default());
    }
    for textarea in form.select(&TEXTAREA) {
        let Some(name) = attr(&textarea, "name").filter(|name| !name.is_empty()) else {
            continue;
        };
        work.set(name, text_of(&textarea));
    }
    work
}

fn named_value(el: &ElementRef<'_>, name: &str) -> Option<String> {
    el.select(&INPUT)
        .find(|input| attr(input, "name") == Some(name))
        .and_then(|input| attr(&input, "value"))
        .map(str::to_owned)
}

fn type_code_from_kind(kind: &str) -> String {
    match kind {
        "单选题" => "0",
        "多选题" => "1",
        "填空题" => "2",
        "判断题" => "3",
        "简答题" => "4",
        _ => "",
    }
    .to_owned()
}

fn saved_answers(div: &ElementRef<'_>, id: &str) -> Vec<String> {
    if id.is_empty() {
        return Vec::new();
    }
    let wanted = format!("answer{id}");
    let editor_prefix = format!("answerEditor{id}");
    let mut answers = Vec::new();
    for el in div.select(&INPUT) {
        let name = attr(&el, "name").unwrap_or_default();
        if name == wanted || name.starts_with(&editor_prefix) {
            if let Some(value) = attr(&el, "value").map(str::trim).filter(|v| !v.is_empty()) {
                answers.push(value.to_owned());
            }
        }
    }
    for el in div.select(&TEXTAREA) {
        let name = attr(&el, "name").unwrap_or_default();
        if name == wanted || name.starts_with(&editor_prefix) {
            let raw = text_of(&el);
            let value = HTML_TAG_RE.replace_all(&raw, " ");
            let value = one_line(&value);
            if !value.is_empty() {
                answers.push(value);
            }
        }
    }
    answers
}

fn render_markdown(course: &Course, works: &[WorkEntry]) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", course.title));
    out.push_str(&format!(
        "- 课程 ID：{} / 班级 ID：{}\n",
        course.course_id, course.clazz_id
    ));
    out.push_str(&format!(
        "- 导出时间：{}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    ));
    out.push_str("- 说明：仅导出题目供复习，未提交或修改任何作答。\n\n");

    for entry in works {
        let item = &entry.item;
        let detail = &entry.detail;
        out.push_str(&format!("## {}\n\n", detail.title));
        if !item.status.is_empty() {
            out.push_str(&format!("- 状态：{}\n", item.status));
        }
        if !item.time.is_empty() {
            out.push_str(&format!("- 时间：{}\n", item.time));
        }
        if !detail.question_count.is_empty() {
            out.push_str(&format!("- 题量：{}\n", detail.question_count));
        }
        if !detail.full_score.is_empty() {
            out.push_str(&format!("- 满分：{}\n", detail.full_score));
        }
        if !detail.answer_window.is_empty() {
            out.push_str(&format!("- 作答时间：{}\n", detail.answer_window));
        }
        out.push('\n');

        for question in &detail.questions {
            out.push_str(&format!(
                "### {}. {}\n\n",
                question.number,
                if question.kind.is_empty() {
                    "题目"
                } else {
                    question.kind.as_str()
                }
            ));
            if !question.title.is_empty() {
                out.push_str(&question.title);
                out.push_str("\n\n");
            }
            for option in &question.options {
                out.push_str(&format!("- {}. {}\n", option.label, option.text));
            }
            if !question.options.is_empty() {
                out.push('\n');
            }
            if !question.saved_answer.is_empty() {
                out.push_str(&format!(
                    "> 已保存的作答：{}\n\n",
                    question.saved_answer.join(" / ")
                ));
            }
        }
    }
    out
}

fn extract_rich(el: &ElementRef<'_>, decoder: Option<&FontDecoder>) -> String {
    let mut out = String::new();
    for node in el.descendants() {
        match node.value() {
            Node::Text(text) => out.push_str(&decode_text(decoder, text)),
            Node::Element(element) if element.name() == "img" => {
                let src = element.attr("src").unwrap_or_default();
                if !src.is_empty() {
                    out.push_str(&format!("![图片]({src})"));
                }
            }
            Node::Element(element) if element.name() == "br" => out.push('\n'),
            Node::Element(element)
                if element.name() == "p" && !out.is_empty() && !out.ends_with('\n') =>
            {
                out.push('\n');
            }
            _ => {}
        }
    }
    out
}

fn decode_text(decoder: Option<&FontDecoder>, text: &str) -> String {
    match decoder {
        Some(decoder) => decoder.decode(text),
        None => text.to_owned(),
    }
}

fn clean_title(raw: &str) -> String {
    let without_number = LEADING_NUMBER_RE.replace(raw, "");
    let without_type = TYPE_MARK_RE.replace_all(&without_number, "");
    clean_text(&without_type)
}

fn clean_text(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        let line = one_line(line);
        if line.is_empty() && matches!(lines.last(), Some(last) if last.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    while matches!(lines.first(), Some(line) if line.is_empty()) {
        lines.remove(0);
    }
    while matches!(lines.last(), Some(line) if line.is_empty()) {
        lines.pop();
    }
    BLANK_LINES_RE
        .replace_all(&lines.join("\n"), "\n\n")
        .to_string()
}

fn one_line(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn after_label(text: &str, label: &str) -> Option<String> {
    let (_, rest) = text.split_once(label)?;
    let value = rest
        .trim_start_matches([':', '：', ' ', '\u{a0}'])
        .trim()
        .to_owned();
    (!value.is_empty()).then_some(value)
}

fn hidden_value(doc: &Html, id: &str) -> Option<String> {
    doc.select(&INPUT)
        .find(|input| attr(input, "id") == Some(id))
        .and_then(|input| attr(&input, "value"))
        .map(str::to_owned)
}

fn absolute_url(base: &str, location: &str) -> String {
    if location.starts_with("http://") || location.starts_with("https://") {
        location.to_owned()
    } else if location.starts_with('/') {
        format!("{base}{location}")
    } else {
        format!("{base}/{location}")
    }
}

fn now_ms() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

fn first<'a>(el: &ElementRef<'a>, selector: &Selector) -> Option<ElementRef<'a>> {
    el.select(selector).next()
}

fn first_doc<'a>(doc: &'a Html, selector: &Selector) -> Option<ElementRef<'a>> {
    doc.select(selector).next()
}

fn attr<'a>(el: &ElementRef<'a>, name: &str) -> Option<&'a str> {
    el.value().attr(name)
}

fn text_of(el: &ElementRef<'_>) -> String {
    el.text().collect()
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            ch if ch.is_control() => '_',
            ch => ch,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "course".to_owned()
    } else {
        trimmed.chars().take(120).collect()
    }
}

fn unique_file_stem(base: &str, clazz_id: &str, used: &mut HashSet<String>) -> String {
    let mut candidate = base.to_owned();
    if used.contains(&candidate) {
        candidate = format!("{base}-{clazz_id}");
    }
    let mut index = 2;
    while used.contains(&candidate) {
        candidate = format!("{base}-{clazz_id}-{index}");
        index += 1;
    }
    used.insert(candidate.clone());
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn homework_list_extracts_links_titles_and_status() {
        let html = r#"
        <div class="bottomList"><ul>
          <li onclick="goTask(this);" data="https://mooc1.chaoxing.com/mooc-ans/mooc2/work/task?courseId=1&classId=2&cpi=3&workId=57600508&answerId=55788500&enc=abc" aria-label="第四五六章 作业（大四选修） ; 未交">
            <p class="overHidden2 fl">第四五六章 作业（大四选修）</p>
            <p class="status fl">未交</p>
            <div class="time notOver">剩余20小时14分钟</div>
          </li>
        </ul></div>"#;
        let items = parse_homework_list(html);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].work_id, "57600508");
        assert_eq!(items[0].title, "第四五六章 作业（大四选修）");
        assert_eq!(items[0].status, "未交");
        assert_eq!(items[0].time, "剩余20小时14分钟");
        assert!(items[0].url.contains("workId=57600508"));
    }

    #[test]
    fn homework_detail_keeps_displayed_option_letters_and_images() {
        let html = r#"
        <h2 class="mark_title">第一章 作业</h2>
        <div class="infoHead"><span>题量: 2</span><span>满分: 100</span>
          <p>作答时间:<em>10-27 11:07</em>至<em>11-08 22:30</em></p></div>
        <div class="questionLi singleQuesId" typeName="单选题" data="405631708" aria-label="题目 1. ">
          <h3 class="mark_name">1.<span class="colorShallow">(单选题)</span>
            <p>在调用 C 函数时，参数依次是：</p>
            <p><img src="https://example.com/a.jpg"></p>
          </h3>
          <input type="hidden" name="answer405631708" value="">
          <div class="answerBg"><span class="num_option">A</span><div class="answer_p"><p>1 2 3</p></div></div>
          <div class="answerBg"><span class="num_option_dx">B</span><div class="answer_p"><p>1 2 2</p></div></div>
        </div>
        <div class="questionLi singleQuesId" typeName="判断题" data="405631444" aria-label="题目 2. ">
          <h3 class="mark_name">2.<span class="colorShallow">(判断题)</span><p>该指令是入栈操作。</p></h3>
          <input type="hidden" name="answer405631444" value="A">
          <div class="answerBg"><span class="num_option">A</span><div class="answer_p"><p>对</p></div></div>
          <div class="answerBg"><span class="num_option">B</span><div class="answer_p"><p>错</p></div></div>
        </div>"#;
        let detail = parse_homework_detail(html);
        assert_eq!(detail.title, "第一章 作业");
        assert_eq!(detail.question_count, "2");
        assert_eq!(detail.full_score, "100");
        assert_eq!(detail.answer_window, "10-27 11:07至11-08 22:30");
        assert_eq!(detail.questions.len(), 2);
        assert_eq!(detail.questions[0].number, "1");
        assert_eq!(detail.questions[0].kind, "单选题");
        assert!(detail.questions[0].title.contains("在调用 C 函数时"));
        assert!(
            detail.questions[0]
                .title
                .contains("![图片](https://example.com/a.jpg)")
        );
        assert_eq!(detail.questions[0].options[1].label, "B");
        assert_eq!(detail.questions[0].options[1].text, "1 2 2");
        assert_eq!(detail.questions[1].saved_answer, vec!["A".to_owned()]);
    }

    #[test]
    fn filename_strips_path_separators() {
        assert_eq!(sanitize_filename("a/b:c*?\"<>|"), "a_b_c______");
        assert_eq!(sanitize_filename("  ...  "), "course");
    }

    fn option(label: &str, value: &str, text: &str) -> HomeworkOption {
        HomeworkOption {
            label: label.into(),
            value: value.into(),
            text: text.into(),
        }
    }

    fn page_with(question: HomeworkQuestion) -> WorkPage {
        WorkPage {
            detail: HomeworkDetail {
                title: "测试作业".into(),
                questions: vec![question],
                ..Default::default()
            },
            form: WorkForm {
                action: "/mooc-ans/work/addStudentWorkNewWeb?courseid=1".into(),
                method: "post".into(),
                fields: vec![],
            },
        }
    }

    #[test]
    fn choice_answer_maps_displayed_letter_to_backend_value() {
        let page = page_with(HomeworkQuestion {
            id: "q1".into(),
            number: "1".into(),
            kind: "单选题".into(),
            type_code: "0".into(),
            options: vec![
                option("A", "C", "甲"),
                option("B", "D", "乙"),
                option("C", "A", "丙"),
                option("D", "B", "丁"),
            ],
            ..Default::default()
        });
        let answers = HashMap::from([("q1".to_owned(), AnswerValue::Text("A".into()))]);
        let fields = build_form_fields(&page, &answers).unwrap();
        assert!(fields.contains(&("answerq1".to_owned(), "C".to_owned())));
        assert!(fields.contains(&("answertypeq1".to_owned(), "0".to_owned())));
        assert!(fields.contains(&("answerwqbid".to_owned(), "q1,".to_owned())));
    }

    #[test]
    fn multiple_answer_sorts_backend_values() {
        let page = page_with(HomeworkQuestion {
            id: "q2".into(),
            number: "2".into(),
            kind: "多选题".into(),
            type_code: "1".into(),
            options: vec![
                option("A", "C", "甲"),
                option("B", "A", "乙"),
                option("C", "D", "丙"),
            ],
            ..Default::default()
        });
        let answers = HashMap::from([("q2".to_owned(), AnswerValue::Text("AC".into()))]);
        let fields = build_form_fields(&page, &answers).unwrap();
        assert!(fields.contains(&("answerq2".to_owned(), "CD".to_owned())));
    }

    #[test]
    fn judgement_answer_accepts_chinese_text() {
        let page = page_with(HomeworkQuestion {
            id: "q3".into(),
            number: "3".into(),
            kind: "判断题".into(),
            type_code: "3".into(),
            options: vec![option("A", "true", "对"), option("B", "false", "错")],
            ..Default::default()
        });
        let answers = HashMap::from([("q3".to_owned(), AnswerValue::Text("错".into()))]);
        let fields = build_form_fields(&page, &answers).unwrap();
        assert!(fields.contains(&("answerq3".to_owned(), "false".to_owned())));
    }

    #[test]
    fn fill_in_answers_use_editor_fields() {
        let page = page_with(HomeworkQuestion {
            id: "q4".into(),
            number: "4".into(),
            kind: "填空题".into(),
            type_code: "2".into(),
            blank_count: 2,
            ..Default::default()
        });
        let answers = HashMap::from([(
            "q4".to_owned(),
            AnswerValue::List(vec!["32".into(), "哈佛".into()]),
        )]);
        let fields = build_form_fields(&page, &answers).unwrap();
        assert!(fields.contains(&("answerEditorq41".to_owned(), "32".to_owned())));
        assert!(fields.contains(&("answerEditorq42".to_owned(), "哈佛".to_owned())));
    }

    #[test]
    fn json_wrapped_ai_answer_is_unwrapped() {
        assert_eq!(
            clean_answer_payload(r#"{"answer": ["第一点", "第二点"]}"#),
            "第一点\n第二点"
        );
        assert_eq!(clean_answer_payload("普通答案"), "普通答案");
    }

    #[tokio::test]
    async fn submit_posts_form_fields_with_backend_values() {
        use std::sync::Arc;

        use crate::client::Endpoints;
        use crate::http::Http;
        use crate::testutil::{MockResponse, MockServer};

        let server = MockServer::start(vec![
            MockResponse::json(200, serde_json::json!({"status": 3})),
            MockResponse::json(200, serde_json::json!({"status": true, "msg": "ok"})),
        ])
        .await;
        let client = ChaoxingClient::new_with_endpoints(
            Arc::new(Http::new("/nonexistent/cookies.txt").unwrap()),
            Endpoints::all(&server.url),
        );
        let course = Course {
            course_id: "1".into(),
            clazz_id: "2".into(),
            cpi: "3".into(),
            ..Default::default()
        };
        let page = WorkPage {
            detail: HomeworkDetail {
                title: "测试作业".into(),
                questions: vec![HomeworkQuestion {
                    id: "q1".into(),
                    number: "1".into(),
                    kind: "单选题".into(),
                    type_code: "0".into(),
                    options: vec![option("A", "C", "甲"), option("B", "D", "乙")],
                    ..Default::default()
                }],
                ..Default::default()
            },
            form: WorkForm {
                action: "/mooc-ans/work/addStudentWorkNewWeb?courseid=1".into(),
                method: "post".into(),
                fields: vec![("courseId".into(), "1".into())],
            },
        };
        let answers = HashMap::from([("q1".to_owned(), AnswerValue::Text("A".into()))]);
        let result = submit_work(
            &client,
            &course,
            &page,
            &answers,
            "https://mooc1.chaoxing.com/mooc-ans/mooc2/work/task?workId=1",
        )
        .await
        .unwrap();
        assert_eq!(result["status"], true);

        let requests = server.requests();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].path.starts_with("/mooc-ans/work/validate?"));
        assert_eq!(requests[1].method, "POST");
        assert!(
            requests[1]
                .path
                .starts_with("/mooc-ans/work/addStudentWorkNewWeb?")
        );
        let body = &requests[1].body;
        assert!(body.contains("answerq1=C"), "{body}");
        assert!(
            body.contains("answerwqbid=q1%2C") || body.contains("answerwqbid=q1,"),
            "{body}"
        );
        assert!(requests[1].path.contains("ua=pc"), "{}", requests[1].path);
    }

    #[test]
    fn work_form_extracts_named_hidden_fields() {
        let html = r#"
        <form action="/mooc-ans/work/addStudentWorkNewWeb?courseid=1" method="post" id="submitForm">
          <input type="hidden" name="courseId" value="265855129" />
          <input type="hidden" name="answer405631708" value="" />
          <textarea name="answerEditor4056315451"></textarea>
        </form>"#;
        let form = parse_work_form(html);
        assert_eq!(
            form.action,
            "/mooc-ans/work/addStudentWorkNewWeb?courseid=1"
        );
        assert_eq!(form.method, "post");
        assert!(
            form.fields
                .contains(&("courseId".into(), "265855129".into()))
        );
        assert!(form.fields.contains(&("answer405631708".into(), "".into())));
        assert!(
            form.fields
                .contains(&("answerEditor4056315451".into(), "".into()))
        );
    }
}
