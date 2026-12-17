//! `tasks`: a to-do list with reminders.
//!
//! Command line, `tasks json` for the Omarchy bar plugin and `tasks service`
//! (systemd) for the reminders.

mod data;
mod parse;
mod service;

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use data::{Repeat, Snooze, Task};
use serde_json::json;
use service::tr;
use std::process::exit;

const HELP: &str = "\
tasks - a to-do list with reminders

  tasks add Call João tomorrow at 3pm #work !      day, time, #tags and ! (high) in the text
  tasks add Meeting --day friday --at 10:00        or as options (today|tomorrow|friday|DD/MM[/YYYY])
  tasks add Pay rent every month --note \"Bank app\"
  tasks list [--tag work] [--archived]
  tasks done 3           also: undo 3 · toggle 3 · rm 3 (several ids allowed)
  tasks edit 1 --at 16:00      --title \"...\" · --no-time · --day tomorrow · --repeat weekly|--no-repeat
                               --note \"...\" · --tags a,b · --high|--normal · --quick \"text as in add\"
  tasks snooze 3 [1h|30m|tomorrow|monday]   (default 1h)
  tasks reschedule-overdue [--to today|tomorrow|DAY] [--stale]
  tasks archive-stale [--days 7]   hide tasks overdue for more than N days
  tasks unarchive 3
  tasks log [--days 7]           what was done recently
  tasks test             sample notification
  tasks json             state for the bar plugin
  tasks service          reminders (run by systemd: tasks.service)";

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("tasks: {msg}");
    exit(1)
}

/// Options that take no value.
const FLAGS: [&str; 9] = ["--no-time", "--sem-horario", "--no-repeat", "--high", "--normal", "--stale", "--archived", "--all", "--no-note"];

/// Separates loose words from options (`--at 3pm`, `--no-time`).
fn options(args: &[String]) -> (Vec<String>, Vec<(String, Option<String>)>) {
    let (mut loose, mut opts) = (Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        // A lone "--": everything after is text (the panel always sends it).
        if a == "--" {
            loose.extend(it.by_ref().cloned());
        } else if FLAGS.contains(&a.as_str()) {
            opts.push((a.clone(), None));
        } else if a.starts_with("--") {
            opts.push((a.clone(), Some(it.next().cloned().unwrap_or_else(|| fail(format!("{a} needs a value"))))));
        } else {
            loose.push(a.clone());
        }
    }
    (loose, opts)
}

fn ids(args: &[String]) -> Vec<u32> {
    if args.is_empty() {
        fail("missing the task number");
    }
    args.iter().map(|a| a.trim_start_matches('#').parse().unwrap_or_else(|_| fail(format!("invalid number: {a}")))).collect()
}

fn weekday_short(w: Weekday) -> &'static str {
    let en = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let pt = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
    let i = w.num_days_from_monday() as usize;
    if service::portuguese() { pt[i] } else { en[i] }
}

/// "today", "yesterday", "tomorrow" or "Fri 30/10".
fn day_name(d: NaiveDate, today: NaiveDate) -> String {
    match (d - today).num_days() {
        0 => tr("today", "hoje").into(),
        -1 => tr("yesterday", "ontem").into(),
        1 => tr("tomorrow", "amanhã").into(),
        _ => format!("{} {}", weekday_short(d.weekday()), d.format("%d/%m")),
    }
}

fn line(t: &Task, today: NaiveDate, with_day: bool) -> String {
    let mark = if t.done() { "[x]" } else { "[ ]" };
    let mut s = format!("  {mark} #{:<3} ", t.id);
    if with_day {
        s += &format!("{:<11} ", day_name(t.day, today));
    }
    s += &format!("{:<6}{}", t.time.as_deref().unwrap_or(""), t.title);
    if t.high {
        s += "  !";
    }
    for tag in &t.tags {
        s += &format!("  #{tag}");
    }
    if let Some(r) = t.repeat {
        s += &format!("  ↻ {}", r.name());
    }
    s
}

fn time_arg(v: &str) -> String {
    parse::parse_time(v).unwrap_or_else(|| fail(format!("invalid time: {v}")))
}

fn day_arg(v: &str, today: NaiveDate) -> NaiveDate {
    parse::parse_day(v, today).unwrap_or_else(|| fail(format!("invalid day: {v}")))
}

fn repeat_arg(v: &str) -> Repeat {
    Repeat::parse(v).unwrap_or_else(|| fail(format!("invalid repeat (use daily, weekdays, weekly or monthly): {v}")))
}

fn tags_arg(v: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in v.split(',').map(|t| t.trim().trim_start_matches('#').to_lowercase()).filter(|t| !t.is_empty()) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// One task as the plugin sees it. Days go as ISO dates plus the offset from
/// today, so the plugin can format them in the display language.
fn item(t: &Task, today: NaiveDate, now: chrono::NaiveDateTime) -> serde_json::Value {
    json!({
        "id": t.id,
        "title": t.title,
        "time": t.time,
        "day": t.day.to_string(),
        "day_offset": (t.day - today).num_days(),
        "done": t.done(),
        "done_on": t.done_on.map(|d| d.to_string()),
        // The time of a task for today has passed and it is not done.
        "passed": !t.done() && t.day == today && t.moment().is_some_and(|m| m <= now),
        "high": t.high,
        "tags": t.tags,
        "note": t.note,
        "repeat": t.repeat.map(Repeat::name),
    })
}

/// Everything the plugin needs. Never fails: an error goes in the `error` field.
fn state_json() -> serde_json::Value {
    let now = chrono::Local::now().naive_local();
    let today = now.date();
    let file = data::path().map(|p| p.display().to_string()).unwrap_or_default();
    let (list, error) = match data::load() {
        Ok(l) => (l, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let s = data::sections(&list, today);
    let items = |v: &[&Task]| v.iter().map(|t| item(t, today, now)).collect::<Vec<_>>();
    let next = s
        .today
        .iter()
        .filter(|t| !t.done() && t.moment().is_some_and(|m| m > now))
        .min_by_key(|t| t.moment())
        .map(|t| json!({ "time": t.time, "title": t.title }));
    let mut tags: Vec<&String> = list.iter().filter(|t| !t.archived() && !t.done()).flat_map(|t| t.tags.iter()).collect();
    tags.sort();
    tags.dedup();
    json!({
        "today": today.to_string(),
        "file": file,
        "error": error,
        "service_seen_ago": service::seen_ago(),
        "pending_today": s.today.iter().filter(|t| !t.done()).count(),
        "overdue": items(&s.overdue),
        "stale": items(&s.stale),
        "tasks_today": items(&s.today),
        "upcoming": items(&s.upcoming),
        "recent_done": items(&s.recent_done),
        "next": next,
        "tags": tags,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        println!("{HELP}");
        return;
    };
    let rest = &args[1..];
    let today = data::today();

    match cmd {
        "-h" | "--help" | "help" | "ajuda" => println!("{HELP}"),
        "test" | "testar" => match service::notify(None, tr("Sample task", "Exemplo de tarefa"), tr("Scheduled for now", "Agendada para agora")) {
            Ok(()) => println!("notification sent"),
            Err(e) => fail(e),
        },
        "service" | "servico" => service::run(),
        "json" => println!("{}", state_json()),
        "add" | "adicionar" => {
            let (loose, opts) = options(rest);
            let text = loose.join(" ");
            // With --day, --at or --repeat the text is the title as it is (only #tags and ! are read).
            let tail = !opts.iter().any(|(k, _)| matches!(k.as_str(), "--at" | "--as" | "--day" | "--dia" | "--repeat"));
            let mut q = parse::parse_quick(&text, today, tail).unwrap_or_else(|| fail("missing the title"));
            let mut note = None;
            for (k, v) in opts {
                let v = v.unwrap_or_default();
                match k.as_str() {
                    "--at" | "--as" => q.time = Some(time_arg(&v)),
                    "--day" | "--dia" => q.day = Some(day_arg(&v, today)),
                    "--repeat" => q.repeat = Some(repeat_arg(&v)),
                    "--note" => note = Some(v).filter(|n| !n.trim().is_empty()),
                    "--tags" => q.tags = tags_arg(&v),
                    "--high" => q.high = true,
                    _ => fail(format!("unknown option: {k}")),
                }
            }
            let t = data::change(|list| {
                let mut t = Task::new(data::next_id(list), q.title, q.day.unwrap_or(today));
                t.time = q.time;
                t.repeat = q.repeat;
                t.tags = q.tags;
                t.high = q.high;
                t.note = note;
                list.push(t.clone());
                Ok((t, true))
            })
            .unwrap_or_else(|e| fail(e));
            println!("{}\n{}", tr("added:", "adicionada:"), line(&t, today, true));
        }
        "list" | "ls" => {
            let (_, opts) = options(rest);
            let tag = opts.iter().find(|(k, _)| k == "--tag").and_then(|(_, v)| v.clone()).map(|v| v.trim_start_matches('#').to_lowercase());
            let archived = opts.iter().any(|(k, _)| k == "--archived");
            let list = data::load().unwrap_or_else(|e| fail(format!("could not read the list ({e})")));
            if archived {
                let mut any = false;
                for t in list.iter().filter(|t| t.archived()) {
                    any = true;
                    println!("{}", line(t, today, true));
                }
                if !any {
                    println!("{}", tr("No archived tasks.", "Nenhuma tarefa arquivada."));
                }
                return;
            }
            let s = data::sections(&list, today);
            let keep = |t: &&&Task| tag.as_ref().is_none_or(|g| t.tags.contains(g));
            let mut any = false;
            for (name, items, with_day) in [
                (tr("Overdue", "Atrasadas"), &s.overdue, true),
                (tr("Stale", "Paradas há tempo"), &s.stale, true),
                (tr("Today", "Hoje"), &s.today, false),
                (tr("Upcoming", "Próximas"), &s.upcoming, true),
            ] {
                let shown: Vec<_> = items.iter().filter(keep).collect();
                if !shown.is_empty() {
                    any = true;
                    println!("{name}");
                    shown.iter().for_each(|t| println!("{}", line(t, today, with_day)));
                }
            }
            if !any {
                println!("{}", tr("No tasks.", "Nenhuma tarefa."));
            }
        }
        "log" => {
            let (_, opts) = options(rest);
            let days: i64 = opts.iter().find(|(k, _)| k == "--days").and_then(|(_, v)| v.as_deref()?.parse().ok()).unwrap_or(7);
            let list = data::load().unwrap_or_else(|e| fail(format!("could not read the list ({e})")));
            let mut done: Vec<&Task> = list.iter().filter(|t| t.done_on.is_some_and(|d| d >= today - Duration::days(days))).collect();
            done.sort_by_key(|t| (std::cmp::Reverse(t.done_on), t.id));
            if done.is_empty() {
                println!("{}", tr("Nothing done in that period.", "Nada concluído nesse período."));
            }
            for t in done {
                println!("  [x] #{:<3} {:<11} {}", t.id, day_name(t.done_on.unwrap_or(today), today), t.title);
            }
        }
        "done" | "feita" | "undo" | "desfazer" | "toggle" | "alternar" | "rm" => {
            let ids = ids(rest);
            let msgs = data::change(|list| {
                let mut msgs = Vec::new();
                for &id in &ids {
                    let pos = list.iter().position(|t| t.id == id).ok_or(format!("there is no task #{id}"))?;
                    let want = match cmd {
                        "toggle" | "alternar" => Some(!list[pos].done()),
                        "done" | "feita" => Some(true),
                        "undo" | "desfazer" => Some(false),
                        _ => None,
                    };
                    match want {
                        Some(true) => {
                            data::mark_done(list, id, today)?;
                            msgs.push(format!("#{id}: {}", tr("done", "feita")));
                        }
                        Some(false) => {
                            data::mark_undone(list, id)?;
                            msgs.push(format!("#{id}: {}", tr("pending", "pendente")));
                        }
                        None => {
                            list.remove(pos);
                            msgs.push(format!("#{id}: {}", tr("deleted", "apagada")));
                        }
                    }
                }
                Ok((msgs, true))
            })
            .unwrap_or_else(|e| fail(e));
            msgs.iter().for_each(|m| println!("{m}"));
        }
        "edit" | "editar" => {
            let (loose, opts) = options(rest);
            let id = ids(&loose)[0];
            if opts.is_empty() {
                fail("nothing to edit (use --title, --at, --day, --repeat, --note, --tags, --high ...)");
            }
            let t = data::change(|list| {
                let t = data::find(list, id)?;
                for (k, v) in &opts {
                    let v = v.clone().unwrap_or_default();
                    match k.as_str() {
                        // Replaces title, day, time, repeat, tags and priority with what the text says.
                        "--quick" => {
                            let q = parse::parse_quick(&v, today, true).ok_or("empty title")?;
                            t.title = q.title;
                            t.day = q.day.unwrap_or(today);
                            t.time = q.time;
                            t.repeat = q.repeat;
                            t.tags = q.tags;
                            t.high = q.high;
                            t.rearm();
                        }
                        "--title" | "--titulo" => {
                            if v.trim().is_empty() {
                                return Err("empty title".into());
                            }
                            t.title = v.trim().to_string();
                        }
                        "--at" | "--as" => {
                            t.time = Some(parse::parse_time(&v).ok_or(format!("invalid time: {v}"))?);
                            t.rearm();
                        }
                        "--no-time" | "--sem-horario" => t.time = None,
                        "--day" | "--dia" => {
                            t.day = parse::parse_day(&v, today).ok_or(format!("invalid day: {v}"))?;
                            t.rearm();
                        }
                        "--repeat" => t.repeat = Some(Repeat::parse(&v).ok_or(format!("invalid repeat: {v}"))?),
                        "--no-repeat" => t.repeat = None,
                        "--note" => t.note = Some(v.trim().to_string()).filter(|n| !n.is_empty()),
                        "--no-note" => t.note = None,
                        "--tags" => t.tags = tags_arg(&v),
                        "--high" => t.high = true,
                        "--normal" => t.high = false,
                        _ => return Err(format!("unknown option: {k}")),
                    }
                }
                Ok((t.clone(), true))
            })
            .unwrap_or_else(|e| fail(e));
            println!("{}\n{}", tr("edited:", "editada:"), line(&t, today, true));
        }
        "snooze" | "adiar" => {
            let (loose, _) = options(rest);
            let id = ids(&loose[..1.min(loose.len())])[0];
            let spec = loose.get(1).map(String::as_str).unwrap_or("1h");
            let how = match parse::parse_duration(spec) {
                Some(d) => Snooze::For(d),
                None => Snooze::ToDay(parse::parse_day(spec, today).unwrap_or_else(|| fail(format!("invalid snooze (use 30m, 1h, tomorrow, monday...): {spec}")))),
            };
            let t = data::change(|list| {
                let t = data::find(list, id)?;
                if t.done() {
                    return Err(format!("task #{id} is already done"));
                }
                data::snooze(t, &how, chrono::Local::now().naive_local());
                Ok((t.clone(), true))
            })
            .unwrap_or_else(|e| fail(e));
            println!("{}\n{}", tr("snoozed:", "adiada:"), line(&t, today, true));
        }
        "reschedule-overdue" | "reagendar" => {
            let (_, opts) = options(rest);
            let to = opts.iter().find(|(k, _)| k == "--to").and_then(|(_, v)| v.clone()).unwrap_or_else(|| "today".into());
            let day = day_arg(&to, today);
            let only_stale = opts.iter().any(|(k, _)| k == "--stale");
            let n = data::change(|list| {
                let now = chrono::Local::now().naive_local();
                let limit = today - Duration::days(data::STALE_DAYS);
                let mut n = 0;
                for t in list.iter_mut().filter(|t| !t.done() && !t.archived() && t.day < today && (!only_stale || t.day < limit)) {
                    data::snooze(t, &Snooze::ToDay(day), now);
                    n += 1;
                }
                Ok((n, n > 0))
            })
            .unwrap_or_else(|e| fail(e));
            println!("{n} {}", tr("task(s) moved", "tarefa(s) movida(s)"));
        }
        "archive-stale" | "arquivar" => {
            let (_, opts) = options(rest);
            let days: i64 = opts.iter().find(|(k, _)| k == "--days").and_then(|(_, v)| v.as_deref()?.parse().ok()).unwrap_or(data::STALE_DAYS);
            let n = data::change(|list| {
                let limit = today - Duration::days(days);
                let mut n = 0;
                for t in list.iter_mut().filter(|t| !t.done() && !t.archived() && t.day < limit) {
                    t.archived_on = Some(today);
                    n += 1;
                }
                Ok((n, n > 0))
            })
            .unwrap_or_else(|e| fail(e));
            println!("{n} {}", tr("task(s) archived", "tarefa(s) arquivada(s)"));
        }
        "unarchive" | "desarquivar" => {
            let ids = ids(rest);
            data::change(|list| {
                for &id in &ids {
                    data::find(list, id)?.archived_on = None;
                }
                Ok(((), true))
            })
            .unwrap_or_else(|e| fail(e));
            println!("{}", tr("restored", "restaurada(s)"));
        }
        _ => {
            eprintln!("{HELP}");
            exit(2);
        }
    }
}
