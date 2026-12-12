use std::{
    collections::{HashSet, VecDeque},
    fs, io,
    path::Path,
};

pub(crate) fn children(pid: i64) -> Vec<i64> {
    fs::read_dir(format!("/proc/{pid}/task"))
        .into_iter()
        .flatten()
        .filter_map(|task| fs::read_to_string(task.ok()?.path().join("children")).ok())
        .flat_map(|children| {
            children
                .split_whitespace()
                .filter_map(|child| child.parse().ok())
                .collect::<Vec<_>>()
        })
        .collect()
}

pub(crate) fn descendants(root: i64) -> Vec<i64> {
    let mut visited = HashSet::from([root]);
    let mut queue = VecDeque::from(children(root));
    let mut result = Vec::new();
    while let Some(pid) = queue.pop_front() {
        if !visited.insert(pid) {
            continue;
        }
        result.push(pid);
        queue.extend(children(pid));
    }
    result
}

pub(crate) struct ProcessInfo {
    pub(crate) pid: u32,
    pub(crate) args: Vec<String>,
}

pub(crate) fn find_processes(exact_name: &str) -> Vec<ProcessInfo> {
    find_matching_processes(exact_name, None, true)
}

pub(crate) fn find_first_pid(exact_name: &str) -> Option<u32> {
    find_matching_processes(exact_name, Some(1), false)
        .into_iter()
        .next()
        .map(|info| info.pid)
}

fn find_matching_processes(
    exact_name: &str,
    limit: Option<usize>,
    need_args: bool,
) -> Vec<ProcessInfo> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let wrapped_name = format!(".{exact_name}-wrapped");
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if let Some(info) =
            read_matching_process_with_wrapped(&entry.path(), pid, exact_name, &wrapped_name, need_args)
        {
            found.push(info);
            if limit.is_some_and(|max| found.len() >= max) {
                break;
            }
        }
    }
    found
}

pub(crate) fn signal_processes(exact_name: &str, signal: libc::c_int) -> crate::Result<usize> {
    let mut signaled = 0usize;
    for proc_info in find_processes(exact_name) {
        let rc = unsafe { libc::kill(proc_info.pid as libc::pid_t, signal) };
        if rc == 0 {
            signaled += 1;
            continue;
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            continue;
        }
        return Err(io::Error::new(
            error.kind(),
            format!("failed to signal {exact_name} ({}): {error}", proc_info.pid),
        )
        .into());
    }
    Ok(signaled)
}

fn comm_matches(comm: &str, expected: &str) -> Option<bool> {
    if comm == expected {
        Some(false)
    } else if expected.len() > 15 && comm.as_bytes() == &expected.as_bytes()[..15] {
        Some(true)
    } else {
        None
    }
}

fn file_name_str(path: &Path) -> Option<&str> {
    path.file_name().and_then(|name| name.to_str())
}

#[cfg(test)]
fn read_matching_process(pid: u32, proc_dir: &Path, exact_name: &str) -> Option<ProcessInfo> {
    let wrapped_name = format!(".{exact_name}-wrapped");
    read_matching_process_with_wrapped(proc_dir, pid, exact_name, &wrapped_name, true)
}

fn read_matching_process_with_wrapped(
    proc_dir: &Path,
    pid: u32,
    exact_name: &str,
    wrapped_name: &str,
    need_args: bool,
) -> Option<ProcessInfo> {
    let stat = fs::read_to_string(proc_dir.join("stat")).ok()?;
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    let comm = &stat[open + 1..close];
    let state = stat.get(close + 2..close + 3)?;
    // Zombie/dead tasks are not alive for lock or daemon presence checks.
    if matches!(state, "Z" | "X") {
        return None;
    }

    // Nix wrappers (`makeWrapper`/`makeCWrapper`) exec `.{name}-wrapped`, which Linux truncates to 15 bytes in `stat`.
    let (is_wrapped, truncated) = if let Some(truncated) = comm_matches(comm, exact_name) {
        (false, truncated)
    } else {
        let truncated = comm_matches(comm, wrapped_name)?;
        (true, truncated)
    };

    let args = if truncated || need_args {
        read_cmdline(proc_dir)
    } else {
        Vec::new()
    };
    if truncated {
        let arg0_name = args.first().and_then(|arg0| file_name_str(Path::new(arg0)));
        let exe_target = fs::read_link(proc_dir.join("exe")).ok();
        let exe_name = exe_target.as_deref().and_then(file_name_str);
        let matches = if is_wrapped {
            arg0_name == Some(exact_name)
                || arg0_name == Some(wrapped_name)
                || exe_name == Some(wrapped_name)
        } else {
            arg0_name == Some(exact_name) || exe_name == Some(exact_name)
        };
        if !matches {
            return None;
        }
    }

    Some(ProcessInfo { pid, args })
}

fn read_cmdline(proc_dir: &Path) -> Vec<String> {
    let Ok(bytes) = fs::read(proc_dir.join("cmdline")) else {
        return Vec::new();
    };
    bytes
        .split(|byte| *byte == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::os::unix::fs::symlink;

    fn fake_proc(comm: &str, state: &str, cmdline: &[&str], exe: Option<&Path>) -> TempDir {
        let dir = TempDir::new("desktopctl-proc-util").expect("temp dir");
        fs::write(dir.path().join("stat"), format!("42 ({comm}) {state} 1 1 1\n"))
            .expect("write stat");
        let mut raw_cmd = Vec::new();
        for arg in cmdline {
            raw_cmd.extend_from_slice(arg.as_bytes());
            raw_cmd.push(0);
        }
        fs::write(dir.path().join("cmdline"), raw_cmd).expect("write cmdline");
        if let Some(target) = exe {
            symlink(target, dir.path().join("exe")).expect("symlink exe");
        }
        dir
    }

    #[test]
    fn matches_exact_direct_and_short_wrapped_processes() {
        let direct = fake_proc("hyprsunset", "S", &["hyprsunset"], None);
        let matched = read_matching_process(42, direct.path(), "hyprsunset").expect("exact match");
        assert_eq!(matched.pid, 42);
        assert_eq!(matched.args, vec!["hyprsunset"]);

        let wrapped = fake_proc(".foo-wrapped", "S", &["foo", "--flag"], None);
        assert!(read_matching_process(42, wrapped.path(), "foo").is_some());
    }

    #[test]
    fn matches_truncated_direct_and_nix_wrapped_processes() {
        let long_name = "very-long-binary-name";
        let direct = fake_proc(
            &long_name[..15],
            "S",
            &["/usr/bin/very-long-binary-name", "--serve"],
            None,
        );
        assert!(read_matching_process(7, direct.path(), long_name).is_some());

        let ghostty_arg0 = fake_proc(
            ".ghostty-wrappe",
            "S",
            &["/etc/profiles/per-user/kevin/bin/ghostty"],
            None,
        );
        assert!(read_matching_process(7, ghostty_arg0.path(), "ghostty").is_some());

        let ghostty_exe = fake_proc(
            ".ghostty-wrappe",
            "S",
            &["custom-argv0"],
            Some(Path::new("/nix/store/hash-ghostty/bin/.ghostty-wrapped")),
        );
        assert!(read_matching_process(7, ghostty_exe.path(), "ghostty").is_some());
    }

    #[test]
    fn rejects_truncated_collisions_and_dead_processes() {
        let collision = fake_proc(
            ".ghostty-wrappe",
            "S",
            &["/nix/store/hash-other/bin/.ghostty-wrapper-other"],
            Some(Path::new("/nix/store/hash-other/bin/.ghostty-wrapper-other")),
        );
        assert!(read_matching_process(9, collision.path(), "ghostty").is_none());

        for state in ["Z", "X"] {
            let dead = fake_proc("ghostty", state, &["ghostty"], None);
            assert!(read_matching_process(9, dead.path(), "ghostty").is_none());
        }
    }
}
