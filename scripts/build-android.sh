#!/usr/bin/env bash
# Local development builds always use the isolated preview application ID.
# ROMGI_SIGNED_BETA=1 requires ROMGI_KEYSTORE and ROMGI_PASSWORD_FILE.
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

case "$arch:${ROMGI_SIGNED_BETA:-0}:${GITHUB_ACTIONS:-false}" in
  arm64:1:*) mode=release ;;
  arm64:0:true) mode=unsigned ;;
  *:0:*) mode=test ;;
  *) echo "Use ROMGI_SIGNED_BETA=1 only for ARM64 releases" >&2; exit 1 ;;
esac
if [[ "$mode" == release ]]; then
  : "${ROMGI_KEYSTORE:?Set ROMGI_KEYSTORE to the release PKCS12 file}"
  : "${ROMGI_PASSWORD_FILE:?Set ROMGI_PASSWORD_FILE to the release password file}"
  [[ -f "$ROMGI_KEYSTORE" && -s "$ROMGI_KEYSTORE" && -f "$ROMGI_PASSWORD_FILE" && -s "$ROMGI_PASSWORD_FILE" ]] ||
    { echo "Missing release signing input" >&2; exit 1; }
  expected=$(sed -n 's/^ *\[\[ "\$signer" == \([a-f0-9]\{64\}\) \]\]$/\1/p' .github/workflows/release.yml)
  [[ "$expected" =~ ^[a-f0-9]{64}$ && ! "$expected" =~ ^0+$ ]] ||
    { echo "Missing release certificate pin" >&2; exit 1; }
  actual=$(keytool -exportcert -alias romgi3ds -storetype PKCS12 -keystore "$ROMGI_KEYSTORE" \
    -storepass:file "$ROMGI_PASSWORD_FILE" | openssl dgst -sha256 -r | cut -d' ' -f1)
  [[ "$actual" == "$expected" ]] || { echo "Incorrect release signing certificate" >&2; exit 1; }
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
# Keep the Java class names and JNI exports independent of the installed app ID.
version=$(sed -n 's/.*android:versionName="\([^"]*\)".*/\1/p' AndroidManifest.xml)
code=$(sed -n 's/.*android:versionCode="\([0-9]*\)".*/\1/p' AndroidManifest.xml)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$code" =~ ^[1-9][0-9]*$ ]] ||
  { echo "Invalid Android version" >&2; exit 1; }
grep -Fxq "version = \"$version\"" Cargo.toml ||
  { echo "Cargo and Android versions differ" >&2; exit 1; }
manifest=AndroidManifest.xml
pkg=dev.fatechopper.romgi3ds
label=Romgi3Ds
if [[ "$mode" == test ]]; then
  version="Beta ${version%.0}"
  pkg=dev.fatechopper.romgi3ds.preview
  label="Romgi3Ds Test"
  manifest="$stage/AndroidManifest.xml"
  sed -e 's/package="dev\.fatechopper\.romgi3ds"/package="dev.fatechopper.romgi3ds.preview"/' \
      -e 's/android:taskAffinity="dev\.fatechopper\.romgi3ds\.lower"/android:taskAffinity="dev.fatechopper.romgi3ds.preview.lower"/' \
      -e "s/android:versionName=\"[0-9.]*\"/android:versionName=\"$version\"/" \
      -e 's/android:label="Romgi3Ds"/android:label="Romgi3Ds Test"/' AndroidManifest.xml > "$manifest"
fi
"$tools/aapt2" link -I "$platform" --manifest "$manifest" -o "$stage/base.apk" "$stage/res.zip"
(cd "$stage" && zip -q -0 base.apk "$lib" classes.dex)
"$tools/zipalign" -P 16 4 "$stage/base.apk" "$stage/aligned.apk"
"$tools/zipalign" -c -P 16 4 "$stage/aligned.apk"
metadata=$("$tools/aapt2" dump badging "$stage/aligned.apk")
grep -F "package: name='$pkg' versionCode='$code' versionName='$version'" <<< "$metadata"
grep -Fx "application-label:'$label'" <<< "$metadata"
grep -F "launchable-activity: name='android.app.NativeActivity'" <<< "$metadata"
grep -Fx "native-code: '$abi'" <<< "$metadata"
checksum() {
  if command -v sha256sum >/dev/null; then
    sha256sum "$1"
  else
    shasum -a 256 "$1"
  fi
}
if [[ "$mode" == unsigned ]]; then
  # The CI output is a signing input, not a user-installable APK.
  mv "$stage/aligned.apk" "$out/Romgi3Ds-arm64.unsigned"
  (cd "$out" && checksum Romgi3Ds-arm64.unsigned | tee Romgi3Ds-arm64.unsigned.sha256)
  exit 0
fi

name="Romgi3Ds-$arch.apk"
if [[ "$mode" == release ]]; then
  # Reuse the PKCS12 store password for the key without reading the file twice.
  signing=(--ks "$ROMGI_KEYSTORE" --ks-type PKCS12 --ks-key-alias romgi3ds
           --ks-pass "file:$ROMGI_PASSWORD_FILE")
else
  [[ "$pkg" == dev.fatechopper.romgi3ds.preview ]] || exit 1
  if [[ "$arch" == arm64 ]]; then name=Romgi3Ds-Test-arm64.apk; fi
  keystore="${ANDROID_USER_HOME:-$HOME/.android}/romgi3ds-test.keystore"
  if [[ ! -f "$keystore" ]]; then
    (
      umask 077
      mkdir -p "$(dirname "$keystore")"
      keytool -genkeypair -keystore "$keystore" -storepass android -keypass android \
        -alias androiddebugkey -keyalg RSA -keysize 3072 -validity 10000 \
        -dname "CN=Romgi Development,O=Android,C=US"
    )
  fi
  signing=(--ks "$keystore" --ks-key-alias androiddebugkey --ks-pass pass:android --key-pass pass:android)
fi
apk="$stage/$name"
"$tools/apksigner" sign "${signing[@]}" --v4-signing-enabled false \
  --out "$apk" "$stage/aligned.apk" </dev/null
"$tools/zipalign" -c -P 16 4 "$apk"
signer=$("$tools/apksigner" verify --print-certs "$apk" | awk '/^Signer #[0-9]+ certificate SHA-256 digest:/ {print $NF}')
[[ "$signer" =~ ^[a-f0-9]{64}$ ]]
if [[ "$mode" == release ]]; then
  [[ "$signer" == "$expected" ]] || { echo "Unexpected APK signing certificate" >&2; exit 1; }
fi
(cd "$stage" && checksum "$name" > "$name.sha256")
mv "$apk" "$apk.sha256" "$out/"
echo "Verified $out/$name"
