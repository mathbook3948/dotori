#!/usr/bin/env bash
set -euo pipefail
tag=$1
built=${2:-target/release}
mkdir image
app="image/dotori.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources"
cp "$built/dotori" "$app/MacOS/"
cp -R carried/* "$app/Resources/"
mkdir dotori.iconset
for side in 16 32 128 256 512; do
  "$built/dotori" icon "$side" "dotori.iconset/icon_${side}x${side}.png"
  "$built/dotori" icon "$((side * 2))" "dotori.iconset/icon_${side}x${side}@2x.png"
done
iconutil --convert icns --output "$app/Resources/dotori.icns" dotori.iconset
sed "s/{version}/${tag#v}/g" .github/assets/Info.plist > "$app/Info.plist"
plutil -lint "$app/Info.plist"
mkdir -p "$app/Resources/en.lproj" "$app/Resources/ko.lproj"
cp .github/assets/InfoPlist.en.strings "$app/Resources/en.lproj/InfoPlist.strings"
cp .github/assets/InfoPlist.ko.strings "$app/Resources/ko.lproj/InfoPlist.strings"
plutil -lint "$app/Resources/en.lproj/InfoPlist.strings" "$app/Resources/ko.lproj/InfoPlist.strings"
codesign --force --sign - image/dotori.app
ln -s /Applications image/Applications
hdiutil create -volname dotori -srcfolder image -fs HFS+ -format UDZO \
  "dotori-$tag-macos-arm64.dmg"
