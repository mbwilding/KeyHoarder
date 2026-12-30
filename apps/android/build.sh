#!/usr/bin/env bash
set -euo pipefail

version=${1:?Expected the release version}
code=${GITHUB_RUN_NUMBER:-1}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$code" =~ ^[1-9][0-9]*$ ]]
target=${CARGO_TARGET_DIR:-target}
out="$target/android/package"
tools="$ANDROID_HOME/build-tools/36.0.0"
mkdir -p "$out"
sed -E "s/android:versionCode=\"[0-9]+\"/android:versionCode=\"$code\"/; s/android:versionName=\"[^\"]+\"/android:versionName=\"$version\"/" \
    apps/android/AndroidManifest.xml > "$out/AndroidManifest.xml"

export CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=8
rune android build --manifest-path apps/android/Cargo.toml \
    --android-manifest "$out/AndroidManifest.xml" --compile-sdk 36 \
    --release --strip symbols --compress-native-libs --abi arm64-v8a,armeabi-v7a,x86_64,x86 \
    --target-dir "$target" --out-dir "$out"

apk="$out/keyhoarder-android-universal.apk"
"$tools/apksigner" verify "$apk"
"$tools/zipalign" -c -P 16 4 "$apk"
badging=$("$tools/aapt2" dump badging "$apk")
grep -F "package: name='com.keyhoarder.configurator' versionCode='$code' versionName='$version'" <<< "$badging"
if grep -q '^application-debuggable' <<< "$badging"; then
    echo "Refusing to package a debuggable APK" >&2
    exit 1
fi
for feature in usb.host bluetooth bluetooth_le; do
    grep -F "uses-feature-not-required: name='android.hardware.$feature'" <<< "$badging"
done
for abi in arm64-v8a armeabi-v7a x86_64 x86; do
    unzip -tq "$apk" "lib/$abi/libkeyhoarder_android.so"
done
