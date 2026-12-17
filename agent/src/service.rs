//! Reminder service (`tasks service`, run by systemd): every 10 s it looks for
//! today's pending tasks whose time has come and sends a notification.
//!
//! - A task is announced once; if it is still pending 10 minutes later it is
//!   announced again, up to 3 more times ("nags").
//! - If the laptop was asleep at the time, the notice comes on wake ("It was due at 15:30").
//! - The notification has "Snooze 10 min" and "Done" buttons where the
//!   notification daemon supports actions.
//! - Once a day the list is copied to ~/.local/state/tasks/backups (last 14 kept).

use crate::data;
use chrono::{Duration, NaiveDate};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration as StdDuration, SystemTime};

const INTERVAL: StdDuration = StdDuration::from_secs(10);
/// Minutes between a reminder and its follow-up.
const NAG_MINUTES: i64 = 10;
/// Follow-up reminders after the first one.
const MAX_NAGS: u8 = 3;
const KEEP_BACKUPS: usize = 14;

/// Whether messages should be in Portuguese (the service has no UI language of its own).
pub fn portuguese() -> bool {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).is_some_and(|v| v.to_lowercase().starts_with("pt"))
}

pub fn tr<'a>(en: &'a str, pt: &'a str) -> &'a str {
    if portuguese() { pt } else { en }
}

fn state_dir() -> Option<PathBuf> {
    Some(dirs::state_dir()?.join("tasks"))
}

/// File the service touches every round; the panel uses it to know it is alive.
fn heartbeat() -> Option<PathBuf> {
    Some(state_dir()?.join("service-alive"))
}

/// Seconds since the service last ran, or `None` if it never did.
pub fn seen_ago() -> Option<u64> {
    let m = std::fs::metadata(heartbeat()?).ok()?.modified().ok()?;
    Some(SystemTime::now().duration_since(m).map(|d| d.as_secs()).unwrap_or(0))
}

/// Critical notification: stays until dismissed and passes through Do Not Disturb.
/// Blocks until it is closed, and runs the chosen button, so call it from a thread.
pub fn notify(id: Option<u32>, title: &str, body: &str) -> Result<(), String> {
    let mut base = Command::new("notify-send");
    base.args(["--app-name", "Tasks", "--urgency", "critical", "--icon", "task-due", "--expire-time", "30000"]);
    let Some(id) = id else {
        return base.arg("--").arg(title).arg(body).status().map_err(|e| format!("notify-send: {e}")).map(|_| ());
    };
    let snooze = format!("snooze={}", tr("Snooze 10 min", "Adiar 10 min"));
    let done = format!("done={}", tr("Done", "Feito"));
    // Buttons need libnotify 0.8+; with an older notify-send, send it plain.
    let out = Command::new("notify-send")
        .args(["--app-name", "Tasks", "--urgency", "critical", "--icon", "task-due", "--expire-time", "30000"])
        .args(["--wait", "--action", &snooze, "--action", &done, "--", title, body])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            match String::from_utf8_lossy(&o.stdout).trim() {
                "snooze" => {
                    let _ = data::change(|list| {
                        let now = chrono::Local::now().naive_local();
                        data::snooze(data::find(list, id)?, &data::Snooze::For(Duration::minutes(NAG_MINUTES)), now);
                        Ok(((), true))
                    });
                }
                "done" => {
                    let _ = data::change(|list| {
                        let changed = data::mark_done(list, id, data::today())?;
                        Ok(((), changed))
                    });
                }
                _ => {}
            }
            Ok(())
        }
        _ => base.arg("--").arg(title).arg(body).status().map_err(|e| format!("notify-send: {e}")).map(|_| ()),
    }
}

struct Notice {
    id: u32,
    title: String,
    body: String,
}

/// Marks reminders as sent (under the lock) and returns what to announce.
fn due() -> Result<Vec<Notice>, String> {
    data::change(|list| {
        let now = chrono::Local::now().naive_local();
        let today = now.date();
        let mut notices = Vec::new();
        for t in list.iter_mut() {
            let Some(m) = t.moment() else { continue };
            if t.done() || t.archived() || t.day != today || m > now {
                continue;
            }
            let hm = m.format("%H:%M");
            if !t.notified {
                t.notified = true;
                t.nags = 0;
                t.nag_at = Some(now + Duration::minutes(NAG_MINUTES));
                let body = if (now - m).num_minutes() >= 2 {
                    tr("It was due at %", "Era para as %").replace('%', &hm.to_string())
                } else {
                    tr("Scheduled for %", "Agendada para as %").replace('%', &hm.to_string())
                };
                notices.push(Notice { id: t.id, title: t.title.clone(), body });
            } else if t.nags < MAX_NAGS && t.nag_at.is_some_and(|at| at <= now) {
                t.nags += 1;
                t.nag_at = Some(now + Duration::minutes(NAG_MINUTES));
                let body = tr("Still pending (due at %)", "Ainda pendente (era para as %)").replace('%', &hm.to_string());
                notices.push(Notice { id: t.id, title: t.title.clone(), body });
            }
        }
        let changed = !notices.is_empty();
        Ok((notices, changed))
    })
}

fn backup_dir() -> Option<PathBuf> {
    Some(state_dir()?.join("backups"))
}

/// Copies the list once per day and keeps the last `KEEP_BACKUPS` copies.
fn backup(today: NaiveDate) {
    let (Some(src), Some(dir)) = (data::path(), backup_dir()) else { return };
    if !src.exists() || std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let dst = dir.join(format!("tasks-{today}.json"));
    if !dst.exists() {
        let _ = std::fs::copy(&src, &dst);
    }
    let Ok(read) = std::fs::read_dir(&dir) else { return };
    let mut files: Vec<PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    while files.len() > KEEP_BACKUPS {
        let _ = std::fs::remove_file(files.remove(0));
    }
}

pub fn run() -> ! {
    let beat = heartbeat();
    if let Some(p) = beat.as_ref().and_then(|p| p.parent()) {
        let _ = std::fs::create_dir_all(p);
    }
    eprintln!("tasks: reminder service started");
    let mut last_error = String::new();
    let mut last_backup: Option<NaiveDate> = None;
    loop {
        match due() {
            Ok(notices) => {
                last_error.clear();
                for n in notices {
                    eprintln!("reminder: {} ({})", n.title, n.body);
                    // One thread per notification: it waits for a button press.
                    std::thread::spawn(move || {
                        if let Err(e) = notify(Some(n.id), &n.title, &n.body) {
                            eprintln!("tasks: {e}");
                        }
                    });
                }
            }
            // Broken file: say so in the log once and wait for it to be fixed.
            Err(e) if e != last_error => {
                eprintln!("tasks: {e}");
                last_error = e;
            }
            Err(_) => {}
        }
        let today = data::today();
        if last_backup != Some(today) {
            backup(today);
            last_backup = Some(today);
        }
        if let Some(p) = &beat {
            let _ = std::fs::write(p, b"");
        }
        std::thread::sleep(INTERVAL);
    }
}
