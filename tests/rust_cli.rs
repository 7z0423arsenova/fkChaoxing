use std::process::Command;

#[test]
fn ask_reports_missing_provider_instead_of_claiming_an_answer() {
    let dir = std::env::temp_dir().join(format!(
        "fkchaoxing-rust-cli-{}-{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config.ini");
    std::fs::write(&config, "[tiku]\nprovider=\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_fkChaoxing"))
        .current_dir(&dir)
        .args(["-c", config.to_str().unwrap(), "ask", "中国的首都是哪里？"])
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("题库"));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("ok"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn no_subcommand_without_terminal_is_an_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_fkChaoxing"))
        .args(["--config", "config.ini"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("请指定子命令"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn config_is_found_in_current_directory_without_flag() {
    let dir = std::env::temp_dir().join(format!(
        "fkchaoxing-cwd-config-{}-{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.ini"), "[tiku]\nprovider=\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_fkChaoxing"))
        .current_dir(&dir)
        .args(["ask", "题目"])
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("题库"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn completions_do_not_require_a_config_file() {
    let output = Command::new(env!("CARGO_BIN_EXE_fkChaoxing"))
        .args(["completions", "bash"])
        .output()
        .unwrap();

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("_fkChaoxing"));
}
