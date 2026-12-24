//! Runs a command that may activate a new generation, then brings the running
//! session up to whatever it changed ([[nix]]).

use crate::{Result, cmd, hypr, paths};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use tokio::signal::unix::{SignalKind, signal};

/// By content: every generation relinks each file to a new store path.
type Files = BTreeMap<PathBuf, Vec<u8>>;

struct Session {
    system: Option<PathBuf>,
    hypr: Files,
    shell: Files,
}

impl Session {
    fn read() -> Result<Self> {
        let config = paths::xdg_config_home()?;
        let mut hypr = read_files(&config.join("hypr"))?;
        hypr.retain(|path, _| path.extension().is_some_and(|extension| extension == "lua"));
        Ok(Self {
            system: fs::read_link("/run/current-system").ok(),
            hypr,
            shell: read_files(&config.join("quickshell"))?,
        })
    }
}

/// Returns the command's exit code.
pub(crate) fn run(command: &[String]) -> Result<i32> {
    let [program, args @ ..] = command else {
        return Err(crate::invalid_input("empty command").into());
    };
    let before = Session::read()?;

    // Handled, not ignored: Ctrl+C must reach the command (exec resets handlers) without
    // killing this process before it unmutes the watcher.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _entered = runtime.enter();
    let _interrupt = signal(SignalKind::interrupt())?;
    let _terminate = signal(SignalKind::terminate())?;

    let autoreload_disabled = hypr::autoreload_disabled().ok();
    if autoreload_disabled.is_some() {
        hypr::set_autoreload_disabled(true)?;
    }
    let status = Command::new(program).args(args).status();
    if let Some(disabled) = autoreload_disabled {
        hypr::set_autoreload_disabled(disabled)?;
        catch_up(&before, &Session::read()?)?;
    }

    Ok(status?.code().unwrap_or(1))
}

fn catch_up(before: &Session, after: &Session) -> Result<()> {
    if after.system != before.system {
        // It caches desktop entries.
        hypr::dispatch(&hypr::exec_dispatcher("vicinae server --replace"))?;
    }
    if after.hypr != before.hypr {
        cmd::run(["hyprctl", "reload"])?;
    }
    if after.shell != before.shell {
        hypr::dispatch(&hypr::exec_dispatcher("desktopctl launch-quickshell"))?;
    }
    Ok(())
}

fn read_files(root: &Path) -> io::Result<Files> {
    let mut files = Files::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if let Ok(content) = fs::read(&path) {
                files.insert(path, content);
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fs_util::replace_with_symlink, test_support::TempDir};

    #[test]
    fn relinking_to_equal_content_is_not_a_change() -> Result<()> {
        let dir = TempDir::new("desktopctl-activation")?;
        let store = dir.path().join("store");
        fs::create_dir_all(&store)?;
        for (generation, content) in [("one", "same"), ("two", "same"), ("three", "new")] {
            fs::write(store.join(generation), content)?;
        }
        let config = dir.path().join("config");
        let link = config.join("bar/Bar.qml");

        replace_with_symlink(&link, &store.join("one"))?;
        let first = read_files(&config)?;
        replace_with_symlink(&link, &store.join("two"))?;
        assert_eq!(read_files(&config)?, first);

        replace_with_symlink(&link, &store.join("three"))?;
        assert_ne!(read_files(&config)?, first);

        fs::remove_file(&link)?;
        assert!(read_files(&config)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_missing_tree_has_no_files() -> Result<()> {
        let dir = TempDir::new("desktopctl-activation-missing")?;
        assert!(read_files(&dir.path().join("absent"))?.is_empty());
        Ok(())
    }
}
