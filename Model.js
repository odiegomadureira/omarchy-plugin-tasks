.pragma library

// Nerd Font (Material Design) icons used by the Omarchy bar.
var glyph = {
  tasks: String.fromCodePoint(0xF014E),     // clipboard with check
  pending: String.fromCodePoint(0xF0131),   // empty box
  done: String.fromCodePoint(0xF0135),      // box with check
  trash: String.fromCodePoint(0xF0A7A),
  clock: String.fromCodePoint(0xF0150),
  alert: String.fromCodePoint(0xF0028),
  edit: String.fromCodePoint(0xF03EB),      // pencil
  snooze: String.fromCodePoint(0xF068E),
  repeat: String.fromCodePoint(0xF0456),
  tag: String.fromCodePoint(0xF04FC),
  flag: String.fromCodePoint(0xF023B),
  open: String.fromCodePoint(0xF0140),      // chevron down
  closed: String.fromCodePoint(0xF0142),    // chevron right
  restart: String.fromCodePoint(0xF0709),
  moveDay: String.fromCodePoint(0xF1135),   // calendar with arrow
  archive: String.fromCodePoint(0xF125A),
  note: String.fromCodePoint(0xF11D7)
}

// Reads the output of `tasks json`. Never throws: bad data = null.
function parse(text) {
  try {
    var v = JSON.parse(String(text || ""))
    if (!v || typeof v !== "object") return null
    var keys = ["overdue", "stale", "tasks_today", "upcoming", "recent_done", "tags"]
    for (var i = 0; i < keys.length; i++)
      if (!Array.isArray(v[keys[i]])) v[keys[i]] = []
    return v
  } catch (e) {
    return null
  }
}

function filtered(list, tag) {
  if (!tag) return list
  return list.filter(function(t) { return t.tags && t.tags.indexOf(tag) >= 0 })
}

// The visible sections, each with the position of its first row in the single
// list the keyboard cursor walks. Stale and recently done are collapsible.
function sections(d, showStale, showDone, tag) {
  var empty = { overdue: [], stale: [], today: [], upcoming: [], done: [] }
  if (!d) return { overdue: { list: [], start: 0 }, stale: { list: [], start: 0, count: 0 }, today: { list: [], start: 0 },
                   upcoming: { list: [], start: 0 }, done: { list: [], start: 0, count: 0 }, flat: [] }
  var s = {
    overdue: filtered(d.overdue, tag),
    stale: filtered(d.stale, tag),
    today: filtered(d.tasks_today, tag),
    upcoming: filtered(d.upcoming, tag),
    done: filtered(d.recent_done, tag)
  }
  var shownStale = showStale ? s.stale : []
  var shownDone = showDone ? s.done : []
  var out = {}
  var pos = 0
  var order = [["overdue", s.overdue], ["stale", shownStale], ["today", s.today], ["upcoming", s.upcoming], ["done", shownDone]]
  var flat = []
  for (var i = 0; i < order.length; i++) {
    out[order[i][0]] = { list: order[i][1], start: pos }
    pos += order[i][1].length
    flat = flat.concat(order[i][1])
  }
  out.stale.count = s.stale.length
  out.done.count = s.done.length
  out.flat = flat
  return out
}

function plural(n, one, many) { return n + " " + (n === 1 ? one : many) }

// "Wed, Dec 16 · 3 for today · 2 overdue"
function summary(d, tr) {
  if (!d) return ""
  var date = parseDay(d.today)
  var parts = [date.toLocaleDateString(Qt.locale(tr.locale), "ddd, d MMM")]
  var n = Number(d.pending_today || 0)
  parts.push(n === 0 ? tr.t("meta.nothing") : tr.tn("meta.today", n).replace("%1", n))
  var late = d.overdue.length + d.stale.length
  if (late) parts.push(tr.tn("meta.overdue", late).replace("%1", late))
  return parts.join(" · ")
}

// Something asks for attention: overdue, or a time of today that has passed.
function attention(d) {
  if (!d) return false
  if (d.overdue.length || d.stale.length) return true
  for (var i = 0; i < d.tasks_today.length; i++) if (d.tasks_today[i].passed) return true
  return false
}

// The service touches a file every 10 s; over a minute without it = stopped.
function serviceStopped(d) {
  return !d || d.service_seen_ago === null || d.service_seen_ago === undefined || d.service_seen_ago > 60
}

function parseDay(iso) {
  var p = String(iso || "").split("-")
  return new Date(Number(p[0]), Number(p[1]) - 1, Number(p[2]))
}

// "today", "tomorrow", "yesterday" or "Fri 30 Oct".
function dayLabel(it, tr) {
  if (it.day_offset === 0) return tr.t("day.today")
  if (it.day_offset === 1) return tr.t("day.tomorrow")
  if (it.day_offset === -1) return tr.t("day.yesterday")
  return parseDay(it.day).toLocaleDateString(Qt.locale(tr.locale), "ddd d MMM")
}

function timeLine(it, withDay, tr) {
  var parts = []
  if (withDay) parts.push(dayLabel(it, tr))
  if (it.time) parts.push(it.time)
  return parts.join(" · ")
}

// The small line under a title: tags, repeat and the start of the note.
function details(it, tr) {
  var parts = []
  if (it.repeat) parts.push(glyph.repeat + " " + tr.t("repeat." + it.repeat))
  for (var i = 0; i < (it.tags || []).length; i++) parts.push("#" + it.tags[i])
  if (it.note) parts.push(glyph.note + " " + String(it.note).split("\n")[0])
  return parts.join("  ")
}

// The text that, run through the quick entry, gives this task back (for editing).
function quickText(it) {
  var parts = [it.title]
  for (var i = 0; i < (it.tags || []).length; i++) parts.push("#" + it.tags[i])
  if (it.high) parts.push("!")
  parts.push(it.day)
  if (it.time) parts.push(it.time)
  if (it.repeat) parts.push(it.repeat)
  return parts.join(" ")
}

function tip(d, tr) {
  if (!d) return tr.t("title")
  if (d.next) return tr.t("title") + " · " + d.next.time + " " + d.next.title
  return tr.t("title") + " · " + summary(d, tr)
}

// "~/.config/..." instead of the full path.
function short(path, home) {
  path = String(path || "")
  return home && path.indexOf(home + "/") === 0 ? "~" + path.slice(home.length) : path
}
