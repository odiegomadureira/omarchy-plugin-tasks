#!/bin/bash
# Builds the `tasks` helper, installs it in ~/.local/bin and starts the reminder
# service (systemd, user). No sudo. Run it from the plugin folder.
set -euo pipefail
cd "$(dirname "$0")"

BIN="$HOME/.local/bin"
UNITS="$HOME/.config/systemd/user"

case "${1:-install}" in
  install)
    command -v cargo >/dev/null || { echo "Rust is needed: omarchy pkg add rust" >&2; exit 1; }
    (cd agent && cargo build --release)
    install -Dm0755 agent/target/release/tasks "$BIN/tasks"
    install -Dm0644 systemd/tasks.service "$UNITS/tasks.service"
    systemctl --user daemon-reload
    systemctl --user enable tasks.service
    # Starts it, or restarts it with the new binary if it was already running.
    systemctl --user restart tasks.service
    echo
    echo "Installed. Put the icon on the bar: omarchy bar put odiegomadureira.tasks --section left"
    echo "A list from the older Portuguese-only 'tarefas' is imported on first use."
    ;;
  uninstall)
    systemctl --user disable --now tasks.service 2>/dev/null || true
    rm -f "$BIN/tasks" "$UNITS/tasks.service"
    systemctl --user daemon-reload
    echo "Removed. Your list (~/.config/tasks) was kept."
    ;;
  *) echo "usage: $0 [install|uninstall]" >&2; exit 2 ;;
esac
