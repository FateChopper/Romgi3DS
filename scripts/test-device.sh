#!/usr/bin/env bash
# Runs only against a fresh Android emulator in CI. No external catalog required.
set -euo pipefail
# On a stalled emulator an adb call may wait indefinitely, even after Android
# reports that the install was successful. Bound each call so we still collect
# diagnostics and screenshots from completed steps.
function device_adb() {
  timeout -k 3s 30s adb "$@"
}
case "$(device_adb get-serialno)" in emulator-*) ;; *) echo "Use a fresh emulator"; exit 1 ;; esac
package=dev.fatechopper.romgi
mkdir -p captures/device
function save_log_and_reset_display() {
  device_adb logcat -d -s Romgi:V AndroidRuntime:E RustStdoutStderr:V libc:F ActivityTaskManager:I | tee captures/device/log.txt || true
  device_adb shell settings delete global overlay_display_devices
}
trap save_log_and_reset_display EXIT
device_adb install -r target/android/Romgi3Ds-x86_64.apk
device_adb logcat -c
# The app's first frame and a screenshot are the readiness signals. The
# activity manager's synchronous -W wait can stall on a cold virtual device.
device_adb shell am start -n "$package/android.app.NativeActivity"
function wait_for_frame() {
  local number=${2:-1}
  for i in {1..45}; do
    local lines
    lines=$(device_adb logcat -d -s Romgi:I)
    if grep -E "Display $1 presented first frame" <<< "$lines" | sed -n "${number}p" | grep .; then
      sleep 2
      return 0
    fi
    sleep 1
  done
  return 1
}
function capture_display() {
  echo "Capturing $1"
  device_adb shell pidof "$package"
  device_adb exec-out screencap -p > "captures/device/$1.png"
  test "$(wc -c < "captures/device/$1.png")" -gt 30000
}
wait_for_frame 0
capture_display home
device_adb logcat -d -s Romgi:I | grep -F 'Keystore round trip passed'
# Navigate with a controller, type three synthetic digits and discard them.
device_adb shell input keyevent KEYCODE_DPAD_LEFT KEYCODE_BUTTON_A
sleep 1
device_adb shell input keyevent KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_BUTTON_A
sleep 1
capture_display torbox
device_adb shell input keyevent KEYCODE_BUTTON_A
sleep 1
device_adb shell input keyevent KEYCODE_BUTTON_A KEYCODE_BUTTON_A KEYCODE_BUTTON_A
sleep 1
capture_display masked
device_adb shell input keyevent KEYCODE_BACK KEYCODE_BACK KEYCODE_BACK KEYCODE_DPAD_RIGHT
sleep 1
device_adb shell input keyevent KEYCODE_BUTTON_X
sleep 2
capture_display search
device_adb shell input keyevent KEYCODE_BACK
device_adb shell settings put global overlay_display_devices 744x648/240
wait_for_frame '[1-9][0-9]*'
capture_display dual
# Reconnect even when a companion Activity already exists. The fresh
# activity has to present a frame before returning to the carousel.
previous=$(device_adb logcat -d -s Romgi:I | grep -Ec 'Display [1-9][0-9]* presented first frame')
device_adb shell input keyevent KEYCODE_DPAD_LEFT KEYCODE_BUTTON_A
sleep 1
device_adb shell input keyevent KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_BUTTON_A
wait_for_frame '[1-9][0-9]*' "$((previous + 1))"
capture_display retry
device_adb shell input keyevent KEYCODE_BACK KEYCODE_DPAD_RIGHT
sleep 1
device_adb shell input keyevent KEYCODE_DPAD_RIGHT
sleep 2
capture_display selection
device_adb shell settings delete global overlay_display_devices
sleep 4
capture_display disconnected
# Retain prior logs but require a new frame on the reconnected display.
previous=$(device_adb logcat -d -s Romgi:I | grep -Ec 'Display [1-9][0-9]* presented first frame')
device_adb shell settings put global overlay_display_devices 744x648/240
wait_for_frame '[1-9][0-9]*' "$((previous + 1))"
capture_display reconnected
device_adb shell input keyevent KEYCODE_DPAD_LEFT
sleep 2
capture_display resumed
if device_adb logcat -d -s RustStdoutStderr:V Romgi:V | grep -E 'pixels_per_point .* changed|Android request failed|panicked at'; then
  exit 1
fi
