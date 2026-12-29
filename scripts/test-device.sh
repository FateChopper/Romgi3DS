#!/usr/bin/env bash
# Runs only against a fresh Android emulator in CI. No external catalog required.
set -euo pipefail
case "$(adb get-serialno)" in emulator-*) ;; *) echo "Use a fresh emulator"; exit 1 ;; esac
package=dev.fatechopper.romgi
mkdir -p captures/device
function save_log_and_reset_display() {
  adb logcat -d -s Romgi:V AndroidRuntime:E RustStdoutStderr:V libc:F | tee captures/device/log.txt
  adb shell settings delete global overlay_display_devices
}
trap save_log_and_reset_display EXIT
adb install -r target/android/Romgi-x86_64.apk
adb logcat -c
adb shell am start -W -n "$package/android.app.NativeActivity"
function wait_for_frame() {
  for i in {1..45}; do
    if adb logcat -d -s Romgi:I | grep -E "Display $1 requesting"; then
      sleep 2
      return 0
    fi
    sleep 1
  done
  return 1
}
function capture_display() {
  adb shell pidof "$package"
  adb exec-out screencap -p > "captures/device/$1.png"
  test "$(wc -c < "captures/device/$1.png")" -gt 30000
}
wait_for_frame 0
capture_display home
adb shell input keyevent KEYCODE_BUTTON_X
sleep 2
capture_display search
adb shell input keyevent KEYCODE_BACK
adb shell settings put global overlay_display_devices 744x648/240
wait_for_frame '[1-9][0-9]*'
capture_display dual
adb shell input keyevent KEYCODE_DPAD_RIGHT
sleep 2
capture_display selection
adb shell settings delete global overlay_display_devices
sleep 4
capture_display disconnected
