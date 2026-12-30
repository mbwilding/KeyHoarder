#!/usr/bin/env bash
set -euo pipefail

out="${CARGO_TARGET_DIR:-target}/android/package"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tool="$work/bundletool.jar"
curl -fsSL --retry 3 https://github.com/google/bundletool/releases/download/1.18.3/bundletool-all-1.18.3.jar -o "$tool"
echo "a099cfa1543f55593bc2ed16a70a7c67fe54b1747bb7301f37fdfd6d91028e29  $tool" | sha256sum --check

"$ANDROID_HOME/build-tools/36.0.0/aapt2" convert --output-format proto \
    -o "$work/proto.apk" "$out/keyhoarder-android-universal.apk"
unzip -q "$work/proto.apk" -x 'META-INF/*' -d "$work/base"
(
    cd "$work/base"
    mkdir manifest dex
    mv AndroidManifest.xml manifest/
    mv classes*.dex dex/
    zip -q -0 -r ../base.zip .
)
bundle="$out/keyhoarder-android.aab"
java -jar "$tool" build-bundle --modules="$work/base.zip" --output="$bundle" --overwrite
java -jar "$tool" validate --bundle="$bundle"
