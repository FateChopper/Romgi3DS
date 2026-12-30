#!/usr/bin/env bash
# Runs only against a fresh Android emulator in CI. No external catalog required.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/test-panel-window.sh"
test_panel_window

# On a stalled emulator an adb call may wait indefinitely, even after Android
# reports that the install was successful. Bound each call so we still collect
# diagnostics and screenshots from completed steps.
function device_adb() {
  timeout -k 3s 30s adb "$@"
}
case "$(device_adb get-serialno)" in emulator-*) ;; *) echo "Use a fresh emulator"; exit 1 ;; esac
# Both local and CI x86_64 builds use their own app ID. The companion's
# Java class stays in the original namespace, so ".Companion" is incorrect.
readonly package=dev.fatechopper.romgi3ds.preview
readonly companion=dev.fatechopper.romgi.Companion
mkdir -p captures/device
function save_log_and_reset_display() {
  device_adb logcat -d -s Romgi:V AndroidRuntime:E RustStdoutStderr:V libc:F ActivityTaskManager:I | tee captures/device/log.txt || true
  device_adb shell settings delete global overlay_display_devices
}
trap save_log_and_reset_display EXIT
device_adb install -r target/android/Romgi3Ds-x86_64.apk
device_adb shell pm list packages "$package" | tr -d '\r' | grep -Fx "package:$package"
echo "Checking lower-screen component $package/$companion"
device_adb logcat -c
# The app's first frame and a screenshot are the readiness signals. The
# activity manager's synchronous -W wait can stall on a cold virtual device.
device_adb shell am start -n "$package/android.app.NativeActivity"
function wait_for_frame() {
  local number=${2:-1} prefix=${3:-Display}
  for i in {1..45}; do
    local lines
    lines=$(device_adb logcat -d -s Romgi:I)
    if grep -E "$prefix $1 presented first frame" <<< "$lines" | sed -n "${number}p" | grep .; then
      sleep 2
      return 0
    fi
    sleep 1
  done
  echo "Timed out waiting for $prefix $1 to present frame #$number" >&2
  return 1
}
function capture_display() {
  echo "Capturing $1"
  device_adb shell pidof "$package"
  device_adb exec-out screencap -p > "captures/device/$1.png"
  test "$(wc -c < "captures/device/$1.png")" -gt 30000
}
# Android 13 lists each display's activity history from front to back.
# Looking only at the focused package can accidentally pass on display 0.
function wait_for_display_top() {
  local dump top component=" $2/${3:-}"
  for i in {1..30}; do
    dump=$(device_adb shell dumpsys activity activities)
    top=$(awk -v id="#$1" '
      $1 == "Display" && $2 ~ /^#[0-9]+$/ { selected = ($2 == id) }
      selected && /Hist[[:space:]]+#[0-9]+: ActivityRecord/ { print; exit }
    ' <<< "$dump")
    # Require the full class token when supplied. Settings may use any
    # activity in its own package, while Romgi's two display roles differ.
    if [[ "$top" == *"$component"* && ( $# == 2 || "$top" == *"$component "* || "$top" == *"$component}"* ) ]]; then
      echo "Display $1 top activity: $top"
      return 0
    fi
    sleep 0.25
  done
  printf '%s\n' "$dump" > captures/device/activities.txt
  echo "Expected $2 on display $1, got: $top" >&2
  return 1
}
function frame_count() {
  # Zero is a valid baseline before the first Presentation.
  device_adb logcat -d -s Romgi:I | awk -v pattern="${2:-Display} $1 presented first frame" \
    '$0 ~ pattern { count++ } END { print count + 0 }'
}
function companion_attempts() {
  device_adb logcat -d -s Romgi:I | awk '/Opening the companion window on display/ { count++ } END { print count + 0 }'
}
# An ordinary attachment must neither reject its requested display nor
# retire a companion as co-located. Snapshot this count only in stable
# attachment phases, not across a disconnect where Android can move a task.
function companion_route_rejections() {
  device_adb logcat -d -s Romgi:I | awk '/Rejecting companion launch requested on display|Retiring companion sharing the host.s display/ { count++ } END { print count + 0 }'
}
function check_companion_destination() {
  # The most recent automatic launch must have requested the display that
  # actually acquired a fresh frame. An independent NativeActivity starts
  # with companion=false, so it cannot satisfy the arrival check.
  local lines requested assigned
  lines=$(device_adb logcat -d -s Romgi:I)
  requested=$(sed -nE 's/.*Opening the companion window on display ([0-9]+)$/\1/p' <<< "$lines" | tail -1)
  assigned=$(sed -nE 's/.*Native window on display ([0-9]+), companion=true$/\1/p' <<< "$lines" | tail -1)
  if [[ "$requested" != "$1" || "$assigned" != "$1" ]]; then
    echo "Expected automatic launch and assignment on display $1, got request=$requested assignment=$assigned" >&2
    return 1
  fi
  echo "Companion requested and assigned display $1"
}
# Require an actual one-display inventory, not merely a deleted setting.
# Android 13 reports logical displays as anchored "Display N:" headings.
function wait_for_single_display() {
  local dump
  for i in {1..30}; do
    dump=$(device_adb shell dumpsys display)
    if awk '
      /^[[:space:]]*Display [0-9]+:[[:space:]]*$/ {
        count++
        if ($2 == "0:") primary++
      }
      END { exit !(count == 1 && primary == 1) }
    ' <<< "$dump"; then
      echo "Only logical display 0 remains"
      return 0
    fi
    sleep 0.25
  done
  printf '%s\n' "$dump" > captures/device/displays.txt
  echo "Expected only logical display 0 after detaching" >&2
  return 1
}
function presentation_failures() {
  device_adb logcat -d -s Romgi:I | awk '/Presentation rejected on display|Presentation launch failed on display|Presentation EGL on display/ { count++ } END { print count + 0 }'
}
# Activity history alone cannot show a Presentation or an overlay above it.
function wait_for_presentation_window() {
  local window expected=${2:-visible}
  for i in {1..30}; do
    window=$(device_adb shell dumpsys window windows | panel_window_state "$1" "$package")
    if [[ "$window" == "$expected" ]]; then
      echo "Display $1 window state: $window"
      return 0
    fi
    sleep 0.25
  done
  # Window titles can contain private data. Keep only the route and status.
  echo "Expected $expected window on display $1, got $window" >&2
  return 1
}
# Controller events can be processed on the next rendered frame. Wait for
# the smoke bridge to acknowledge the action before changing focus.
function wait_for_smoke_log() {
  local lines number=${2:-1}
  for i in {1..30}; do
    lines=$(device_adb logcat -d -s Romgi:I)
    if grep -F "$1" <<< "$lines" | sed -n "${number}p" | grep .; then
      return 0
    fi
    sleep 0.25
  done
  echo "Missing smoke log #$number: $1" >&2
  return 1
}
function exercise_key_page() {
  # In smoke builds the button reports its destination without opening a browser.
  device_adb shell input keyevent KEYCODE_DPAD_UP KEYCODE_BUTTON_A
  wait_for_smoke_log "API key page requested: $1"
  wait_for_display_top 0 "$package" android.app.NativeActivity
  device_adb shell input keyevent KEYCODE_DPAD_DOWN KEYCODE_BUTTON_A KEYCODE_BUTTON_A KEYCODE_BUTTON_A
}
wait_for_frame 0
capture_display home
wait_for_smoke_log 'Keystore round trip passed'
wait_for_smoke_log 'Update self-test passed'
wait_for_smoke_log 'ROMs folder self-test passed'
# From Browse, wrap left to Catalog and open the first Switch review.
# Wait for the offline US review before capturing its settled frame.
device_adb shell input keyevent KEYCODE_DPAD_LEFT KEYCODE_DPAD_LEFT KEYCODE_DPAD_LEFT KEYCODE_BUTTON_A
device_adb shell input keyevent KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_BUTTON_A
wait_for_smoke_log 'Switch games US review ready'
sleep 1
capture_display switch-us-review
# Cancel without touching Import. Back again restores Catalog on the home
# carousel, then three steps right restore the initial Browse selection.
device_adb shell input keyevent KEYCODE_BACK KEYCODE_BACK KEYCODE_DPAD_RIGHT KEYCODE_DPAD_RIGHT KEYCODE_DPAD_RIGHT
# Navigate with a controller, type three synthetic digits and discard them.
device_adb shell input keyevent KEYCODE_DPAD_LEFT KEYCODE_BUTTON_A
sleep 1
device_adb shell input keyevent KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_BUTTON_A
sleep 1
capture_display torbox
device_adb shell input keyevent KEYCODE_BUTTON_A
sleep 1
exercise_key_page TorBox
sleep 1
capture_display masked
# The two providers must have separate masked keyboards and independent keys.
device_adb shell input keyevent KEYCODE_BACK KEYCODE_BACK KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_BUTTON_A
sleep 1
capture_display steamgriddb
device_adb shell input keyevent KEYCODE_BUTTON_A
sleep 1
exercise_key_page SteamGridDB
sleep 1
capture_display grid-masked
# Return to SteamGridDB in Settings, then move four rows to App updates.
device_adb shell input keyevent KEYCODE_BACK KEYCODE_BACK
device_adb shell input keyevent KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_BUTTON_A
sleep 1
capture_display updates
# Check now rejects x86_64 before any network request or installation.
device_adb shell input keyevent KEYCODE_BUTTON_A
wait_for_smoke_log 'Manual update check passed'
device_adb shell input keyevent KEYCODE_BACK KEYCODE_BACK KEYCODE_DPAD_RIGHT
sleep 1
device_adb shell input keyevent KEYCODE_BUTTON_X
sleep 2
capture_display search
device_adb shell input keyevent KEYCODE_BACK
attempts=$(companion_attempts)
route_rejections=$(companion_route_rejections)
device_adb shell settings put global overlay_display_devices 744x648/240
wait_for_frame '[1-9][0-9]*'
secondary=$(device_adb logcat -d -s Romgi:I | sed -nE 's/.*Display ([1-9][0-9]*) presented first frame.*/\1/p' | tail -1)
[[ "$secondary" =~ ^[1-9][0-9]*$ ]]
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(companion_attempts)" -eq "$((attempts + 1))"
check_companion_destination "$secondary"
test "$(companion_route_rejections)" -eq "$route_rejections"
capture_display dual

# Simulate a handheld launcher starting a second copy independently, without
# the app's companion extra. It needs to draw and remain recoverable.
previous=$(frame_count "$secondary")
device_adb shell am start --display "$secondary" -f 0x18000000 -n "$package/android.app.NativeActivity"
wait_for_frame "$secondary" "$((previous + 1))"
device_adb logcat -d -s Romgi:I | grep -F "Native window on display $secondary, companion=false"
wait_for_display_top "$secondary" "$package" android.app.NativeActivity
wait_for_presentation_window "$secondary" activity
wait_for_display_top 0 "$package" android.app.NativeActivity
capture_display independent

# Cover the lower panel without removing the display. Confirm Android is
# actually on top there, then require a fresh frame and Romgi on that same
# panel before closing Settings or sending any input to the app.
attempts=$(companion_attempts)
presentations=$(frame_count "$secondary" "Presentation on display")
previous=$(frame_count "$secondary")
device_adb shell am start --display "$secondary" -f 0x18000000 -a android.settings.SETTINGS -p com.android.settings
wait_for_display_top "$secondary" com.android.settings
capture_display covered
wait_for_smoke_log "Retiring stale window on display $secondary"
wait_for_frame "$secondary" "$((previous + 1))"
check_companion_destination "$secondary"
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
wait_for_display_top 0 "$package" android.app.NativeActivity
# The last working route was Activity; a delayed second launch or hidden
# Presentation would defeat recovery even if the first frame was logged.
sleep 6
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(companion_attempts)" -eq "$((attempts + 1))"
test "$(frame_count "$secondary" "Presentation on display")" -eq "$presentations"
capture_display restored
device_adb shell am force-stop com.android.settings

# A Presentation is a window, so activity history cannot prove it drew.
# Require a fresh frame from that route on the same simulated display.
device_adb shell input keyevent KEYCODE_DPAD_LEFT KEYCODE_BUTTON_A
sleep 1
previous=$(frame_count "$secondary" "Presentation on display")
device_adb shell input keyevent KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_BUTTON_A
wait_for_frame "$secondary" "$((previous + 1))" "Presentation on display"
wait_for_presentation_window "$secondary"
capture_display presentation

# Tap Reconnect on the lower panel. This exercises the SurfaceView touch
# listener and JNI gesture path, independently of controller focus.
previous=$(frame_count "$secondary")
device_adb shell input -d "$secondary" tap 372 460
wait_for_frame "$secondary" "$((previous + 1))"
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
capture_display retry
# The injected confirmation keys and the lower tap must both arrive in
# session time. Catch missing JNI timestamps or milliseconds passed as ns.
for source in Activity Presentation; do
  device_adb logcat -d -s Romgi:I | grep -F "Input clock verified for $source"
done
device_adb shell input keyevent KEYCODE_BACK KEYCODE_DPAD_RIGHT
sleep 1
device_adb shell input keyevent KEYCODE_DPAD_RIGHT
sleep 2
capture_display selection
device_adb shell settings delete global overlay_display_devices
sleep 4
capture_display disconnected
# Retain prior logs but require a new frame on the reconnected display.
previous=$(frame_count '[1-9][0-9]*')
device_adb shell settings put global overlay_display_devices 744x648/240
wait_for_frame '[1-9][0-9]*' "$((previous + 1))"
secondary=$(device_adb logcat -d -s Romgi:I | sed -nE 's/.*Display ([1-9][0-9]*) presented first frame.*/\1/p' | tail -1)
[[ "$secondary" =~ ^[1-9][0-9]*$ ]]
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
wait_for_display_top 0 "$package" android.app.NativeActivity
capture_display reconnected
device_adb shell input keyevent KEYCODE_DPAD_LEFT
sleep 2
capture_display resumed
# Reopen with a Thor-sized panel already present. The first attempt should
# use the touchable Presentation without requiring a trip to Settings.
device_adb shell am force-stop "$package"
device_adb shell settings delete global overlay_display_devices
sleep 2
device_adb shell settings put global overlay_display_devices 1240x1080/369
sleep 3
previous=$(frame_count '[1-9][0-9]*' "Presentation on display")
primary=$(frame_count 0)
attempts=$(companion_attempts)
device_adb shell am start -n "$package/android.app.NativeActivity"
wait_for_frame 0 "$((primary + 1))"
wait_for_frame '[1-9][0-9]*' "$((previous + 1))" "Presentation on display"
secondary=$(device_adb logcat -d -s Romgi:I | sed -nE 's/.*Presentation on display ([1-9][0-9]*) presented first frame.*/\1/p' | tail -1)
[[ "$secondary" =~ ^[1-9][0-9]*$ ]]
wait_for_display_top 0 "$package" android.app.NativeActivity
wait_for_presentation_window "$secondary"
test "$(companion_attempts)" -eq "$attempts"
capture_display thor-cold-start
# Controller input should still reach the host with a Presentation showing.
previous=$(frame_count "$secondary")
device_adb shell input keyevent KEYCODE_DPAD_LEFT KEYCODE_BUTTON_A
sleep 1
device_adb shell input keyevent KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_BUTTON_A
wait_for_frame "$secondary" "$((previous + 1))"
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
capture_display thor-controller
# Reconnect must stay selected in Settings after the handoff. Send A directly
# to the new lower activity and require a second Presentation on that display.
previous=$(frame_count "$secondary" "Presentation on display")
attempts=$(companion_attempts)
echo "Activating Reconnect from the controller on display $secondary"
device_adb shell input -d "$secondary" keyevent KEYCODE_BUTTON_A
wait_for_frame "$secondary" "$((previous + 1))" "Presentation on display"
wait_for_presentation_window "$secondary"
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(companion_attempts)" -eq "$attempts"
capture_display thor-presentation-return

# Simulate a launcher opening the lower activity over an existing Presentation.
# Wait through a full reconnect interval so a queued launch cannot replace it.
previous=$(frame_count "$secondary")
attempts=$(companion_attempts)
device_adb shell am start --display "$secondary" -f 0x18000000 -n "$package/android.app.NativeActivity"
wait_for_frame "$secondary" "$((previous + 1))"
wait_for_smoke_log "Managing independently launched window on display $secondary as companion"
wait_for_display_top "$secondary" "$package" android.app.NativeActivity
wait_for_presentation_window "$secondary" activity
sleep 6
wait_for_display_top "$secondary" "$package" android.app.NativeActivity
wait_for_presentation_window "$secondary" activity
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(companion_attempts)" -eq "$attempts"
capture_display thor-independent

# The launcher window took over from a Presentation. Cover it while keeping
# this Thor-sized display attached. Recovery must use the last working route
# on that display without needing input or the user to close Settings.
attempts=$(companion_attempts)
previous=$(frame_count "$secondary")
device_adb shell am start --display "$secondary" -f 0x18000000 -a android.settings.SETTINGS -p com.android.settings
wait_for_display_top "$secondary" com.android.settings
capture_display thor-covered
wait_for_smoke_log "Retiring stale window on display $secondary"
wait_for_frame "$secondary" "$((previous + 1))"
check_companion_destination "$secondary"
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
# Wait past the next probe to catch duplicate launches and stale overlays.
sleep 6
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(companion_attempts)" -eq "$((attempts + 1))"
capture_display thor-restored
device_adb shell am force-stop com.android.settings

# Auto initially chose Presentation for this Thor-sized display, but its last
# working route is now Activity. Remove the lower display long enough to run
# empty reconnect probes (GRACE = 5 s) without restarting the host.
host_pid=$(device_adb shell pidof "$package")
presentations=$(frame_count '[1-9][0-9]*' "Presentation on display")
presentation_errors=$(presentation_failures)
attempts=$(companion_attempts)
device_adb shell settings delete global overlay_display_devices
wait_for_single_display
wait_for_display_top 0 "$package" android.app.NativeActivity
wait_for_presentation_window "$secondary" absent
sleep 13
wait_for_single_display
wait_for_display_top 0 "$package" android.app.NativeActivity
wait_for_presentation_window "$secondary" absent
test "$(device_adb shell pidof "$package")" == "$host_pid"
test "$(companion_attempts)" -eq "$attempts"
capture_display thor-detached

# Re-create the same geometry. The display ID can change, so require a new
# Activity frame on the current panel and a live, topmost companion there.
previous=$(frame_count '[1-9][0-9]*')
route_rejections=$(companion_route_rejections)
device_adb shell settings put global overlay_display_devices 1240x1080/369
wait_for_frame '[1-9][0-9]*' "$((previous + 1))"
secondary=$(device_adb logcat -d -s Romgi:I | sed -nE 's/.*Display ([1-9][0-9]*) presented first frame.*/\1/p' | tail -1)
[[ "$secondary" =~ ^[1-9][0-9]*$ ]]
device_adb logcat -d -s Romgi:I | grep -F "Checking display $secondary (1240 x 1080)"
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
wait_for_display_top 0 "$package" android.app.NativeActivity
sleep 7
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_presentation_window "$secondary" activity
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(device_adb shell pidof "$package")" == "$host_pid"
test "$(companion_attempts)" -eq "$((attempts + 1))"
test "$(frame_count '[1-9][0-9]*' "Presentation on display")" -eq "$presentations"
test "$(presentation_failures)" -eq "$presentation_errors"
check_companion_destination "$secondary"
test "$(companion_route_rejections)" -eq "$route_rejections"
capture_display thor-reattached

# Activity is working. Press R3 on the host while there is no destination.
# Require both the manual probe and a later empty retry before attaching.
attempts=$(companion_attempts)
device_adb shell settings delete global overlay_display_devices
wait_for_single_display
wait_for_display_top 0 "$package" android.app.NativeActivity
wait_for_presentation_window "$secondary" absent
pending='Reconnect pending: no launch attempted, next route Presentation'
pending_count=$(device_adb logcat -d -s Romgi:I | awk -v message="$pending" \
  'index($0, message) { count++ } END { print count + 0 }')
device_adb shell input -d 0 keyevent KEYCODE_BUTTON_THUMBR
wait_for_smoke_log "$pending" "$((pending_count + 1))"
wait_for_smoke_log "$pending" "$((pending_count + 2))"
wait_for_single_display

# Auto would pick Activity at this size. Only a remembered switch should
# produce a new Presentation here, without an intervening Activity attempt.
activities=$(frame_count '[1-9][0-9]*')
presentations=$(frame_count '[1-9][0-9]*' "Presentation on display")
device_adb shell settings put global overlay_display_devices 744x648/240
wait_for_frame '[1-9][0-9]*' "$((presentations + 1))" "Presentation on display"
secondary=$(device_adb logcat -d -s Romgi:I | sed -nE 's/.*Presentation on display ([1-9][0-9]*) presented first frame.*/\1/p' | tail -1)
[[ "$secondary" =~ ^[1-9][0-9]*$ ]]
device_adb logcat -d -s Romgi:I | grep -F "Checking display $secondary (744 x 648)"
wait_for_presentation_window "$secondary"
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(device_adb shell pidof "$package")" == "$host_pid"
test "$(companion_attempts)" -eq "$attempts"
test "$(frame_count '[1-9][0-9]*')" -eq "$activities"
test "$(presentation_failures)" -eq "$presentation_errors"
capture_display thor-detached-r3

# The lower panel can report rotated dimensions after a reboot. Require
# a new window on that exact panel, not a leftover landscape log entry.
device_adb shell am force-stop "$package"
device_adb shell settings delete global overlay_display_devices
sleep 2
device_adb shell settings put global overlay_display_devices 1080x1240/369
sleep 3
primary=$(frame_count 0)
previous=$(frame_count '[1-9][0-9]*' "Presentation on display")
attempts=$(companion_attempts)
device_adb shell am start -n "$package/android.app.NativeActivity"
wait_for_frame 0 "$((primary + 1))"
wait_for_frame '[1-9][0-9]*' "$((previous + 1))" "Presentation on display"
secondary=$(device_adb logcat -d -s Romgi:I | sed -nE 's/.*Presentation on display ([1-9][0-9]*) presented first frame.*/\1/p' | tail -1)
[[ "$secondary" =~ ^[1-9][0-9]*$ ]]
device_adb logcat -d -s Romgi:I | grep -F "Checking display $secondary (1080 x 1240)"
wait_for_display_top 0 "$package" android.app.NativeActivity
wait_for_presentation_window "$secondary"
test "$(companion_attempts)" -eq "$attempts"
capture_display thor-portrait

# Wait for the emulator to actually sleep. Keep the display attached,
# then require fresh frames and visible windows without launching the app.
function wait_for_power() {
  local power
  for i in {1..40}; do
    power=$(device_adb shell dumpsys power)
    if grep -Eq "^[[:space:]]*mWakefulness=($1)[[:space:]]*$" <<< "$power"; then
      return 0
    fi
    sleep 0.5
  done
  echo "Timed out waiting for emulator power state $1" >&2
  return 1
}
device_adb shell input keyevent KEYCODE_SLEEP
wait_for_power 'Asleep|Dozing'
sleep 3
primary=$(frame_count 0)
previous=$(frame_count "$secondary" "Presentation on display")
device_adb shell input keyevent KEYCODE_WAKEUP
wait_for_power Awake
device_adb shell wm dismiss-keyguard
wait_for_frame 0 "$((primary + 1))"
wait_for_frame "$secondary" "$((previous + 1))" "Presentation on display"
wait_for_display_top 0 "$package" android.app.NativeActivity
wait_for_presentation_window "$secondary"
capture_display thor-wake

# Recover using only the host after wake. Aim at the centre of the Hero
# footer's rightmost button, away from the simulated lower display overlay.
# Use the rotated screenshot dimensions and the logical scale in graphics.rs.
read -r tap_x tap_y single_x < <(python3 - <<'PY'
import struct
with open("captures/device/thor-wake.png", "rb") as image:
    w, h = struct.unpack(">II", image.read(24)[16:24])
scale = min(h / 540, w / 686)
print(round(w - 80 * scale), round(h - 26 * scale), round(w - 240 * scale))
PY
)
previous=$(frame_count "$secondary")
attempts=$(companion_attempts)
device_adb shell input -d 0 tap "$tap_x" "$tap_y"
wait_for_frame "$secondary" "$((previous + 1))"
wait_for_display_top "$secondary" "$package" "$companion"
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(companion_attempts)" -eq "$((attempts + 1))"
wait_for_presentation_window "$secondary" activity
capture_display thor-host-reconnect

# The lower window may still report frames behind a dashboard. Use only
# the host's One screen button. Keep the same virtual display attached.
function wait_for_single_screen() {
  local dump
  for i in {1..30}; do
    dump=$(device_adb shell dumpsys activity activities)
    if awk -v id="#$secondary" -v app=" $package/" '
      $1 == "Display" && $2 ~ /^#[0-9]+$/ {
        lower = ($2 == id)
        if (lower) attached = 1
      }
      lower && /Hist[[:space:]]+#[0-9]+: ActivityRecord/ && index($0, app) { busy = 1 }
      END { exit !(attached && !busy) }
    ' <<< "$dump"; then
      echo "Display $secondary attached without a Romgi activity"
      return 0
    fi
    sleep 0.25
  done
  printf '%s\n' "$dump" > captures/device/activities.txt
  return 1
}
function check_single_screen() {
  # A new Presentation would bypass the activity history check.
  sleep 6
  wait_for_single_screen
  wait_for_display_top 0 "$package" android.app.NativeActivity
  test "$(companion_attempts)" -eq "$attempts"
  test "$(frame_count "$secondary" "Presentation on display")" -eq "$previous"
}
attempts=$(companion_attempts)
previous=$(frame_count "$secondary" "Presentation on display")
device_adb shell input -d 0 tap "$single_x" "$tap_y"
wait_for_single_screen
check_single_screen
capture_display thor-single

# A process restart must respect the saved setting. Re-enable Dual screen
# from Settings with the controller and require a new, visible Presentation.
device_adb shell am force-stop "$package"
primary=$(frame_count 0)
device_adb shell am start --display 0 -n "$package/android.app.NativeActivity"
wait_for_frame 0 "$((primary + 1))"
check_single_screen
capture_display thor-single-restart
device_adb shell input -d 0 keyevent KEYCODE_DPAD_LEFT KEYCODE_BUTTON_A
sleep 1
device_adb shell input -d 0 keyevent KEYCODE_BUTTON_A
wait_for_frame "$secondary" "$((previous + 1))" "Presentation on display"
wait_for_presentation_window "$secondary"
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(companion_attempts)" -eq "$attempts"
capture_display thor-dual-return

# Dual screen is still selected. Change Lower screen startup to Activity
# first, leaving the working Presentation on the attached Thor panel.
for step in {1..11}; do device_adb shell input -d 0 keyevent KEYCODE_DPAD_DOWN; done
device_adb shell input -d 0 keyevent KEYCODE_BUTTON_A
sleep 2
wait_for_presentation_window "$secondary"
test "$(companion_attempts)" -eq "$attempts"
capture_display thor-startup-setting

function check_activity_route() {
  wait_for_display_top 0 "$package" android.app.NativeActivity
  wait_for_presentation_window 0 activity
  wait_for_display_top "$secondary" "$package" "$companion"
  wait_for_presentation_window "$secondary" activity
  test "$(companion_attempts)" -eq "$1"
  test "$(frame_count "$secondary" "Presentation on display")" -eq "$presentations"
}
# The smoke build logs each route before calling Android, including rejected
# attempts that never produce a frame. Keep only this host's requests.
function route_requests() {
  device_adb logcat -d --pid="$1" -s Romgi:I | sed -nE 's/.*Trying (Activity|Presentation) on display ([0-9]+)$/\1 \2/p'
}
function check_solo_reconnect() {
  local pid requests attempts previous activities presentations first
  pid=$(device_adb shell pidof "$package")
  requests=$(route_requests "$pid" | wc -l)
  attempts=$(companion_attempts)
  previous=$(frame_count "$secondary" "Presentation on display")
  # L3 must dismiss the live Presentation. Activity history alone is already
  # empty on this panel, so check the windows across a retry interval.
  device_adb shell input -d 0 keyevent KEYCODE_BUTTON_THUMBL
  wait_for_presentation_window "$secondary" absent
  check_single_screen
  wait_for_presentation_window "$secondary" absent
  if [[ "$1" == Activity-first ]]; then capture_display thor-l3-single; fi
  test "$(route_requests "$pid" | wc -l)" -eq "$requests"

  # R3 must try Activity first, even when Auto would choose Presentation.
  activities=$(frame_count "$secondary")
  presentations=$(frame_count "$secondary" "Presentation on display")
  device_adb shell input -d 0 keyevent KEYCODE_BUTTON_THUMBR
  wait_for_frame "$secondary" "$((activities + presentations + 1))" '(Display|Presentation on display)'
  first=$(route_requests "$pid" | sed -n "$((requests + 1))p")
  echo "$1 R3 from solo: first request $first (expected Activity $secondary)"
  test "$first" == "Activity $secondary"
  # Check the window again after a retry interval to catch stale replacements.
  sleep 6
  test "$(device_adb shell pidof "$package")" == "$pid"
  if [[ $(frame_count "$secondary") -gt "$activities" ]]; then
    check_activity_route "$((attempts + 1))"
    check_companion_destination "$secondary"
  else
    # A rejected or no-frame Activity may fall back to a visible Presentation.
    wait_for_presentation_window "$secondary"
    wait_for_display_top 0 "$package" android.app.NativeActivity
    wait_for_presentation_window 0 activity
    test "$(companion_attempts)" -ge "$attempts"
    test "$(companion_attempts)" -le "$((attempts + 1))"
    test "$(frame_count "$secondary")" -eq "$activities"
  fi
  if [[ "$1" == Activity-first ]]; then capture_display thor-r3-reconnect; fi
}
# The startup setting above takes effect on the next launch. This host is
# still using Auto, which would reopen the same Presentation if L3 lost it.
check_solo_reconnect Auto

# Count only new frames and launches after force-stop. A briefly working
# Presentation followed by an Activity fallback must also fail this test.
device_adb shell am force-stop "$package"
primary=$(frame_count 0)
previous=$(frame_count "$secondary")
presentations=$(frame_count "$secondary" "Presentation on display")
attempts=$(companion_attempts)
device_adb shell am start --display 0 -n "$package/android.app.NativeActivity"
wait_for_frame 0 "$((primary + 1))"
wait_for_frame "$secondary" "$((previous + 1))"
check_activity_route "$((attempts + 1))"
sleep 6
check_activity_route "$((attempts + 1))"
capture_display thor-activity-first

# Sleep longer than the five-second frame grace with the Activity attached.
# Sample the counters while asleep so pre-sleep frames cannot satisfy wake.
host_pid=$(device_adb shell pidof "$package")
attempts=$(companion_attempts)
route_rejections=$(companion_route_rejections)
presentation_errors=$(presentation_failures)
device_adb shell input keyevent KEYCODE_SLEEP
wait_for_power 'Asleep|Dozing'
sleep 7
wait_for_power 'Asleep|Dozing'
primary=$(frame_count 0)
previous=$(frame_count "$secondary")
device_adb shell input keyevent KEYCODE_WAKEUP
wait_for_power Awake
device_adb shell wm dismiss-keyguard
wait_for_frame 0 "$((primary + 1))"
wait_for_frame "$secondary" "$((previous + 1))"
# The host can probe before the paused companion resumes. Allow one
# replacement in that case, then require stability across another probe.
wake_attempts=$(companion_attempts)
echo "Activity wake companion launches: $((wake_attempts - attempts))"
test "$wake_attempts" -ge "$attempts"
test "$wake_attempts" -le "$((attempts + 1))"
check_activity_route "$wake_attempts"
sleep 6
check_activity_route "$wake_attempts"
test "$(device_adb shell pidof "$package")" == "$host_pid"
test "$(companion_route_rejections)" -eq "$route_rejections"
test "$(presentation_failures)" -eq "$presentation_errors"
check_companion_destination "$secondary"
capture_display thor-activity-wake

# R3 must switch transports even when the lower Activity is already linked
# and drawing; Activity-first is only the startup preference. Host touch
# Reconnect was exercised above, so use the host controller here.
activities=$(frame_count "$secondary")
device_adb shell input -d 0 keyevent KEYCODE_BUTTON_THUMBR
wait_for_frame "$secondary" "$((presentations + 1))" "Presentation on display"
wait_for_presentation_window "$secondary"
wait_for_display_top 0 "$package" android.app.NativeActivity
sleep 6
wait_for_presentation_window "$secondary"
wait_for_display_top 0 "$package" android.app.NativeActivity
test "$(companion_attempts)" -eq "$wake_attempts"
test "$(frame_count "$secondary")" -eq "$activities"
capture_display thor-activity-reconnect

check_solo_reconnect Activity-first

# The emulator has no personal files. Verify Android can open the system
# tree picker from Settings, then cancel without granting storage access.
device_adb shell mkdir -p /sdcard/Download/Roms
device_adb shell am force-stop "$package"
device_adb shell settings delete global overlay_display_devices
sleep 2
primary=$(frame_count 0)
device_adb shell am start --display 0 -n "$package/android.app.NativeActivity"
wait_for_frame 0 "$((primary + 1))"
device_adb shell input keyevent KEYCODE_DPAD_LEFT KEYCODE_BUTTON_A
sleep 1
for step in {1..10}; do device_adb shell input keyevent KEYCODE_DPAD_DOWN; done
sleep 1
capture_display rom-folder-settings
device_adb shell input keyevent KEYCODE_BUTTON_A
for attempt in {1..30}; do
  active_window=$(device_adb shell dumpsys window | grep -m1 'mCurrentFocus=' || true)
  [[ "$active_window" == *documentsui* ]] && break
  sleep 0.4
done
[[ "$active_window" == *documentsui* ]] || { echo "Missing folder picker"; exit 1; }
# Android's sparse system window is smaller than the game's own screens.
# Require the tree intent and focused provider, then validate the PNG itself.
device_adb logcat -d -s ActivityTaskManager:I | grep -F 'android.intent.action.OPEN_DOCUMENT_TREE'
sleep 3
device_adb exec-out screencap -p > captures/device/rom-folder-picker.png
python3 - <<'PYTHON'
import pathlib, struct, zlib
b = pathlib.Path("captures/device/rom-folder-picker.png").read_bytes()
assert b[:8] == bytes.fromhex("89504e470d0a1a0a") and b[12:16] == b"IHDR"
assert min(struct.unpack_from(">II", b, 16)) >= 240
pos = 8
while pos < len(b):
    n = struct.unpack_from(">I", b, pos)[0]
    end = pos + 8 + n
    assert zlib.crc32(b[pos+4:end]) == struct.unpack_from(">I", b, end)[0]
    pos = end + 4
assert pos == len(b) and b[-8:-4] == b"IEND"
PYTHON
# Depending on DocumentsUI, Back may first move up the directory tree.
# Never inject another Back once the picker relinquishes focus.
for attempt in {1..4}; do
  active_window=$(device_adb shell dumpsys window | grep -m1 'mCurrentFocus=' || true)
  [[ "$active_window" == *documentsui* ]] || break
  device_adb shell input keyevent KEYCODE_BACK
  sleep 1
done
wait_for_display_top 0 "$package" android.app.NativeActivity
sleep 2
capture_display rom-folder-return
if device_adb logcat -d -s RustStdoutStderr:V Romgi:V | grep -E 'pixels_per_point .* changed|Android request failed|panicked at'; then
  exit 1
fi
