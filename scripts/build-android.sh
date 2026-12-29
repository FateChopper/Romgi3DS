#!/usr/bin/env bash
# Build the arm64 preview with a local development certificate.
# For an x86_64 Android emulator use: bash scripts/build-android.sh x86_64
# Requires a JDK, zip, Android SDK 36, Build Tools 36.0.0 and NDK r28c.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK directory}"
ndk="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/28.2.13676358}"
tools="$ANDROID_HOME/build-tools/36.0.0"
platform="$ANDROID_HOME/platforms/android-36/android.jar"
case "$(uname -s)" in
  Linux) host=linux-x86_64 ;;
  Darwin) host=darwin-x86_64 ;;
  *) echo "Use a Linux or macOS build host" >&2; exit 1 ;;
esac
bin="$ndk/toolchains/llvm/prebuilt/$host/bin"
case "${1:-arm64}" in
  arm64) arch=arm64; abi=arm64-v8a; target=aarch64-linux-android ;;
  x86_64) arch=x86_64; abi=x86_64; target=x86_64-linux-android ;;
  *) echo "Usage: bash scripts/build-android.sh [arm64|x86_64]" >&2; exit 1 ;;
esac
triplet="${target//-/_}"
clang="$bin/${target}30-clang"
export "CC_$triplet=$clang"
export "CXX_$triplet=$clang++"
export "AR_$triplet=$bin/llvm-ar"
export "CARGO_TARGET_$(echo "$triplet" | tr '[:lower:]' '[:upper:]')_LINKER=$clang"
for path in "$clang" "$tools"/{aapt2,zipalign,apksigner,d8} "$platform"; do
  [[ -f "$path" ]] || { echo "Missing $path" >&2; exit 1; }
done

keystore="${ANDROID_USER_HOME:-$HOME/.android}/romgi-debug.keystore"
if [[ "${ROMGI_SIGNED_BETA:-0}" == 1 ]]; then
  [[ "$arch" == arm64 && -s "$keystore" ]] || { echo "A signed beta requires the original ARM64 signing environment." >&2; exit 1; }
  expected=$(sed -n 's/^ *\[\[ "\$signer" == \([a-f0-9]\{64\}\) \]\]$/\1/p' .github/workflows/release.yml)
  actual=$(keytool -exportcert -alias androiddebugkey -keystore "$keystore" -storepass android | openssl dgst -sha256 -r | cut -d' ' -f1)
  [[ -n "$expected" && "$actual" == "$expected" ]] || { echo "Incorrect beta signing certificate." >&2; exit 1; }
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
features=()
if [[ "${ROMGI_DEVICE_SMOKE:-0}" == 1 ]]; then
  [[ "$arch" == x86_64 ]] || { echo "Use a fresh x86_64 emulator for smoke tests"; exit 1; }
  features+=(--features device-smoke)
fi
cargo build --locked --release --lib --target "$target" "${features[@]}"
out="$(cd "$CARGO_TARGET_DIR" && pwd)/android"
mkdir -p "$out"
stage=$(mktemp -d "$out/build.XXXXXX")
trap 'rm -rf "$stage"' EXIT
lib="lib/$abi/libromgi.so"
mkdir -p "$stage/$(dirname "$lib")"
"$bin/llvm-strip" --strip-unneeded "$CARGO_TARGET_DIR/$target/release/libromgi.so" -o "$stage/$lib"

# Fail before distributing an APK that cannot be loaded by NativeActivity.
"$bin/llvm-readelf" --dyn-syms -W "$stage/$lib" | grep -E 'GLOBAL +DEFAULT +[0-9]+ +ANativeActivity_onCreate$'
for callback in attach detach gesture; do
  "$bin/llvm-readelf" --dyn-syms -W "$stage/$lib" | grep -E "GLOBAL +DEFAULT +[0-9]+ +Java_dev_fatechopper_romgi_PanelPresentation_${callback}$"
done
"$bin/llvm-readelf" -lW "$stage/$lib" | awk '
  $1 == "LOAD" { seen++; if ($NF !~ /^0x(4000|8000|10000)$/) bad++ }
  END { if (!seen || bad) { print "ELF segments must support 16 KiB pages"; exit 1 } }'

# Package the NativeActivity and Presentation bridges, including nested classes.
sources=(android/*.java)
if [[ "${ROMGI_DEVICE_SMOKE:-0}" == 1 ]]; then
  sources+=(tests/ReleaseFeedTest.java)
fi
java -m jdk.compiler/com.sun.tools.javac.Main -source 11 -target 11 -Xlint:-options -proc:none \
  -classpath "$platform" -d "$stage" "${sources[@]}"
"$tools/d8" --min-api 30 --lib "$platform" --output "$stage" \
  "$stage"/dev/fatechopper/romgi/*.class
"$tools/aapt2" compile --dir res -o "$stage/res.zip"
# Every CI development build, including main and pull requests, must
# install separately from the signed app. The emulator uses this same ID.
manifest=AndroidManifest.xml
if [[ "${GITHUB_ACTIONS:-}" == true && "${ROMGI_SIGNED_BETA:-0}" != 1 ]]; then
  # Match the Settings footer, which drops a final zero patch number.
  version=$(sed -n 's/.*android:versionName="\([^"]*\)".*/\1/p' AndroidManifest.xml)
  code=$(sed -n 's/.*android:versionCode="\([^"]*\)".*/\1/p' AndroidManifest.xml)
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$code" =~ ^[1-9][0-9]*$ ]] ||
    { echo "Invalid Android preview version" >&2; exit 1; }
  grep -Fxq "version = \"$version\"" Cargo.toml ||
    { echo "Cargo and Android versions differ" >&2; exit 1; }
  preview_name="Beta ${version%.0}"
  manifest="$stage/AndroidManifest.xml"
  sed -e 's/package="dev.fatechopper.romgi"/package="dev.fatechopper.romgi.preview"/' \
      -e 's/android:name="\.Companion"/android:name="dev.fatechopper.romgi.Companion"/' \
      -e 's/android:taskAffinity="dev.fatechopper.romgi.lower"/android:taskAffinity="dev.fatechopper.romgi.preview.lower"/' \
      -e "s/android:versionName=\"[0-9.]*\"/android:versionName=\"$preview_name\"/" \
      -e 's/android:label="Romgi3Ds"/android:label="Romgi3Ds Test"/' AndroidManifest.xml > "$manifest"
fi
"$tools/aapt2" link -I "$platform" --manifest "$manifest" -o "$stage/base.apk" "$stage/res.zip"
# Check the actual package independently of manifest selection.
if [[ "${GITHUB_ACTIONS:-}" == true && "${ROMGI_SIGNED_BETA:-0}" != 1 ]]; then
  metadata=$("$tools/aapt2" dump badging "$stage/base.apk")
  grep -F "package: name='dev.fatechopper.romgi.preview' versionCode='$code' versionName='$preview_name'" <<< "$metadata"
  grep -Fx "application-label:'Romgi3Ds Test'" <<< "$metadata"
  grep -F "launchable-activity: name='android.app.NativeActivity'" <<< "$metadata"
fi
(cd "$stage" && zip -q -0 base.apk "$lib" classes.dex)
"$tools/zipalign" -P 16 4 "$stage/base.apk" "$stage/aligned.apk"

# Keep the development key outside the checkout. Never use this for a store release.
if [[ ! -f "$keystore" ]]; then
  [[ "${ROMGI_SIGNED_BETA:-0}" != 1 ]] || exit 1
  (
    umask 077
    mkdir -p "$(dirname "$keystore")"
    keytool -genkeypair -keystore "$keystore" -storepass android -keypass android \
      -alias androiddebugkey -keyalg RSA -keysize 3072 -validity 10000 \
      -dname "CN=Romgi Development,O=Android,C=US"
  )
fi
apk="$stage/Romgi3Ds-$arch.apk"
"$tools/apksigner" sign --ks "$keystore" --ks-key-alias androiddebugkey \
  --ks-pass pass:android --key-pass pass:android --v4-signing-enabled false \
  --out "$apk" "$stage/aligned.apk"
"$tools/zipalign" -c -P 16 4 "$apk"
"$tools/apksigner" verify --verbose "$apk"
mv "$apk" "$out/Romgi3Ds-$arch.apk"
echo "Verified $out/Romgi3Ds-$arch.apk"
