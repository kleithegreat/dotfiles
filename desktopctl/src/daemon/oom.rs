//! Announces the kernel's OOM kills on the desktop.

use crate::daemon::SubsystemHealth;
use std::{collections::HashMap, io, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::watch,
};
use zbus::Variant;

const NAME: &str = "kernel oom watcher";
const URGENCY_CRITICAL: u8 = 2;
const EXPIRE_MS: i32 = 15_000;

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    #[expect(clippy::too_many_arguments, reason = "the interface's own signature")]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Variant<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;
}

pub async fn run(
    mut shutdown: watch::Receiver<bool>,
    health: SubsystemHealth,
) -> crate::Result<()> {
    let session_bus = zbus::Connection::session().await?;
    let notifications = NotificationsProxy::new(&session_bus).await?;
    let mut journal = Command::new("journalctl")
        .args(["--dmesg", "--follow", "--output=cat", "--since=now"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let stdout = journal.stdout.take().expect("piped stdout");
    let mut lines = BufReader::new(stdout).lines();
    health.set_running(NAME);

    loop {
        tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return Ok(());
                }
            }
            line = lines.next_line() => {
                let Some(line) = line? else {
                    return Err(io::Error::other("journalctl stopped following the kernel log").into());
                };
                let Some(summary) = summarize(&line) else {
                    continue;
                };
                let hints = HashMap::from([("urgency", Variant::from(URGENCY_CRITICAL))]);
                if let Err(error) = notifications
                    .notify("kernel-oom", 0, "", &summary, &line, &[], hints, EXPIRE_MS)
                    .await
                {
                    tracing::warn!(error = %error, "could not announce: {line}");
                }
            }
        }
    }
}

/// Every kill the kernel logs, global or cgroup, reads
/// `…: Killed process <pid> (<comm>) total-vm:…`.
fn summarize(line: &str) -> Option<String> {
    let (_, victim) = line.split_once("Killed process ")?;
    let (pid, rest) = victim.split_once(" (")?;
    let (comm, _) = rest.rsplit_once(')')?;
    Some(format!("Kernel OOM killed {comm} (pid {pid})"))
}

#[cfg(test)]
mod tests {
    use super::summarize;

    #[test]
    fn names_the_victim_of_global_and_cgroup_kills() {
        assert_eq!(
            summarize(
                "Out of memory: Killed process 4242 (cc1plus) total-vm:9000kB, anon-rss:1kB, UID:1000 oom_score_adj:0"
            )
            .as_deref(),
            Some("Kernel OOM killed cc1plus (pid 4242)")
        );
        assert_eq!(
            summarize(
                "Memory cgroup out of memory: Killed process 7 (Web Content) total-vm:1kB, UID:1000"
            )
            .as_deref(),
            Some("Kernel OOM killed Web Content (pid 7)")
        );
        assert_eq!(
            summarize("Out of memory: Killed process 9 ((sd-pam)) total-vm:1kB").as_deref(),
            Some("Kernel OOM killed (sd-pam) (pid 9)")
        );
    }

    #[test]
    fn ignores_other_kernel_lines() {
        for line in [
            "usb 1-11.3: reset high-speed USB device number 9 using xhci_hcd",
            "oom-kill:constraint=CONSTRAINT_NONE,task=cc1plus,pid=4242,uid=1000",
            "oom_reaper: reaped process 4242 (cc1plus), now anon-rss:0kB",
        ] {
            assert_eq!(summarize(line), None, "{line}");
        }
    }
}
