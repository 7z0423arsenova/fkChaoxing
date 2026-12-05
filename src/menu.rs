//! 无参数启动时的简单菜单。

use anyhow::{Result, bail};
use clap::CommandFactory;

use crate::cli::{Cli, Command, CoursesArgs, HomeworkArgs, StudyOptions};
use crate::console::{CONSOLE, stdin_is_interactive};

/// 让用户选一个命令；返回 `None` 表示退出。
pub async fn choose() -> Result<Option<Command>> {
    if !stdin_is_interactive() {
        bail!("请指定子命令；运行 `fkChaoxing --help` 查看用法");
    }

    loop {
        println!("fkChaoxing");
        println!("  1) 列出课程");
        println!("  2) 开始学习（使用配置中的课程，未配置时选择）");
        println!("  3) 导出作业（未指定时选择课程）");
        println!("  4) 查看帮助");
        println!("  0) 退出");
        let Some(answer) = CONSOLE.prompt("请选择 [0-4]：").await else {
            return Ok(None);
        };
        match answer.trim() {
            "1" => return Ok(Some(Command::Courses(CoursesArgs::default()))),
            "2" => return Ok(Some(Command::Study(StudyOptions::default()))),
            "3" => return Ok(Some(Command::Homework(HomeworkArgs::default()))),
            "4" => {
                Cli::command().print_help()?;
                println!();
            }
            "0" | "q" | "quit" | "" => return Ok(None),
            other => println!("无效选择：{other}"),
        }
    }
}
