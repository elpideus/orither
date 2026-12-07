//! Input from the phone, as fixed 16-byte records on a stream of their own
//! (`monitor.input`), so a touch never waits behind video or JSON.
//!
//! | byte  | field                                                            |
//! |-------|------------------------------------------------------------------|
//! | 0     | kind: 1 down, 2 move, 3 up, 4 cancel, 5 hover, 6 button, 7 scroll |
//! | 1     | slot: the pointer's id while it is down                          |
//! | 2     | tool: 0 finger, 1 stylus, 2 eraser, 3 mouse                       |
//! | 3     | buttons held: 1 primary, 2 secondary, 4 tertiary, 8 stylus, 16 stylus 2 |
//! | 4-5   | x, a fraction of the monitor's width, 0 to 65535, big-endian     |
//! | 6-7   | y, likewise                                                      |
//! | 8-9   | pressure, 0 to 65535                                             |
//! | 10    | tilt along x, degrees, signed                                     |
//! | 11    | tilt along y, degrees, signed                                     |
//! | 12-13 | scroll x in 1/120 notches, signed; or the button for kind 6     |
//! | 14-15 | scroll y in 1/120 notches, signed; or 1 pressed, 0 released     |
//!
//! The phone's `MonitorInput.kt` writes the same layout.

pub const SIZE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Down = 1,
    Move = 2,
    Up = 3,
    Cancel = 4,
    /// A pen or mouse that moves without touching.
    Hover = 5,
    Button = 6,
    Scroll = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Tool {
    Finger = 0,
    Stylus = 1,
    Eraser = 2,
    Mouse = 3,
}

pub const PRIMARY: u8 = 1;
pub const SECONDARY: u8 = 2;
pub const TERTIARY: u8 = 4;
pub const STYLUS_PRIMARY: u8 = 8;
pub const STYLUS_SECONDARY: u8 = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    pub kind: Kind,
    pub slot: u8,
    pub tool: Tool,
    pub buttons: u8,
    /// Fractions of the monitor, 0 to 1.
    pub x: f32,
    pub y: f32,
    /// 0 to 1.
    pub pressure: f32,
    pub tilt_x: i8,
    pub tilt_y: i8,
    pub a: i16,
    pub b: i16,
}

fn fraction(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * 65535.0).round() as u16
}

impl Record {
    pub fn new(kind: Kind, tool: Tool, slot: u8, x: f32, y: f32) -> Self {
        Self { kind, slot, tool, buttons: 0, x, y, pressure: 0.0, tilt_x: 0, tilt_y: 0, a: 0, b: 0 }
    }

    pub fn encode(&self) -> [u8; SIZE] {
        let mut bytes = [0; SIZE];
        bytes[0] = self.kind as u8;
        bytes[1] = self.slot;
        bytes[2] = self.tool as u8;
        bytes[3] = self.buttons;
        bytes[4..6].copy_from_slice(&fraction(self.x).to_be_bytes());
        bytes[6..8].copy_from_slice(&fraction(self.y).to_be_bytes());
        bytes[8..10].copy_from_slice(&fraction(self.pressure).to_be_bytes());
        bytes[10] = self.tilt_x as u8;
        bytes[11] = self.tilt_y as u8;
        bytes[12..14].copy_from_slice(&self.a.to_be_bytes());
        bytes[14..16].copy_from_slice(&self.b.to_be_bytes());
        bytes
    }

    /// None for a kind or tool this side does not know, which a newer phone may send.
    pub fn decode(bytes: &[u8; SIZE]) -> Option<Self> {
        let kind = match bytes[0] {
            1 => Kind::Down,
            2 => Kind::Move,
            3 => Kind::Up,
            4 => Kind::Cancel,
            5 => Kind::Hover,
            6 => Kind::Button,
            7 => Kind::Scroll,
            _ => return None,
        };
        let tool = match bytes[2] {
            0 => Tool::Finger,
            1 => Tool::Stylus,
            2 => Tool::Eraser,
            3 => Tool::Mouse,
            _ => return None,
        };
        let unit = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]) as f32 / 65535.0;
        Some(Self {
            kind,
            slot: bytes[1],
            tool,
            buttons: bytes[3],
            x: unit(4),
            y: unit(6),
            pressure: unit(8),
            tilt_x: bytes[10] as i8,
            tilt_y: bytes[11] as i8,
            a: i16::from_be_bytes([bytes[12], bytes[13]]),
            b: i16::from_be_bytes([bytes[14], bytes[15]]),
        })
    }
}

/// Turns records into what libei can do on Linux today: fingers as touches, and a pen or
/// a mouse as the absolute pointer, a pen's contact as the left button (neither the
/// portal nor KWin has tablet tools yet; pressure needs uinput, later).
#[derive(Default)]
pub struct Translate {
    /// Whether a pen or mouse holds the left button down by touching.
    contact: bool,
    buttons: u8,
}

/// What a record becomes, before the compositor's coordinates are known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    TouchDown { slot: u32, x: f32, y: f32 },
    TouchMove { slot: u32, x: f32, y: f32 },
    TouchUp { slot: u32 },
    TouchCancel { slot: u32 },
    PointerMove { x: f32, y: f32 },
    /// A Linux button code.
    Button { code: u32, pressed: bool },
    /// In notches.
    Scroll { dx: f32, dy: f32 },
}

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;

impl Translate {
    pub fn record(&mut self, record: &Record) -> Vec<Action> {
        let (x, y, slot) = (record.x, record.y, u32::from(record.slot));
        let mut actions = Vec::new();
        match (record.tool, record.kind) {
            (Tool::Finger, Kind::Down) => actions.push(Action::TouchDown { slot, x, y }),
            (Tool::Finger, Kind::Move) => actions.push(Action::TouchMove { slot, x, y }),
            (Tool::Finger, Kind::Up) => actions.push(Action::TouchUp { slot }),
            (Tool::Finger, Kind::Cancel) => actions.push(Action::TouchCancel { slot }),
            (_, Kind::Scroll) => actions.push(Action::Scroll { dx: f32::from(record.a) / 120.0, dy: f32::from(record.b) / 120.0 }),
            (_, Kind::Button) => actions.push(Action::Button { code: record.a as u16 as u32, pressed: record.b != 0 }),
            (_, kind) => {
                actions.push(Action::PointerMove { x, y });
                // A pen touching, or a mouse's primary button, is the left button; a pen's
                // side button held while touching makes it the right one, as on Windows.
                let touching = matches!(kind, Kind::Down | Kind::Move) && record.tool != Tool::Mouse;
                let side = record.buttons & STYLUS_PRIMARY != 0;
                if touching != self.contact {
                    self.contact = touching;
                    let code = if side { BTN_RIGHT } else { BTN_LEFT };
                    actions.push(Action::Button { code, pressed: touching });
                }
                if record.tool == Tool::Mouse {
                    for (bit, code) in [(PRIMARY, BTN_LEFT), (SECONDARY, BTN_RIGHT), (TERTIARY, BTN_MIDDLE)] {
                        let (was, now) = (self.buttons & bit != 0, record.buttons & bit != 0);
                        if was != now {
                            actions.push(Action::Button { code, pressed: now });
                        }
                    }
                    self.buttons = record.buttons;
                }
            }
        }
        actions
    }

    /// Lets go of whatever is held, as when the phone goes away.
    pub fn release(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        if std::mem::take(&mut self.contact) {
            actions.push(Action::Button { code: BTN_LEFT, pressed: false });
        }
        for (bit, code) in [(PRIMARY, BTN_LEFT), (SECONDARY, BTN_RIGHT), (TERTIARY, BTN_MIDDLE)] {
            if self.buttons & bit != 0 {
                actions.push(Action::Button { code, pressed: false });
            }
        }
        self.buttons = 0;
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_go_through_unchanged() {
        let mut record = Record::new(Kind::Move, Tool::Stylus, 3, 0.25, 0.75);
        record.pressure = 0.5;
        record.tilt_x = -30;
        record.tilt_y = 12;
        record.buttons = STYLUS_PRIMARY;
        let bytes = record.encode();
        // The same bytes MonitorInput.kt writes for this record.
        assert_eq!(bytes, [2, 3, 1, 8, 0x40, 0x00, 0xbf, 0xff, 0x80, 0x00, 0xe2, 12, 0, 0, 0, 0]);
        let back = Record::decode(&bytes).unwrap();
        assert_eq!(back.kind, Kind::Move);
        assert_eq!(back.tool, Tool::Stylus);
        assert!((back.x - 0.25).abs() < 1e-4 && (back.y - 0.75).abs() < 1e-4);
        assert!((back.pressure - 0.5).abs() < 1e-4);
        assert_eq!((back.tilt_x, back.tilt_y, back.slot, back.buttons), (-30, 12, 3, STYLUS_PRIMARY));
    }

    #[test]
    fn unknown_kinds_are_skipped() {
        let mut bytes = Record::new(Kind::Down, Tool::Finger, 0, 0.0, 0.0).encode();
        bytes[0] = 99;
        assert!(Record::decode(&bytes).is_none());
    }

    #[test]
    fn fingers_touch_and_a_pen_clicks() {
        let mut translate = Translate::default();
        assert_eq!(
            translate.record(&Record::new(Kind::Down, Tool::Finger, 1, 0.5, 0.5)),
            [Action::TouchDown { slot: 1, x: 0.5, y: 0.5 }]
        );
        assert_eq!(translate.record(&Record::new(Kind::Hover, Tool::Stylus, 0, 0.1, 0.2)), [Action::PointerMove { x: 0.1, y: 0.2 }]);
        assert_eq!(
            translate.record(&Record::new(Kind::Down, Tool::Stylus, 0, 0.1, 0.2)),
            [Action::PointerMove { x: 0.1, y: 0.2 }, Action::Button { code: BTN_LEFT, pressed: true }]
        );
        assert_eq!(translate.record(&Record::new(Kind::Move, Tool::Stylus, 0, 0.2, 0.2)), [Action::PointerMove { x: 0.2, y: 0.2 }]);
        assert_eq!(
            translate.record(&Record::new(Kind::Up, Tool::Stylus, 0, 0.2, 0.2)),
            [Action::PointerMove { x: 0.2, y: 0.2 }, Action::Button { code: BTN_LEFT, pressed: false }]
        );
    }

    #[test]
    fn a_mouse_presses_what_it_holds_and_lets_go_when_the_phone_leaves() {
        let mut translate = Translate::default();
        let mut record = Record::new(Kind::Move, Tool::Mouse, 0, 0.3, 0.3);
        record.buttons = SECONDARY;
        assert_eq!(
            translate.record(&record),
            [Action::PointerMove { x: 0.3, y: 0.3 }, Action::Button { code: BTN_RIGHT, pressed: true }]
        );
        assert_eq!(translate.release(), [Action::Button { code: BTN_RIGHT, pressed: false }]);
        let mut scroll = Record::new(Kind::Scroll, Tool::Mouse, 0, 0.0, 0.0);
        scroll.b = -240;
        assert_eq!(translate.record(&scroll), [Action::Scroll { dx: 0.0, dy: -2.0 }]);
    }
}
