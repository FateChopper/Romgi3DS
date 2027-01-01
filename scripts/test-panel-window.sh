#!/usr/bin/env bash
# Android 13 dumpsys window windows lists windows front to back. Remember
# whether a foreign overlay preceded the first live app window of each kind.
# Keep Presentation precedence so a stale Presentation still fails Activity.
function panel_window_state() {
  awk -v display="mDisplayId=$1" -v owner="package=$2" '
    function record() {
      if (!window || !surface || !visible || hidden) return
      if (overlay) {
        if (panel && !primary && !app) covered = 1
        return
      }
      if (!app) return
      if (primary && !presentation) host = 1
      if (!panel) return
      if (presentation && !shown) shown = covered ? "obscured" : "visible"
      if (!presentation && !activity) activity = covered ? "obscured" : "activity"
    }
    $1 == "Window" && $2 ~ /^#[0-9]+$/ {
      record()
      window = 1
      primary = panel = app = presentation = overlay = surface = visible = hidden = 0
      next
    }
    /mDisplayId=|package=/ {
      for (i = 1; i <= NF; i++) {
        if ($i == "mDisplayId=0") primary = 1
        if ($i == display) panel = 1
        if ($i == owner) app = 1
      }
    }
    /ty=(PRESENTATION|2037)([^[:alnum:]_]|$)/ { presentation = 1 }
    /ty=(APPLICATION_OVERLAY|2038)([^[:alnum:]_]|$)/ { overlay = 1 }
    /mHasSurface=true/ { surface = 1 }
    /isOnScreen=true|isVisible=true/ { visible = 1 }
    /isVisible=false/ { hidden = 1 }
    END {
      record()
      if (shown) print shown
      else if (activity) print activity
      else if (host) print "absent"
      else print "unknown"
    }
  '
}

# A retired companion and its replacement can use the same display. Require
# a new assignment and a subsequent first frame from that renderer. With
# logcat -v threadtime, fields 3 and 4 identify the process and thread.
# During recovery, require a new retirement by the requesting process
# before launch. The retirement and launch threads may differ. Reject
# even a short-lived Presentation. Both baselines are taken before cover.
# On wake, only count a match after the Activity frame count sampled asleep.
function companion_route_state() {
  awk -v display="$1" -v before="${2:-}" -v retired_before="${3:-}" -v frames_before="${4:-0}" '
    $0 ~ ("Retiring stale window on display " display "$") {
      retirements++
      retirement_pid = $3
    }
    /Opening the companion window on display [0-9]+$/ {
      requested = $NF
      request_pid = $3
      fresh_retirement = (retirements + 0 > retired_before + 0 &&
                          retirement_pid ~ /^[1-9][0-9]*$/ && retirement_pid == request_pid)
      assigned = ""
      drew = 0
    }
    /Native window on display [0-9]+, companion=true$/ {
      assigned = ""
      drew = 0
      if ($3 !~ /^[1-9][0-9]*$/ || $4 !~ /^[1-9][0-9]*$/ || $3 != request_pid) next
      renderer_tid = $4
      assigned = $(NF - 1)
      sub(/,$/, "", assigned)
    }
    $0 ~ ("Display " display " presented first frame$") {
      frames++
      if (frames > frames_before && assigned == display && $3 == request_pid && $4 == renderer_tid)
        drew = 1
    }
    $0 ~ ("Presentation on display " display " presented first frame$") { presentations++ }
    END {
      if (requested != display) print "wrong or missing request"
      else if (retired_before != "" && !fresh_retirement) print "missing fresh retirement before launch"
      else if (assigned != display) print "wrong or missing assignment"
      else if (!drew) print "missing frame after assignment"
      else if (before != "" && presentations + 0 != before) print "Presentation count changed"
      else print "activity"
    }
  '
}

# Synthetic Android 13 window records, ordered from front to back.
function test_panel_window() (
  set -euo pipefail
  local app=example.test foreign=example.test.other count=0 failures=0
  function fixture() {
    printf '  Window #%s Window{abc u0 private-title}:\n' "$1"
    printf '    mDisplayId=%s mOwnerUid=10000 package=%s\n' "$2" "$3"
    printf '    mAttrs={(0,0)(fillxfill) ty=%s}\n' "$4"
    printf '    mHasSurface=%s %s\n' "${5:-true}" "${6:-isVisible=true}"
  }
  function check() {
    local label=$1 expected=$2 state
    shift 2
    state=$(printf '%s\n' "$@" | panel_window_state 7 "$app")
    count=$((count + 1))
    if [[ "$state" != "$expected" ]]; then
      echo "Panel check failed ($label), expected $expected" >&2
      failures=$((failures + 1))
    fi
  }
  local type route panel host cover
  host=$(fixture 0 0 "$app" BASE_APPLICATION)
  for type in BASE_APPLICATION PRESENTATION 2037; do
    route=visible
    if [[ "$type" == BASE_APPLICATION ]]; then route=activity; fi
    panel=$(fixture 2 7 "$app" "$type")
    check "$type clear" "$route" "$host" "$panel"
    for cover in APPLICATION_OVERLAY 2038; do
      check "$type behind $cover" obscured "$(fixture 1 7 "$foreign" "$cover")" "$panel"
      check "$type above $cover" "$route" "$panel" "$(fixture 3 7 "$foreign" "$cover")"
    done
    check "$type other displays" "$route" "$(fixture 0 0 "$foreign" 2038)" \
      "$(fixture 1 70 "$foreign" APPLICATION_OVERLAY)" "$panel"
    check "$type hidden or retired" "$route" \
      "$(fixture 0 7 "$foreign" 2038 true 'isVisible=false isOnScreen=true')" \
      "$(fixture 1 7 "$foreign" APPLICATION_OVERLAY false)" "$panel"
    check "$type unrelated windows" "$route" "$(fixture 0 7 "$foreign" NAVIGATION_BAR)" \
      "$(fixture 1 7 "$app" APPLICATION_OVERLAY)" "$panel"
  done
  check "host only" absent "$host"
  check "other display only" unknown "$(fixture 1 70 "$app" PRESENTATION)"
  check "empty" unknown ""
  check "on-screen overlay" obscured "$(fixture 1 7 "$foreign" 2038 true isOnScreen=true)" "$panel"
  check "occluded is not absent" obscured "$host" "$(fixture 1 7 "$foreign" APPLICATION_OVERLAY)" "$panel"
  check "retired panel" absent "$host" "$(fixture 2 7 "$app" 2037 false)"
  check "hidden panel" absent "$host" "$(fixture 2 7 "$app" BASE_APPLICATION true isVisible=false)"
  check "stale Presentation" visible "$(fixture 1 7 "$app" BASE_APPLICATION)" "$panel"
  check "overlay between routes" obscured "$(fixture 0 7 "$app" BASE_APPLICATION)" \
    "$(fixture 1 7 "$foreign" 2038)" "$panel"
  local frames_before=0
  function check_route() {
    local expected=$1 baseline=$2 retired=$3 state
    shift 3
    state=$(printf '%s\n' "$@" | companion_route_state 7 "$baseline" "$retired" "$frames_before")
    count=$((count + 1))
    if [[ "$state" != "$expected" ]]; then
      echo "Companion check failed, expected $expected, got $state" >&2
      failures=$((failures + 1))
    fi
  }
  # Synthetic threadtime records. The launch and renderer run on different threads.
  local stamp="01-02 03:04:05.000" tag="I Romgi   : romgi::android:"
  local retire="$stamp 100 101 I Romgi   : romgi::display: Retiring stale window on display 7"
  local other_retire="${retire/100/200}"
  local launch="$stamp 100 100 $tag Opening the companion window on display 7"
  local assigned="$stamp 100 102 $tag Native window on display 7, companion=true"
  local frame="$stamp 100 102 $tag Display 7 presented first frame"
  local shown="$stamp 100 103 ${tag}:presentation: Presentation on display 7 presented first frame"
  check_route activity "" "" "$launch" "$assigned" "$frame"
  check_route "wrong or missing request" 0 "" "${launch}0" "$assigned" "$frame"
  check_route "wrong or missing assignment" 0 "" "$launch" "$assigned" "$frame" "$launch" "$frame"
  check_route "wrong or missing assignment" 0 "" "$launch" "${assigned/true/false}" "$frame"
  check_route "missing frame after assignment" 0 "" "$launch" "$frame" "$assigned" "${frame/7/70}"
  check_route activity 1 "" "$shown" "$launch" "$assigned" "${shown/7/70}" "$frame"
  check_route "Presentation count changed" 0 "" "$shown" "$launch" "$assigned" "$frame"
  check_route activity 0 0 "$retire" "$launch" "$assigned" "$frame"
  check_route activity 0 1 "$retire" "$retire" "$launch" "$assigned" "$frame"
  check_route activity 0 1 "$other_retire" "$retire" "$launch" "$assigned" "$frame"
  check_route "missing fresh retirement before launch" 0 0 "$other_retire" "$launch" "$assigned" "$frame"
  check_route "missing fresh retirement before launch" 0 1 "$retire" "$other_retire" "$launch" "$assigned" "$frame"
  check_route "missing fresh retirement before launch" 0 0 "${retire/100/1e2}" "$launch" "$assigned" "$frame"
  check_route "missing fresh retirement before launch" 0 1 "$retire" "$launch" "$assigned" "$frame"
  check_route "missing fresh retirement before launch" 0 0 "${retire}0" "$launch" "$assigned" "$frame"
  check_route "missing fresh retirement before launch" 0 0 "$launch" "$assigned" "$frame" "$retire"
  check_route "missing frame after assignment" 0 0 "$retire" "$launch" "$assigned" "${frame/102/101}"
  check_route "missing frame after assignment" 0 0 "$retire" "$launch" "$assigned" "${frame/100/200}"
  check_route "missing frame after assignment" 0 "" "$launch" "$assigned" "$frame" "${assigned/102/104}" "$frame"
  check_route activity 0 "" "$launch" "$assigned" "${frame/102/101}" "$frame"
  check_route "wrong or missing assignment" 0 "" "$launch" "${assigned#*android: }" "${frame#*android: }"
  check_route "wrong or missing assignment" 0 "" "$launch" "${assigned/100/200}" "${frame/100/200}"
  # A resumed companion can draw again without a new assignment.
  frames_before=1 check_route "missing frame after assignment" 0 "" "$launch" "$assigned" "$frame" "${frame/102/101}"
  frames_before=1 check_route activity 0 "" "$launch" "$assigned" "$frame" "$frame"
  frames_before=1 check_route activity 0 "" "$launch" "$assigned" "$frame" "$launch" "${assigned/102/104}" "${frame/102/104}"
  echo "Panel window checks: $count run, $failures failed"
  test "$failures" -eq 0
)
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  test_panel_window
fi
