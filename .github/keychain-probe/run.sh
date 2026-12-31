#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "$0")"
mkdir -p shots built
for n in 1 2 3; do
  PROBE_BUILD=$n cargo build -q && cp target/debug/keychain-probe built/p$n && codesign -dv built/p$n 2>&1 | grep -i -e cdhash -e flags -e Signature
  touch src/main.rs
done
codesign -d -vvv built/p1 2>&1 | grep CDHash; codesign -d -vvv built/p2 2>&1 | grep CDHash; codesign -d -vvv built/p3 2>&1 | grep CDHash
security create-keychain -p probe probe.keychain
security unlock-keychain -p probe probe.keychain
security set-keychain-settings probe.keychain
security list-keychains -d user -s probe.keychain
security default-keychain -d user -s probe.keychain
sw_vers
ask() {
  local label=$1 button=$2; shift 2
  "$@" > out.txt 2>&1 &
  local pid=$! asked=0 tries=0
  while kill -0 $pid 2>/dev/null; do
    said="$(osascript answer.applescript probe "$button" 2>&1)"
    if [ "$said" != none ]; then
      asked=$((asked + 1)); echo "  dialog $asked: $said"
      screencapture -x "shots/$label-$asked.png"
    fi
    tries=$((tries + 1)); [ $tries -gt 30 ] && { screencapture -x "shots/$label-stuck.png"; echo stuck; kill $pid; break; }
    sleep 2
  done
  echo "== $label ($button): asked $asked times"; cat out.txt
}
ask 1-write-by-build1 "Always Allow" built/p1 write pc vault
ask 2-build1-reads "Always Allow" built/p1 read pc vault
ask 3-build2-always "Always Allow" built/p2 read pc vault
ask 4-build2-second-process "Always Allow" built/p2 read pc vault
ask 5-build3-allow "Allow" built/p3 read pc vault
ask 6-build3-second-process "Allow" built/p3 read pc vault
ask 7-build1-after-always "Always Allow" built/p1 read pc
security dump-keychain -a probe.keychain | head -150
