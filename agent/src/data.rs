//! Tasks live in ~/.config/tasks/tasks.json.
//!
//! The command, the reminder service and the panel all touch the same file:
//! every change goes through `change`, which holds a lock (flock) for the whole
//! read -> modify -> write cycle.

use chrono::{Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::PathBuf;

/// Tasks done longer ago than this are dropped from the file.
const KEEP_DONE_DAYS: i64 = 30;
/// Archived tasks are dropped after this many days.
const KEEP_ARCHIVED_DAYS: i64 = 90;
/// Overdue for more than this many days counts as "stale".
pub const STALE_DAYS: i64 = 7;
/// How long the panel lists tasks that were done on earlier days.
pub const RECENT_DONE_DAYS: i64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    Daily,
    Weekdays,
    Weekly,
    Monthly,
}

impl Repeat {
    pub fn name(self) -> &'static str {
        match self {
            Repeat::Daily => "daily",
            Repeat::Weekdays => "weekdays",
            Repeat::Weekly => "weekly",
            Repeat::Monthly => "monthly",
        }
    }

    pub fn parse(s: &str) -> Option<Repeat> {
        match s.trim().to_lowercase().as_str() {
            "daily" | "day" | "diario" | "diário" | "diariamente" => Some(Repeat::Daily),
            "weekdays" | "weekday" | "dias-uteis" | "dias-úteis" => Some(Repeat::Weekdays),
            "weekly" | "week" | "semanal" | "semanalmente" => Some(Repeat::Weekly),
            "monthly" | "month" | "mensal" | "mensalmente" => Some(Repeat::Monthly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: u32,
    #[serde(alias = "titulo")]
    pub title: String,
    /// Day it should be done.
    #[serde(alias = "dia")]
    pub day: NaiveDate,
    /// "HH:MM": the reminder arrives then.
    #[serde(default, alias = "horario", skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default, alias = "feita_em", skip_serializing_if = "Option::is_none")]
    pub done_on: Option<NaiveDate>,
    /// The first reminder was sent.
    #[serde(default, alias = "notificada", skip_serializing_if = "std::ops::Not::not")]
    pub notified: bool,
    /// Follow-up reminders sent so far.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub nags: u8,
    /// When the next follow-up reminder is due.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nag_at: Option<NaiveDateTime>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub high: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_on: Option<NaiveDate>,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

impl Task {
    pub fn new(id: u32, title: String, day: NaiveDate) -> Task {
        Task {
            id,
            title,
            day,
            time: None,
            done_on: None,
            notified: false,
            nags: 0,
            nag_at: None,
            high: false,
            tags: Vec::new(),
            note: None,
            repeat: None,
            archived_on: None,
        }
    }

    pub fn clock(&self) -> Option<NaiveTime> {
        self.time.as_deref().and_then(|h| NaiveTime::parse_from_str(h, "%H:%M").ok())
    }

    pub fn moment(&self) -> Option<NaiveDateTime> {
        self.clock().map(|h| self.day.and_time(h))
    }

    pub fn done(&self) -> bool {
        self.done_on.is_some()
    }

    pub fn archived(&self) -> bool {
        self.archived_on.is_some()
    }

    /// A new alarm is armed again (day or time changed, snoozed, ...).
    pub fn rearm(&mut self) {
        self.notified = false;
        self.nags = 0;
        self.nag_at = None;
    }
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("tasks"))
}

pub fn path() -> Option<PathBuf> {
    Some(dir()?.join("tasks.json"))
}

/// The list this tool replaces (the Portuguese-only first version).
fn legacy_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("tarefas").join("tarefas.json"))
}

/// Missing file = empty list, except that the old `tarefas.json` is imported once.
/// A file with errors gives `Err` (so it is never overwritten).
pub fn load() -> Result<Vec<Task>, String> {
    let p = path().ok_or("no config directory")?;
    let source = if p.exists() { p } else { legacy_path().filter(|l| l.exists()).unwrap_or(p) };
    match std::fs::read(&source) {
        Ok(b) if b.iter().all(u8::is_ascii_whitespace) => Ok(Vec::new()),
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", source.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", source.display())),
    }
}

fn save(list: &mut Vec<Task>) -> Result<(), String> {
    let now = today();
    let done_limit = now - Duration::days(KEEP_DONE_DAYS);
    let archive_limit = now - Duration::days(KEEP_ARCHIVED_DAYS);
    list.retain(|t| t.done_on.is_none_or(|d| d >= done_limit) && t.archived_on.is_none_or(|d| d >= archive_limit));
    let p = path().ok_or("no config directory")?;
    let json = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, json + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

/// Reads, applies `f` and writes, holding the lock the whole time. `f` returns
/// `Ok((value, false))` when nothing changed (then nothing is written).
pub fn change<T>(f: impl FnOnce(&mut Vec<Task>) -> Result<(T, bool), String>) -> Result<T, String> {
    let dir = dir().ok_or("no config directory")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let lock = File::create(dir.join(".lock")).map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| format!("lock: {e}"))?;
    let mut list = load()?;
    let (r, changed) = f(&mut list)?;
    if changed {
        save(&mut list)?;
    }
    Ok(r)
}

pub fn next_id(list: &[Task]) -> u32 {
    list.iter().map(|t| t.id).max().unwrap_or(0) + 1
}

pub fn find(list: &mut [Task], id: u32) -> Result<&mut Task, String> {
    list.iter_mut().find(|t| t.id == id).ok_or(format!("there is no task #{id}"))
}

// ---- Sections ---------------------------------------------------------------

pub struct Sections<'a> {
    /// Not done, from earlier days (up to `STALE_DAYS` ago).
    pub overdue: Vec<&'a Task>,
    /// Not done, overdue for more than `STALE_DAYS`.
    pub stale: Vec<&'a Task>,
    /// Today's; the ones done today go last.
    pub today: Vec<&'a Task>,
    pub upcoming: Vec<&'a Task>,
    /// Done on an earlier day, within `RECENT_DONE_DAYS`, newest first.
    pub recent_done: Vec<&'a Task>,
}

pub fn sections(list: &[Task], day: NaiveDate) -> Sections<'_> {
    let live = || list.iter().filter(|t| !t.archived());
    let order = |t: &&Task| (t.done(), t.day, t.clock().is_none(), t.clock(), !t.high, t.id);
    let stale_limit = day - Duration::days(STALE_DAYS);
    let mut s = Sections {
        overdue: live().filter(|t| !t.done() && t.day < day && t.day >= stale_limit).collect(),
        stale: live().filter(|t| !t.done() && t.day < stale_limit).collect(),
        today: live()
            .filter(|t| match t.done_on {
                Some(f) => f == day,
                None => t.day == day,
            })
            .collect(),
        upcoming: live().filter(|t| !t.done() && t.day > day).collect(),
        recent_done: live()
            .filter(|t| t.done_on.is_some_and(|f| f < day && f >= day - Duration::days(RECENT_DONE_DAYS)))
            .collect(),
    };
    s.overdue.sort_by_key(order);
    s.stale.sort_by_key(order);
    s.today.sort_by_key(order);
    s.upcoming.sort_by_key(order);
    s.recent_done.sort_by_key(|t| (std::cmp::Reverse(t.done_on), t.id));
    s
}

// ---- Dates ------------------------------------------------------------------

/// The next day after `from` that is a working day (Mon-Fri).
fn next_weekday(from: NaiveDate) -> NaiveDate {
    let mut d = from.succ_opt().unwrap_or(from);
    while matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
        d = d.succ_opt().unwrap_or(d);
    }
    d
}

fn step(d: NaiveDate, r: Repeat) -> NaiveDate {
    match r {
        Repeat::Daily => d.succ_opt().unwrap_or(d),
        Repeat::Weekdays => next_weekday(d),
        Repeat::Weekly => d + Duration::days(7),
        Repeat::Monthly => d.checked_add_months(Months::new(1)).unwrap_or(d + Duration::days(30)),
    }
}

/// The next occurrence strictly after `today`, keeping the rhythm of `day`.
pub fn next_occurrence(day: NaiveDate, r: Repeat, today: NaiveDate) -> NaiveDate {
    let mut d = step(day, r);
    let mut guard = 0;
    while d <= today && guard < 4000 {
        d = step(d, r);
        guard += 1;
    }
    d
}

/// Marks a task done. A repeating task also gets its next occurrence.
pub fn mark_done(list: &mut Vec<Task>, id: u32, today: NaiveDate) -> Result<bool, String> {
    let pos = list.iter().position(|t| t.id == id).ok_or(format!("there is no task #{id}"))?;
    if list[pos].done() {
        return Ok(false);
    }
    let mut next = None;
    if let Some(r) = list[pos].repeat {
        let mut n = list[pos].clone();
        n.id = next_id(list);
        n.day = next_occurrence(list[pos].day, r, today);
        n.done_on = None;
        n.archived_on = None;
        n.rearm();
        next = Some(n);
    }
    list[pos].done_on = Some(today);
    list[pos].repeat = None; // the repeat lives on in the new occurrence
    list[pos].rearm();
    if let Some(n) = next {
        list.push(n);
    }
    Ok(true)
}

pub fn mark_undone(list: &mut [Task], id: u32) -> Result<bool, String> {
    let t = find(list, id)?;
    if !t.done() {
        return Ok(false);
    }
    t.done_on = None;
    Ok(true)
}

pub enum Snooze {
    /// From now: a new day and time.
    For(Duration),
    /// To another day, keeping the time (if any).
    ToDay(NaiveDate),
}

pub fn snooze(t: &mut Task, how: &Snooze, now: NaiveDateTime) {
    match how {
        Snooze::For(d) => {
            let at = truncate_minutes(now + *d);
            t.day = at.date();
            t.time = Some(at.format("%H:%M").to_string());
        }
        Snooze::ToDay(day) => {
            t.day = *day;
            // Moving to today with a time that already passed would ring at once.
            if t.day == now.date() && t.moment().is_some_and(|m| m <= now) {
                t.time = None;
            }
        }
    }
    t.rearm();
}

fn truncate_minutes(t: NaiveDateTime) -> NaiveDateTime {
    use chrono::Timelike;
    t.date().and_time(NaiveTime::from_hms_opt(t.hour(), t.minute(), 0).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn t(id: u32, day: &str, time: Option<&str>, done: Option<&str>) -> Task {
        let mut x = Task::new(id, format!("t{id}"), d(day));
        x.time = time.map(String::from);
        x.done_on = done.map(d);
        x
    }

    fn ids(v: &[&Task]) -> Vec<u32> {
        v.iter().map(|t| t.id).collect()
    }

    #[test]
    fn sections_split_the_list() {
        let today = d("2026-11-20");
        let list = vec![
            t(1, "2026-11-18", None, None),               // overdue
            t(2, "2026-11-01", None, None),               // stale
            t(3, "2026-11-20", Some("15:30"), None),      // today
            t(4, "2026-11-20", Some("09:00"), None),      // today, earlier
            t(5, "2026-11-20", None, Some("2026-11-20")), // done today
            t(6, "2026-11-25", None, None),               // upcoming
            t(7, "2026-11-10", None, Some("2026-11-17")), // done earlier this week
            t(8, "2026-11-01", None, Some("2026-11-02")), // done long ago
        ];
        let s = sections(&list, today);
        assert_eq!(ids(&s.overdue), vec![1]);
        assert_eq!(ids(&s.stale), vec![2]);
        assert_eq!(ids(&s.today), vec![4, 3, 5]);
        assert_eq!(ids(&s.upcoming), vec![6]);
        assert_eq!(ids(&s.recent_done), vec![7]);
    }

    #[test]
    fn archived_tasks_are_hidden() {
        let mut a = t(1, "2026-11-01", None, None);
        a.archived_on = Some(d("2026-11-20"));
        let list = [a];
        let s = sections(&list, d("2026-11-20"));
        assert!(s.overdue.is_empty() && s.stale.is_empty());
    }

    #[test]
    fn next_occurrences() {
        let today = d("2026-11-20"); // Friday
        assert_eq!(next_occurrence(d("2026-11-20"), Repeat::Daily, today), d("2026-11-21"));
        assert_eq!(next_occurrence(d("2026-11-20"), Repeat::Weekdays, today), d("2026-11-23")); // skips the weekend
        assert_eq!(next_occurrence(d("2026-11-13"), Repeat::Weekly, today), d("2026-11-27"));
        assert_eq!(next_occurrence(d("2026-01-31"), Repeat::Monthly, d("2026-02-01")), d("2026-02-28"));
        // Done late: the next one is still in the future.
        assert_eq!(next_occurrence(d("2026-11-01"), Repeat::Daily, today), d("2026-11-21"));
    }

    #[test]
    fn done_repeating_task_creates_the_next_one() {
        let today = d("2026-11-20");
        let mut a = t(1, "2026-11-20", Some("10:00"), None);
        a.repeat = Some(Repeat::Weekly);
        a.notified = true;
        let mut list = vec![a];
        assert!(mark_done(&mut list, 1, today).unwrap());
        assert_eq!(list.len(), 2);
        assert!(list[0].done() && list[0].repeat.is_none());
        assert_eq!(list[1].day, d("2026-11-27"));
        assert_eq!(list[1].repeat, Some(Repeat::Weekly));
        assert!(!list[1].notified && !list[1].done());
        // Done twice changes nothing.
        assert!(!mark_done(&mut list, 1, today).unwrap());
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn snooze_by_time_and_by_day() {
        let now = d("2026-11-20").and_hms_opt(14, 7, 33).unwrap();
        let mut a = t(1, "2026-11-20", Some("14:00"), None);
        a.notified = true;
        a.nags = 2;
        snooze(&mut a, &Snooze::For(Duration::hours(1)), now);
        assert_eq!((a.day, a.time.as_deref()), (d("2026-11-20"), Some("15:07")));
        assert!(!a.notified && a.nags == 0);

        let mut b = t(2, "2026-11-20", Some("09:00"), None);
        snooze(&mut b, &Snooze::ToDay(d("2026-11-21")), now);
        assert_eq!((b.day, b.time.as_deref()), (d("2026-11-21"), Some("09:00")));

        // To today, with a time already gone: the time is dropped (no instant alarm).
        let mut c = t(3, "2026-11-10", Some("09:00"), None);
        snooze(&mut c, &Snooze::ToDay(d("2026-11-20")), now);
        assert_eq!((c.day, c.time), (d("2026-11-20"), None));
    }

    #[test]
    fn old_portuguese_file_still_loads() {
        let old = r#"[{"id":3,"titulo":"Pagar boleto","dia":"2026-11-20","horario":"10:00","feita_em":"2026-11-20","notificada":true}]"#;
        let v: Vec<Task> = serde_json::from_str(old).unwrap();
        assert_eq!(v[0].title, "Pagar boleto");
        assert_eq!(v[0].time.as_deref(), Some("10:00"));
        assert!(v[0].done() && v[0].notified);
    }
}
