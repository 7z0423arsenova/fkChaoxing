//! 学习通正式考试：抓取试卷、终端作答、逐题暂存（不交卷）。
//!
//! 考试与作业是两套独立接口：
//! 1. `GET exam-ans/exam/test/reVersionTestStartNew` 逐题加载（每页 1 题）；
//! 2. `POST exam-ans/exam/test/reVersionSubmitTestNew` 提交当前题答案。
//!
//! 同一个提交接口靠 `tempSave` 区分“暂存”（true）与“交卷”（false）。本模块
//! 只使用 `tempSave=true`，永远不碰交卷；考试会一直挂到自然时间结束自动收卷。

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result, anyhow, bail};
use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use serde::Serialize;
use tracing::{info, warn};
use url::Url;

use crate::client::ChaoxingClient;
use crate::console;
use crate::font::FontDecoder;
use crate::homework::middle_tokens;
use crate::http::{snippet, verification_required};
use crate::models::{Course, Question, QuestionType};
use crate::tiku::{QueryContext, Tiku, TikuSettings, matching};

macro_rules! selector {
    ($name:ident, $css:expr) => {
        static $name: LazyLock<Selector> =
            LazyLock::new(|| Selector::parse($css).expect("valid selector"));
    };
}

selector!(INPUT, "input");
selector!(TEXTAREA, "textarea");
selector!(SUBMIT_FORM, "form#submitTest");
selector!(QUESTION, "div.singleQuesId");
selector!(QUESTION_TITLE, "h3.mark_name");
selector!(QUESTION_BODY, "h3.mark_name div");
selector!(TYPE_LABEL, "span.colorShallow");
selector!(OPTION_ROW, "div.answerBg");
selector!(OPTION_LABEL, "span[class*='num_option']");
selector!(OPTION_TEXT, "div.answer_p");
selector!(SUBJECT, "h2.h2_subject");
selector!(EXAM_ITEM, "div.bottomList > ul > li");
selector!(EXAM_TITLE, "p.overHidden2");
selector!(EXAM_STATUS, "p.status");
selector!(EXAM_LINK, "div[onclick]");

static TOTAL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:Number of questions|题量)\s*[:：]\s*(\d+)").unwrap());
static BLANK_LINES_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").unwrap());
static LEADING_NUMBER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\d+\s*[.、．]\s*").unwrap());
static TYPE_MARK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[（(]\s*(单选题|多选题|判断题|填空题|简答题)[^）)]*[)）]").unwrap()
});

/// 从进入考试的 URL 解析出的会话参数。
#[derive(Debug, Clone)]
struct ExamSession {
    /// 接口域名，从用户 URL 的 scheme+host 得到。
    base: String,
    course_id: String,
    class_id: String,
    cpi: String,
    openc: String,
    /// URL 里的 `tId`，即 testPaperId。
    test_paper_id: String,
    /// URL 里的 `id`，即 testUserRelationId。
    relation_id: String,
    enc: String,
    remain_time: String,
    last_update_time: String,
    /// 当前题号（0 起始）。
    start: usize,
    /// 总题数（首次 GET 后从页面解析）。
    total: usize,
    /// 考试名称。
    title: String,
}

/// 一道考试题目。
#[derive(Debug, Clone, Default, Serialize)]
pub struct ExamQuestion {
    /// 题目在后端表单里的 id，提交时拼 `answer<id>`。
    pub id: String,
    /// 题号，从 1 开始。
    pub number: String,
    /// 单选题、多选题、判断题、填空题、简答题。
    pub kind: String,
    /// 原始题型代码（0 单选、1 多选、2 填空、3 判断、4 简答）。
    pub type_code: String,
    /// 题干，图片会写成 Markdown 图片链接。
    pub title: String,
    pub options: Vec<ExamOption>,
    /// 页面上已保存的作答；未作答时为空。
    #[serde(skip)]
    pub saved_answer: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ExamOption {
    /// 页面显示的选项字母（学习通会打乱顺序，和底层 data 不一定一致）。
    pub label: String,
    /// 提交时真正要填的值（`data` 属性；判断题是 `true/false`）。
    pub value: String,
    pub text: String,
}

/// 一个题目页面：题目 + 可提交表单的全部字段。
#[derive(Debug, Clone)]
struct ExamPage {
    start: usize,
    subject: String,
    total: usize,
    question: ExamQuestion,
    /// 提交表单的隐藏字段与输入框（含 `answer<id>` 等）。
    form: Vec<(String, String)>,
}

/// 用户/题库给出的答案。选择题是选项字母或判定词，填空题可以用多个空。
#[derive(Debug, Clone, PartialEq, Eq)]
enum AnswerValue {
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

/// 一次暂存（tempSave=true）的响应。
struct SubmitResponse {
    last_update_time: String,
    remain_time: String,
    enc: String,
}

/// 考试命令的运行选项。
pub struct RunOptions<'a> {
    /// 进入考试的完整 URL（浏览器地址栏复制）。
    pub url: &'a str,
    pub out: &'a Path,
    pub as_json: bool,
    /// 手动答案文件（questionId -> 答案）。
    pub answers: Option<&'a Path>,
    /// 用题库/大模型自动作答。
    pub auto: bool,
    /// 真正逐题暂存（tempSave=true，不交卷）；默认只导出和预览。
    pub save: bool,
    /// 逐题暂存后主动交卷（tempSave=false，结束考试）；默认不交卷。
    pub submit: bool,
    /// 只构建提交表单并检查，不发请求。
    pub dry_run: bool,
    /// 跳过交互确认。
    pub yes: bool,
    pub query_delay: f64,
}

/// 抓取试卷并（可选）作答与暂存。
pub async fn run(
    client: &ChaoxingClient,
    tiku: Option<&Tiku>,
    options: &RunOptions<'_>,
) -> Result<usize> {
    if (options.save || options.submit || options.dry_run)
        && options.answers.is_none()
        && !options.auto
    {
        bail!("--save/--submit/--dry-run 需要同时提供 --answers 或 --auto");
    }
    if options.auto && tiku.is_none() {
        bail!("--auto 需要可用题库；请先在 [tiku] 中配置 provider");
    }
    let answer_book = match options.answers {
        Some(path) => Some(load_answer_book(path)?),
        None => None,
    };

    let mut session = parse_entry_url(options.url)?;
    std::fs::create_dir_all(options.out)
        .with_context(|| format!("创建输出目录失败：{}", options.out.display()))?;

    // 第一次进入，解析元信息（总题数、标题）。
    let mut current = fetch_page(client, &session, session.start).await?;
    if session.total == 0 {
        session.total = current.total;
    }
    if session.title.is_empty() {
        session.title = current.subject.clone();
    }
    if session.total == 0 {
        bail!("无法从考试页面解析总题数；请确认 URL 是已进入考试后的地址");
    }
    info!("考试：{}，共 {} 题", session.title, session.total);

    let total = session.total;
    let mut questions: Vec<ExamQuestion> = Vec::with_capacity(total);
    questions.resize(total, ExamQuestion::default());
    let mut answers: Vec<Option<AnswerValue>> = Vec::with_capacity(total);
    answers.resize(total, None);

    // save/dry-run 需要交互确认（非交互环境必须 --yes）。
    if options.save && !options.yes && !console::stdin_is_interactive() {
        bail!("非交互环境暂存需要加 --yes");
    }
    if options.save && !options.yes && !confirm_save(&session.title, total, options.yes).await? {
        println!("已取消暂存");
        return Ok(0);
    }

    // 单遍遍历：顺序抓题，抓到一题就算答案并立即提交（save）或构建检查（dry-run）。
    // 中途某题失败只会停在这里，前面已经提交的题不会丢。
    let mut saved = 0usize;
    let mut buildable = 0usize;
    for (target, slot) in answers.iter_mut().enumerate().take(total) {
        if current.start != target {
            let resp = submit_page(client, &session, &mut current, None).await?;
            update_session(&mut session, &resp);
            current = fetch_page(client, &session, target).await?;
        }
        record_page(&current, &mut questions);
        let resolved = if current.question.saved_answer.is_empty() {
            resolve_answer_for(&current.question, tiku, answer_book.as_ref(), options).await?
        } else {
            None
        };
        *slot = resolved.clone();
        let Some(answer) = resolved else {
            continue;
        };
        if options.dry_run {
            match build_submit_fields(&current, &answer) {
                Ok(_) => buildable += 1,
                Err(error) => warn!("第 {} 题构建表单失败，跳过：{error:#}", target + 1),
            }
        } else if options.save || options.submit {
            match submit_page(client, &session, &mut current, Some(&answer)).await {
                Ok(resp) => {
                    update_session(&mut session, &resp);
                    saved += 1;
                    info!("暂存第 {} 题", target + 1);
                }
                Err(error) => warn!("第 {} 题暂存失败，跳过：{error:#}", target + 1),
            }
        }
    }

    // 导出试卷 Markdown 与答案 JSON。
    let base = sanitize_filename(&session.title);
    let markdown_path = options.out.join(format!("{base}.md"));
    let markdown = render_markdown(&session, &questions, &answers);
    std::fs::write(&markdown_path, markdown)
        .with_context(|| format!("写入试卷文件失败：{}", markdown_path.display()))?;
    println!(
        "{}：{} 题 -> {}",
        session.title,
        questions.iter().filter(|q| !q.id.is_empty()).count(),
        markdown_path.display()
    );

    let answers_path = options.out.join(format!("{base}-answers.json"));
    let answers_json = answer_book_json(&session, &questions, &answers);
    std::fs::write(
        &answers_path,
        serde_json::to_string_pretty(&answers_json).context("序列化答案文件失败")?,
    )
    .with_context(|| format!("写入答案文件失败：{}", answers_path.display()))?;
    println!("  答案文件 -> {}", answers_path.display());

    if options.as_json {
        let json_path = options.out.join(format!("{base}.json"));
        let json = serde_json::to_string_pretty(&serde_json::json!({
            "title": session.title,
            "test_paper_id": session.test_paper_id,
            "relation_id": session.relation_id,
            "total": total,
            "questions": questions,
        }))
        .context("序列化 JSON 失败")?;
        std::fs::write(&json_path, json)
            .with_context(|| format!("写入 JSON 失败：{}", json_path.display()))?;
        println!("  JSON -> {}", json_path.display());
    }

    let question_count = questions.iter().filter(|q| !q.id.is_empty()).count();
    if options.submit {
        // 交卷：用最后一题的表单提交 tempSave=false，结束考试。
        if options.yes || confirm_submit(&session.title, options.yes).await? {
            submit_final(client, &session, &current).await?;
            println!("已主动交卷（{saved} 题答案已提交）");
        } else {
            println!("已取消交卷，答案仍为暂存状态");
        }
    } else if options.save {
        println!("已逐题暂存 {saved} 题（未交卷，等待自然时间结束）");
    } else if options.dry_run {
        println!("  dry-run：{buildable} 题可暂存（未发送）");
    }
    Ok(question_count)
}

fn record_page(page: &ExamPage, questions: &mut [ExamQuestion]) {
    if page.start < questions.len() {
        questions[page.start] = page.question.clone();
    }
}

fn update_session(session: &mut ExamSession, resp: &SubmitResponse) {
    session.last_update_time = resp.last_update_time.clone();
    session.remain_time = resp.remain_time.clone();
    session.enc = resp.enc.clone();
}

/// 考试列表里的一条记录。
#[derive(Debug, Clone)]
pub struct ExamListItem {
    pub test_paper_id: String,
    pub relation_id: String,
    pub title: String,
    pub status: String,
}

/// 发现课程里的考试（含已完成和未完成）。
pub async fn discover_exams(client: &ChaoxingClient, course: &Course) -> Result<Vec<ExamListItem>> {
    let tokens = middle_tokens(client, course).await?;
    let base = client.endpoints.mooc1.trim_end_matches('/');
    let url = format!("{base}/exam-ans/mooc2/exam/list");
    let referer = format!(
        "{base}/mooc-ans/mycourse/stu?courseid={}&clazzid={}&cpi={}",
        course.course_id, course.clazz_id, course.cpi
    );
    let html = client
        .fetch_text(
            client
                .http
                .client
                .get(&url)
                .header(reqwest::header::REFERER, &referer)
                .query(&[
                    ("classId", course.clazz_id.as_str()),
                    ("courseId", course.course_id.as_str()),
                    ("cpi", course.cpi.as_str()),
                    ("ut", "s"),
                    ("examsystem", "0"),
                    ("openc", tokens.openc.as_str()),
                ]),
        )
        .await
        .with_context(|| format!("读取考试列表失败：{}", course.title))?;
    if let Some(error) = verification_required(&url, &html) {
        return Err(error);
    }
    Ok(parse_exam_list(&html))
}

/// 构造进入考试的 URL。
///
/// “待做”考试的列表里 `relation_id` 通常是 0，需要先请求考试说明页
/// `examnotes` 领取试卷拿到真实 testUserRelationId，再用 `examcheck` 校验拿 enc。
pub async fn build_entry_url(
    client: &ChaoxingClient,
    course: &Course,
    item: &ExamListItem,
) -> Result<String> {
    let (relation_id, openc) = if item.relation_id == "0" || item.relation_id.is_empty() {
        fetch_examnotes(client, course, &item.test_paper_id).await?
    } else {
        let tokens = middle_tokens(client, course).await?;
        (item.relation_id.clone(), tokens.openc)
    };
    let enc = fetch_exam_enc(client, course, &item.test_paper_id, &relation_id).await?;
    let base = client.endpoints.mooc1.trim_end_matches('/');
    Ok(format!(
        "{base}/exam-ans/exam/test/reVersionTestStartNew?courseId={}&classId={}&tId={}&id={}&p=1&tag=1&enc={}&cpi={}&openc={}&newMooc=true",
        course.course_id, course.clazz_id, item.test_paper_id, relation_id, enc, course.cpi, openc,
    ))
}

/// 请求考试说明页，领取试卷并返回真实 testUserRelationId 与 openc。
async fn fetch_examnotes(
    client: &ChaoxingClient,
    course: &Course,
    test_paper_id: &str,
) -> Result<(String, String)> {
    let base = client.endpoints.mooc1.trim_end_matches('/');
    let url = format!("{base}/exam-ans/exam/test/examcode/examnotes");
    let html = client
        .fetch_text(client.http.client.get(&url).query(&[
            ("courseId", course.course_id.as_str()),
            ("classId", course.clazz_id.as_str()),
            ("examId", test_paper_id),
            ("cpi", course.cpi.as_str()),
        ]))
        .await
        .context("领取试卷（examnotes）失败")?;
    let doc = Html::parse_document(&html);
    let relation_id = hidden_value_by_id(&doc, "testUserRelationId").unwrap_or_default();
    let openc = hidden_value_by_id(&doc, "openc").unwrap_or_default();
    if relation_id.is_empty() || relation_id == "0" {
        bail!("考试说明页没有返回有效的 testUserRelationId");
    }
    Ok((relation_id, openc))
}

/// 用 examcheck 校验并拿进入考试的 enc。
async fn fetch_exam_enc(
    client: &ChaoxingClient,
    course: &Course,
    test_paper_id: &str,
    relation_id: &str,
) -> Result<String> {
    let base = client.endpoints.mooc1.trim_end_matches('/');
    let url = format!("{base}/exam-ans/exam/test/examcheck");
    let body = client
        .fetch_text(client.http.client.get(&url).query(&[
            ("view", "json"),
            ("answerId", relation_id),
            ("examId", test_paper_id),
            ("classId", course.clazz_id.as_str()),
            ("courseId", course.course_id.as_str()),
            ("cpi", course.cpi.as_str()),
            ("code", ""),
            ("sdlkey", ""),
            ("facekey", ""),
            ("captchavalidate", ""),
        ]))
        .await
        .context("考试校验（examcheck）失败")?;
    let value: serde_json::Value = serde_json::from_str(&body)
        .with_context(|| format!("examcheck 返回非 JSON：{}", snippet(&body, 160)))?;
    if value.get("status").and_then(serde_json::Value::as_bool) == Some(true) {
        if let Some(enc) = value.get("enc").and_then(serde_json::Value::as_str) {
            if !enc.is_empty() {
                return Ok(enc.to_owned());
            }
        }
    }
    if value.get("type").and_then(serde_json::Value::as_str) == Some("captchaVerify") {
        bail!(
            "进入考试需要滑块验证码，程序无法自动完成；请在浏览器手动进入考试后复制地址栏 URL，用 fkChaoxing exam \"URL\" 继续"
        );
    }
    bail!(
        "考试校验未通过：{}",
        value
            .get("msg")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("服务器未返回原因")
    );
}

fn hidden_value_by_id(doc: &Html, id: &str) -> Option<String> {
    doc.select(&INPUT)
        .find(|input| attr(input, "id") == Some(id))
        .and_then(|input| attr(&input, "value"))
        .map(str::to_owned)
}

/// 解析考试列表 HTML。
fn parse_exam_list(html: &str) -> Vec<ExamListItem> {
    let doc = Html::parse_document(html);
    let mut items = Vec::new();
    for li in doc.select(&EXAM_ITEM) {
        let title = first(&li, &EXAM_TITLE)
            .map(|el| text_of(&el))
            .unwrap_or_default()
            .trim()
            .to_owned();
        let status = first(&li, &EXAM_STATUS)
            .map(|el| text_of(&el))
            .unwrap_or_default()
            .trim()
            .to_owned();
        let onclick = li
            .select(&EXAM_LINK)
            .find_map(|el| attr(&el, "onclick").map(str::to_owned))
            .unwrap_or_default();
        let Some((test_paper_id, relation_id)) = parse_exam_onclick(&onclick) else {
            continue;
        };
        items.push(ExamListItem {
            test_paper_id,
            relation_id,
            title,
            status,
        });
    }
    items
}

/// 从考试条目的 onclick 里提取 testPaperId 与 testUserRelationId。
///
/// `goTest(courseId, tId, id, ...)` 与 `viewExamAnswer(testPaperId, testUserRelationId)`
/// 的参数可能是带引号或不带引号的数字（“待做”考试的 id 通常为 0）。
fn parse_exam_onclick(onclick: &str) -> Option<(String, String)> {
    let start = onclick.find('(')?;
    let end = onclick.rfind(')')?;
    let args: Vec<String> = onclick[start + 1..end]
        .split(',')
        .map(|arg| arg.trim().trim_matches(['\'', '"']).to_owned())
        .collect();
    if onclick.contains("goTest") {
        Some((args.get(1)?.clone(), args.get(2)?.clone()))
    } else if onclick.contains("viewExamAnswer") {
        Some((args.first()?.clone(), args.get(1)?.clone()))
    } else {
        None
    }
}

/// 解析进入考试的 URL。
fn parse_entry_url(raw: &str) -> Result<ExamSession> {
    // 从终端或文档复制折行 URL 时常混入换行与缩进空格；考试入口 URL 不含空白，先剔除再解析。
    let cleaned: String = raw.chars().filter(|ch| !ch.is_whitespace()).collect();
    let url = Url::parse(&cleaned).context("进入考试的 URL 不合法")?;
    let base = format!(
        "{}://{}",
        url.scheme(),
        url.host_str().ok_or_else(|| anyhow!("URL 缺少主机名"))?
    );
    let get = |name: &str| -> String {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
            .unwrap_or_default()
    };
    let session = ExamSession {
        base,
        course_id: get("courseId"),
        class_id: get("classId"),
        cpi: get("cpi"),
        openc: get("openc"),
        test_paper_id: get("tId"),
        relation_id: get("id"),
        enc: get("enc"),
        remain_time: get("remainTimeParam"),
        last_update_time: get("relationAnswerLastUpdateTime"),
        start: get("start").parse().unwrap_or(0),
        total: 0,
        title: String::new(),
    };
    if session.course_id.is_empty() || session.class_id.is_empty() {
        bail!("进入考试的 URL 缺少 courseId/classId；请从浏览器地址栏复制完整地址");
    }
    if session.test_paper_id.is_empty() || session.relation_id.is_empty() {
        bail!("进入考试的 URL 缺少 tId/id；请确认已进入考试页面后再复制地址");
    }
    Ok(session)
}

/// GET 指定题号的题目页。
async fn fetch_page(
    client: &ChaoxingClient,
    session: &ExamSession,
    start: usize,
) -> Result<ExamPage> {
    let url = format!("{}/exam-ans/exam/test/reVersionTestStartNew", session.base);
    let referer = format!("{}/exam-ans/exam/test/reVersionTestStartNew", session.base);
    let html = client
        .fetch_text(
            client
                .http
                .client
                .get(&url)
                .header(reqwest::header::REFERER, &referer)
                .query(&[
                    ("keyboardDisplayRequiresUserAction", "1"),
                    ("courseId", session.course_id.as_str()),
                    ("classId", session.class_id.as_str()),
                    ("tId", session.test_paper_id.as_str()),
                    ("id", session.relation_id.as_str()),
                    ("p", "1"),
                    ("start", &start.to_string()),
                    ("monitorStatus", "0"),
                    ("monitorOp", "-1"),
                    ("examsystem", "0"),
                    ("qbanksystem", "0"),
                    ("qbankbackurl", ""),
                    ("remainTimeParam", session.remain_time.as_str()),
                    (
                        "relationAnswerLastUpdateTime",
                        session.last_update_time.as_str(),
                    ),
                    ("enc", session.enc.as_str()),
                    ("cpi", session.cpi.as_str()),
                    ("openc", session.openc.as_str()),
                    ("newMooc", "true"),
                    ("webSnapshotMonitor", "0"),
                ]),
        )
        .await
        .with_context(|| format!("读取第 {} 题失败", start + 1))?;
    if let Some(error) = verification_required(&url, &html) {
        return Err(error);
    }
    if html.contains("无权限") || html.contains("您长时间没有操作") {
        bail!("考试页面没有访问权限；响应片段：{}", snippet(&html, 200));
    }
    parse_exam_page(&html, start)
}

/// 解析考试题目页 HTML，返回题目与提交表单。
fn parse_exam_page(html: &str, start: usize) -> Result<ExamPage> {
    let doc = Html::parse_document(html);
    let decoder = FontDecoder::from_html(&doc).ok().flatten();
    let subject = first_doc(&doc, &SUBJECT)
        .map(|el| text_of(&el))
        .unwrap_or_default()
        .trim()
        .to_owned();
    let total = TOTAL_RE
        .captures(html)
        .and_then(|cap| cap[1].parse().ok())
        .unwrap_or(0);

    let Some(question_div) = doc.select(&QUESTION).next() else {
        bail!(
            "第 {} 题页面没有题目内容；响应片段：{}",
            start + 1,
            snippet(html, 200)
        );
    };
    let id = attr(&question_div, "data").unwrap_or_default().to_owned();
    let type_code = named_value(&question_div, &format!("type{id}")).unwrap_or_default();
    let kind = named_value(&question_div, &format!("typeName{id}"))
        .or_else(|| attr(&question_div, "typeName").map(str::to_owned))
        .or_else(|| {
            first(&question_div, &TYPE_LABEL).map(|label| {
                text_of(&label)
                    .trim()
                    .trim_matches(['(', ')', '（', '）'])
                    .split([' ', ',', '，'])
                    .next()
                    .unwrap_or("")
                    .to_owned()
            })
        })
        .unwrap_or_else(|| QuestionType::from_code(&type_code).display().to_owned());
    let number = (start + 1).to_string();
    let body = first(&question_div, &QUESTION_BODY)
        .map(|el| clean_text(&extract_rich(&el, decoder.as_ref())))
        .unwrap_or_else(|| {
            first(&question_div, &QUESTION_TITLE)
                .map(|el| clean_title(&extract_rich(&el, decoder.as_ref())))
                .unwrap_or_default()
        });
    let type_code = if type_code.is_empty() {
        type_code_from_kind(&kind)
    } else {
        type_code
    };
    let options = question_div
        .select(&OPTION_ROW)
        .map(|row| {
            let label = first(&row, &OPTION_LABEL)
                .map(|el| text_of(&el).trim().to_owned())
                .unwrap_or_default();
            let value = first(&row, &OPTION_LABEL)
                .and_then(|el| attr(&el, "data"))
                .map(str::to_owned)
                .unwrap_or_else(|| label.clone());
            ExamOption {
                label,
                value,
                text: first(&row, &OPTION_TEXT)
                    .map(|el| one_line(&extract_rich(&el, decoder.as_ref())))
                    .unwrap_or_default(),
            }
        })
        .filter(|option| !option.label.is_empty() || !option.text.is_empty())
        .collect();
    // 多选题的提交字段是 `answers<id>`（复数），单选/判断/简答是 `answer<id>`（单数）。
    let saved_answer = if type_code == "1" {
        named_value(&question_div, &format!("answers{id}")).unwrap_or_default()
    } else {
        named_value(&question_div, &format!("answer{id}")).unwrap_or_default()
    };

    let mut form = Vec::new();
    if let Some(form_el) = doc.select(&SUBMIT_FORM).next() {
        for input in form_el.select(&INPUT) {
            if let Some(name) = attr(&input, "name").filter(|name| !name.is_empty()) {
                let value = attr(&input, "value").unwrap_or_default();
                form.push((name.to_owned(), value.to_owned()));
            }
        }
        for textarea in form_el.select(&TEXTAREA) {
            if let Some(name) = attr(&textarea, "name").filter(|name| !name.is_empty()) {
                form.push((name.to_owned(), text_of(&textarea)));
            }
        }
    }

    Ok(ExamPage {
        start,
        subject,
        total,
        question: ExamQuestion {
            id,
            number,
            kind,
            type_code,
            title: body,
            options,
            saved_answer,
        },
        form,
    })
}

/// 提交当前题目页（tempSave=true，永不交卷）。
///
/// 提交成功后会把本次提交的字段写回 `page.form`，这样下一次“跳转”时用
/// `None` 提交的是刚暂存的新答案，而不是抓题时的旧值，避免覆盖。
async fn submit_page(
    client: &ChaoxingClient,
    session: &ExamSession,
    page: &mut ExamPage,
    answer: Option<&AnswerValue>,
) -> Result<SubmitResponse> {
    let url = format!("{}/exam-ans/exam/test/reVersionSubmitTestNew", session.base);
    let referer = format!("{}/exam-ans/exam/test/reVersionTestStartNew", session.base);
    let mut fields = match answer {
        Some(value) => build_submit_fields(page, value)?,
        None => page.form.clone(),
    };
    // 浏览器暂存时会把表单里的 tempSave 置为 true；不置位的话服务器可能按 false 交卷。
    set_field(&mut fields, "tempSave", "true");
    let fetched = client
        .fetch(
            client
                .http
                .client
                .post(&url)
                .header(reqwest::header::REFERER, &referer)
                .header("X-Requested-With", "XMLHttpRequest")
                .query(&[
                    ("classId", session.class_id.as_str()),
                    ("courseId", session.course_id.as_str()),
                    ("cpi", session.cpi.as_str()),
                    ("testPaperId", session.test_paper_id.as_str()),
                    ("testUserRelationId", session.relation_id.as_str()),
                    ("tempSave", "true"),
                    ("pos", ""),
                    ("version", "1"),
                ])
                .form(&fields),
        )
        .await
        .with_context(|| format!("暂存第 {} 题请求失败", page.start + 1))?;
    if let Some(error) = verification_required(&fetched.url, &fetched.body) {
        return Err(error);
    }
    if fetched.status == reqwest::StatusCode::FORBIDDEN {
        bail!("暂存被拒绝（HTTP 403），请检查登录状态");
    }
    if !fetched.status.is_success() {
        bail!("暂存失败：HTTP {}", fetched.status);
    }
    let data: serde_json::Value = serde_json::from_str(&fetched.body)
        .with_context(|| format!("暂存返回非 JSON：{}", snippet(&fetched.body, 200)))?;
    let status = data
        .get("status")
        .map(|value| value.as_str().unwrap_or_default())
        .unwrap_or_default();
    if status == "error" {
        bail!(
            "暂存失败：{}",
            data.get("msg")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("服务器未返回原因")
        );
    }
    if status == "submitted" || status == "forceSubmitted" {
        bail!("考试已经被交卷，无法继续暂存");
    }
    let raw = data
        .get("data")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let parts: Vec<&str> = raw.split('|').collect();
    if parts.len() < 3 {
        bail!("暂存响应格式异常：{}", snippet(raw, 120));
    }
    // 提交成功：把本次提交的字段（含新答案）写回页面表单，供后续跳转复用。
    page.form = fields;
    Ok(SubmitResponse {
        last_update_time: parts[0].to_owned(),
        remain_time: parts[1].to_owned(),
        enc: parts[2].to_owned(),
    })
}

/// 交卷（tempSave=false，结束考试）。只在答完所有题后调用一次。
async fn submit_final(
    client: &ChaoxingClient,
    session: &ExamSession,
    page: &ExamPage,
) -> Result<()> {
    let url = format!("{}/exam-ans/exam/test/reVersionSubmitTestNew", session.base);
    let referer = format!("{}/exam-ans/exam/test/reVersionTestStartNew", session.base);
    let mut fields = page.form.clone();
    set_field(&mut fields, "tempSave", "false");
    let fetched = client
        .fetch(
            client
                .http
                .client
                .post(&url)
                .header(reqwest::header::REFERER, &referer)
                .header("X-Requested-With", "XMLHttpRequest")
                .query(&[
                    ("classId", session.class_id.as_str()),
                    ("courseId", session.course_id.as_str()),
                    ("cpi", session.cpi.as_str()),
                    ("testPaperId", session.test_paper_id.as_str()),
                    ("testUserRelationId", session.relation_id.as_str()),
                    ("tempSave", "false"),
                    ("pos", ""),
                    ("version", "1"),
                ])
                .form(&fields),
        )
        .await
        .context("交卷请求失败")?;
    if let Some(error) = verification_required(&fetched.url, &fetched.body) {
        return Err(error);
    }
    if !fetched.status.is_success() {
        bail!("交卷失败：HTTP {}", fetched.status);
    }
    let data: serde_json::Value = serde_json::from_str(&fetched.body)
        .with_context(|| format!("交卷返回非 JSON：{}", snippet(&fetched.body, 200)))?;
    let status = data
        .get("status")
        .map(|value| value.as_str().unwrap_or_default())
        .unwrap_or_default();
    if status == "submitted" || status == "forceSubmitted" {
        return Ok(());
    }
    if status == "error" {
        bail!(
            "交卷失败：{}",
            data.get("msg")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("服务器未返回原因")
        );
    }
    bail!(
        "交卷未确认成功，status={status}：{}",
        snippet(&fetched.body, 160)
    );
}

/// 用作答值覆盖当前题的表单字段，返回提交字段。
fn build_submit_fields(page: &ExamPage, answer: &AnswerValue) -> Result<Vec<(String, String)>> {
    let mut fields = page.form.clone();
    let qid = &page.question.id;
    let answer_name = format!("answer{qid}");
    match page.question.type_code.as_str() {
        "0" => {
            let value = choice_value(&page.question, &answer.as_text(), false)?;
            set_field(&mut fields, &answer_name, &value);
        }
        "1" => {
            let value = choice_value(&page.question, &answer.as_text(), true)?;
            // 多选题提交字段名是 `answers<id>`（复数），值需排序（sortMultiAnswer）。
            set_field(&mut fields, &format!("answers{qid}"), &value);
        }
        "3" => {
            let text = answer.as_text();
            let option = find_option(&page.question, &text)
                .ok_or_else(|| anyhow!("第 {} 题找不到判定选项：{text}", page.question.number))?;
            set_field(&mut fields, &answer_name, &option.value);
        }
        "2" => {
            let blanks = match answer {
                AnswerValue::List(values) => values.clone(),
                AnswerValue::Text(text) => split_blanks(text),
            };
            let count = blank_count(&page.form, qid).unwrap_or(blanks.len().max(1));
            if blanks.len() < count {
                bail!(
                    "第 {} 题需要 {count} 个填空答案，实际只有 {}",
                    page.question.number,
                    blanks.len()
                );
            }
            for (index, blank) in blanks.into_iter().take(count).enumerate() {
                set_field(
                    &mut fields,
                    &format!("answerEditor{qid}{}", index + 1),
                    &blank,
                );
            }
            set_field(&mut fields, &answer_name, "");
        }
        "4" => {
            set_field(&mut fields, &answer_name, &answer.as_text());
        }
        code => bail!(
            "第 {} 题题型 {} 暂不支持自动暂存",
            page.question.number,
            if code.is_empty() {
                &page.question.kind
            } else {
                code
            }
        ),
    }
    Ok(fields)
}

fn set_field(fields: &mut Vec<(String, String)>, name: &str, value: &str) {
    match fields.iter_mut().find(|(key, _)| key == name) {
        Some(entry) => entry.1 = value.to_owned(),
        None => fields.push((name.to_owned(), value.to_owned())),
    }
}

fn blank_count(form: &[(String, String)], qid: &str) -> Option<usize> {
    let prefix = format!("answerEditor{qid}");
    let count = form
        .iter()
        .filter(|(name, _)| name.starts_with(&prefix))
        .count();
    (count > 0).then_some(count)
}

fn choice_value(question: &ExamQuestion, raw: &str, multiple: bool) -> Result<String> {
    if multiple {
        let mut picked: Vec<String> = Vec::new();
        for item in split_choice_items(raw) {
            let option = find_option(question, &item)
                .ok_or_else(|| anyhow!("第 {} 题找不到选项：{item}", question.number))?;
            picked.push(option.value.clone());
        }
        // 浏览器提交前会 sortMultiAnswer：把 data 值排序后再拼接。
        picked.sort();
        picked.dedup();
        if picked.is_empty() {
            bail!("第 {} 题没有有效选项", question.number);
        }
        Ok(picked.concat())
    } else {
        let option = find_option(question, raw)
            .ok_or_else(|| anyhow!("第 {} 题找不到选项：{raw}", question.number))?;
        Ok(option.value.clone())
    }
}

fn find_option<'a>(question: &'a ExamQuestion, raw: &str) -> Option<&'a ExamOption> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let stripped = matching::strip_option_prefix(raw);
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

fn is_special_type(type_code: &str) -> bool {
    matches!(type_code, "11" | "13" | "14" | "15" | "16" | "19")
}

/// 计算某题的作答值（单选/多选/判断已归一化，填空/简答保留原文）。
async fn resolve_answer_for(
    question: &ExamQuestion,
    tiku: Option<&Tiku>,
    answer_book: Option<&AnswerBook>,
    options: &RunOptions<'_>,
) -> Result<Option<AnswerValue>> {
    if is_special_type(&question.type_code) {
        warn!(
            "第 {} 题（{}）是连线/排序/阅读等特殊题型，暂不支持自动作答，已跳过",
            question.number, question.kind
        );
        return Ok(None);
    }

    let raw = if options.auto {
        let Some(tiku) = tiku else {
            bail!("--auto 需要可用题库");
        };
        let q = Question {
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
        };
        let answers = tiku
            .query_all(
                &mut [q],
                &QueryContext {
                    course: None,
                    delay: options.query_delay,
                    ..Default::default()
                },
            )
            .await;
        let Some(answer) = answers.into_iter().next().flatten() else {
            warn!("第 {} 题未找到答案", question.number);
            return Ok(None);
        };
        AnswerValue::Text(clean_answer_payload(&answer))
    } else if let Some(book) = answer_book {
        match book.answers.get(&question.id) {
            Some(value) => value.clone(),
            None => return Ok(None),
        }
    } else {
        return Ok(None);
    };

    let q_type = QuestionType::from_code(&question.type_code);
    let settings = tiku.map(|t| &t.settings).unwrap_or(&DEFAULT_SETTINGS);
    // 单选/多选/判断需要把任意格式答案归一化；填空/简答保留原文。
    let normalized = match q_type {
        QuestionType::Single | QuestionType::Multiple | QuestionType::Judgement => {
            // 判断题先按选项匹配（A/B、true/false、True/False），避免“A”被当判断题词随机化。
            if q_type == QuestionType::Judgement
                && let Some(option) = find_option(question, &raw.as_text())
            {
                AnswerValue::Text(option.value.clone())
            } else {
                let q = Question {
                    id: question.id.clone(),
                    title: question.title.clone(),
                    options: question
                        .options
                        .iter()
                        .map(|option| format!("{}. {}", option.label, option.text))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    q_type,
                    type_code: question.type_code.clone(),
                };
                let resolved = matching::resolve_answer(&q, &raw.as_text(), settings);
                if resolved.is_empty() {
                    raw
                } else {
                    AnswerValue::Text(resolved)
                }
            }
        }
        QuestionType::Completion => raw,
        _ => raw,
    };

    Ok(Some(normalized))
}

static DEFAULT_SETTINGS: LazyLock<TikuSettings> = LazyLock::new(TikuSettings::default);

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

struct AnswerBook {
    answers: HashMap<String, AnswerValue>,
}

fn load_answer_book(path: &Path) -> Result<AnswerBook> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("读取答案文件失败：{}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text).context("答案文件不是合法 JSON")?;
    let object = value
        .as_object()
        .ok_or_else(|| anyhow!("答案文件必须是 JSON 对象"))?;
    // 兼容两种格式：{"answers": {...}} 或直接 {"questionId": 答案}。
    let source = object
        .get("answers")
        .and_then(serde_json::Value::as_object)
        .unwrap_or(object);
    let mut answers = HashMap::new();
    for (qid, value) in source {
        if qid == "title"
            || qid == "questions"
            || qid == "exam_id"
            || qid == "test_paper_id"
            || qid == "relation_id"
        {
            continue;
        }
        if let Some(value) = parse_answer_value(value) {
            answers.insert(qid.clone(), value);
        }
    }
    Ok(AnswerBook { answers })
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

fn answer_book_json(
    session: &ExamSession,
    questions: &[ExamQuestion],
    answers: &[Option<AnswerValue>],
) -> serde_json::Value {
    let mut answer_map = serde_json::Map::new();
    let mut question_map = serde_json::Map::new();
    for question in questions {
        if question.id.is_empty() {
            continue;
        }
        let index = question
            .number
            .parse::<usize>()
            .unwrap_or(0)
            .saturating_sub(1);
        let value = answers
            .get(index)
            .and_then(|answer| answer.as_ref().map(answer_to_json))
            .unwrap_or_else(|| serde_json::Value::String(String::new()));
        answer_map.insert(question.id.clone(), value);
        question_map.insert(
            question.id.clone(),
            serde_json::Value::String(format!(
                "{}. {} {}",
                question.number, question.kind, question.title
            )),
        );
    }
    serde_json::json!({
        "title": session.title,
        "test_paper_id": session.test_paper_id,
        "answers": answer_map,
        "questions": question_map,
    })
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

fn render_markdown(
    session: &ExamSession,
    questions: &[ExamQuestion],
    answers: &[Option<AnswerValue>],
) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", session.title));
    out.push_str(&format!("- 考试 ID：{}\n", session.test_paper_id));
    out.push_str(&format!(
        "- 导出时间：{}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    ));
    out.push_str("- 说明：仅导出试卷供作答，提交时使用 tempSave（暂存）永不交卷。\n\n");

    for question in questions {
        if question.id.is_empty() {
            continue;
        }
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
        let index = question
            .number
            .parse::<usize>()
            .unwrap_or(0)
            .saturating_sub(1);
        if let Some(answer) = answers.get(index).and_then(|answer| answer.as_ref()) {
            out.push_str(&format!("> 作答：{}\n\n", answer.as_text()));
        } else if !question.saved_answer.is_empty() {
            out.push_str(&format!("> 已保存的作答：{}\n\n", question.saved_answer));
        }
    }
    out
}

async fn confirm_submit(title: &str, yes: bool) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    if !console::stdin_is_interactive() {
        bail!("非交互环境交卷需要加 --yes（交卷后考试结束，无法再改答案）");
    }
    let answer = console::CONSOLE
        .prompt(format!(
            "确认交卷《{title}》？交卷后考试结束，无法再改答案 [y/N] "
        ))
        .await;
    Ok(answer.is_some_and(|answer| {
        matches!(
            answer.trim().to_ascii_lowercase().as_str(),
            "y" | "yes" | "是"
        )
    }))
}

async fn confirm_save(title: &str, total: usize, yes: bool) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    if !console::stdin_is_interactive() {
        bail!("非交互环境暂存需要加 --yes（建议先不加 --save 预览一次）");
    }
    let answer = console::CONSOLE
        .prompt(format!(
            "确认把《{title}》的答案逐题暂存（共 {total} 题，不交卷）？[y/N] "
        ))
        .await;
    Ok(answer.is_some_and(|answer| {
        matches!(
            answer.trim().to_ascii_lowercase().as_str(),
            "y" | "yes" | "是"
        )
    }))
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
    clean_text(&TYPE_MARK_RE.replace_all(&without_number, ""))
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
        "exam".to_owned()
    } else {
        trimmed.chars().take(120).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(body: &str) -> String {
        format!(
            "<html><body><h2 class=\"h2_subject\">形势与政策2026年秋</h2>\
             <p>Number of questions:  85 </p>{body}</body></html>"
        )
    }

    #[test]
    fn parses_single_choice_with_shuffled_options() {
        let body = r#"
        <div class="whiteDiv questionLi singleQuesId ans-cc mainhet" data="888602143" typeName="单选题">
            <h3 class="mark_name colorDeep">3.
                <span class="colorShallow">(单选题, 1.0 points)</span>
                <div style="overflow:hidden;">法治是人类文明的重要成果之一。（）</div>
            </h3>
            <form id="submitTest" action="/exam-ans/exam/test/reVersionSubmitTestNew" method="post">
                <input type="hidden" name="type888602143" value="0"/>
                <input type="hidden" name="typeName888602143" value="单选题"/>
                <input type="hidden" name="answer888602143" value=""/>
                <div class="clearfix answerBg singleoption">
                    <span data="A" class="addChoice choice888602143 num_option fl">A</span>
                    <div class="fl answer_p">立足中国国情、回应时代需求</div>
                </div>
                <div class="clearfix answerBg singleoption">
                    <span data="C" class="addChoice choice888602143 num_option fl">B</span>
                    <div class="fl answer_p">对世界法治成果认真鉴别、合理吸收</div>
                </div>
                <div class="clearfix answerBg singleoption">
                    <span data="B" class="addChoice choice888602143 num_option fl">C</span>
                    <div class="fl answer_p">坚持不忘本来、吸收外来、面向未来</div>
                </div>
                <div class="clearfix answerBg singleoption">
                    <span data="D" class="addChoice choice888602143 num_option fl">D</span>
                    <div class="fl answer_p">尽量参考发达国家成熟法治制度</div>
                </div>
            </form>
        </div>
        "#;
        let page = parse_exam_page(&wrap(body), 2).unwrap();
        assert_eq!(page.total, 85);
        assert_eq!(page.subject, "形势与政策2026年秋");
        assert_eq!(page.question.id, "888602143");
        assert_eq!(page.question.kind, "单选题");
        assert_eq!(page.question.type_code, "0");
        assert_eq!(page.question.number, "3");
        assert_eq!(page.question.title, "法治是人类文明的重要成果之一。（）");
        let labels: Vec<&str> = page
            .question
            .options
            .iter()
            .map(|o| o.label.as_str())
            .collect();
        let values: Vec<&str> = page
            .question
            .options
            .iter()
            .map(|o| o.value.as_str())
            .collect();
        assert_eq!(labels, ["A", "B", "C", "D"]);
        assert_eq!(values, ["A", "C", "B", "D"]);
        // 显示字母 C 对应底层 data 值 B
        assert_eq!(choice_value(&page.question, "C", false).unwrap(), "B");
    }

    #[test]
    fn parses_judgement_and_maps_true_false() {
        let body = r#"
        <div class="whiteDiv questionLi singleQuesId ans-cc mainhet" data="888602175" typeName="判断题">
            <h3 class="mark_name colorDeep">57.
                <span class="colorShallow">(判断题, 1.0 points)</span>
                <div style="overflow:hidden;">自2025年11月郑丽文就任国民党主席。</div>
            </h3>
            <form id="submitTest" action="/exam-ans/exam/test/reVersionSubmitTestNew" method="post">
                <input type="hidden" name="type888602175" value="3"/>
                <input type="hidden" name="typeName888602175" value="判断题"/>
                <input type="hidden" name="answer888602175" value=""/>
                <div class="clearfix answerBg judgeoption">
                    <span data="true" class="addChoice choice888602175 num_option fl">A</span>
                    <div class="fl answer_p"><p>True</p></div>
                </div>
                <div class="clearfix answerBg judgeoption">
                    <span data="false" class="addChoice choice888602175 num_option fl">B</span>
                    <div class="fl answer_p"><p>False</p></div>
                </div>
            </form>
        </div>
        "#;
        let page = parse_exam_page(&wrap(body), 56).unwrap();
        assert_eq!(page.question.type_code, "3");
        assert_eq!(page.question.kind, "判断题");
        let values: Vec<&str> = page
            .question
            .options
            .iter()
            .map(|o| o.value.as_str())
            .collect();
        assert_eq!(values, ["true", "false"]);
        // 提交字段：判断题用 data 值 true/false
        let fields = build_submit_fields(&page, &AnswerValue::Text("true".into())).unwrap();
        assert!(
            fields
                .iter()
                .any(|(name, value)| name == "answer888602175" && value == "true")
        );
    }

    #[test]
    fn multiple_choice_concats_data_in_dom_order() {
        let body = r#"
        <div class="whiteDiv questionLi singleQuesId ans-cc mainhet" data="999" typeName="多选题">
            <h3 class="mark_name colorDeep">1.
                <span class="colorShallow">(多选题, 2.0 points)</span>
                <div style="overflow:hidden;">下列哪些是正确的？</div>
            </h3>
            <form id="submitTest" action="/x" method="post">
                <input type="hidden" name="type999" value="1"/>
                <input type="hidden" name="typeName999" value="多选题"/>
                <input type="hidden" name="answers999" value=""/>
                <div class="clearfix answerBg">
                    <span data="B" class="addMultipleChoice choice999 num_option fl">A</span>
                    <div class="fl answer_p">甲</div>
                </div>
                <div class="clearfix answerBg">
                    <span data="D" class="addMultipleChoice choice999 num_option fl">B</span>
                    <div class="fl answer_p">乙</div>
                </div>
                <div class="clearfix answerBg">
                    <span data="A" class="addMultipleChoice choice999 num_option fl">C</span>
                    <div class="fl answer_p">丙</div>
                </div>
                <div class="clearfix answerBg">
                    <span data="C" class="addMultipleChoice choice999 num_option fl">D</span>
                    <div class="fl answer_p">丁</div>
                </div>
            </form>
        </div>
        "#;
        let page = parse_exam_page(&wrap(body), 0).unwrap();
        assert_eq!(page.question.type_code, "1");
        assert_eq!(page.question.saved_answer, "");
        // 选中显示字母 A、C（对应 data B、A），排序后 -> "AB"
        assert_eq!(choice_value(&page.question, "AC", true).unwrap(), "AB");
        // 提交字段名是多选题特有的 `answers<id>`（复数），值已排序。
        let fields = build_submit_fields(&page, &AnswerValue::Text("AC".into())).unwrap();
        assert!(
            fields
                .iter()
                .any(|(name, value)| name == "answers999" && value == "AB")
        );
        // 第三方题库用 `===` 分隔选项文本时也能直接映射到底层值。
        assert_eq!(choice_value(&page.question, "甲===丙", true).unwrap(), "AB");
    }

    #[test]
    fn parse_entry_url_strips_wrapped_whitespace() {
        let wrapped = "https://mooc1-gray.chaoxing.com/exam-ans/exam/test/reVersionTestStartNew?courseId=1234\n 56789&classId=987654321&tId=11111111&id=222222222&p=1&tag=1&enc=0123456789abcdef012345678\n 9abcdef&cpi=333333333&openc=fedcba9876543210fedcba9876543210&newMooc=true";
        let session = parse_entry_url(wrapped).unwrap();
        assert_eq!(session.base, "https://mooc1-gray.chaoxing.com");
        assert_eq!(session.course_id, "123456789");
        assert_eq!(session.class_id, "987654321");
        assert_eq!(session.test_paper_id, "11111111");
        assert_eq!(session.relation_id, "222222222");
        assert_eq!(session.enc, "0123456789abcdef0123456789abcdef");
        assert_eq!(session.cpi, "333333333");
        assert_eq!(session.openc, "fedcba9876543210fedcba9876543210");
    }
}
