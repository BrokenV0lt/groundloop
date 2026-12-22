#!/bin/bash
# Puts the included plugins into installer/Plugins. Everything is the makers' own unmodified build, checked against a known hash.
set -euo pipefail
cd "$(dirname "$0")/.."; T=$(mktemp -d); trap 'rm -rf "$T"' EXIT; P=installer/Plugins; rm -rf "$P"; mkdir -p "$P/Surge XT" "$P/Dexed" "$P/Airwindows"
get() { curl -fsSL --retry 3 -o "$T/$1" "$2"; echo "$3  $T/$1" | sha256sum -c -; }
get surge.zip https://github.com/surge-synthesizer/releases-xt/releases/download/1.3.4/surge-xt-win64-1.3.4-pluginsonly.zip 564e162c560af07ad4ed47fe1bfcd827cf97a575de30d06c48249aad2e7c35e6
get dexed.zip https://github.com/asb2m10/dexed/releases/download/v1.0.1/dexed-1.0.1-win.zip 1f118445f2c5c411636bb41ddf8b456db09af74cd38f9ede8a93a01020505f05
echo "5d485c4856c8358390d6a23042b87322adae21e146dcebfead0c5ed62d5984be  third_party/airwindows-consolidated-5f121f3-windows.zip" | sha256sum -c -
unzip -q "$T/surge.zip" -d "$T/surge"; unzip -q "$T/dexed.zip" -d "$T/dexed"; unzip -q third_party/airwindows-consolidated-5f121f3-windows.zip -d "$T/aw"
# Surge XT's factory sounds must come from exactly the same version as the plugin.
git -c advice.detachedHead=false clone -q --depth 1 --filter=blob:none --sparse --branch release_xt_1.3.4 https://github.com/surge-synthesizer/surge "$T/src"
[ "$(git -C "$T/src" rev-parse HEAD)" = f7b97c682ade0b87da85ca5968b63d5c7c98e68d ] || { echo "Surge's source isn't the expected commit"; exit 1; }
git -C "$T/src" sparse-checkout set resources/data; cp -r "$T/src/resources/data" "$P/Surge XT/SurgeXTData"; rm -rf "$P/Surge XT/SurgeXTData/"{patches,wavetables}_3rdparty; cp "$T/src/LICENSE" "$P/Surge XT/LICENSE.txt"
for n in "Surge XT" "Surge XT Effects"; do cp "$(find "$T/surge" -type f -path "*$n.vst3/Contents/x86_64-win/$n.vst3")" "$P/Surge XT/"; done
cp "$T/dexed/Dexed.vst3/Contents/x86_64-win/Dexed.vst3" "$P/Dexed/"; cp "$T/dexed/LICENSE" "$P/Dexed/LICENSE.txt"
cp "$T/aw/Airwindows Consolidated.vst3/Contents/x86_64-win/Airwindows Consolidated.vst3" "$P/Airwindows/"; cp "$T/aw/LICENSE.gpl3" "$P/Airwindows/LICENSE.txt"; cp third_party/airwindows-wrapper-LICENSE.txt "$P/Airwindows/LICENSE wrapper MIT.txt"
cp "installer/Where to get the source.txt" "$P/"; du -sh "$P"
