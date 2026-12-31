//! Android single-pointer gestures. The Presentation tracks its own stream in Java.
use crate::model::Key;

pub(crate) enum Touch {
    Down(f32, f32),
    Up(f32, f32, i64),
    Cancel,
    Other,
}

pub(crate) fn track(start: &mut Option<(f32, f32)>, event: Touch, obscured: bool) -> Option<Key> {
    // Even an obscured move invalidates the press. Only a fresh down can rearm it.
    if obscured {
        *start = None;
        return None;
    }
    match event {
        Touch::Down(x, y) => *start = Some((x, y)),
        Touch::Up(x, y, down_ns) => {
            let (x0, y0) = start.take()?;
            return Some(gesture(x0, y0, x, y, down_ns));
        }
        Touch::Cancel => *start = None,
        Touch::Other => {}
    }
    None
}

pub(crate) fn gesture(x: f32, y: f32, end_x: f32, end_y: f32, down_ns: i64) -> Key {
    let (dx, dy) = (end_x - x, end_y - y);
    if dx.abs().max(dy.abs()) < 42. {
        Key::TimedTap((x, y), (end_x, end_y), down_ns)
    } else if dx.abs() > dy.abs() {
        if dx > 0. {
            Key::Left
        } else {
            Key::Right
        }
    } else if dy > 0. {
        Key::Up
    } else {
        Key::Down
    }
}

#[cfg(test)]
mod tests {
    use super::{track, Key, Touch::*};

    #[test]
    fn obscured_move_cancels_tap_or_swipe_until_fresh_down() {
        for end_x in [21., 200.] {
            let mut start = None;
            assert_eq!(track(&mut start, Down(20., 30.), false), None);
            assert_eq!(track(&mut start, Other, true), None);
            assert_eq!(track(&mut start, Up(end_x, 31., 100), false), None);

            assert_eq!(track(&mut start, Down(20., 30.), false), None);
            assert_eq!(track(&mut start, Other, false), None);
            assert_eq!(
                track(&mut start, Up(22., 31., 200), false),
                Some(Key::TimedTap((20., 30.), (22., 31.), 200))
            );
            assert_eq!(track(&mut start, Up(22., 31., 200), false), None);
        }
    }

    #[test]
    fn obscured_endpoints_and_cancel_clear_pending_press() {
        for (down, up) in [(true, false), (false, true)] {
            let mut start = None;
            assert_eq!(track(&mut start, Down(0., 0.), down), None);
            assert_eq!(track(&mut start, Up(1., 1., 10), up), None);
            assert_eq!(track(&mut start, Up(1., 1., 10), false), None);
        }
        let mut start = None;
        assert_eq!(track(&mut start, Down(0., 0.), false), None);
        assert_eq!(track(&mut start, Cancel, false), None);
        assert_eq!(track(&mut start, Up(1., 1., 20), false), None);
    }

    #[test]
    fn clear_swipe_preserves_direction_and_threshold() {
        let mut start = None;
        assert_eq!(track(&mut start, Down(20., 30.), false), None);
        assert_eq!(track(&mut start, Other, false), None);
        assert_eq!(track(&mut start, Up(62., 30., 10), false), Some(Key::Left));
    }
}
