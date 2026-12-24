//! Estimated, not measured: RAPL meters the cores and the iGPU only as wholes,
//! so each sample's core watts are split by CPU time and its iGPU watts by
//! engine time.

use super::Sample;
use std::{
    collections::HashMap,
    ffi::CStr,
    fs,
    os::fd::AsRawFd,
    path::Path,
};

const KEPT: usize = 12;

#[derive(Default)]
pub(super) struct Snapshot {
    processes: HashMap<Key, Usage>,
    /// Engine time by DRM client. Processes sharing a client share one entry,
    /// under the name of the lowest pid.
    gpu_clients: HashMap<String, (String, u64)>,
}

/// A pid alone can be reused within an interval.
#[derive(PartialEq, Eq, Hash)]
struct Key {
    pid: u32,
    start: u64,
}

struct Usage {
    name: String,
    cpu_ticks: u64,
    runs: u64,
}

pub(super) struct Share {
    pub(super) name: String,
    pub(super) cpu_w: Option<f64>,
    pub(super) gpu_w: Option<f64>,
    pub(super) runs_per_s: f64,
}

pub(super) fn snapshot() -> Snapshot {
    let mut pids: Vec<(u32, std::path::PathBuf)> = fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some((entry.file_name().to_str()?.parse().ok()?, entry.path())))
        .collect();
    pids.sort_unstable_by_key(|(pid, _)| *pid);

    let mut snapshot = Snapshot::default();
    for (pid, dir) in pids {
        snapshot.add_process(pid, &dir);
    }
    snapshot
}

/// The heaviest groups of one sample. A process or DRM client absent from
/// `previous` started after it was taken, so its whole lifetime belongs to this
/// interval.
pub(super) fn attribute(previous: &Snapshot, current: &Snapshot, sample: &Sample) -> Vec<Share> {
    let mut groups: HashMap<&str, [u64; 3]> = HashMap::new();
    for (key, now) in &current.processes {
        let before = previous.processes.get(key);
        let delta = |field: fn(&Usage) -> u64| field(now).saturating_sub(before.map_or(0, field));
        let group = groups.entry(&now.name).or_default();
        group[0] += delta(|usage| usage.cpu_ticks);
        group[1] += delta(|usage| usage.runs);
    }
    for (client, (name, now)) in &current.gpu_clients {
        let before = previous.gpu_clients.get(client).map_or(0, |(_, ns)| *ns);
        groups.entry(name).or_default()[2] += now.saturating_sub(before);
    }

    let [_, _, core_w, uncore_w] = sample.watts;
    let total_proc_ticks: u64 = groups.values().map(|group| group[0]).sum();
    let gpu_ns: u64 = groups.values().map(|group| group[2]).sum();
    let mut shares: Vec<Share> = groups
        .into_iter()
        .filter(|(_, group)| group.iter().any(|value| *value > 0))
        .map(|(name, [cpu_ticks, runs, group_gpu_ns])| Share {
            name: name.to_owned(),
            cpu_w: core_w
                .zip(sample.busy_ticks)
                .map(|(watts, busy)| watts * fraction(cpu_ticks, busy.max(total_proc_ticks))),
            gpu_w: uncore_w.map(|watts| watts * fraction(group_gpu_ns, gpu_ns)),
            runs_per_s: runs as f64 / sample.seconds,
        })
        .collect();
    shares.sort_by(|a, b| {
        watts(b)
            .total_cmp(&watts(a))
            .then(b.runs_per_s.total_cmp(&a.runs_per_s))
    });
    shares.truncate(KEPT);
    shares
}

fn watts(share: &Share) -> f64 {
    share.cpu_w.unwrap_or(0.0) + share.gpu_w.unwrap_or(0.0)
}

fn fraction(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).min(1.0)
    }
}

impl Snapshot {
    fn add_process(&mut self, pid: u32, dir: &Path) -> Option<()> {
        let (comm, cpu_ticks, start) = parse_stat(&fs::read_to_string(dir.join("stat")).ok()?)?;
        let cmdline = fs::read(dir.join("cmdline")).unwrap_or_default();
        let name = group_name(&comm, &cmdline);
        let is_kernel = cmdline.is_empty();
        if !is_kernel {
            for (client, ns) in gpu_clients(dir) {
                self.gpu_clients.entry(client).or_insert((name.clone(), ns));
            }
        }
        let runs = task_runs(dir);
        self.processes.insert(
            Key { pid, start },
            Usage {
                name,
                cpu_ticks,
                runs,
            },
        );
        Some(())
    }
}

/// `(comm, utime + stime, starttime)`; comm may itself hold spaces and parentheses.
fn parse_stat(stat: &str) -> Option<(String, u64, u64)> {
    let start = stat.find('(')?;
    let end = stat.rfind(')')?;
    if start >= end {
        return None;
    }
    let comm = &stat[start + 1..end];
    let mut fields = stat[end + 1..].split_whitespace();
    let utime = fields.nth(14 - 3)?.parse::<u64>().ok()?;
    let stime = fields.next()?.parse::<u64>().ok()?;
    let starttime = fields.nth(22 - 15 - 1)?.parse::<u64>().ok()?;
    Some((comm.to_owned(), utime + stime, starttime))
}

/// Groups a program's processes under one name: argv[0]'s basename, the Nix
/// wrapper's `.name-wrapped` undone, or the comm prefix for kernel threads
/// (`kworker/3:1` → `kworker`) and processes that retitle themselves.
fn group_name(comm: &str, cmdline: &[u8]) -> String {
    let argv0 =
        String::from_utf8_lossy(cmdline.split(|byte| *byte == 0).next().unwrap_or_default());
    if argv0.is_empty() {
        return comm.split('/').next().unwrap_or(comm).to_owned();
    }
    if argv0.contains(' ') {
        return comm.to_owned();
    }
    let base = argv0.rsplit('/').next().unwrap_or(&argv0);
    base.strip_prefix('.')
        .and_then(|base| base.strip_suffix("-wrapped"))
        .unwrap_or(base)
        .to_owned()
}

/// Times the process's threads were put on a CPU; for a mostly idle process,
/// its wakeups.
fn task_runs(dir: &Path) -> u64 {
    fs::read_dir(dir.join("task"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|task| {
            fs::read_to_string(task.path().join("schedstat"))
                .ok()?
                .split_whitespace()
                .nth(2)?
                .parse::<u64>()
                .ok()
        })
        .sum()
}

/// Only the process's own user may read its fds; others count as no GPU time.
fn gpu_clients(dir: &Path) -> Vec<(String, u64)> {
    let fd_dir = dir.join("fd");
    let Ok(fd_dir_file) = fs::File::open(&fd_dir) else {
        return Vec::new();
    };
    let Ok(fds) = fs::read_dir(&fd_dir) else {
        return Vec::new();
    };
    let dirfd = fd_dir_file.as_raw_fd();
    let mut buf = [0u8; 32];
    let mut clients = Vec::new();

    for fd in fds.flatten() {
        let name = fd.file_name();
        let bytes = name.as_encoded_bytes();
        let mut c_name = [0u8; 32];
        if bytes.len() >= c_name.len() {
            continue;
        }
        c_name[..bytes.len()].copy_from_slice(bytes);
        let Ok(cstr) = CStr::from_bytes_until_nul(&c_name) else {
            continue;
        };
        let n = unsafe {
            libc::readlinkat(
                dirfd,
                cstr.as_ptr(),
                buf.as_mut_ptr().cast::<libc::c_char>(),
                buf.len(),
            )
        };
        if n <= 0 {
            continue;
        }
        let prefix = &buf[..n as usize];
        if !prefix.starts_with(b"/dev/dri/") {
            continue;
        }
        if let Ok(fdinfo) = fs::read_to_string(dir.join("fdinfo").join(name))
            && let Some(client) = parse_fdinfo(&fdinfo)
        {
            clients.push(client);
        }
    }
    clients
}

/// A DRM client's identity and its engine time summed over engines. Dup'd fds
/// share one client.
fn parse_fdinfo(fdinfo: &str) -> Option<(String, u64)> {
    let mut pdev = None;
    let mut client = None;
    let mut ns = 0;
    for line in fdinfo.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key {
            "drm-pdev" => pdev = Some(value),
            "drm-client-id" => client = Some(value),
            _ if key.starts_with("drm-engine-") && !key.starts_with("drm-engine-capacity-") => {
                ns += value
                    .strip_suffix(" ns")
                    .and_then(|ns| ns.parse::<u64>().ok())
                    .unwrap_or(0);
            }
            _ => {}
        }
    }
    Some((format!("{}/{}", pdev?, client?), ns))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot<const P: usize, const C: usize>(
        processes: [(u32, u64, &str, u64, u64); P],
        clients: [(&str, &str, u64); C],
    ) -> Snapshot {
        Snapshot {
            processes: processes
                .map(|(pid, start, name, cpu_ticks, runs)| {
                    let name = name.to_owned();
                    let usage = Usage { name, cpu_ticks, runs };
                    (Key { pid, start }, usage)
                })
                .into(),
            gpu_clients: clients
                .map(|(client, name, ns)| (client.to_owned(), (name.to_owned(), ns)))
                .into(),
        }
    }

    fn sample() -> Sample {
        Sample {
            seconds: 5.0,
            battery_w: 20.0,
            charge_uah: 1,
            watts: [Some(18.0), Some(8.0), Some(4.0), Some(1.0)],
            busy_ticks: Some(100),
            cpu_busy: Some(0.1),
        }
    }

    #[test]
    fn shares_split_the_watts_by_what_each_group_used_since_the_last_sample() {
        let previous = snapshot(
            [
                (1, 10, "helium", 100, 10),
                (2, 10, "helium", 50, 10),
                (4, 10, "idle", 7, 7),
                (5, 10, "old", 500, 0),
            ],
            [("shared", "helium", 1_000)],
        );
        let current = snapshot(
            [
                (1, 10, "helium", 120, 20),
                (2, 10, "helium", 70, 20),
                (3, 10, "kitty", 10, 5),
                (4, 10, "idle", 7, 7),
                (5, 99, "new", 5, 0),
            ],
            [("shared", "helium", 4_000), ("own", "kitty", 1_000)],
        );
        let shares: Vec<_> = attribute(&previous, &current, &sample())
            .into_iter()
            .map(|share| (share.name, share.cpu_w, share.gpu_w, share.runs_per_s))
            .collect();
        assert_eq!(
            shares,
            [
                ("helium".to_owned(), Some(1.6), Some(0.75), 4.0),
                ("kitty".to_owned(), Some(0.4), Some(0.25), 1.0),
                ("new".to_owned(), Some(0.2), Some(0.0), 0.0),
            ]
        );
    }

    #[test]
    fn a_shared_gpu_client_is_not_billed_again_when_its_first_holder_exits() {
        let previous = snapshot([(1, 1, "a", 0, 0), (2, 1, "b", 0, 0)], [("c", "a", 900)]);
        let current = snapshot([(2, 1, "b", 0, 0)], [("c", "b", 1_000), ("d", "e", 300)]);
        let shares = attribute(&previous, &current, &sample());
        let watts: Vec<_> = shares.iter().map(|share| (&*share.name, share.gpu_w)).collect();
        assert_eq!(watts, [("e", Some(0.75)), ("b", Some(0.25))]);
    }

    #[test]
    fn a_process_that_execs_is_regrouped() {
        let dir = crate::test_support::TempDir::new("desktopctl-proc-name").expect("temp dir");
        for (comm, cmdline) in [("sh", "/bin/sh\0launch\0"), ("firefox", "/bin/firefox\0")] {
            let stat = format!("7 ({comm}) S 1 7 7 0 -1 0 0 0 0 0 5 5 0 0 20 0 1 0 9876 0 0");
            fs::write(dir.path().join("stat"), stat).expect("write stat");
            fs::write(dir.path().join("cmdline"), cmdline).expect("write cmdline");
            let mut snapshot = Snapshot::default();
            snapshot.add_process(7, dir.path()).expect("process");
            assert_eq!(snapshot.processes[&Key { pid: 7, start: 9876 }].name, comm);
        }
    }

    #[test]
    fn stat_parsing_survives_parentheses_in_comm() {
        let stat = "42 (a (b) c) S 1 42 42 0 -1 4194560 0 0 0 0 7 3 0 0 20 0 1 0 12345 0 0";
        assert_eq!(parse_stat(stat), Some(("a (b) c".to_owned(), 10, 12345)));
    }

    #[test]
    fn group_names_follow_argv0() {
        assert_eq!(
            group_name(
                "helium",
                b"/nix/store/x-helium/bin/helium\0--type=renderer\0"
            ),
            "helium"
        );
        assert_eq!(
            group_name(
                ".desktopctl-wra",
                b"/nix/store/x/bin/.desktopctl-wrapped\0daemon\0"
            ),
            "desktopctl"
        );
        assert_eq!(group_name("kworker/u40:3-e", b""), "kworker");
        assert_eq!(group_name("sshd", b"sshd: kevin@pts/0\0"), "sshd");
    }

    #[test]
    fn fdinfo_sums_engines_but_not_capacities() {
        let fdinfo = "drm-driver:\ti915\ndrm-client-id:\t45\ndrm-pdev:\t0000:00:02.0\n\
                      drm-engine-render:\t300 ns\ndrm-engine-video:\t20 ns\ndrm-engine-capacity-video:\t2\n";
        assert_eq!(
            parse_fdinfo(fdinfo),
            Some(("0000:00:02.0/45".to_owned(), 320))
        );
    }
}
