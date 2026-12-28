mod captcha;
mod cli;
mod client;
mod config;
mod console;
mod crypto;
mod decode;
mod error;
mod exam;
mod font;
mod fsutil;
mod homework;
mod http;
mod llm;
mod logging;
mod menu;
mod models;
mod ocr;
mod paths;
mod replay;
mod runner;
mod select;
mod similarity;
mod slide;
mod study;
mod tiku;

#[cfg(test)]
mod testutil;

use std::io;
use std::sync::Arc;

use anyhow::{Result, bail};
use clap::{CommandFactory, Parser};
use cli::{Cli, Command, ExamArgs, ReplayArgs};
use client::ChaoxingClient;
use config::{AppConfig, CommonConfig};
use models::Question;
use paths::Paths;
use tiku::{QueryContext, Tiku};

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(error) = run(cli).await {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}

async fn run(mut cli: Cli) -> Result<()> {
    if cli.command.is_none() {
        cli.command = menu::choose().await?;
        if cli.command.is_none() {
            return Ok(());
        }
    }

    if let Some(Command::Completions { shell }) = &cli.command {
        let mut command = Cli::command();
        clap_complete::generate(*shell, &mut command, "fkChaoxing", &mut io::stdout());
        return Ok(());
    }

    if let Some(Command::Replay(args)) = &cli.command {
        let paths = Paths::resolve(cli.config.as_deref()).unwrap_or_else(|_| Paths::current_dir());
        logging::init(cli.verbose, &paths.log);
        return replay_command(&cli, args, &paths).await;
    }

    let paths = Paths::resolve(cli.config.as_deref())?;
    logging::init(cli.verbose, &paths.log);
    let config = cli.build_config(&paths.config)?;
    let captcha = captcha::CaptchaConfig::from_section(&config.captcha).build();
    let command = cli.command.take().expect("前面已保证有子命令");
    match command {
        Command::Ask(args) => {
            let http = Arc::new(http::Http::new(paths.cookies.clone())?);
            let mut tiku = Tiku::from_config_with_cache(&config.tiku, &http, &paths.cache).await?;
            if tiku.is_disabled() {
                bail!("未配置可用题库；请在配置文件的 [tiku] 中设置 provider");
            }
            if !args.use_cache {
                tiku = tiku.without_cache();
            }
            let mut questions = [Question::new(args.title, args.qtype.into(), &args.options)];
            let context = QueryContext {
                course: args.course.as_deref(),
                ..Default::default()
            };
            let answers = tiku.query_all(&mut questions, &context).await;
            match answers.into_iter().next().flatten() {
                Some(answer) => println!("{answer}"),
                None => bail!("题库未找到可用答案"),
            }
        }
        Command::Courses(args) => {
            let http = Arc::new(http::Http::new(paths.cookies.clone())?);
            let client = ChaoxingClient::new(http).with_captcha(captcha);
            login_client(&client, &config.common).await?;
            let courses = client.courses().await?;
            if args.json {
                let data: Vec<_> = courses
                    .iter()
                    .map(|course| {
                        serde_json::json!({
                            "id": course.id,
                            "info": course.info,
                            "roleid": course.roleid,
                            "courseId": course.course_id,
                            "clazzId": course.clazz_id,
                            "cpi": course.cpi,
                            "title": course.title,
                            "teacher": course.teacher,
                            "desc": course.desc,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string(&data)?);
            } else {
                for course in courses {
                    println!(
                        "{}\t{}\t{}",
                        course.course_id, course.clazz_id, course.title
                    );
                }
            }
        }
        Command::Exam(args) => {
            let http = Arc::new(http::Http::new(paths.cookies.clone())?);
            let client = ChaoxingClient::new(http.clone()).with_captcha(captcha);
            login_client(&client, &config.common).await?;
            let tiku = if args.auto {
                Some(Tiku::from_config_with_cache(&config.tiku, &http, &paths.cache).await?)
            } else {
                None
            };
            let query_delay = config.tiku.get_f64("delay").unwrap_or(0.0).max(0.0);

            if let Some(url) = &args.url {
                let options = exam_options(&args, url, query_delay);
                let count = exam::run(&client, tiku.as_ref(), &options).await?;
                println!("共处理 {count} 题，目录：{}", args.out.display());
            } else if let Some(ids) = &args.course_ids {
                let courses = client.courses().await?;
                let ids_list = config::split_list(ids);
                let selected = select::select_courses(&courses, &ids_list, "考试").await?;
                let mut total = 0usize;
                for course in &selected {
                    let exams = exam::discover_exams(&client, course).await?;
                    if exams.is_empty() {
                        println!("{}：没有考试", course.title);
                        continue;
                    }
                    for item in &exams {
                        println!("{}：{}（{}）", course.title, item.title, item.status);
                        if item.status.contains("已完成") || item.status.contains("已交") {
                            continue;
                        }
                        let url = exam::build_entry_url(&client, course, item).await?;
                        let options = exam_options(&args, &url, query_delay);
                        let count = exam::run(&client, tiku.as_ref(), &options).await?;
                        total += count;
                    }
                }
                println!("共处理 {total} 题，目录：{}", args.out.display());
            } else {
                bail!("需要提供考试 URL，或用 --course-ids 自动发现考试");
            }
        }
        Command::Homework(args) => {
            let http = Arc::new(http::Http::new(paths.cookies.clone())?);
            let client = ChaoxingClient::new(http.clone()).with_captcha(captcha);
            login_client(&client, &config.common).await?;
            let courses = client.courses().await?;
            let ids = args
                .course_ids
                .as_deref()
                .map(config::split_list)
                .filter(|ids| !ids.is_empty())
                .unwrap_or_else(|| config.common.course_list.clone());
            let selected = select::select_courses(&courses, &ids, "导出作业").await?;
            let tiku = if args.auto {
                Some(Tiku::from_config_with_cache(&config.tiku, &http, &paths.cache).await?)
            } else {
                None
            };
            let query_delay = config.tiku.get_f64("delay").unwrap_or(0.0).max(0.0);
            let exported = homework::run(
                &client,
                tiku.as_ref(),
                &selected,
                &homework::RunOptions {
                    out: &args.out,
                    only_work: args.work_id.as_deref(),
                    as_json: args.json,
                    answers: args.answers.as_deref(),
                    auto: args.auto,
                    submit: args.submit,
                    dry_run: args.dry_run,
                    yes: args.yes,
                    query_delay,
                },
            )
            .await?;
            println!("共处理 {exported} 份作业，目录：{}", args.out.display());
        }
        Command::Study(_) => {
            let http = Arc::new(http::Http::new(paths.cookies.clone())?);
            let client = Arc::new(ChaoxingClient::new(http.clone()).with_captcha(captcha));
            login_client(&client, &config.common).await?;
            let tiku = Arc::new(if config.common.work_enabled {
                Tiku::from_config_with_cache(&config.tiku, &http, &paths.cache).await?
            } else {
                tracing::info!("已关闭章节检测答题，将跳过答题任务点");
                Tiku::disabled()
            });
            if config.common.work_enabled
                && config.tiku.bool_or("check_llm_connection", true)
                && !tiku.check_llm_connection().await
            {
                let continue_run = console::stdin_is_interactive()
                    && console::CONSOLE
                        .prompt("大模型连接检查失败，继续运行？[Y/n] ")
                        .await
                        .is_some_and(|answer| {
                            matches!(answer.trim().to_lowercase().as_str(), "" | "y" | "yes")
                        });
                if !continue_run {
                    bail!("大模型连接检查失败");
                }
            }
            let query_delay = config.tiku.get_f64("delay").unwrap_or(0.0).max(0.0);
            runner::run(client, tiku, &config.common, query_delay).await?;
        }
        Command::Replay(_) => unreachable!("replay 已在读取配置之前处理"),
        Command::Completions { .. } => unreachable!("completions 已在读取配置之前处理"),
    }
    Ok(())
}

async fn replay_command(cli: &Cli, args: &ReplayArgs, paths: &Paths) -> Result<()> {
    let cookies = args
        .cookies
        .clone()
        .unwrap_or_else(|| paths.cookies.clone());
    let http = Arc::new(http::Http::new(cookies)?);
    if args.login {
        let config_path = paths::resolve_config(cli.config.as_deref())?;
        let config = AppConfig::from_file(&config_path)?;
        let captcha = captcha::CaptchaConfig::from_section(&config.captcha).build();
        let client = ChaoxingClient::new(http.clone()).with_captcha(captcha);
        login_client(&client, &config.common).await?;
    }

    let capture = replay::load_capture(&args.capture)?;
    let options = replay::ReplayOptions {
        media: args.media.into(),
        object_id: args.object_id.clone(),
        jobid: args.jobid.clone(),
        limit: args.limit,
        delay: std::time::Duration::from_millis(args.delay_ms),
        dry_run: args.dry_run,
        stop_on_passed: args.stop_on_passed,
        continue_on_error: args.continue_on_error,
        refresh_t: !args.keep_captured_t,
        cookie: None,
        prefer_capture_cookies: args.use_capture_cookies,
    };
    let selected = replay::select(&capture, &options);
    if selected.is_empty() {
        bail!(
            "抓包里没有匹配的媒体进度报文；可用 --media all 检查，或确认抓的是 /mooc-ans/multimedia/log/ 请求"
        );
    }
    println!(
        "抓包：{}，匹配媒体进度报文 {} 条",
        args.capture.display(),
        selected.len()
    );
    for request in &selected {
        if let Some(warning) = replay::enc_mismatch(request) {
            tracing::warn!("{warning}");
        }
    }
    if !args.dry_run
        && http.uid().is_err()
        && selected
            .iter()
            .all(|request| request.header("cookie").is_none())
    {
        bail!(
            "没有可用 Cookie：请先导出带 Cookie 的抓包，或用 --login 重新登录，或通过 --cookies 指定 cookies.txt"
        );
    }

    let outcome = replay::replay(&http, &selected, &options).await?;
    if args.dry_run {
        println!("dry-run：共 {} 条，未发送请求。", outcome.sent);
        return Ok(());
    }
    println!(
        "已重放 {} 条报文；服务器确认完成：{}",
        outcome.sent,
        if outcome.passed { "是" } else { "否" }
    );
    if !outcome.passed && !args.allow_incomplete {
        bail!(
            "服务器尚未确认任务完成；可能抓包没有覆盖到结尾，或需要保留更长的发送间隔（--delay-ms）"
        );
    }
    Ok(())
}

fn exam_options<'a>(args: &'a ExamArgs, url: &'a str, query_delay: f64) -> exam::RunOptions<'a> {
    exam::RunOptions {
        url,
        out: &args.out,
        as_json: args.json,
        answers: args.answers.as_deref(),
        auto: args.auto,
        save: args.save,
        submit: args.submit,
        dry_run: args.dry_run,
        yes: args.yes,
        query_delay,
    }
}

async fn login_client(client: &ChaoxingClient, common: &CommonConfig) -> Result<()> {
    let mut username = common.username.clone();
    let mut password = common.password.clone();
    if !common.use_cookies && console::stdin_is_interactive() {
        if username.is_empty() {
            username = console::CONSOLE
                .prompt("手机号: ")
                .await
                .unwrap_or_default();
        }
        if password.is_empty() {
            password = console::CONSOLE.prompt("密码: ").await.unwrap_or_default();
        }
    }
    client.login(common.use_cookies, &username, &password).await
}
