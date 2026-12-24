#!/usr/bin/env bash
set -euo pipefail
image=$1
stay=20
work="$(cd "$(mktemp -d)" && pwd -P)"
hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$work/mounted" "$image"
ditto "$work/mounted/dotori.app" "$work/dotori.app"
hdiutil detach -force "$work/mounted"
codesign --verify --deep --strict "$work/dotori.app"
program="$work/dotori.app/Contents/MacOS/dotori"
export DOTORI_TEST_WITHOUT_KEYCHAIN=1

running() {
  pgrep -f "^$program( --tray)?\$" > /dev/null
}

stop() {
  pkill -f "$work/dotori.app" || true
  sleep 3
  pkill -9 -f "$work/dotori.app" || true
}

judge() {
  local name=$1
  sleep "$stay"
  echo "--- $name: what it printed"
  cat "$work/$name.log" 2> /dev/null || true
  echo "--- $name: its processes"
  ps -axo pid,ppid,command | grep -F "$work/dotori.app" | grep -v grep || true
  for pid in $(pgrep -f "$work/dotori.app"); do
    echo "$pid $(lsappinfo info -only ApplicationType "$(lsappinfo find "pid=$pid")" || true)"
  done
  if ! running; then
    echo "::error::dotori started $name and was gone $stay seconds later"
    stop
    exit 1
  fi
  stop
}

export DOTORI_HOME="$work/home-tray"
"$program" --tray > /dev/null 2> "$work/at-login.log" &
judge at-login

export DOTORI_HOME="$work/home-program"
"$program" > /dev/null 2> "$work/by-its-program.log" &
judge by-its-program

open -n --env "DOTORI_HOME=$work/home-opened" --env DOTORI_TEST_WITHOUT_KEYCHAIN=1 \
  --stderr "$work/as-an-app.log" "$work/dotori.app"
judge as-an-app
