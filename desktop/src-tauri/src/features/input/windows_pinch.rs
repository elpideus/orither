//! Where two fingers go on a Windows screen for a pinch the phone makes: either side of the
//! pointer, so that the program under it zooms there. A finger cannot leave the screen, so a
//! pinch that needs more room lifts both and puts them down again, as a hand does. Nothing
//! here calls Windows, so it is tested on every system.

/// How far apart the fingers go for how far apart they are on the phone, as a power: a pinch
/// on a phone is short. The same as on Linux.
const GAIN: f64 = 1.5;
/// How far each finger lands from the pointer, in pixels at 100 %, where there is room.
const LANDS_AT: f64 = 120.0;
/// Closer than this to the pointer, two fingers are one to most programs.
const CLOSEST: f64 = 24.0;
/// The least room a pinch needs beside the pointer. Nearer to a screen's corner, it is made
/// that much further in.
const LEAST_ROOM: f64 = 96.0;

pub type Point = (i32, i32);

/// One screen: left, top, right and bottom in pixels, and its scale.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub scale: f64,
}

/// What the two fingers do next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    Down([Point; 2]),
    Move([Point; 2]),
    Up([Point; 2]),
}

/// A pinch under way.
#[derive(Debug)]
pub struct Pinch {
    middle: (f64, f64),
    /// Side by side, or else one above the other.
    level: bool,
    closest: f64,
    furthest: f64,
    lands_at: f64,
    /// The phone's ratio at which the fingers landed last, and how far from the pointer.
    landed: (f64, f64),
    now: f64,
}

impl Pinch {
    /// Puts the fingers down around the pointer.
    pub fn start(pointer: Point, screen: Screen) -> (Self, Touch) {
        let room = LEAST_ROOM * screen.scale;
        let (mut x, mut y) = (f64::from(pointer.0), f64::from(pointer.1));
        // The last pixels of a screen are one short of its right and bottom.
        let (left, top) = (f64::from(screen.left), f64::from(screen.top));
        let (right, bottom) = (f64::from(screen.right - 1), f64::from(screen.bottom - 1));
        let beside = |x: f64| (x - left).min(right - x);
        let above = |y: f64| (y - top).min(bottom - y);
        if beside(x).max(above(y)) < room {
            x = x.clamp(left + room, (right - room).max(left + room));
            y = y.clamp(top + room, (bottom - room).max(top + room));
        }
        let level = beside(x) >= above(y);
        let furthest = if level { beside(x) } else { above(y) };
        let lands_at = (LANDS_AT * screen.scale).min(furthest / 1.5);
        let pinch = Self { middle: (x, y), level, closest: CLOSEST * screen.scale, furthest, lands_at, landed: (1.0, lands_at), now: lands_at };
        let fingers = pinch.fingers();
        (pinch, Touch::Down(fingers))
    }

    /// The phone's fingers are `scale` times as far apart as when they started.
    pub fn to(&mut self, scale: f64) -> Vec<Touch> {
        let wanted = self.landed.1 * (scale / self.landed.0).powf(GAIN);
        self.now = wanted.clamp(self.closest, self.furthest);
        let mut touches = vec![Touch::Move(self.fingers())];
        if self.now != wanted {
            touches.push(Touch::Up(self.fingers()));
            // From here on the next part of the pinch has all the room its direction needs.
            let opens = wanted > self.now;
            self.now = if opens { self.closest * 1.5 } else { self.furthest / 1.5 }.min(self.lands_at).max(self.closest);
            self.landed = (scale, self.now);
            touches.push(Touch::Down(self.fingers()));
        }
        touches
    }

    /// Where the fingers are, which Windows wants to hear again and again while they rest.
    pub fn fingers(&self) -> [Point; 2] {
        let (x, y) = self.middle;
        let at = |away: f64| {
            let (x, y) = if self.level { (x + away, y) } else { (x, y + away) };
            (x.round() as i32, y.round() as i32)
        };
        [at(-self.now), at(self.now)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Screen = Screen { left: 0, top: 0, right: 1920, bottom: 1080, scale: 1.0 };

    fn gap([(x1, y1), (x2, y2)]: [Point; 2]) -> f64 {
        f64::from(x2 - x1).hypot(f64::from(y2 - y1))
    }

    /// How many times bigger the program is after `scales`, going by the fingers on it.
    fn zoomed(pointer: Point, screen: Screen, scales: &[f64]) -> f64 {
        let (mut pinch, down) = Pinch::start(pointer, screen);
        let Touch::Down(mut before) = down else { panic!("{down:?}") };
        let mut zoom = 1.0;
        for touch in scales.iter().flat_map(|scale| pinch.to(*scale)) {
            let (Touch::Down(fingers) | Touch::Move(fingers) | Touch::Up(fingers)) = touch;
            for (x, y) in fingers {
                assert!((screen.left..screen.right).contains(&x) && (screen.top..screen.bottom).contains(&y), "{touch:?}");
            }
            if !matches!(touch, Touch::Down(_)) {
                zoom *= gap(fingers) / gap(before);
            }
            before = fingers;
        }
        zoom
    }

    #[test]
    fn fingers_land_either_side_of_the_pointer() {
        let (_, down) = Pinch::start((900, 500), SCREEN);
        assert_eq!(down, Touch::Down([(780, 500), (1020, 500)]));
        let (_, down) = Pinch::start((900, 500), Screen { scale: 2.0, ..SCREEN });
        assert_eq!(down, Touch::Down([(660, 500), (1140, 500)]));
    }

    #[test]
    fn a_pinch_zooms_by_the_gain() {
        assert!((zoomed((960, 540), SCREEN, &[1.1, 1.5, 2.0]) - 2f64.powf(GAIN)).abs() < 0.05);
        assert!((zoomed((960, 540), SCREEN, &[0.9, 0.7]) - 0.7f64.powf(GAIN)).abs() < 0.02);
    }

    #[test]
    fn at_an_edge_the_fingers_go_the_other_way() {
        let (_, down) = Pinch::start((2, 540), SCREEN);
        assert_eq!(down, Touch::Down([(2, 420), (2, 660)]));
    }

    #[test]
    fn in_a_corner_the_pinch_moves_in() {
        let (_, down) = Pinch::start((1919, 1079), SCREEN);
        let Touch::Down([first, second]) = down else { panic!("{down:?}") };
        assert_eq!((first.0 + second.0) / 2, 1823);
        zoomed((1919, 1079), SCREEN, &[1.5, 2.0, 1.0, 0.3]);
    }

    #[test]
    fn a_pinch_out_of_room_lifts_and_goes_on() {
        let beside = Screen { left: -1280, top: 0, right: 0, bottom: 1024, scale: 1.5 };
        let (mut pinch, _) = Pinch::start((-1000, 300), beside);
        let touches = pinch.to(6.0);
        assert!(matches!(touches[..], [Touch::Move(_), Touch::Up(_), Touch::Down(_)]), "{touches:?}");
        assert!(matches!(pinch.to(6.5)[..], [Touch::Move(_)]));
        // Little is lost where the pinch comes in small steps, as a phone sends it.
        let steps: Vec<f64> = (0..=120).map(|step| 1.0 + f64::from(step) * 0.05).collect();
        let zoom = zoomed((-1000, 300), beside, &steps);
        assert!((zoom / 7f64.powf(GAIN) - 1.0).abs() < 0.15, "{zoom}");
    }
}
