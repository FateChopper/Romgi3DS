//! A display ID is assigned by Android, not by the model of the handheld.
//! A window counts as present only after an actual frame has reached EGL.
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub(crate) const GRACE: Duration = Duration::from_secs(5);
const COVER_WAIT: Duration = Duration::from_secs(3);
const RESUME_WAIT: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Display {
    pub id: i32,
    pub width: i32,
    pub height: i32,
}

impl Display {
    // Surface orientation can change while the device is waking up.
    pub fn is_thor_panel(self) -> bool {
        matches!((self.width, self.height), (1240, 1080) | (1080, 1240))
    }
}

// A display ID is a tie-breaker for this probe only. Never persist it in
// Retry: a panel can disappear or be assigned a different ID after wake.
pub(crate) struct DisplayProbe {
    pub here: i32,
    preferred: Option<i32>,
}

impl DisplayProbe {
    pub fn new(here: i32) -> Self {
        Self {
            here,
            preferred: None,
        }
    }

    pub fn prefer_live_peer(&mut self, peer: Option<&Panel>, now: Instant) {
        self.preferred = peer.filter(|p| p.frames.visible(now)).map(|p| p.display);
    }

    pub fn destinations(&self, screens: &mut Vec<Display>) {
        let here = self.here;
        // Android normally reserves display 0 for the primary panel. Some Thor
        // firmware revisions assign nonzero IDs to both built-in panels, though,
        // so only prefer display 0 when it is actually present. Otherwise keep
        // every other live display and let the geometry preference choose.
        let has_primary = screens.iter().any(|d| d.id == 0 && d.id != here);
        screens.retain(|d| d.id != here && (!has_primary || d.id == 0));
        // The Thor panel still outranks an attached TV. Break ties in favor
        // of a drawing peer on Reconnect, keeping Android's order otherwise.
        screens.sort_by_key(|d| (!d.is_thor_panel(), Some(d.id) != self.preferred));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameState {
    AwaitingFirst,
    Resuming,
    Ready,
    Lost { resume_deadline: Option<Instant> },
}

pub(crate) struct Frames {
    last: Instant,
    state: FrameState,
}

impl Default for Frames {
    fn default() -> Self {
        Self {
            last: Instant::now(),
            state: FrameState::AwaitingFirst,
        }
    }
}

impl Frames {
    pub fn presented(&mut self, now: Instant) -> bool {
        self.last = now;
        std::mem::replace(&mut self.state, FrameState::Ready) != FrameState::Ready
    }

    pub fn lost(&mut self) {
        if self.state == FrameState::Ready {
            self.state = FrameState::Lost {
                resume_deadline: None,
            };
        }
    }

    fn resume(&mut self, now: Instant) {
        // After a long pause the host may probe before the first new swap.
        // Only a previously drawing window earns this grace period. Further
        // lifecycle events cannot restart the timer without a successful swap.
        if matches!(self.state, FrameState::Lost { .. }) {
            self.last = now;
            self.state = FrameState::Resuming;
        }
    }

    pub fn stale(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last) >= GRACE
    }

    pub fn visible(&self, now: Instant) -> bool {
        self.state == FrameState::Ready && !self.stale(now)
    }
}

// An explicit reconnect switches transports even when swaps succeed behind
// a system overlay. After a disconnect, first retry the last working route.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Route {
    #[default]
    Activity,
    Presentation,
}

impl Route {
    pub fn alternate(self) -> Self {
        match self {
            Self::Activity => Self::Presentation,
            Self::Presentation => Self::Activity,
        }
    }
}

// A candidate may reject a Presentation or an Activity, or disappear while
// Android is opening it. Stop only when a route actually accepts the request.
// Return the last route tried so the reconnect loop retains its retry policy.
pub(crate) fn launch_candidates<E>(
    screens: impl IntoIterator<Item = Display>,
    presentation_requested: bool,
    automatic: bool,
    mut launch: impl FnMut(Display, Route) -> Result<bool, E>,
) -> Option<Route> {
    let mut attempted = None;
    for screen in screens.into_iter().take(6) {
        // During detection only the Thor panel prefers Presentation. A retry
        // that explicitly asks for it may try other displays too.
        if presentation_requested
            && (!automatic || screen.is_thor_panel())
            && matches!(launch(screen, Route::Presentation), Ok(true))
        {
            return Some(Route::Presentation);
        }
        attempted = Some(Route::Activity);
        if matches!(launch(screen, Route::Activity), Ok(true)) {
            break;
        }
    }
    attempted
}

// Keep the last transport even when a window stops drawing before the user
// selects Reconnect. A failed launch and an explicit switch both call for
// the alternate route, even across probes that find no awake destination.
#[derive(Default, Clone, Copy)]
pub(crate) enum Retry {
    #[default]
    Detect,
    Working(Route),
    Dormant(Route),
    Attempted(Route),
    Requested(Route),
}

impl Retry {
    pub fn observe(&mut self, dual: bool, peer: Option<Route>) {
        if !dual {
            // Solo cancels pending launches. Remember only a route already
            // confirmed by drawing in dual mode, never the outgoing peer.
            *self = match *self {
                Self::Working(route) | Self::Dormant(route) => Self::Dormant(route),
                _ => Self::Detect,
            };
        } else if let Some(route) = peer {
            *self = Self::Working(route);
        }
    }

    pub fn begin_probe(&mut self, manual: bool, activity_first: bool) -> Option<Route> {
        // The Java callback can be dropped on pause or find a sleeping
        // display. Latch the user's choice before queuing it. Repeated
        // presses without a new attempt must not undo the switch. R3 and
        // turning Dual screen back on in Settings both request this switch.
        if manual {
            if let Self::Working(route) | Self::Dormant(route) | Self::Attempted(route) = *self {
                *self = Self::Requested(route.alternate());
            }
        }
        match *self {
            // None lets Android choose by panel size. Only a manual probe
            // uses the route remembered from before solo mode.
            Self::Detect | Self::Dormant(_) => activity_first.then_some(Route::Activity),
            Self::Working(route) | Self::Requested(route) => Some(route),
            Self::Attempted(route) => Some(route.alternate()),
        }
    }

    pub fn record_attempt(&mut self, attempted: Option<Route>) {
        // A probe that finds no awake destination did not try a transport.
        // Keep the last working or attempted route across that wake interval.
        if let Some(route) = attempted {
            *self = Self::Attempted(route);
        }
    }
}

/// Private companion launch identity carried by the Android Intent. The
/// requested display is separate from the display Android actually assigns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ActivityLaunch {
    pub id: usize,
    pub display: i32,
}

// A replayed companion Intent can arrive before any host after process
// death. Only a launcher or Files window may start the download queue.
pub(crate) fn activity_session<T>(
    session: &mut Option<T>,
    launch: Option<ActivityLaunch>,
    start: impl FnOnce() -> T,
) -> Option<&mut T> {
    if launch.is_some() {
        session.as_mut()
    } else {
        Some(session.get_or_insert_with(start))
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    pub display: i32,
    pub frames: Frames,
    pub focused: bool,
    pub resumed: bool,
    host_resume: Option<Instant>,
    covered_at: Option<Instant>,
    next_probe: Option<Instant>,
    pub companion: bool,
    pub retired: bool,
    pub route: Route,
    // A generation, never a pointer. Ignore callbacks from superseded windows.
    pub request: Option<usize>,
    // Shared only by the owner and its automatically launched Activity.
    pub activity_launch: Option<usize>,
    #[cfg(target_os = "android")]
    pub clear_input: bool,
}

impl Panel {
    // The launcher and Files both create ordinary activities. A second
    // display must not acquire its own independent reconnect loop. A fresh
    // same-display launch takes over that display's role, while a misrouted
    // automatic launch must never replace a foreground activity.
    pub fn attach(
        panels: &mut HashMap<usize, Self>,
        display: i32,
        automatic: bool,
        dual: bool,
        busy_import: bool,
    ) -> Self {
        let mut incoming = Self {
            display,
            companion: automatic,
            ..Self::default()
        };
        // On disconnect the host can move onto its companion's display
        // or disappear before the companion sees its teardown. Replace all
        // occupants together. An orphan cannot confer a companion role.
        let mut replaced_host = false;
        for old in panels
            .values_mut()
            .filter(|p| !p.retired && p.display == display)
        {
            if automatic || busy_import {
                incoming.retired = true;
                return incoming;
            }
            replaced_host |= !old.companion;
            old.retired = true;
        }
        if dual && !replaced_host && panels.values().any(|p| !p.companion && !p.retired) {
            incoming.companion = true;
        }
        incoming
    }

    pub fn attach_activity(
        panels: &mut HashMap<usize, Self>,
        display: i32,
        launch: Option<ActivityLaunch>,
        dual: bool,
        busy_import: bool,
    ) -> Self {
        let mut panel = Self::attach(panels, display, launch.is_some(), dual, busy_import);
        if let Some(launch) = launch {
            // A task queued before Reconnect can arrive before the new
            // Presentation's first surface. It no longer owns this display.
            panel.activity_launch = Some(launch.id);
            // The requested destination can disappear while Android is
            // starting the task. A matching generation on the wrong screen
            // is not the selected companion; never let it claim the role.
            panel.retired |= !dual
                || launch.display != display
                || launch.display < 0
                || !panels.values().any(|owner| {
                    !owner.retired && !owner.companion && owner.activity_launch == Some(launch.id)
                });
        } else if !panel.retired && panel.companion {
            // The launcher supplied the second window. Cancel any queued
            // automatic launch before releasing the session lock. Keep the
            // request until the new activity draws so replace_presentation
            // can still dismiss the old Java window exactly once.
            for old in panels.values_mut() {
                if !old.retired && !old.companion {
                    old.activity_launch = None;
                } else if old.companion {
                    // The launcher chose the new lower window. A previous
                    // Activity or Presentation on another display may still
                    // be swapping, but must stop counting immediately.
                    old.retired = true;
                }
            }
        } else if !panel.retired {
            // A Presentation has no Activity launch ID. Retire it before
            // the new owner's first probe, even if its worker has not yet
            // seen the revoked token. Keep independently opened Activities.
            for old in panels.values_mut() {
                if old.companion
                    && (old.activity_launch.is_some() || old.route == Route::Presentation)
                {
                    old.retired = true;
                }
            }
        }
        panel
    }

    pub fn hero(&self, other: &Self) -> bool {
        self.display == 0 || (other.display != 0 && !self.companion)
    }

    pub fn owns_launch(&self, launch: usize) -> bool {
        !self.retired && !self.companion && self.activity_launch == Some(launch)
    }

    pub fn can_launch(&self, display: i32, launch: usize, token: Option<usize>) -> bool {
        self.owns_launch(launch) && self.resumed && self.display == display && self.request == token
    }

    pub fn can_close(&self) -> bool {
        !self.retired && !self.companion && self.request.is_none()
    }

    pub fn accepts(&self, token: usize) -> bool {
        self.owns_launch(token) && self.request == Some(token)
    }

    // A lower activity may be launched independently over a Presentation.
    // Invalidate its old surface before dismissing the Java window.
    pub fn replace_presentation(&mut self, peer: Route) -> bool {
        peer == Route::Activity && self.request.take().is_some()
    }

    pub fn pause_activity(panels: &mut HashMap<usize, Self>, id: usize, now: Instant) {
        let peer = panels.get_mut(&id).unwrap();
        if !peer.pause(now) || peer.retired {
            return;
        }
        // The host may still be waiting for its first launch check, or
        // watching a Presentation that this Activity just replaced. Bring
        // that check forward. Reconnect will recheck both windows at expiry.
        let display = peer.display;
        let deadline = now + COVER_WAIT;
        for host in panels.values_mut() {
            if host.resumed && !host.retired && !host.companion && host.display != display {
                host.next_probe = host.next_probe.map(|probe| probe.min(deadline));
            }
        }
    }

    fn pause(&mut self, now: Instant) -> bool {
        // Focus may move to the host while the controls are still visible.
        // A failed swap or TerminateWindow can precede Pause. Count a
        // recent real frame for cover timing even if its surface is gone.
        // AwaitingFirst and Resuming timestamps are not successful swaps.
        let covered = self.resumed
            && self.companion
            && self.route == Route::Activity
            && matches!(
                self.frames.state,
                FrameState::Ready | FrameState::Lost { .. }
            )
            && !self.frames.stale(now);
        if covered {
            self.covered_at = Some(now);
        }
        self.resumed = false;
        covered
    }

    pub fn resume_activity(panels: &mut HashMap<usize, Self>, id: usize, now: Instant) {
        let panel = panels.get_mut(&id).unwrap();
        let host_woke = !panel.retired && !panel.companion && !panel.resumed;
        panel.resume(now);
        if !host_woke {
            return;
        }
        // Another Pause/Resume can arrive before the first probe or before
        // the last lower frame expires. Only the first wake starts the wait.
        let here = panel.display;
        for peer in panels.values_mut() {
            if peer.companion
                && !peer.retired
                && !peer.resumed
                && peer.route == Route::Activity
                && peer.display != here
                && now > peer.frames.last
            {
                if let FrameState::Lost { resume_deadline } = &mut peer.frames.state {
                    resume_deadline.get_or_insert(now + RESUME_WAIT);
                }
            }
        }
    }

    fn resume(&mut self, now: Instant) {
        if !self.resumed {
            if !self.companion {
                self.host_resume = Some(now);
            } else if self.route == Route::Activity {
                self.frames.resume(now);
            }
        }
        self.covered_at = None;
        self.resumed = true;
    }

    fn recovery_deadline(&self, host_resume: Option<Instant>) -> Instant {
        // If the host also paused and resumed, the lower panel may simply
        // be waking up. Keep its normal frame lease in that case.
        let expiry = self.frames.last + GRACE;
        if let FrameState::Lost {
            resume_deadline: Some(deadline),
        } = self.frames.state
        {
            return expiry.max(deadline);
        }
        match (host_resume, self.covered_at) {
            (Some(wake), Some(pause)) if wake <= pause => expiry.min(pause + COVER_WAIT),
            _ => expiry,
        }
    }

    pub fn probe_due(&self, manual: bool, now: Instant) -> bool {
        self.resumed && (manual || self.next_probe.is_none_or(|deadline| now >= deadline))
    }

    // A covered companion can stay STARTED with a perfectly usable surface.
    // Stop renewing its frame lease until Resume and a fresh swap. A host
    // may still be visible while paused, and a Presentation has no Resume.
    pub fn update_visibility(&mut self, started: bool) -> bool {
        let active = started && (!self.companion || self.route != Route::Activity || self.resumed);
        if !active {
            self.frames.lost();
        }
        active
    }

    pub fn audible(&self, now: Instant) -> bool {
        !self.retired && self.frames.visible(now) && self.focused && self.resumed
    }

    pub fn any_audible(panels: &HashMap<usize, Self>, now: Instant) -> bool {
        panels.values().any(|panel| panel.audible(now))
    }

    // The lower Activity can swap and pause between two host frames. Keep
    // that route for Reconnect even during Resume, without treating it as
    // linked or audible. A currently drawing peer always takes precedence.
    pub fn drawn_peer<'a>(
        &self,
        panels: &'a HashMap<usize, Self>,
        now: Instant,
    ) -> Option<&'a Self> {
        panels
            .values()
            .filter(|p| {
                p.companion
                    && !p.retired
                    && p.display != self.display
                    && p.frames.state != FrameState::AwaitingFirst
            })
            .max_by_key(|p| p.frames.visible(now))
    }

    pub fn linked(&self, panels: &HashMap<usize, Self>, now: Instant) -> bool {
        !self.retired
            && self.frames.visible(now)
            && panels
                .values()
                .any(|p| !p.retired && p.display != self.display && p.frames.visible(now))
    }

    // The host can re-enable dual mode before the companion sees it off.
    // Retire peers under the session lock, keeping independent owners alive.
    // Each host must dismiss its own Java window on its own UI callback.
    pub fn disable_dual(panels: &mut HashMap<usize, Self>, id: usize) -> bool {
        for panel in panels.values_mut() {
            panel.activity_launch = None;
            if panel.companion {
                panel.retired = true;
            }
        }
        panels.get_mut(&id).unwrap().request.take().is_some()
    }

    pub fn reconnect(
        panels: &mut HashMap<usize, Self>,
        id: usize,
        manual: bool,
        now: Instant,
    ) -> bool {
        let owner = &panels[&id];
        if owner.retired || owner.companion || !owner.resumed {
            return false;
        }
        let here = owner.display;
        let host_resume = owner.host_resume;
        let mut next_probe = now + GRACE;
        let mut empty = true;
        for (&key, other) in panels.iter_mut() {
            if key == id || other.retired {
                continue;
            }
            // An explicit reconnect also reconciles independent windows
            // launched while dual mode was off. Never revive a background
            // owner just because the other display still has a visible task.
            // Android can move the host into a live companion's display
            // when the original panel disappears. That companion's fresh
            // frames no longer count as a second screen and must not block
            // discovery. Independent owners still require manual takeover.
            let deadline = other.recovery_deadline(host_resume);
            if manual || other.companion && (other.display == here || now >= deadline) {
                #[cfg(target_os = "android")]
                if !manual {
                    if other.display == here {
                        log::info!("Retiring companion sharing the host's display {here}");
                    } else {
                        log::info!("Retiring stale window on display {}", other.display);
                    }
                }
                other.retired = true;
            } else {
                // Check at lease expiry even if this probe ran just before it.
                // A stale independent owner would keep the probe due forever.
                if other.companion {
                    next_probe = next_probe.min(deadline);
                    // Notice a subsequent Pause promptly. Only a retained
                    // Activity can shorten this check, never a new launch.
                    if other.route == Route::Activity && other.resumed {
                        next_probe = next_probe.min(now + COVER_WAIT);
                    }
                }
                empty = false;
            }
        }
        panels.get_mut(&id).unwrap().next_probe = Some(next_probe);
        empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_session_rejects_cold_companion_and_reuses_the_host_queue() {
        let launch = Some(ActivityLaunch { id: 8, display: 7 });
        let mut session = None;
        let unexpected = || panic!("companion or replacement started another queue");
        assert!(activity_session(&mut session, launch, unexpected).is_none());
        let host = activity_session(&mut session, None, Vec::new).unwrap();
        host.push((41, 25)); // An existing job waiting at 25% on TorBox.
        for incoming in [launch, None, launch] {
            let queue = activity_session(&mut session, incoming, unexpected).unwrap();
            assert_eq!(queue, &[(41, 25)]);
        }
    }

    #[test]
    fn prefer_handheld_over_external_screen_in_either_orientation() {
        let hdmi = Display {
            id: 2,
            width: 1920,
            height: 1080,
        };
        let main = Display { id: 0, ..hdmi };
        for (width, height) in [(1240, 1080), (1080, 1240)] {
            let lower = Display {
                id: 9,
                width,
                height,
            };
            assert!(lower.is_thor_panel());
            assert!(!hdmi.is_thor_panel());
            let mut screens = vec![main, hdmi, lower];
            DisplayProbe::new(0).destinations(&mut screens);
            assert_eq!(screens, [lower, hdmi]);
            let mut screens = vec![hdmi, lower, main];
            DisplayProbe::new(9).destinations(&mut screens);
            assert_eq!(screens, [main]);

            // A firmware that numbers both built-in panels nonzero must still
            // expose the other panel instead of reporting no destination.
            let mut screens = vec![
                Display { id: 2, ..hdmi },
                Display {
                    id: 9,
                    width,
                    height,
                },
            ];
            DisplayProbe::new(2).destinations(&mut screens);
            assert_eq!(
                screens,
                [Display {
                    id: 9,
                    width,
                    height
                }]
            );
        }
    }

    #[test]
    fn rejected_or_exceptional_presentation_falls_back_to_the_same_display() {
        let first = Display {
            id: 9,
            width: 1240,
            height: 1080,
        };
        let second = Display { id: 2, ..first };
        for failure in [Ok(false), Err("presentation unavailable")] {
            let mut calls = Vec::new();
            let attempted = launch_candidates([first, second], true, true, |screen, route| {
                calls.push((screen.id, route));
                match route {
                    Route::Presentation => failure,
                    Route::Activity => Ok(true),
                }
            });
            assert_eq!(attempted, Some(Route::Activity));
            assert_eq!(calls, [(9, Route::Presentation), (9, Route::Activity)]);
        }
    }

    #[test]
    fn failed_activity_continues_to_next_ranked_display() {
        let thor = Display {
            id: 9,
            width: 1080,
            height: 1240,
        };
        let hdmi = Display {
            id: 2,
            width: 1920,
            height: 1080,
        };
        let extra = Display { id: 5, ..hdmi };
        let mut screens = vec![hdmi, thor, extra];
        DisplayProbe::new(0).destinations(&mut screens);
        for failure in [Ok(false), Err("startActivity failed")] {
            let mut calls = Vec::new();
            let attempted = launch_candidates(screens.clone(), true, true, |screen, route| {
                calls.push((screen.id, route));
                if screen.id == thor.id {
                    failure
                } else {
                    Ok(true)
                }
            });
            assert_eq!(attempted, Some(Route::Activity));
            assert_eq!(
                calls,
                [
                    (9, Route::Presentation),
                    (9, Route::Activity),
                    (2, Route::Activity)
                ]
            );
        }
    }

    #[test]
    fn accepted_presentation_stops_launches_and_explicit_routes_are_respected() {
        let screen = Display {
            id: 2,
            width: 1920,
            height: 1080,
        };
        let thor = Display {
            width: 1240,
            height: 1080,
            ..screen
        };
        for (candidate, presentation_requested, automatic, expected) in [
            (screen, true, false, Route::Presentation),
            (screen, true, true, Route::Activity),
            (thor, true, true, Route::Presentation),
            (thor, false, false, Route::Activity),
        ] {
            let mut calls = Vec::new();
            let attempted = launch_candidates(
                [candidate, candidate],
                presentation_requested,
                automatic,
                |_, route| {
                    calls.push(route);
                    Ok::<_, ()>(true)
                },
            );
            assert_eq!(attempted, Some(expected));
            assert_eq!(calls, [expected]);
        }
    }

    #[test]
    fn empty_probe_does_not_consume_a_retry_and_attempts_stay_bounded() {
        let screen = Display {
            id: 9,
            width: 1240,
            height: 1080,
        };
        let mut calls = 0;
        let attempted = launch_candidates([], true, true, |_, _| {
            calls += 1;
            Err::<bool, _>(())
        });
        assert_eq!(attempted, None);
        assert_eq!(calls, 0);
        let attempted = launch_candidates([screen; 7], true, true, |_, _| {
            calls += 1;
            Err::<bool, _>(())
        });
        assert_eq!(attempted, Some(Route::Activity));
        assert_eq!(calls, 12);
        assert_eq!(
            Retry::Attempted(attempted.unwrap()).begin_probe(false, false),
            Some(Route::Presentation)
        );
    }

    #[test]
    fn stopped_failed_and_stalled_panels_allow_recovery() {
        let mut frames = Frames::default();
        let now = Instant::now();
        assert!(!frames.visible(now) && !frames.stale(now));
        assert!(frames.stale(now + GRACE));
        assert!(frames.presented(now));
        assert!(!frames.presented(now));
        assert!(frames.visible(now));
        frames.lost();
        assert!(!frames.visible(now));
        assert!(frames.presented(now));
        assert!(!frames.visible(now + GRACE));
        assert!(frames.stale(now + GRACE));
    }

    fn add(panels: &mut HashMap<usize, Panel>, id: usize, display: i32, auto: bool) {
        let mut panel = Panel::attach(panels, display, auto, true, false);
        panel.resumed = true;
        panel.focused = true;
        panels.insert(id, panel);
    }

    #[test]
    fn audio_tracks_failed_swaps_retirement_and_recovery_across_panels() {
        let now = Instant::now();
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        add(&mut panels, 2, 4, true);
        for panel in panels.values_mut() {
            panel.frames.presented(now);
        }
        panels.get_mut(&1).unwrap().frames.lost();
        assert!(Panel::any_audible(&panels, now));
        panels.get_mut(&2).unwrap().retired = true;
        assert!(!Panel::any_audible(&panels, now));
        panels.get_mut(&1).unwrap().frames.presented(now);
        assert!(Panel::any_audible(&panels, now));
        panels.get_mut(&1).unwrap().frames.lost();
        assert!(!Panel::any_audible(&panels, now));
    }

    #[test]
    fn unrelated_launcher_start_and_covered_secondary_recover_on_the_same_display() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        add(&mut panels, 2, 9, true);
        add(&mut panels, 3, 9, false);
        assert!(panels[&2].retired && panels[&3].companion);
        let now = Instant::now();
        panels.get_mut(&1).unwrap().frames.presented(now);
        assert!(!panels[&1].linked(&panels, now));
        panels.get_mut(&3).unwrap().frames.presented(now);
        assert!(panels[&1].linked(&panels, now));
        assert!(panels[&3].audible(now));
        panels.get_mut(&3).unwrap().frames.lost();
        assert!(!panels[&1].linked(&panels, now));
        assert!(!Panel::reconnect(&mut panels, 1, false, now));
        assert!(Panel::reconnect(&mut panels, 1, false, now + GRACE));
        assert!(panels[&3].retired);
        add(&mut panels, 4, 9, true);
        panels.get_mut(&1).unwrap().frames.presented(now + GRACE);
        assert!(!panels[&1].linked(&panels, now + GRACE));
        panels.get_mut(&4).unwrap().frames.presented(now + GRACE);
        assert!(panels[&1].linked(&panels, now + GRACE));
    }

    #[test]
    fn paused_companion_cannot_keep_a_covered_surface_linked() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        let launch = Instant::now();
        let host = panels.get_mut(&1).unwrap();
        host.resumed = false;
        host.resume(launch);
        assert!(host.probe_due(false, launch));
        assert!(Panel::reconnect(&mut panels, 1, false, launch));
        add(&mut panels, 2, 4, true);
        let now = launch + Duration::from_millis(10);
        panels.get_mut(&1).unwrap().frames.presented(now);
        let peer = panels.get_mut(&2).unwrap();
        peer.frames.presented(now);
        peer.focused = false;
        assert!(peer.update_visibility(true));
        assert!(peer.frames.visible(now));
        peer.resumed = false;
        assert!(!peer.update_visibility(true));
        assert!(!panels[&1].linked(&panels, now));
        // The first scheduled probe lands 10 ms before the last swap expires.
        let early = launch + GRACE;
        let expiry = now + GRACE;
        assert!(panels[&1].probe_due(false, early));
        assert!(!Panel::reconnect(&mut panels, 1, false, early));
        assert!(!panels[&2].retired);
        assert!(!panels[&1].probe_due(false, expiry - Duration::from_millis(1)));
        assert!(panels[&1].probe_due(false, expiry));
        assert!(Panel::reconnect(&mut panels, 1, false, expiry));
        assert!(panels[&2].retired);
        assert!(!panels[&1].probe_due(false, expiry));
        assert!(panels[&1].probe_due(false, expiry + GRACE));
    }

    #[test]
    fn early_cover_after_first_frame_advances_the_initial_probe() {
        for automatic in [false, true] {
            let mut panels = HashMap::new();
            let mut host = Panel::attach_activity(&mut panels, 0, None, true, false);
            let launch = Instant::now();
            host.resume(launch);
            panels.insert(1, host);
            assert!(Panel::reconnect(&mut panels, 1, false, launch));
            panels.get_mut(&1).unwrap().activity_launch = Some(7);
            let task = automatic.then_some(ActivityLaunch { id: 7, display: 9 });
            let mut peer = Panel::attach_activity(&mut panels, 9, task, true, false);
            let frame = launch + Duration::from_millis(100);
            peer.resume(frame);
            peer.frames.presented(frame);
            panels.insert(2, peer);
            panels.get_mut(&1).unwrap().frames.presented(frame);
            assert!(panels[&1].linked(&panels, frame));
            let pause = frame + Duration::from_millis(100);
            Panel::pause_activity(&mut panels, 2, pause);
            assert!(!panels.get_mut(&2).unwrap().update_visibility(true));
            assert!(!panels[&1].linked(&panels, pause));
            let due = pause + COVER_WAIT;
            assert!(!panels[&1].probe_due(false, due - Duration::from_millis(1)));
            assert!(panels[&1].probe_due(false, due));
            assert!(Panel::reconnect(&mut panels, 1, false, due));
            assert!(panels[&2].retired);
            assert!(!panels[&1].probe_due(false, launch + GRACE));
            assert!(panels[&1].probe_due(false, due + GRACE));
        }
    }

    #[test]
    fn lower_surface_loss_just_before_pause_still_schedules_cover_recovery() {
        let mut panels = HashMap::new();
        let launch = Instant::now();
        let mut host = Panel::default();
        host.resume(launch);
        panels.insert(1, host);
        assert!(Panel::reconnect(&mut panels, 1, false, launch));
        add(&mut panels, 2, 9, true);
        let frame = launch + Duration::from_millis(100);
        for panel in panels.values_mut() {
            panel.frames.presented(frame);
        }
        assert!(panels[&1].linked(&panels, frame));
        // A failed EGL swap can invalidate the surface before Android's Pause.
        panels.get_mut(&2).unwrap().frames.lost();
        let pause = frame + Duration::from_millis(50);
        Panel::pause_activity(&mut panels, 2, pause);
        assert!(!panels.get_mut(&2).unwrap().update_visibility(true));
        assert!(!panels[&1].linked(&panels, pause));
        let due = pause + COVER_WAIT;
        assert!(!panels[&1].probe_due(false, due - Duration::from_millis(1)));
        assert!(panels[&1].probe_due(false, due));
        assert!(Panel::reconnect(&mut panels, 1, false, due));
        assert!(panels[&2].retired);
        assert!(!panels[&1].probe_due(false, due + COVER_WAIT));
    }

    #[test]
    fn lower_surface_loss_cannot_turn_a_resume_timestamp_into_a_swap() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        add(&mut panels, 2, 9, true);
        let frame = Instant::now();
        let lower = panels.get_mut(&2).unwrap();
        lower.frames.presented(frame);
        assert!(lower.pause(frame));
        assert!(!lower.update_visibility(true));
        let wake = frame + 2 * GRACE;
        lower.resume(wake);
        lower.frames.lost();
        assert!(!lower.pause(wake));
        assert!(!lower.frames.visible(wake));
        assert_eq!(lower.recovery_deadline(Some(frame)), wake + GRACE);
    }

    #[test]
    fn early_cover_needs_a_live_peer_and_is_rechecked_before_replacement() {
        for (drew, retired, resume) in [
            (false, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            let mut panels = HashMap::new();
            let mut host = Panel::default();
            let launch = Instant::now();
            host.resume(launch);
            host.frames.presented(launch);
            panels.insert(1, host);
            assert!(Panel::reconnect(&mut panels, 1, false, launch));
            add(&mut panels, 2, 9, true);
            let frame = launch + Duration::from_millis(100);
            let peer = panels.get_mut(&2).unwrap();
            if drew {
                peer.frames.presented(frame);
            }
            peer.retired = retired;
            Panel::pause_activity(&mut panels, 2, frame);
            let peer = panels.get_mut(&2).unwrap();
            assert!(!peer.update_visibility(true));
            let check = frame + COVER_WAIT;
            if resume {
                peer.resume(check - Duration::from_millis(1));
                assert!(panels[&1].probe_due(false, check));
                assert!(!Panel::reconnect(&mut panels, 1, false, check));
                assert!(!panels[&2].retired);
                assert!(!panels[&1].linked(&panels, check));
            } else {
                assert!(!panels[&1].probe_due(false, check));
                assert!(panels[&1].probe_due(false, launch + GRACE));
            }
        }
    }

    #[test]
    fn covered_activity_recovers_three_seconds_after_pause_once() {
        for automatic in [false, true] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 9, automatic);
            let start = Instant::now();
            let host = panels.get_mut(&1).unwrap();
            host.pause(start);
            host.resume(start);
            let frame = start + GRACE;
            let peer = panels.get_mut(&2).unwrap();
            peer.focused = false;
            peer.frames.presented(frame);
            assert!(peer.update_visibility(true));
            assert!(!Panel::reconnect(&mut panels, 1, false, frame));

            // Settings takes the lower Activity out of Resume. A late Pause
            // and then Stop must neither shorten nor renew its waiting time.
            let pause = frame + Duration::from_millis(400);
            let peer = panels.get_mut(&2).unwrap();
            peer.pause(pause);
            assert!(!peer.update_visibility(true));
            peer.pause(pause + Duration::from_secs(1));
            assert!(!peer.update_visibility(false));
            let early = frame + Duration::from_secs(3);
            assert!(panels[&1].probe_due(false, early));
            assert!(!Panel::reconnect(&mut panels, 1, false, early));
            let due = pause + Duration::from_secs(3);
            assert!(!panels[&1].probe_due(false, due - Duration::from_millis(1)));
            assert!(panels[&1].probe_due(false, due));
            assert!(Panel::reconnect(&mut panels, 1, false, due));
            assert!(panels[&2].retired);
            assert!(!panels[&1].probe_due(false, due + Duration::from_secs(3)));
            assert!(panels[&1].probe_due(false, due + GRACE));
        }
    }

    #[test]
    fn covered_activity_keeps_normal_grace_on_wake_or_resume() {
        for wake_host in [true, false] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 9, true);
            let now = Instant::now();
            let host = panels.get_mut(&1).unwrap();
            host.pause(now);
            host.resume(now);
            let peer = panels.get_mut(&2).unwrap();
            peer.frames.presented(now);
            peer.pause(now);
            assert!(!peer.update_visibility(true));
            let early = now + Duration::from_secs(3);
            if wake_host {
                let host = panels.get_mut(&1).unwrap();
                host.pause(now);
                assert!(!host.probe_due(true, early));
                assert!(!Panel::reconnect(&mut panels, 1, false, early));
                panels.get_mut(&1).unwrap().resume(early);
            } else {
                peer.resume(early);
            }
            assert!(!Panel::reconnect(&mut panels, 1, false, early));
            assert!(!panels[&2].retired);
            let expiry = if wake_host { now } else { early } + GRACE;
            assert!(Panel::reconnect(&mut panels, 1, false, expiry));
        }
    }

    #[test]
    fn activity_replacement_keeps_the_full_launch_cooldown() {
        for manual in [true, false] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 9, true);
            let now = Instant::now();
            let peer = panels.get_mut(&2).unwrap();
            peer.focused = false;
            peer.frames.presented(now);
            assert!(!Panel::reconnect(&mut panels, 1, false, now + COVER_WAIT));
            let replace = now + if manual { COVER_WAIT } else { GRACE };
            assert!(Panel::reconnect(&mut panels, 1, manual, replace));
            assert!(!panels[&1].probe_due(false, replace + COVER_WAIT));
            assert!(panels[&1].probe_due(false, replace + GRACE));
        }
    }

    #[test]
    fn host_wake_just_before_frame_expiry_still_allows_companion_resume() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        add(&mut panels, 2, 9, true);
        let now = Instant::now();
        for panel in panels.values_mut() {
            panel.frames.presented(now);
            panel.pause(now);
            panel.update_visibility(false);
        }
        let wake = now + GRACE - Duration::from_millis(100);
        Panel::resume_activity(&mut panels, 1, wake);
        assert!(!Panel::reconnect(&mut panels, 1, false, now + GRACE));
        assert!(panels[&1].probe_due(false, wake + RESUME_WAIT));
        assert!(Panel::reconnect(&mut panels, 1, false, wake + RESUME_WAIT));
    }

    #[test]
    fn interrupted_host_wake_cannot_restart_the_companion_wait_before_expiry() {
        for early_probe in [false, true] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 4, true);
            let frame = Instant::now();
            for id in [1, 2] {
                panels.get_mut(&id).unwrap().frames.presented(frame);
                Panel::pause_activity(&mut panels, id, frame);
                assert!(!panels.get_mut(&id).unwrap().update_visibility(false));
            }

            // The host briefly wakes before the old frame expires. Android
            // may pause it again before it has a chance to probe the peer.
            let wake = frame + GRACE - Duration::from_millis(500);
            Panel::resume_activity(&mut panels, 1, wake);
            if early_probe {
                assert!(!Panel::reconnect(&mut panels, 1, false, wake));
            }
            Panel::pause_activity(&mut panels, 1, wake + Duration::from_millis(100));
            let second = wake + Duration::from_millis(400);
            Panel::resume_activity(&mut panels, 1, second);
            panels.get_mut(&1).unwrap().frames.presented(second);
            let expiry = frame + GRACE;
            assert!(!Panel::reconnect(&mut panels, 1, false, expiry));
            assert!(!panels[&1].linked(&panels, expiry));
            let deadline = wake + RESUME_WAIT;
            assert!(!panels[&1].probe_due(false, deadline - Duration::from_millis(1)));
            assert!(panels[&1].probe_due(false, deadline));
            assert!(Panel::reconnect(&mut panels, 1, false, deadline));
            assert!(panels[&2].retired);
            assert!(!panels[&1].probe_due(false, deadline + COVER_WAIT));
        }
    }

    #[test]
    fn fresh_swap_before_expiry_prevents_replacement_and_moves_the_next_probe() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        add(&mut panels, 2, 4, true);
        let now = Instant::now();
        let peer = panels.get_mut(&2).unwrap();
        peer.route = Route::Presentation;
        peer.frames.presented(now);
        let midway = now + GRACE / 2;
        assert!(panels[&1].probe_due(false, midway));
        assert!(!Panel::reconnect(&mut panels, 1, false, midway));
        let expiry = now + GRACE;
        let swap = expiry - Duration::from_millis(1);
        panels.get_mut(&2).unwrap().frames.presented(swap);
        assert!(panels[&1].probe_due(false, expiry));
        assert!(!Panel::reconnect(&mut panels, 1, false, expiry));
        assert!(!panels[&2].retired);
        assert!(!panels[&1].probe_due(false, expiry + GRACE / 2));
        assert!(panels[&1].probe_due(false, swap + GRACE));
        assert!(Panel::reconnect(&mut panels, 1, false, swap + GRACE));
    }

    #[test]
    fn stale_independent_owner_neither_retires_nor_causes_continuous_probes() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        let other = Panel::attach(&mut panels, 4, false, false, false);
        panels.insert(2, other);
        let now = Instant::now() + GRACE;
        assert!(panels[&1].probe_due(false, now));
        assert!(!Panel::reconnect(&mut panels, 1, false, now));
        assert!(!panels[&2].retired);
        assert!(!panels[&1].probe_due(false, now + GRACE / 2));
        assert!(panels[&1].probe_due(false, now + GRACE));
    }

    #[test]
    fn host_first_wake_keeps_the_paused_activity_until_resume_and_a_real_swap() {
        for automatic in [false, true] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 9, automatic);
            let before = Instant::now();
            let wake = before + 2 * GRACE;
            for panel in panels.values_mut() {
                panel.frames.presented(before);
                panel.resumed = false;
                assert!(!panel.update_visibility(false));
            }
            Panel::resume_activity(&mut panels, 1, wake);
            panels.get_mut(&1).unwrap().frames.presented(wake);
            assert!(!Panel::reconnect(&mut panels, 1, false, wake));
            assert!(!panels[&2].retired);
            assert!(panels[&2].frames.stale(wake));
            assert!(!panels[&2].audible(wake));
            assert!(!panels[&1].linked(&panels, wake));
            let resume = wake + Duration::from_millis(750);
            panels.get_mut(&2).unwrap().resume(resume);
            let check = wake + Duration::from_secs(1);
            assert!(!Panel::reconnect(&mut panels, 1, false, check));
            assert!(!panels[&2].audible(check));
            assert!(!panels[&1].linked(&panels, check));
            assert!(panels.get_mut(&2).unwrap().frames.presented(check));
            assert!(panels[&2].audible(check));
            assert!(panels[&1].linked(&panels, check));
        }
    }

    #[test]
    fn host_first_wait_is_bounded_even_across_repeated_resumes() {
        for manual in [false, true] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 9, true);
            let before = Instant::now();
            let wake = before + 2 * GRACE;
            let peer = panels.get_mut(&2).unwrap();
            peer.frames.presented(before);
            peer.resumed = false;
            assert!(!peer.update_visibility(true));
            panels.get_mut(&1).unwrap().resumed = false;
            Panel::resume_activity(&mut panels, 1, wake);
            let midway = wake + Duration::from_millis(500);
            assert!(!Panel::reconnect(&mut panels, 1, false, midway));
            Panel::resume_activity(&mut panels, 1, midway);
            Panel::pause_activity(&mut panels, 1, midway);
            Panel::resume_activity(&mut panels, 1, midway);
            let deadline = wake + Duration::from_secs(1);
            assert!(!panels[&1].probe_due(false, deadline - Duration::from_millis(1)));
            assert!(panels[&1].probe_due(false, deadline));
            assert!(panels[&1].probe_due(true, midway));
            let probe = if manual { midway } else { deadline };
            assert!(Panel::reconnect(&mut panels, 1, manual, probe));
            assert!(panels[&2].retired);
        }
    }

    #[test]
    fn host_first_wait_excludes_moved_undrawn_and_presentation_peers() {
        for (moved, drew, route) in [
            (true, true, Route::Activity),
            (false, false, Route::Activity),
            (false, true, Route::Presentation),
        ] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 9, true);
            let before = Instant::now();
            let wake = before + 2 * GRACE;
            let peer = panels.get_mut(&2).unwrap();
            peer.route = route;
            if drew {
                peer.frames.presented(before);
            }
            peer.resumed = false;
            assert!(!peer.update_visibility(false));
            panels.get_mut(&1).unwrap().resumed = false;
            Panel::resume_activity(&mut panels, 1, wake);
            if moved {
                panels.get_mut(&1).unwrap().display = 9;
            }
            assert!(Panel::reconnect(&mut panels, 1, false, wake));
            assert!(panels[&2].retired);
        }
    }

    #[test]
    fn resumed_companion_survives_probe_before_its_first_wake_swap() {
        for automatic in [false, true] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 9, automatic);
            let before = Instant::now();
            let wake = before + 2 * GRACE;
            let peer = panels.get_mut(&2).unwrap();
            assert!(peer.companion);
            peer.frames.presented(before);
            peer.resumed = false;
            assert!(!peer.update_visibility(true));
            peer.resume(wake);
            assert!(peer.update_visibility(true));
            assert!(!peer.audible(wake));
            panels.get_mut(&1).unwrap().frames.presented(wake);
            assert!(!panels[&1].linked(&panels, wake));
            assert!(!Panel::reconnect(&mut panels, 1, false, wake));
            assert!(!panels[&2].retired);
            let drawn = wake + Duration::from_millis(750);
            assert!(panels.get_mut(&2).unwrap().frames.presented(drawn));
            assert!(panels[&1].linked(&panels, drawn));
            assert!(!Panel::reconnect(&mut panels, 1, false, wake + GRACE));
        }
    }

    #[test]
    fn resumed_companion_gets_only_one_grace_interval_per_successful_frame() {
        for manual in [false, true] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 9, true);
            let before = Instant::now();
            let wake = before + 2 * GRACE;
            let peer = panels.get_mut(&2).unwrap();
            peer.frames.presented(before);
            peer.resumed = false;
            assert!(!peer.update_visibility(false));
            peer.resume(wake);
            assert!(peer.update_visibility(true));
            let midway = wake + GRACE / 2;
            peer.resume(midway);
            assert!(panels[&1].probe_due(false, midway));
            assert!(!Panel::reconnect(&mut panels, 1, false, midway));
            let peer = panels.get_mut(&2).unwrap();
            peer.resumed = false;
            assert!(!peer.update_visibility(true));
            peer.resume(midway);
            assert!(peer.update_visibility(true));
            assert!(!panels[&1].probe_due(false, midway));
            let probe = if manual { midway } else { wake + GRACE };
            assert!(panels[&1].probe_due(manual, probe));
            assert!(Panel::reconnect(&mut panels, 1, manual, probe));
            assert!(panels[&2].retired);
        }
    }

    #[test]
    fn undrawn_launch_and_duplicate_resume_cannot_defer_stale_recovery() {
        for drew in [false, true] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 9, true);
            let before = Instant::now();
            let peer = panels.get_mut(&2).unwrap();
            if drew {
                peer.frames.presented(before);
                peer.frames.lost(); // EGL failed while still resumed.
            } else {
                peer.resumed = false;
                assert!(!peer.update_visibility(false));
            }
            let deadline = before + GRACE;
            peer.resume(deadline);
            assert!(Panel::reconnect(&mut panels, 1, false, deadline));
            assert!(panels[&2].retired);
        }
    }

    #[test]
    fn only_a_resumed_activity_companion_needs_a_fresh_frame_after_pause() {
        let mut peer = Panel {
            companion: true,
            ..Panel::default()
        };
        let now = Instant::now();
        peer.frames.presented(now);
        assert!(!peer.update_visibility(true));
        peer.resumed = true;
        assert!(peer.update_visibility(true));
        assert!(!peer.frames.visible(now));
        assert!(peer.frames.presented(now));
        peer.resumed = false;
        peer.route = Route::Presentation;
        assert!(peer.update_visibility(true));
        peer.route = Route::Activity;
        peer.companion = false;
        assert!(peer.update_visibility(true));
        assert!(peer.frames.visible(now));
        assert!(!peer.update_visibility(false));
        assert!(!peer.frames.visible(now));
    }

    #[test]
    fn launcher_replaces_hidden_owner_but_neither_misrouting_nor_home_revives_it() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        add(&mut panels, 2, 0, true);
        assert!(panels[&2].retired && !panels[&1].retired);
        add(&mut panels, 3, 9, false);
        assert!(panels[&3].companion);
        panels.get_mut(&1).unwrap().resumed = false;
        let later = Instant::now() + GRACE;
        assert!(!Panel::reconnect(&mut panels, 1, false, later));
        assert!(!Panel::reconnect(&mut panels, 3, false, later));
        add(&mut panels, 4, 0, false);
        assert!(panels[&1].retired && !panels[&4].companion);
        assert!(Panel::reconnect(&mut panels, 4, true, later));
        assert!(panels[&3].retired && !panels[&4].retired);
    }

    #[test]
    fn disabling_dual_retires_peers_before_the_next_worker_frame() {
        for route in [Route::Activity, Route::Presentation] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 4, true);
            let now = Instant::now();
            let owner = panels.get_mut(&1).unwrap();
            owner.activity_launch = Some(11);
            owner.request = (route == Route::Presentation).then_some(11);
            owner.frames.presented(now);
            let peer = panels.get_mut(&2).unwrap();
            peer.route = route;
            peer.frames.presented(now);
            assert!(panels[&1].linked(&panels, now));
            let close = Panel::disable_dual(&mut panels, 1);
            assert_eq!(close, route == Route::Presentation);
            assert!(!Panel::disable_dual(&mut panels, 1));
            assert!(panels[&2].retired && !panels[&2].audible(now));
            assert!(!panels[&1].linked(&panels, now));
            assert!(!panels[&1].accepts(11));
            assert!(!panels[&1].owns_launch(11));
            let late = Panel::attach_activity(
                &mut panels,
                4,
                Some(ActivityLaunch { id: 11, display: 4 }),
                true,
                false,
            );
            assert!(late.retired);
            panels.get_mut(&1).unwrap().activity_launch = Some(12);
            let fresh = Panel::attach_activity(
                &mut panels,
                4,
                Some(ActivityLaunch { id: 12, display: 4 }),
                true,
                false,
            );
            assert!(!fresh.retired);
        }
    }

    #[test]
    fn disabling_dual_preserves_independent_owners_and_their_close_requests() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        let mut other = Panel::attach_activity(&mut panels, 4, None, false, false);
        other.activity_launch = Some(15);
        other.request = Some(15);
        panels.insert(2, other);
        assert!(!Panel::disable_dual(&mut panels, 1));
        assert!(!panels[&2].retired && !panels[&2].accepts(15));
        assert!(Panel::disable_dual(&mut panels, 2));
        assert!(!Panel::disable_dual(&mut panels, 2));
    }

    #[test]
    fn disabled_dual_mode_and_busy_import_preserve_existing_window() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        let duplicate = Panel::attach(&mut panels, 0, false, true, true);
        assert!(duplicate.retired && !panels[&1].retired);
        let single = Panel::attach(&mut panels, 9, false, false, false);
        assert!(!single.retired && !single.companion);
    }

    #[test]
    fn one_preview_even_without_display_zero_and_when_opened_from_below() {
        for (host, lower, host_is_hero) in [(0, 7, true), (2, 9, true), (9, 0, false)] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, host, false);
            add(&mut panels, 2, lower, true);
            assert_eq!(panels[&1].hero(&panels[&2]), host_is_hero);
            assert_eq!(panels[&2].hero(&panels[&1]), !host_is_hero);
        }
    }

    #[test]
    fn manual_switch_retires_old_window_and_invalidates_late_surface_callbacks() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        add(&mut panels, 2, 9, true);
        let next = panels[&2].route.alternate();
        assert_eq!(next, Route::Presentation);
        assert!(Panel::reconnect(&mut panels, 1, true, Instant::now()));
        panels.get_mut(&1).unwrap().activity_launch = Some(3);
        panels.get_mut(&1).unwrap().request = Some(3);
        assert!(panels[&1].accepts(3));
        add(&mut panels, 3, 9, true);
        panels.get_mut(&3).unwrap().route = next;
        assert!(!panels[&3].retired);
        assert_eq!(panels[&3].route.alternate(), Route::Activity);
        assert!(Panel::reconnect(&mut panels, 1, true, Instant::now()));
        panels.get_mut(&1).unwrap().request = None;
        assert!(!panels[&1].accepts(3));
        assert!(panels[&3].retired);
        add(&mut panels, 4, 9, true);
        assert!(!panels[&4].retired);
    }

    #[test]
    fn activity_first_only_overrides_initial_detection() {
        let activity = Some(Route::Activity);
        let presentation = Some(Route::Presentation);
        for manual in [false, true] {
            assert_eq!(Retry::Detect.begin_probe(manual, false), None);
            assert_eq!(Retry::Detect.begin_probe(manual, true), activity);
            let mut failed = Retry::Attempted(Route::Activity);
            assert_eq!(failed.begin_probe(manual, true), presentation);
        }
        let mut recovered = Retry::Working(Route::Presentation);
        assert_eq!(recovered.begin_probe(false, true), presentation);
        assert_eq!(recovered.begin_probe(true, true), activity);
        let mut working = Retry::Working(Route::Activity);
        assert_eq!(working.begin_probe(false, true), activity);
        assert_eq!(working.begin_probe(true, true), presentation);
    }

    #[test]
    fn reconnect_keeps_drawing_panel_when_equal_candidates_change_order() {
        for route in [Route::Presentation, Route::Activity] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 4, true);
            let now = Instant::now();
            panels.get_mut(&1).unwrap().frames.presented(now);
            let lower = panels.get_mut(&2).unwrap();
            lower.route = route;
            lower.frames.presented(now);
            assert!(panels[&1].linked(&panels, now));
            let mut retry = Retry::default();
            let peer = panels[&1].drawn_peer(&panels, now);
            let mut probe = DisplayProbe::new(0);
            probe.prefer_live_peer(peer, now);
            retry.observe(true, peer.map(|p| p.route));
            assert!(Panel::reconnect(&mut panels, 1, true, now));
            let next = retry.begin_probe(true, false);

            let panel = Display {
                id: 4,
                width: 1240,
                height: 1080,
            };
            let mut choices = vec![Display { id: 9, ..panel }, panel];
            probe.destinations(&mut choices);
            let mut calls = Vec::new();
            launch_candidates(choices, next == Some(Route::Presentation), false, |d, r| {
                calls.push((d.id, r));
                Ok::<_, ()>(true)
            });
            assert_eq!(calls, [(4, route.alternate())]);
        }
    }

    #[test]
    fn reconnect_display_hint_respects_priority_detach_and_expiry() {
        let lower = Display {
            id: 4,
            width: 744,
            height: 648,
        };
        let other = Display { id: 9, ..lower };
        let thor = Display {
            id: 8,
            width: 1080,
            height: 1240,
        };
        let main = Display { id: 0, ..lower };
        let mut peer = Panel {
            display: lower.id,
            ..Panel::default()
        };
        let now = Instant::now();
        peer.frames.presented(now);
        let mut probe = DisplayProbe::new(0);
        probe.prefer_live_peer(Some(&peer), now);
        let mut screens = vec![main, other, lower, thor];
        probe.destinations(&mut screens);
        assert_eq!(screens, [thor, lower, other]);
        // Android can remove the display before the queued callback runs.
        let mut screens = vec![main, other];
        probe.destinations(&mut screens);
        assert_eq!(screens, [other]);
        // A later probe sees no peer, a stale peer or a paused Activity.
        // In each case a recycled display ID has no special treatment.
        for (detached, check) in [(true, now), (false, now + GRACE), (false, now)] {
            if !detached && check == now {
                peer.frames.lost();
            }
            let mut probe = DisplayProbe::new(0);
            probe.prefer_live_peer((!detached).then_some(&peer), check);
            let mut screens = vec![other, lower];
            probe.destinations(&mut screens);
            assert_eq!(screens, [other, lower]);
        }
        peer.frames.presented(now);
        let mut probe = DisplayProbe::new(9);
        probe.prefer_live_peer(Some(&peer), now);
        let mut screens = vec![lower, main, other];
        probe.destinations(&mut screens);
        assert_eq!(screens, [main]);
    }

    #[test]
    fn reconnect_remembers_activity_covered_before_the_host_observes_its_swap() {
        for resume in [false, true] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 4, true);
            let now = Instant::now();
            let host = panels.get_mut(&1).unwrap();
            host.frames.presented(now);
            host.activity_launch = Some(2);
            host.request = Some(2);
            let prior = panels.get_mut(&2).unwrap();
            prior.route = Route::Presentation;
            prior.frames.presented(now);
            let mut retry = Retry::default();
            retry.observe(true, panels[&1].drawn_peer(&panels, now).map(|p| p.route));
            assert!(matches!(retry, Retry::Working(Route::Presentation)));

            // The launcher opens an Activity over the Presentation. Android
            // pauses it between two host frames, after its first real swap.
            let mut lower = Panel::attach_activity(&mut panels, 4, None, true, false);
            lower.resume(now);
            panels.insert(3, lower);
            assert!(panels[&2].retired);
            assert!(panels[&1].drawn_peer(&panels, now).is_none());
            panels.get_mut(&3).unwrap().frames.presented(now);
            Panel::pause_activity(&mut panels, 3, now);
            let lower = panels.get_mut(&3).unwrap();
            assert!(!lower.update_visibility(true));
            let check = now + Duration::from_millis(16);
            if resume {
                lower.resume(check);
            }
            assert!(!panels[&1].linked(&panels, check));
            assert!(!panels[&3].audible(check));
            retry.observe(true, panels[&1].drawn_peer(&panels, check).map(|p| p.route));
            assert!(Panel::reconnect(&mut panels, 1, true, check));
            assert_eq!(retry.begin_probe(true, false), Some(Route::Presentation));
            assert!(panels[&1].drawn_peer(&panels, check).is_none());
        }
    }

    #[test]
    fn reconnect_prefers_live_routes_and_ignores_a_peer_on_the_host_display() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        add(&mut panels, 2, 4, true);
        add(&mut panels, 3, 9, false);
        let now = Instant::now();
        panels.get_mut(&2).unwrap().frames.presented(now);
        let check = now + GRACE;
        let fresh = panels.get_mut(&3).unwrap();
        fresh.route = Route::Presentation;
        fresh.frames.presented(check);
        assert_eq!(
            panels[&1].drawn_peer(&panels, check).map(|p| p.route),
            Some(Route::Presentation)
        );
        panels.get_mut(&3).unwrap().retired = true;
        assert_eq!(
            panels[&1].drawn_peer(&panels, check).map(|p| p.route),
            Some(Route::Activity)
        );
        panels.get_mut(&1).unwrap().display = 4;
        assert!(panels[&1].drawn_peer(&panels, check).is_none());
    }

    #[test]
    fn reconnect_after_lost_frame_switches_once_while_auto_retries_last_success() {
        for route in [Route::Activity, Route::Presentation] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            add(&mut panels, 2, 4, true);
            let peer = panels.get_mut(&2).unwrap();
            peer.route = route;
            let now = Instant::now();
            peer.frames.presented(now);
            let mut retry = Retry::Working(peer.route);
            peer.frames.lost();
            assert!(!peer.frames.visible(now));
            assert_eq!(retry.begin_probe(false, false), Some(route));
            assert!(Panel::reconnect(&mut panels, 1, true, now));
            let attempted = retry.begin_probe(true, false).unwrap();
            assert_eq!(attempted, route.alternate());
            assert_eq!(
                Retry::Attempted(attempted).begin_probe(true, false),
                Some(route)
            );
            assert_eq!(
                Retry::Attempted(attempted).begin_probe(false, false),
                Some(route)
            );
        }
    }

    #[test]
    fn empty_wake_probe_preserves_last_working_or_attempted_route() {
        let panel = Display {
            id: 9,
            width: 1240,
            height: 1080,
        };
        for route in [Route::Activity, Route::Presentation] {
            for activity_first in [false, true] {
                for (mut retry, next) in [
                    (Retry::Working(route), route),
                    (Retry::Attempted(route), route.alternate()),
                ] {
                    assert_eq!(retry.begin_probe(false, activity_first), Some(next));
                    // The display may still be asleep or have disappeared from
                    // Android's eligible candidates. No transport is invoked.
                    retry.record_attempt(launch_candidates(
                        [],
                        next == Route::Presentation,
                        false,
                        |_, _| -> Result<bool, ()> {
                            panic!("a sleeping display is not a launch candidate");
                        },
                    ));
                    assert_eq!(retry.begin_probe(false, activity_first), Some(next));
                    // Once the display wakes, a real attempt can consume the
                    // route while a first frame is still unconfirmed.
                    let mut calls = Vec::new();
                    retry.record_attempt(launch_candidates(
                        [panel],
                        next == Route::Presentation,
                        false,
                        |_, actual| {
                            calls.push(actual);
                            Ok::<_, ()>(true)
                        },
                    ));
                    assert_eq!(calls, [next]);
                    assert_eq!(
                        retry.begin_probe(false, activity_first),
                        Some(next.alternate())
                    );
                }
            }
        }
    }

    #[test]
    fn manual_switch_survives_empty_probes_until_the_first_real_wake_attempt() {
        let panel = Display {
            id: 9,
            width: 1240,
            height: 1080,
        };
        for last in [Route::Activity, Route::Presentation] {
            for activity_first in [false, true] {
                let mut retry = Retry::Working(last);
                let wanted = last.alternate();
                for manual in [true, false, true, false] {
                    retry.observe(true, None);
                    let next = retry.begin_probe(manual, activity_first);
                    assert_eq!(next, Some(wanted));
                    retry.record_attempt(launch_candidates(
                        [],
                        next == Some(Route::Presentation),
                        next.is_none(),
                        |_, _| -> Result<bool, ()> { panic!("no display is awake") },
                    ));
                }
                let next = retry.begin_probe(false, activity_first);
                let mut calls = Vec::new();
                retry.record_attempt(launch_candidates(
                    [panel],
                    next == Some(Route::Presentation),
                    next.is_none(),
                    |screen, route| {
                        calls.push((screen.id, route));
                        Ok::<_, ()>(true)
                    },
                ));
                assert_eq!(calls, [(panel.id, wanted)]);
                // Once attempted, a failed first frame permits ordinary fallback.
                assert_eq!(retry.begin_probe(false, activity_first), Some(last));
            }
        }
    }

    #[test]
    fn reconnect_from_solo_switches_the_last_drawing_route_once() {
        let thor = Display {
            id: 9,
            width: 1240,
            height: 1080,
        };
        for last in [Route::Presentation, Route::Activity] {
            for activity_first in [false, true] {
                let mut retry = Retry::default();
                retry.observe(true, Some(last));
                // L3 can see the old window on its first frame, then no peer.
                retry.observe(false, Some(last));
                retry.observe(false, None);
                retry.observe(false, None);
                retry.observe(true, None);

                let mut automatic = retry;
                assert_eq!(
                    automatic.begin_probe(false, activity_first),
                    activity_first.then_some(Route::Activity)
                );

                // R3, then empty probes while the lower panel wakes.
                let mut next = retry.begin_probe(true, activity_first);
                for manual in [false, true, false] {
                    assert_eq!(next, Some(last.alternate()));
                    retry.record_attempt(None);
                    retry.observe(true, None);
                    next = retry.begin_probe(manual, activity_first);
                }
                let attempted = launch_candidates(
                    [thor],
                    next != Some(Route::Activity),
                    next.is_none(),
                    |_, _| Ok::<_, ()>(true),
                );
                assert_eq!(attempted, Some(last.alternate()));
                retry.record_attempt(attempted);
                assert_eq!(retry.begin_probe(false, activity_first), Some(last));
            }
        }
    }

    #[test]
    fn solo_cancels_unconfirmed_routes_and_ignores_outgoing_peers() {
        for route in [Route::Activity, Route::Presentation] {
            for mut retry in [
                Retry::Detect,
                Retry::Requested(route),
                Retry::Attempted(route),
            ] {
                retry.observe(false, Some(route));
                retry.observe(false, None);
                retry.observe(true, None);
                assert_eq!(retry.begin_probe(true, false), None);
                assert_eq!(retry.begin_probe(true, true), Some(Route::Activity));
            }
        }
    }

    #[test]
    fn dropped_callback_preserves_manual_switch_until_solo_or_a_fresh_peer() {
        for last in [Route::Activity, Route::Presentation] {
            let mut retry = Retry::Working(last);
            assert_eq!(retry.begin_probe(true, false), Some(last.alternate()));
            // The UI thread discarded its callback during pause. No result arrived.
            retry.observe(true, None);
            assert_eq!(retry.begin_probe(false, false), Some(last.alternate()));

            let mut solo = retry;
            solo.observe(false, Some(last));
            solo.observe(true, None);
            assert_eq!(solo.begin_probe(false, false), None);
            assert_eq!(solo.begin_probe(false, true), Some(Route::Activity));

            retry.observe(true, Some(last));
            assert_eq!(retry.begin_probe(false, false), Some(last));
            assert_eq!(retry.begin_probe(true, false), Some(last.alternate()));
        }
    }

    #[test]
    fn queued_display_actions_require_the_current_owner_and_generation() {
        let mut owner = Panel {
            display: 0,
            resumed: true,
            activity_launch: Some(11),
            ..Panel::default()
        };
        assert!(owner.can_launch(0, 11, None));
        assert!(owner.can_close());
        owner.activity_launch = Some(12);
        owner.request = Some(12);
        assert!(!owner.owns_launch(11));
        assert!(owner.owns_launch(12));
        assert!(!owner.can_launch(0, 11, None));
        assert!(!owner.can_close());
        assert!(owner.can_launch(0, 12, Some(12)));
        assert!(!owner.can_launch(4, 12, Some(12)));
        owner.resumed = false;
        assert!(!owner.can_launch(0, 12, Some(12)));
        owner.resumed = true;
        owner.request = None;
        assert!(!owner.can_launch(0, 12, Some(12)));
        assert!(owner.can_close());
        owner.retired = true;
        assert!(!owner.owns_launch(12));
        assert!(!owner.can_close());
        assert!(!owner.can_launch(0, 12, None));
    }

    #[test]
    fn delayed_companion_cannot_claim_a_new_launch() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        panels.get_mut(&1).unwrap().activity_launch = Some(3);
        let late = Panel::attach_activity(
            &mut panels,
            4,
            Some(ActivityLaunch { id: 2, display: 4 }),
            true,
            false,
        );
        assert!(late.retired);
        let mut current = Panel::attach_activity(
            &mut panels,
            4,
            Some(ActivityLaunch { id: 3, display: 4 }),
            true,
            false,
        );
        assert!(!current.retired);
        current.frames.presented(Instant::now());
        panels.insert(4, current);
        let owner = Panel::attach_activity(&mut panels, 0, None, true, false);
        assert!(panels[&4].retired);
        panels.insert(5, owner);
        let manual = Panel::attach_activity(&mut panels, 4, None, true, false);
        assert!(manual.companion && !manual.retired);
        panels.insert(6, manual);
        let _owner = Panel::attach_activity(&mut panels, 0, None, true, false);
        assert!(!panels[&6].retired);
    }

    #[test]
    fn launcher_on_the_last_display_takes_over_during_host_teardown_or_move() {
        for route in [Route::Activity, Route::Presentation] {
            for (original, remaining, moved) in [(0, 9, false), (9, 0, true)] {
                let mut panels = HashMap::new();
                add(&mut panels, 1, original, false);
                add(&mut panels, 2, remaining, true);
                let now = Instant::now();
                let lower = panels.get_mut(&2).unwrap();
                lower.route = route;
                lower.frames.presented(now);

                // The old companion has not yet noticed its owner is gone
                // or moved onto its display. A queued task cannot take over.
                if moved {
                    panels.get_mut(&1).unwrap().display = remaining;
                } else {
                    panels.remove(&1);
                }
                let late = ActivityLaunch {
                    id: 8,
                    display: remaining,
                };
                assert!(
                    Panel::attach_activity(&mut panels, remaining, Some(late), true, false).retired
                );
                assert!(Panel::attach_activity(&mut panels, remaining, None, true, true).retired);
                assert!(panels.values().all(|p| !p.retired));

                let mut host = Panel::attach_activity(&mut panels, remaining, None, true, false);
                assert!(!host.companion && !host.retired);
                assert!(panels.values().all(|p| p.retired));
                host.resume(now);
                host.frames.presented(now);
                panels.insert(3, host);
                assert!(!panels[&3].linked(&panels, now));
                assert!(Panel::reconnect(&mut panels, 3, false, now));
            }
        }
    }

    #[test]
    fn replacement_host_can_probe_before_the_old_presentation_detaches() {
        let mut panels = HashMap::new();
        let now = Instant::now();
        add(&mut panels, 1, 0, false);
        let owner = panels.get_mut(&1).unwrap();
        owner.activity_launch = Some(2);
        owner.request = Some(2);
        owner.frames.presented(now);
        let mut lower = Panel::attach(&mut panels, 4, true, true, false);
        lower.route = Route::Presentation;
        lower.frames.presented(now);
        panels.insert(2, lower);
        assert!(panels[&1].linked(&panels, now));

        // The new host draws before the previous worker checks its token.
        let mut host = Panel::attach_activity(&mut panels, 0, None, true, false);
        host.resume(now);
        host.frames.presented(now);
        panels.insert(3, host);
        assert!(!panels.values().any(|p| p.accepts(2)));
        assert!(!panels[&3].linked(&panels, now));
        assert!(Panel::reconnect(&mut panels, 3, false, now));
        assert!(panels[&2].retired);

        // Late teardown removes only the old token. The replacement needs
        // its own first frame, even when it uses the same physical panel.
        let host = panels.get_mut(&3).unwrap();
        host.activity_launch = Some(4);
        host.request = Some(4);
        let mut fresh = Panel::attach(&mut panels, 4, true, true, false);
        fresh.route = Route::Presentation;
        assert!(!fresh.retired);
        panels.insert(4, fresh);
        panels.remove(&2);
        assert!(!panels[&3].accepts(2) && panels[&3].accepts(4));
        assert!(!panels[&3].linked(&panels, now));
        panels.get_mut(&4).unwrap().frames.presented(now);
        assert!(panels[&3].linked(&panels, now));
    }

    #[test]
    fn current_companion_launch_cannot_claim_an_unrequested_display() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        panels.get_mut(&1).unwrap().activity_launch = Some(11);
        let launch = ActivityLaunch { id: 11, display: 9 };
        // Android can ignore a launch destination which vanished while its
        // task was queued. A third (live) display is not the selected panel.
        let wrong = Panel::attach_activity(&mut panels, 4, Some(launch), true, false);
        assert!(wrong.retired);
        assert!(panels[&1].owns_launch(11));
        let correct = Panel::attach_activity(&mut panels, 9, Some(launch), true, false);
        assert!(!correct.retired && correct.companion);

        // A stale task must never displace a launcher-opened activity.
        let independent = Panel::attach_activity(&mut panels, 4, None, true, false);
        panels.insert(2, independent);
        let wrong = Panel::attach_activity(&mut panels, 4, Some(launch), true, false);
        assert!(wrong.retired && !panels[&2].retired);
        // Missing target extra (e.g. old task replay) is also untrusted.
        let unknown = ActivityLaunch {
            id: 12,
            display: -1,
        };
        panels.get_mut(&1).unwrap().activity_launch = Some(12);
        let wrong = Panel::attach_activity(&mut panels, 9, Some(unknown), true, false);
        assert!(wrong.retired);
    }

    #[test]
    fn companion_on_moved_host_display_cannot_block_reconnect() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 9, false);
        add(&mut panels, 2, 0, true);
        let now = Instant::now();
        for panel in panels.values_mut() {
            panel.frames.presented(now);
        }
        assert!(panels[&1].linked(&panels, now));
        // A host started on the lower display, and Android moved it to
        // the surviving primary display. The companion may still swap.
        panels.get_mut(&1).unwrap().display = 0;
        assert!(!panels[&1].linked(&panels, now));
        assert!(panels[&2].frames.visible(now));
        assert!(Panel::reconnect(&mut panels, 1, false, now));
        assert!(panels[&2].retired && !panels[&1].retired);
    }

    #[test]
    fn independent_activity_cancels_pending_launch_even_after_it_leaves() {
        for token in [None, Some(11)] {
            let mut panels = HashMap::new();
            add(&mut panels, 1, 0, false);
            let owner = panels.get_mut(&1).unwrap();
            owner.activity_launch = Some(11);
            owner.request = token;
            assert!(owner.can_launch(0, 11, token));

            let manual = Panel::attach_activity(&mut panels, 4, None, true, false);
            assert!(manual.companion && !manual.retired);
            panels.insert(2, manual);
            assert!(!panels[&1].can_launch(0, 11, token));
            assert!(!panels[&1].accepts(11));
            assert!(!panels[&1].owns_launch(11));
            panels.remove(&2);

            let late = Panel::attach_activity(
                &mut panels,
                4,
                Some(ActivityLaunch { id: 11, display: 4 }),
                true,
                false,
            );
            assert!(late.retired);
            let owner = panels.get_mut(&1).unwrap();
            owner.activity_launch = Some(12);
            owner.request = None;
            let fresh = Panel::attach_activity(
                &mut panels,
                4,
                Some(ActivityLaunch { id: 12, display: 4 }),
                true,
                false,
            );
            assert!(!fresh.retired);
        }
    }

    #[test]
    fn rejected_activity_does_not_cancel_pending_launch() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        let owner = panels.get_mut(&1).unwrap();
        owner.activity_launch = Some(11);
        owner.request = Some(11);
        let rejected = Panel::attach_activity(&mut panels, 0, None, true, true);
        assert!(rejected.retired && panels[&1].can_launch(0, 11, Some(11)));
        let stale = Panel::attach_activity(
            &mut panels,
            4,
            Some(ActivityLaunch { id: 10, display: 4 }),
            true,
            false,
        );
        assert!(stale.retired && panels[&1].accepts(11));
    }

    #[test]
    fn launcher_on_another_display_supersedes_the_previous_lower_activity() {
        for automatic in [false, true] {
            let mut panels = HashMap::new();
            let mut host = Panel::attach_activity(&mut panels, 0, None, true, false);
            let now = Instant::now();
            host.resume(now);
            host.frames.presented(now);
            host.activity_launch = Some(7);
            panels.insert(1, host);
            let launch = automatic.then_some(ActivityLaunch { id: 7, display: 4 });
            let mut old = Panel::attach_activity(&mut panels, 4, launch, true, false);
            old.resume(now);
            old.frames.presented(now);
            panels.insert(2, old);
            assert!(panels[&1].linked(&panels, now));

            // The previous Activity has not yet handled its finish request.
            let mut lower = Panel::attach_activity(&mut panels, 9, None, true, false);
            lower.resume(now);
            panels.insert(3, lower);
            assert!(!panels[&1].linked(&panels, now));
            assert!(panels[&1].drawn_peer(&panels, now).is_none());
            assert!(panels[&2].retired && !panels[&1].retired);
            panels.get_mut(&3).unwrap().frames.presented(now);
            assert!(panels[&1].linked(&panels, now));
            Panel::pause_activity(&mut panels, 3, now);
            assert!(!panels.get_mut(&3).unwrap().update_visibility(true));
            assert!(!panels[&1].linked(&panels, now));
            assert!(Panel::reconnect(&mut panels, 1, false, now + COVER_WAIT));
        }
    }

    #[test]
    fn revoked_presentation_on_another_display_cannot_mask_a_covered_activity() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        let now = Instant::now();
        let host = panels.get_mut(&1).unwrap();
        host.activity_launch = Some(2);
        host.request = Some(2);
        host.frames.presented(now);
        let mut old = Panel::attach(&mut panels, 4, true, true, false);
        old.route = Route::Presentation;
        old.frames.presented(now);
        panels.insert(2, old);
        assert!(panels[&1].linked(&panels, now));

        // The launcher opens on display 9 while the display 4 worker is
        // still in swap. The host can run before that worker detaches.
        let mut lower = Panel::attach_activity(&mut panels, 9, None, true, false);
        assert!(lower.companion && !lower.retired);
        assert!(!panels[&1].accepts(2));
        lower.resume(now);
        panels.insert(3, lower);
        assert!(!panels[&1].linked(&panels, now));
        assert!(panels[&1].drawn_peer(&panels, now).is_none());
        panels.get_mut(&3).unwrap().frames.presented(now);
        assert!(panels[&1].linked(&panels, now));

        Panel::pause_activity(&mut panels, 3, now);
        assert!(!panels.get_mut(&3).unwrap().update_visibility(true));
        assert!(!panels[&1].linked(&panels, now));
        let peer = panels[&1].drawn_peer(&panels, now).unwrap().route;
        assert_eq!(peer, Route::Activity);
        assert!(panels.get_mut(&1).unwrap().replace_presentation(peer));
        assert!(!panels.get_mut(&1).unwrap().replace_presentation(peer));
        panels.remove(&2);
        assert!(!panels[&3].retired);
    }

    #[test]
    fn independent_activity_clears_the_previous_overlay_once() {
        let mut panels = HashMap::new();
        add(&mut panels, 1, 0, false);
        add(&mut panels, 2, 9, true);
        panels.get_mut(&1).unwrap().activity_launch = Some(2);
        panels.get_mut(&1).unwrap().request = Some(2);
        panels.get_mut(&2).unwrap().route = Route::Presentation;
        assert!(!panels
            .get_mut(&1)
            .unwrap()
            .replace_presentation(Route::Presentation));
        assert!(panels[&1].accepts(2));
        let manual = Panel::attach_activity(&mut panels, 9, None, true, false);
        panels.insert(3, manual);
        assert!(panels[&2].retired);
        assert!(!panels[&1].accepts(2));
        let route = panels[&3].route;
        assert!(panels.get_mut(&1).unwrap().replace_presentation(route));
        assert!(!panels[&1].accepts(2));
        assert!(!panels.get_mut(&1).unwrap().replace_presentation(route));
    }
}
