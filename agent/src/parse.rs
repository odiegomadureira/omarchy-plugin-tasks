//! Reading what people type: times, days, durations and the quick-entry line
//! ("Call João tomorrow 3pm #work !"). English and Portuguese are understood.

use crate::data::Repeat;
use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Weekday};

/// Accepts "15:30", "15h30", "15h", "9:05", "3pm", "3:30pm", "12am".
pub fn parse_time(s: &str) -> Option<String> {
    let mut s = s.trim().to_lowercase();
    let mut pm = None;
    if let Some(x) = s.strip_suffix("pm") {
        pm = Some(true);
        s = x.trim().to_string();
    } else if let Some(x) = s.strip_suffix("am") {
        pm = Some(false);
        s = x.trim().to_string();
    }
    let s = s.replace('h', ":");
    let (h, m) = s.split_once(':').unwrap_or((&s, ""));
    if h.is_empty() || !h.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut h: u32 = h.parse().ok()?;
    let m: u32 = if m.trim().is_empty() { 0 } else { m.trim().parse().ok()? };
    if let Some(pm) = pm {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if pm { 12 } else { 0 };
    }
    NaiveTime::from_hms_opt(h, m, 0).map(|t| t.format("%H:%M").to_string())
}

fn weekday_word(s: &str) -> Option<Weekday> {
    Some(match s {
        "mon" | "monday" | "seg" | "segunda" | "segunda-feira" => Weekday::Mon,
        "tue" | "tues" | "tuesday" | "ter" | "terça" | "terca" | "terça-feira" | "terca-feira" => Weekday::Tue,
        "wed" | "wednesday" | "qua" | "quarta" | "quarta-feira" => Weekday::Wed,
        "thu" | "thur" | "thurs" | "thursday" | "qui" | "quinta" | "quinta-feira" => Weekday::Thu,
        "fri" | "friday" | "sex" | "sexta" | "sexta-feira" => Weekday::Fri,
        "sat" | "saturday" | "sab" | "sáb" | "sábado" | "sabado" => Weekday::Sat,
        "sun" | "sunday" | "dom" | "domingo" => Weekday::Sun,
        _ => return None,
    })
}

fn next_weekday_named(today: NaiveDate, w: Weekday) -> Option<NaiveDate> {
    let mut d = today.succ_opt()?;
    while d.weekday() != w {
        d = d.succ_opt()?;
    }
    Some(d)
}

/// Accepts today, tomorrow, a weekday name (the next one, never today),
/// "DD/MM" (next occurrence), "DD/MM/YYYY" and "YYYY-MM-DD".
pub fn parse_day(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    let s = s.trim().to_lowercase();
    match s.as_str() {
        "today" | "hoje" => return Some(today),
        "tomorrow" | "amanha" | "amanhã" => return today.succ_opt(),
        _ => {}
    }
    if let Some(w) = weekday_word(&s) {
        return next_weekday_named(today, w);
    }
    if let Ok(d) = NaiveDate::parse_from_str(&s, "%Y-%m-%d") {
        return Some(d);
    }
    let parts: Vec<&str> = s.split('/').collect();
    let (dd, mm) = (parts.first()?.parse().ok()?, parts.get(1)?.parse().ok()?);
    match parts.get(2) {
        Some(y) => {
            let y: i32 = y.parse().ok()?;
            NaiveDate::from_ymd_opt(if y < 100 { 2000 + y } else { y }, mm, dd)
        }
        None => {
            let d = NaiveDate::from_ymd_opt(today.year(), mm, dd)?;
            Some(if d < today { NaiveDate::from_ymd_opt(today.year() + 1, mm, dd)? } else { d })
        }
    }
}

/// "30m", "1h", "2d", "1h30m".
pub fn parse_duration(s: &str) -> Option<Duration> {
    let s = s.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    let (mut total, mut num, mut seen) = (Duration::zero(), String::new(), false);
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        let n: i64 = num.parse().ok()?;
        num.clear();
        total += match c {
            'm' => Duration::minutes(n),
            'h' => Duration::hours(n),
            'd' => Duration::days(n),
            _ => return None,
        };
        seen = true;
    }
    (num.is_empty() && seen && total > Duration::zero()).then_some(total)
}

/// A word that is a whole day by itself (so a title word that merely starts
/// like a day, such as "sunday-school", is left alone).
fn is_day_word(w: &str) -> bool {
    let w = w.to_lowercase();
    matches!(w.as_str(), "today" | "hoje" | "tomorrow" | "amanha" | "amanhã")
        || weekday_word(&w).is_some()
        || w.contains('/')
        || (w.len() == 10 && w.matches('-').count() == 2 && w.chars().next().is_some_and(|c| c.is_ascii_digit()))
}

/// "Party of Sunday" is a title, not "Party" on Sunday.
fn after_of(words: &[&str]) -> bool {
    words.len() >= 2 && ["de", "do", "da", "of"].contains(&words[words.len() - 2].to_lowercase().as_str())
}

/// Repeat phrases at the end: "daily", "every week", "todo dia", "dias úteis"...
fn tail_repeat(words: &[&str]) -> Option<(Repeat, usize)> {
    let low: Vec<String> = words.iter().rev().take(3).map(|w| w.to_lowercase()).collect();
    let last = low.first()?.as_str();
    if let Some(r) = match last {
        "daily" | "diariamente" => Some(Repeat::Daily),
        "weekdays" | "weekday" => Some(Repeat::Weekdays),
        "weekly" | "semanalmente" => Some(Repeat::Weekly),
        "monthly" | "mensalmente" => Some(Repeat::Monthly),
        _ => None,
    } {
        return Some((r, 1));
    }
    let prev = low.get(1).map(String::as_str).unwrap_or("");
    let pair = match (prev, last) {
        ("every" | "todo", "day" | "dia") => Some(Repeat::Daily),
        ("every", "weekday") | ("dias", "úteis" | "uteis") => Some(Repeat::Weekdays),
        ("every" | "toda", "week" | "semana") => Some(Repeat::Weekly),
        ("every" | "todo", "month" | "mês" | "mes") => Some(Repeat::Monthly),
        _ => None,
    };
    if let Some(r) = pair {
        return Some((r, 2));
    }
    if low.len() == 3 && low[2] == "todos" && prev == "os" && last == "dias" {
        return Some((Repeat::Daily, 3));
    }
    None
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Quick {
    pub title: String,
    pub day: Option<NaiveDate>,
    pub time: Option<String>,
    pub repeat: Option<Repeat>,
    pub tags: Vec<String>,
    pub high: bool,
}

/// Splits `#tags` and `!` (high priority) out of the words, anywhere in the text.
fn take_marks<'a>(words: Vec<&'a str>, q: &mut Quick) -> Vec<&'a str> {
    let mut rest = Vec::new();
    for w in words {
        if let Some(tag) = w.strip_prefix('#').filter(|t| !t.is_empty()) {
            let tag = tag.to_lowercase();
            if !q.tags.contains(&tag) {
                q.tags.push(tag);
            }
        } else if matches!(w, "!" | "!high" | "!alta") {
            q.high = true;
        } else {
            rest.push(w);
        }
    }
    rest
}

/// The quick-entry line: "Call João tomorrow at 3pm #work !" becomes the title
/// "Call João", tomorrow, 15:00, tag "work", high priority. Day, time and repeat
/// are only read at the end of the text (in any order, optionally after
/// "at", "às", "on", "dia"...); the rest is the title. With `tail` false only
/// the `#tags` and `!` are read.
pub fn parse_quick(text: &str, today: NaiveDate, tail: bool) -> Option<Quick> {
    let mut q = Quick::default();
    let mut words = take_marks(text.split_whitespace().collect(), &mut q);
    while tail && words.len() >= 2 {
        let last = *words.last()?;
        let mut cut = 1;
        if q.repeat.is_none()
            && let Some((r, n)) = tail_repeat(&words).filter(|(_, n)| words.len() > *n)
        {
            q.repeat = Some(r);
            cut = n;
        } else if q.time.is_none() && last.chars().next().is_some_and(|c| c.is_ascii_digit()) && !last.contains('/') && !last.contains('-') {
            match parse_time(last) {
                Some(h) => q.time = Some(h),
                None => break,
            }
        } else if q.day.is_none() && is_day_word(last) && !after_of(&words) {
            match parse_day(last, today) {
                Some(d) => q.day = Some(d),
                None => break,
            }
        } else {
            break;
        }
        words.truncate(words.len() - cut);
        if words.len() >= 2 {
            let p = words.last()?.to_lowercase();
            if ["às", "as", "na", "no", "dia", "at", "on"].contains(&p.as_str()) {
                words.pop();
            }
        }
    }
    q.title = words.join(" ");
    (!q.title.is_empty()).then_some(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("15h30").as_deref(), Some("15:30"));
        assert_eq!(parse_time("9:05").as_deref(), Some("09:05"));
        assert_eq!(parse_time("15h").as_deref(), Some("15:00"));
        assert_eq!(parse_time("3pm").as_deref(), Some("15:00"));
        assert_eq!(parse_time("3:30pm").as_deref(), Some("15:30"));
        assert_eq!(parse_time("12am").as_deref(), Some("00:00"));
        assert_eq!(parse_time("12pm").as_deref(), Some("12:00"));
        assert_eq!(parse_time("13pm"), None);
        assert_eq!(parse_time("25:00"), None);
        assert_eq!(parse_time("today"), None);
    }

    #[test]
    fn days() {
        let today = d("2026-11-02"); // Monday
        assert_eq!(parse_day("tomorrow", today), Some(d("2026-11-03")));
        assert_eq!(parse_day("amanhã", today), Some(d("2026-11-03")));
        assert_eq!(parse_day("friday", today), Some(d("2026-11-06")));
        assert_eq!(parse_day("sexta", today), Some(d("2026-11-06")));
        assert_eq!(parse_day("monday", today), Some(d("2026-11-09")));
        assert_eq!(parse_day("15/11", today), Some(d("2026-11-15")));
        assert_eq!(parse_day("01/01", today), Some(d("2027-01-01")));
        assert_eq!(parse_day("2026-12-24", today), Some(d("2026-12-24")));
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("30m"), Some(Duration::minutes(30)));
        assert_eq!(parse_duration("1h"), Some(Duration::hours(1)));
        assert_eq!(parse_duration("1h30m"), Some(Duration::minutes(90)));
        assert_eq!(parse_duration("2d"), Some(Duration::days(2)));
        assert_eq!(parse_duration("30"), None);
        assert_eq!(parse_duration("tomorrow"), None);
        assert_eq!(parse_duration("0m"), None);
    }

    #[test]
    fn quick_entry() {
        let today = d("2026-11-02");
        let q = |s| parse_quick(s, today, true);
        let r = q("Call João tomorrow at 3pm").unwrap();
        assert_eq!((r.title.as_str(), r.day, r.time.as_deref()), ("Call João", Some(d("2026-11-03")), Some("15:00")));
        let r = q("Ligar pro João amanhã às 15h30").unwrap();
        assert_eq!((r.title.as_str(), r.day, r.time.as_deref()), ("Ligar pro João", Some(d("2026-11-03")), Some("15:30")));
        let r = q("Meeting 10:00 friday").unwrap();
        assert_eq!((r.title.as_str(), r.day, r.time.as_deref()), ("Meeting", Some(d("2026-11-06")), Some("10:00")));
        let r = q("Pagar boleto dia 20/11").unwrap();
        assert_eq!((r.title.as_str(), r.day, r.time.as_deref()), ("Pagar boleto", Some(d("2026-11-20")), None));
        let r = q("Buy bread").unwrap();
        assert_eq!((r.title.as_str(), r.day, r.time.as_deref()), ("Buy bread", None, None));
        // A number in the middle stays in the title; only the end is read.
        assert_eq!(q("Read 3 chapters").unwrap().title, "Read 3 chapters");
        assert_eq!(q("Party of sunday").unwrap().title, "Party of sunday");
        assert_eq!(q("Festa de domingo").unwrap().title, "Festa de domingo");
        assert_eq!(q("Treino 99h").unwrap().title, "Treino 99h");
        assert_eq!(q("tomorrow").unwrap().title, "tomorrow");
        assert!(q("   ").is_none());
    }

    #[test]
    fn tags_priority_and_repeat() {
        let today = d("2026-11-02");
        let r = parse_quick("Check backups #eavmicl #Backup ! monday 9h weekly", today, true).unwrap();
        assert_eq!(r.title, "Check backups");
        assert_eq!(r.tags, vec!["eavmicl", "backup"]);
        assert!(r.high);
        assert_eq!((r.day, r.time.as_deref(), r.repeat), (Some(d("2026-11-09")), Some("09:00"), Some(Repeat::Weekly)));
        assert_eq!(parse_quick("Pay rent every month", today, true).unwrap().repeat, Some(Repeat::Monthly));
        assert_eq!(parse_quick("Regar plantas toda semana", today, true).unwrap().repeat, Some(Repeat::Weekly));
        assert_eq!(parse_quick("Standup todos os dias 9h", today, true).unwrap().repeat, Some(Repeat::Daily));
        assert_eq!(parse_quick("Standup dias úteis", today, true).unwrap().repeat, Some(Repeat::Weekdays));
        // Without tail parsing only the marks are read.
        let r = parse_quick("Meeting friday #team", today, false).unwrap();
        assert_eq!((r.title.as_str(), r.day, r.tags.clone()), ("Meeting friday", None, vec!["team".to_string()]));
    }
}
