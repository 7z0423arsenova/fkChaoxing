//! 配置文件与运行数据的位置。
//!
//! 优先使用用户显式指定的 `-c`；否则依次查找当前目录、可执行文件目录和
//! 各系统的标准配置目录。运行数据（cookies、缓存、日志）放在配置文件旁边，
//! 这样从任意目录运行都能找到同一份会话。

use std::env;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

/// 一次运行用到的文件和目录。
#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub cookies: PathBuf,
    pub cache: PathBuf,
    pub log: PathBuf,
}

impl Paths {
    /// 按 `-c`、环境变量、当前目录、可执行文件目录、系统配置目录的顺序找配置。
    pub fn resolve(explicit: Option<&Path>) -> Result<Self> {
        let config = resolve_config(explicit)?;
        let state_dir = config
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        Ok(Self::under(state_dir, config))
    }

    /// 不做配置查找，所有文件都放在当前目录；`replay` 等不依赖配置的命令使用。
    pub fn current_dir() -> Self {
        let dir = PathBuf::from(".");
        Self::under(dir.clone(), dir.join("config.ini"))
    }

    fn under(state_dir: PathBuf, config: PathBuf) -> Self {
        Self {
            cookies: state_dir.join("cookies.txt"),
            cache: state_dir.join("cache.json"),
            log: state_dir.join("fkChaoxing.log"),
            config,
        }
    }
}

/// 查找配置文件；找不到时返回带默认路径的提示。
pub fn resolve_config(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path.to_path_buf());
    }
    if let Some(path) = env::var_os("FKCHAOXING_CONFIG").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(path));
    }

    let local = PathBuf::from("config.ini");
    if local.is_file() {
        return Ok(local);
    }
    if let Some(dir) = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        let candidate = dir.join("config.ini");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    let candidate = default_config_dir().join("config.ini");
    if candidate.is_file() {
        return Ok(candidate);
    }

    bail!(
        "找不到配置文件。请把 template.ini 复制到 {}，或用 -c 指定",
        candidate.display()
    )
}

/// 当前系统的标准配置目录。
pub fn default_config_dir() -> PathBuf {
    if cfg!(target_os = "windows") {
        env::var_os("APPDATA")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("fkChaoxing")
    } else if cfg!(target_os = "macos") {
        home_dir()
            .map(|home| home.join("Library/Application Support/fkChaoxing"))
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                home_dir()
                    .map(|home| home.join(".config"))
                    .unwrap_or_else(|| PathBuf::from("."))
            })
            .join("fkChaoxing")
    }
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .or_else(|| env::var_os("USERPROFILE").filter(|value| !value.is_empty()))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_files_live_next_to_explicit_config() {
        let dir = env::temp_dir().join(format!(
            "fkchaoxing-paths-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("config.ini");
        std::fs::write(&config, "[common]\n").unwrap();

        let paths = Paths::resolve(Some(&config)).unwrap();
        assert_eq!(paths.config, config);
        assert_eq!(paths.cookies, dir.join("cookies.txt"));
        assert_eq!(paths.cache, dir.join("cache.json"));
        assert_eq!(paths.log, dir.join("fkChaoxing.log"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn default_config_dir_is_absolute_or_dot() {
        let dir = default_config_dir();
        assert!(dir.is_absolute() || dir == Path::new("."));
    }
}
