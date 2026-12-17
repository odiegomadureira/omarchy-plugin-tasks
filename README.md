# Tasks

A to-do list in the Omarchy bar: overdue, today and upcoming tasks, quick entry, snooze, repeating tasks and reminders on time.

![Tasks](preview.png)

## Features

- Clipboard icon in the bar, red when something is overdue or a time has passed; hover shows the next task
- Quick entry: `Call João tomorrow at 3pm #work !` becomes a task for tomorrow 15:00, tagged `work`, high priority
- **Snooze** (1 hour, tomorrow, Monday), **edit in place**, delete, and a smooth slide when you check a task
- **Repeating tasks**: daily, weekdays, weekly, monthly (checking one creates the next)
- **Tags** with a filter, **high priority** flag, and a one-line **note** per task
- **Stale tasks** (overdue for over 7 days) are collapsed, with buttons to move them all to today or archive them
- Recently done tasks stay one click away
- **Reminders on time** through a systemd user service: a critical notification with *Snooze 10 min* and *Done* buttons, repeated up to 3 times, 10 minutes apart, until you check the task. If the laptop was asleep, the reminder comes on wake
- The list is copied once a day to `~/.local/state/tasks/backups` (last 14 kept)

## Requirements

- [Omarchy](https://omarchy.org) 4.6 (tested on 4.6.1)
- Rust (`omarchy pkg add rust`)

## Install

```bash
omarchy plugin add https://github.com/odiegomadureira/omarchy-plugin-tasks.git --enable
~/.config/omarchy/plugins/odiegomadureira.tasks/install.sh
```

The second command builds `tasks`, the small Rust helper this plugin talks to, puts it in `~/.local/bin` and starts the reminder service (`tasks.service`). No sudo.

## Usage

Click the icon, write in the field and press `Enter`. Day, time, repeat, `#tags` and `!` are read at the end of the text, in any order:

| You type | You get |
|---|---|
| `Call João tomorrow at 3pm` | "Call João", tomorrow, 15:00 |
| `Meeting friday 10h` | "Meeting", next Friday, 10:00 |
| `Pay rent on 20/11` | "Pay rent", 20 Nov, no time |
| `Check backups monday 9h weekly #ops !` | repeats every week, tag `ops`, high priority |
| `Buy bread` | "Buy bread", today |

A weekday is always the next one, never today. "Party of Sunday" stays a title. Times accept `15:30`, `15h30`, `3pm`. English and Portuguese words both work.

In the panel: `↑↓` select, `Enter` check, `E` edit, `S` snooze 1 hour, `T` tomorrow, `M` next Monday, `Del` delete, `Ctrl+E` open the list file, `Esc` cancel or close. Click a tag to filter.

Shortcut for the panel: `omarchy-shell odiegomadureira.tasks toggle`.

## Command line

```sh
tasks add Call João tomorrow at 3pm '#work' '!'
tasks add Meeting --day friday --at 10:00 --note "Room 2"
tasks list [--tag work] [--archived]
tasks done 3          # also: undo 3 · toggle 3 · rm 3 (several ids allowed)
tasks edit 1 --at 16:00        # --title · --no-time · --day · --repeat weekly|--no-repeat · --note · --tags a,b · --high|--normal
tasks snooze 3 [1h|30m|tomorrow|monday]
tasks reschedule-overdue --to today [--stale]
tasks archive-stale --days 7
tasks log --days 7    # what was done recently
tasks test            # sample notification
```

## Files

- List: `~/.config/tasks/tasks.json`. Done tasks are dropped after 30 days, archived ones after 90. A list with errors is never overwritten; the panel shows the error.
- The command, the service and the panel write under a lock (`~/.config/tasks/.lock`), so they never overwrite each other.
- Service heartbeat: `~/.local/state/tasks/service-alive`.
- A list from the older Portuguese-only `tarefas` (`~/.config/tarefas/tarefas.json`) is imported on first use and left untouched.

## Remove

```bash
~/.config/omarchy/plugins/odiegomadureira.tasks/install.sh uninstall
omarchy plugin remove odiegomadureira.tasks
```

## Languages

English and Brazilian Portuguese, following the Omarchy display language. The reminder service follows `LANG`. To add one, copy `i18n/en.json` to `i18n/<code>.json` and open a pull request.

## License

[MIT](LICENSE)
