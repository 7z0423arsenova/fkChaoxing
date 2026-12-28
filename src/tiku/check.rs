//! 答案格式校验。

use super::{TikuSettings, matching};
use crate::models::{Question, QuestionType};

pub const BUILTIN_TRUE: &[&str] = &["true", "t", "1", "对", "正确", "√", "是", "yes", "y"];
pub const BUILTIN_FALSE: &[&str] = &[
    "false",
    "f",
    "0",
    "错",
    "错误",
    "×",
    "否",
    "no",
    "n",
    "不对",
    "不正确",
];

/// 第三方题库常用的多字符答案分隔符（优先于逗号、空格等单字符切分，避免拆断选项内标点）。
pub const MULTI_SEPARATORS: &[&str] = &["===", "###", "---", "&&&", "|||"];

/// 按常见分隔符切分答案，返回第一个能切出结果的分隔方式；全为空时返回 `None`。
pub fn cut(answer: &str) -> Option<Vec<String>> {
    for &sep in MULTI_SEPARATORS {
        if !answer.contains(sep) {
            continue;
        }
        let sep_char = sep.chars().next().expect("non-empty separator");
        let parts: Vec<String> = answer
            .split(sep)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.chars().all(|ch| ch == sep_char))
            .map(str::to_owned)
            .collect();
        return (!parts.is_empty()).then_some(parts);
    }
    const SEPARATORS: &[char] = &[
        '\n', ',', '，', '|', '\r', '\t', '#', '*', '-', '_', '+', '@', '~', '/', '\\', '.', '&',
        ' ', '、',
    ];
    if answer
        .chars()
        .all(|ch| ch.is_whitespace() || SEPARATORS.contains(&ch))
    {
        return None;
    }
    for &sep in SEPARATORS {
        if !answer.contains(sep) {
            continue;
        }
        let parts: Vec<String> = answer
            .split(sep)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if !parts.is_empty() {
            return Some(parts);
        }
    }
    let stripped = answer.trim();
    (!stripped.is_empty()).then(|| vec![stripped.to_owned()])
}

/// 单选答案：句内的逗号属于正常标点，只有出现明显的多段分隔符时才判定为非单选。
pub fn check_single(answer: &str) -> bool {
    let text = answer.trim();
    if text.is_empty() {
        return false;
    }
    if MULTI_SEPARATORS
        .iter()
        .any(|&sep| text.split(sep).filter(|p| !p.trim().is_empty()).count() > 1)
    {
        return false;
    }
    const STRONG: &[char] = &['\n', '|', '#', '\t', '\r', '、'];
    !STRONG
        .iter()
        .any(|&sep| text.split(sep).filter(|p| !p.trim().is_empty()).count() > 1)
}

pub fn check_multiple(answer: &str) -> bool {
    cut(answer).is_some_and(|v| !v.is_empty())
}

/// 判断题答案归类：`Some(true)` 正确、`Some(false)` 错误、`None` 无法判断。
pub fn judge(answer: &str, true_list: &[String], false_list: &[String]) -> Option<bool> {
    let val = answer.trim().to_lowercase();
    if BUILTIN_TRUE.contains(&val.as_str()) || true_list.iter().any(|x| x.to_lowercase() == val) {
        Some(true)
    } else if BUILTIN_FALSE.contains(&val.as_str())
        || false_list.iter().any(|x| x.to_lowercase() == val)
    {
        Some(false)
    } else {
        None
    }
}

/// 识别第三方题库返回的“未找到答案”占位提示，避免写入缓存或阻止回退到下一个题库/大模型。
pub fn is_placeholder_answer(answer: &str) -> bool {
    let text = answer.trim();
    if text.is_empty() {
        return true;
    }
    const PLACEHOLDERS: &[&str] = &[
        "题库没有该题",
        "搜不到答案",
        "未找到该题",
        "暂无答案",
        "暂无该题",
        "非常抱歉，题库没有",
        "非常抱歉,题库没有",
        "AI人工智能自动搜题",
    ];
    PLACEHOLDERS.iter().any(|marker| text.contains(marker))
}

/// 校验题库返回的答案是否与题型相符。
pub fn check_answer(answer: &str, q_type: QuestionType, settings: &TikuSettings) -> bool {
    if is_placeholder_answer(answer) {
        return false;
    }
    let is_judgement = || judge(answer, &settings.true_list, &settings.false_list).is_some();
    match q_type {
        QuestionType::Single => check_single(answer) && !is_judgement(),
        QuestionType::Multiple => check_multiple(answer) && !is_judgement(),
        QuestionType::Completion => !answer.is_empty(),
        QuestionType::Judgement => is_judgement(),
        QuestionType::ShortAnswer | QuestionType::Unknown => true,
    }
}

/// 结合题目选项校验题库返回的答案是否与题型相符。
///
/// 当单选/多选题的选项文本本身就是“是 / 否 / 0 / 1 / 正确 / 错误”等词时，
/// 不应把它们误判为判断题答案而丢弃。
pub fn check_question_answer(answer: &str, question: &Question, settings: &TikuSettings) -> bool {
    if is_placeholder_answer(answer) {
        return false;
    }
    if check_answer(answer, question.q_type, settings) {
        return true;
    }
    match question.q_type {
        QuestionType::Single => check_single(answer) && option_matches_answer(question, answer),
        QuestionType::Multiple => check_multiple(answer) && option_matches_answer(question, answer),
        _ => false,
    }
}

fn option_matches_answer(question: &Question, answer: &str) -> bool {
    let trimmed = answer.trim();
    let target = matching::normalize_text(trimmed);
    if target.is_empty() {
        return false;
    }
    question.option_lines().into_iter().any(|option| {
        let stripped = matching::strip_option_prefix(option);
        stripped.eq_ignore_ascii_case(trimmed) || matching::normalize_text(&stripped) == target
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> TikuSettings {
        TikuSettings::default()
    }

    #[test]
    fn cut_uses_first_matching_separator() {
        assert_eq!(
            cut("A. 北京\nB. 上海"),
            Some(vec!["A. 北京".into(), "B. 上海".into()])
        );
        assert_eq!(cut("年长===优秀"), Some(vec!["年长".into(), "优秀".into()]));
        // 多字符分隔符优先于选项内的逗号、空格等标点
        assert_eq!(
            cut("甲，含逗号===乙，含逗号"),
            Some(vec!["甲，含逗号".into(), "乙，含逗号".into()])
        );
        // 单个等号（如公式）不应被当成多选分隔符
        assert_eq!(cut("x=1"), Some(vec!["x=1".into()]));
        assert_eq!(cut("==="), None);
        assert_eq!(cut("甲,乙，丙"), Some(vec!["甲".into(), "乙，丙".into()]));
        assert_eq!(cut("  单个  "), Some(vec!["单个".into()]));
        assert_eq!(cut("   "), None);
        assert_eq!(cut(",,"), None);
    }

    #[test]
    fn single_allows_inner_commas() {
        // "、" 与 "===" 视为多段答案的分隔符。
        assert!(!check_single("工人阶级领导的、以工农联盟为基础的"));
        assert!(!check_single("年长===优秀"));
        assert!(check_single("x=1"));
        assert!(check_single("中国，一个伟大的国家"));
        assert!(!check_single("A\nB"));
        assert!(!check_single("  "));
    }

    #[test]
    fn answers_are_checked_by_type() {
        let s = settings();
        assert!(check_answer("北京", QuestionType::Single, &s));
        assert!(!check_answer("正确", QuestionType::Single, &s));
        assert!(check_answer("北京\n上海", QuestionType::Multiple, &s));
        assert!(check_answer("√", QuestionType::Judgement, &s));
        assert!(!check_answer("也许", QuestionType::Judgement, &s));
        assert!(check_answer("任意", QuestionType::ShortAnswer, &s));
        assert!(!check_answer("", QuestionType::Completion, &s));
        let yanxi_miss = "非常抱歉，题库没有该题的答案（ 每日持续更新中，或尝试开启题库=> <a href=\"https://tk.enncy.cn/tk/article\">AI人工智能自动搜题</a> ）";
        assert!(is_placeholder_answer(yanxi_miss));
        assert!(!check_answer(yanxi_miss, QuestionType::Single, &s));
        assert!(!check_answer(yanxi_miss, QuestionType::Multiple, &s));
        assert!(!check_answer(yanxi_miss, QuestionType::ShortAnswer, &s));
    }

    #[test]
    fn judgement_respects_custom_lists() {
        let true_list = vec!["Right".to_owned()];
        assert_eq!(judge("right", &true_list, &[]), Some(true));
        assert_eq!(judge(" 不正确 ", &[], &[]), Some(false));
        assert_eq!(judge("maybe", &true_list, &[]), None);
    }

    #[test]
    fn choice_question_allows_judgement_words_when_present_in_options() {
        let s = settings();
        let make = |title: &str, opts: &[&str]| {
            let owned: Vec<String> = opts.iter().map(|o| (*o).to_owned()).collect();
            Question::new(title, QuestionType::Single, &owned)
        };
        let philosophy = make(
            "模仿里的哲学问题是“像”和（）。",
            &["A. 真", "B. 假", "C. 是", "D. 非"],
        );
        assert!(check_question_answer("是", &philosophy, &s));
        assert!(!check_question_answer("正确", &philosophy, &s));

        let math = make("1 - 1 = ?", &["A. 0", "B. 1", "C. 2", "D. 3"]);
        assert!(check_question_answer("0", &math, &s));
        assert!(check_question_answer("1", &math, &s));
        assert!(!check_question_answer("对", &math, &s));

        let cities = make("中国的首都是？", &["A. 上海", "B. 北京"]);
        assert!(!check_question_answer("是", &cities, &s));
        assert!(!check_question_answer("正确", &cities, &s));
    }
}
