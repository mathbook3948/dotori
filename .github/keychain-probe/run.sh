#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "$0")"
mkdir -p shots
security create-keychain -p probe probe.keychain
security unlock-keychain -p probe probe.keychain
security set-keychain-settings probe.keychain
security list-keychains -d user -s probe.keychain
security default-keychain -d user -s probe.keychain
export DOTORI_HOME="$PWD/home" DOTORI_TEST_WITHOUT_TRAY=1 DOTORI_PEER_PORT=48123
export HTTPS_PROXY=http://127.0.0.1:9 HTTP_PROXY=http://127.0.0.1:9 NO_PROXY=127.0.0.1
new_build() { cp "built/$1" running; codesign --force --sign - --identifier "probe-$2" running 2>/dev/null; }
ask() {
  local label=$1 button=$2 asked=0 mcp=0
  ./running > out.txt 2>&1 &
  local pid=$!
  for _ in $(seq 1 45); do
    said="$(osascript answer.applescript probe "$button" 2>&1)"
    if [ "$said" != none ]; then
      asked=$((asked + 1)); echo "  dialog $asked: ${said%%/ To allow*}"
      screencapture -x "shots/$label-$asked.png"; mcp=0
    elif pgrep -f "running mcp" > /dev/null; then
      mcp=$((mcp + 1)); [ $mcp -gt 6 ] && break
    fi
    sleep 1.5
  done
  echo "== $label ($button): asked $asked times, looks since the MCP server ran: $mcp"
  grep -v "^$" out.txt | grep -i -e vault -e key -e notes -e error | head -5
  kill $pid; wait $pid 2>/dev/null; pkill -f "running mcp"; sleep 1
}
pip3 install --break-system-packages -q pynacl 2>&1 | tail -1
new_build old 0
python3 home.py "$DOTORI_HOME" "$PWD/running" "$1" || exit 1
ask 0-old-first-start "Always Allow"
new_build old 1; ask 1-old-updated-to-old "Always Allow"
new_build old 2; ask 2-old-updated-to-old "Allow"
new_build new 3; ask 3-old-updated-to-new "Always Allow"
ask 4-new-started-again "Always Allow"
new_build new 5; ask 5-new-updated-to-new "Always Allow"
new_build new 6; ask 6-new-updated-to-new "Allow"
sqlite3 "$DOTORI_HOME/data/vault.sqlite3" "select name from checks"
