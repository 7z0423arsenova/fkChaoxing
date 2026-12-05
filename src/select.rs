//! 课程选择：命令行 / 配置里给了课程 ID 就直接用，没给就在终端里列出来选。

use std::collections::HashSet;

use anyhow::{Result, bail};

use crate::console::{CONSOLE, stdin_is_interactive};
use crate::models::Course;

/// 根据课程 ID 列表选课；列表为空时在交互终端里让用户按序号选择。
pub async fn select_courses(
    courses: &[Course],
    ids: &[String],
    action: &str,
) -> Result<Vec<Course>> {
    if !ids.is_empty() {
        let selected = filter_by_ids(courses, ids);
        if selected.is_empty() {
            bail!("没有找到课程 ID：{}", ids.join(", "));
        }
        return Ok(selected);
    }
    if !stdin_is_interactive() {
        bail!("未指定课程。请用 --course-ids 指定，或在 [common] course_list 中配置");
    }
    if courses.is_empty() {
        bail!("账号下没有课程");
    }

    println!("请选择要{action}的课程：");
    for (index, course) in courses.iter().enumerate() {
        println!(
            "  {}. {}（课程 ID {}）",
            index + 1,
            course.title,
            course.course_id
        );
    }
    let Some(line) = CONSOLE
        .prompt("输入序号或课程 ID，逗号分隔；留空=全部：")
        .await
    else {
        bail!("已取消");
    };
    let line = line.trim();
    if line.is_empty() {
        return Ok(dedup(courses.iter().cloned()));
    }

    let indices = parse_selection(line, courses)?;
    Ok(dedup(
        indices.into_iter().map(|index| courses[index].clone()),
    ))
}

fn filter_by_ids(courses: &[Course], ids: &[String]) -> Vec<Course> {
    dedup(
        courses
            .iter()
            .filter(|course| ids.iter().any(|id| id == &course.course_id))
            .cloned(),
    )
}

/// 解析 `1,3`、`123456,789012` 或两者混用；返回课程下标。
fn parse_selection(line: &str, courses: &[Course]) -> Result<Vec<usize>> {
    let mut indices = Vec::new();
    for token in line
        .split(|c: char| c == ',' || c == '，' || c.is_whitespace())
        .filter(|token| !token.is_empty())
    {
        if let Ok(number) = token.parse::<usize>()
            && (1..=courses.len()).contains(&number)
        {
            indices.push(number - 1);
            continue;
        }
        if let Some(index) = courses
            .iter()
            .position(|course| course.course_id == token || course.clazz_id == token)
        {
            indices.push(index);
            continue;
        }
        if token.chars().all(|c| c.is_ascii_digit()) {
            bail!("课程序号 {token} 超出范围（1-{}）", courses.len());
        }
        bail!("没有找到课程：{token}");
    }
    if indices.is_empty() {
        bail!("没有选中任何课程");
    }
    Ok(indices)
}

fn dedup(courses: impl Iterator<Item = Course>) -> Vec<Course> {
    let mut seen = HashSet::new();
    courses
        .filter(|course| seen.insert((course.course_id.clone(), course.clazz_id.clone())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn course(id: &str, class: &str, title: &str) -> Course {
        Course {
            course_id: id.to_owned(),
            clazz_id: class.to_owned(),
            title: title.to_owned(),
            ..Default::default()
        }
    }

    fn courses() -> Vec<Course> {
        vec![
            course("111", "a", "课程一"),
            course("222", "b", "课程二"),
            course("333", "c", "课程三"),
        ]
    }

    #[test]
    fn parses_numbers_and_ids() {
        let courses = courses();
        assert_eq!(parse_selection("1,3", &courses).unwrap(), vec![0, 2]);
        assert_eq!(parse_selection("222", &courses).unwrap(), vec![1]);
        assert_eq!(parse_selection("1 b", &courses).unwrap(), vec![0, 1]);
    }

    #[test]
    fn rejects_out_of_range_and_unknown_ids() {
        let courses = courses();
        assert!(parse_selection("4", &courses).is_err());
        assert!(parse_selection("999", &courses).is_err());
        assert!(parse_selection("nope", &courses).is_err());
    }

    #[test]
    fn filters_and_dedups_config_ids() {
        let courses = courses();
        let selected = filter_by_ids(&courses, &["222".into(), "222".into()]);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].title, "课程二");
    }
}
