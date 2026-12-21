#!/usr/bin/env bash
# Drives the real dotori windows on a virtual screen with the end-to-end test's fake model.
#   demo.sh start <home>                    build, then start Xvfb, a window manager, the fake model and dotori with its tray
#   demo.sh talk <home> [message ...]       type messages into the chat window (the demo conversation by default)
#   demo.sh shot <home> <out.png> [look] [frames]   open the chat window and save it; frames > 1 saves out-1.png, out-2.png, ...
#   demo.sh settings <home> <out.png> [look]       open the settings window and save it
#   [look] is light, dark, a theme such as forest, or both as forest-dark
#   demo.sh ask <home> <what dotori asks>   stand in for the browser and ask the owner; run it before shot
#   demo.sh stop <home>                     stop what start started
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
display="${DEMO_DISPLAY:-97}"
target="${CARGO_TARGET_DIR:-$repo/target}"
dotori="$target/debug/dotori"
model="$target/debug/examples/demo_model"
screen="$target/debug/examples/demo_screen"
agent="$target/debug/examples/demo_agent"
offline="http://127.0.0.1:9"

usage() { sed -n '2,9p' "$0" >&2; exit 2; }
[ $# -ge 2 ] || usage
command="$1"
home="$(mkdir -p "$2" && cd "$2" && pwd)"
pids="$home/demo.pids"

background() {
  local log="$1"; shift
  setsid "$@" >"$log" 2>&1 </dev/null &
  echo $! >>"$pids"
}

open_window() {
  local which="$1" title="$2" look="$3"
  pkill -f "$dotori $which" 2>/dev/null || true
  background "$home/$which.log" \
    env DISPLAY=":$display" DOTORI_HOME="$home" DOTORI_THEME="$look" LANG=C.UTF-8 "$dotori" "$which"
  window=""
  for _ in $(seq 100); do
    window="$(DISPLAY=":$display" xdotool search --name "$title" 2>/dev/null | head -1 || true)"
    [ -n "$window" ] && break
    sleep 0.1
  done
  [ -n "$window" ] || { echo "no $which window; see $home/$which.log" >&2; exit 1; }
  sleep 2
}

daemon_door() {
  python3 -I -c 'import sqlite3, sys
try:
    sys.exit(0 if sqlite3.connect(sys.argv[1]).execute("SELECT 1 FROM doors WHERE name = ?", ("daemon",)).fetchone() else 1)
except sqlite3.Error:
    sys.exit(1)' "$home/pc.sqlite3"
}

case "$command" in
start)
  (cd "$repo" && mise exec -- cargo build --quiet -p dotori --bin dotori --example demo_model --example demo_screen --example demo_agent)
  if ! pgrep -f "Xvfb :$display( |$)" >/dev/null; then
    rm -f "/tmp/.X11-unix/X$display" "/tmp/.X$display-lock"
    background "$home/xvfb.log" Xvfb ":$display" -screen 0 1280x900x24
    sleep 2
    background "$home/openbox.log" env DISPLAY=":$display" openbox
  fi
  rm -f "$home/model.port"
  background "$home/model.log" "$model" "$home/model.port"
  for _ in $(seq 50); do [ -s "$home/model.port" ] && break; sleep 0.1; done
  [ -s "$home/model.port" ] || { echo "the fake model did not start; see $home/model.log" >&2; exit 1; }
  port="$(cat "$home/model.port")"
  mkdir -p "$home/data"
  python3 -I - "$home/data/settings.sqlite3" "$port" "$agent" <<'EOF'
import json, sqlite3, sys
store = sqlite3.connect(sys.argv[1])
store.executescript(
    "CREATE TABLE IF NOT EXISTS parts (name TEXT PRIMARY KEY, value TEXT NOT NULL);"
    "CREATE TABLE IF NOT EXISTS part_times (name TEXT PRIMARY KEY, changed_ms INTEGER NOT NULL);"
    "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);"
    "PRAGMA user_version = 1;"
)
model = {"provider": "openai-compatible", "base_url": f"http://127.0.0.1:{sys.argv[2]}/v1", "model": "fake"}
agent = {"providers": [{"id": "0192f0c8-0000-7000-8000-00000000d0e0", "label": "Demo agent", "kind": "claude-code", "command": sys.argv[3]}]}
for name, value in [("model", model), ("browser", {"path": "no-browser-in-demo"}), ("sub_sessions", agent)]:
    store.execute("INSERT OR REPLACE INTO parts (name, value) VALUES (?, ?)", (name, json.dumps(value)))
store.execute("INSERT INTO meta (key, value) VALUES ('changes', 1) ON CONFLICT (key) DO UPDATE SET value = value + 1")
store.commit()
EOF
  [ -f "$home/pc.sqlite3" ] && python3 -I -c 'import sqlite3, sys
store = sqlite3.connect(sys.argv[1])
store.execute("DELETE FROM doors WHERE name = ?", ("daemon",))
store.commit()' "$home/pc.sqlite3" 2>/dev/null
  background "$home/dotori.log" \
    env -u WAYLAND_DISPLAY DISPLAY=":$display" HOME="$home" DOTORI_HOME="$home" \
    HTTPS_PROXY="$offline" HTTP_PROXY="$offline" ALL_PROXY="$offline" NO_PROXY=127.0.0.1,localhost \
    "$dotori" --tray
  for _ in $(seq 100); do daemon_door && break; sleep 0.1; done
  daemon_door || { echo "dotori did not start; see $home/dotori.log" >&2; exit 1; }
  echo "ready: $home"
  ;;
talk)
  shift 2
  if [ $# -eq 0 ]; then
    set -- "내일 오전 10시 30분에 치과 예약 있어. 아침 8시에 알려 줘" "이번 주 일정 정리해 줘" "다운로드 폴더의 영수증 PDF를 문서/영수증으로 옮겨 줘"
  fi
  open_window window '^Dotori$' light
  DISPLAY=":$display" xdotool windowactivate --sync "$window"
  for message in "$@"; do
    LC_ALL=C.UTF-8 DISPLAY=":$display" xdotool type --delay 60 "$message"
    DISPLAY=":$display" xdotool key Return
    echo "said: $message"
    sleep 6
  done
  ;;
shot|settings)
  [ $# -ge 3 ] || usage
  out="$3"; look="${4:-light}"; frames="${5:-1}"
  if [ "$command" = shot ]; then
    open_window window '^Dotori$' "$look"
  else
    open_window settings '^Dotori .' "$look"
  fi
  if [ "$frames" -le 1 ]; then
    DISPLAY=":$display" import -window "$window" -frame "$out"
  else
    for n in $(seq "$frames"); do
      DISPLAY=":$display" import -window "$window" -frame "${out%.png}-$n.png"
      sleep 0.05
    done
  fi
  echo "saved: $out"
  ;;
ask)
  [ $# -ge 3 ] || usage
  pkill -f "$screen" 2>/dev/null || true
  background "$home/screen.log" "$screen" "$home" "$3"
  sleep 0.5
  echo "asking: $3"
  ;;
stop)
  pkill -f "$dotori window" 2>/dev/null || true
  pkill -f "$dotori settings" 2>/dev/null || true
  if [ -f "$pids" ]; then
    while read -r pid; do kill "$pid" 2>/dev/null || true; done <"$pids"
    rm -f "$pids"
  fi
  ;;
*)
  usage
  ;;
esac
