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
  echo "Panel window checks: $count run, $failures failed"
  test "$failures" -eq 0
)
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  test_panel_window
fi
