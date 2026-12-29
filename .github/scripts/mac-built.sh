#!/usr/bin/env bash
set -euo pipefail
program=$1
said="$(vtool -show-build "$program")"
echo "$said"
xcodebuild -version
oldest="$(sed -n '/LSMinimumSystemVersion/{n;s/.*<string>\(.*\)<\/string>.*/\1/p;}' .github/assets/Info.plist)"
built="$(awk '$1 == "minos" { print $2 }' <<< "$said")"
if [ "$built" != "$oldest" ]; then
  echo "::error::the program needs macOS $built, but Info.plist promises $oldest"
  exit 1
fi
