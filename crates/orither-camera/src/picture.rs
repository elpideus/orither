//! The camera's pictures: their one size, the ways programs may take them, and what they show
//! while the phone sends none.

/// The size every program that films people takes.
pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
const PIXELS: usize = WIDTH * HEIGHT;
/// The bytes of one as NV12, which is how Orither sends it: brightness for each pixel, then the
/// two colours in turn for each four.
pub const PICTURE: usize = PIXELS * 3 / 2;
#[cfg(windows)]
pub const FPS: u32 = 30;

/// "No picture from your phone. Open Orither to see why.", white on black, one byte a pixel. True
/// without Orither and with it alike, which a program that films cannot tell apart. Drawn with
/// `still.sh`.
static WORDS: &[u8; WORDS_WIDTH * WORDS_HEIGHT] = include_bytes!("still.gray");
const WORDS_WIDTH: usize = 880;
const WORDS_HEIGHT: usize = 128;
/// Orither's dark grey, and how much brighter its text is.
const DARK: u8 = 36;
const BRIGHTER: u32 = 180;

/// How the bytes of a picture may lie. The first is what most webcams give.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    Yuy2,
    Nv12,
    I420,
}

impl Format {
    pub const ALL: [Self; 3] = [Self::Yuy2, Self::Nv12, Self::I420];

    #[cfg(windows)]
    pub fn code(self) -> [u8; 4] {
        *match self {
            Self::Yuy2 => b"YUY2",
            Self::Nv12 => b"NV12",
            Self::I420 => b"I420",
        }
    }

    pub fn bits(self) -> u16 {
        if self == Self::Yuy2 { 16 } else { 12 }
    }

    /// The bytes of one picture.
    pub fn size(self) -> usize {
        PIXELS * usize::from(self.bits()) / 8
    }

    /// Writes an NV12 picture this way. Nothing happens if either has another size than it should.
    pub fn write(self, picture: &[u8], out: &mut [u8]) {
        if picture.len() != PICTURE || out.len() != self.size() {
            return;
        }
        let (bright, colours) = picture.split_at(PIXELS);
        match self {
            Self::Nv12 => out.copy_from_slice(picture),
            Self::I420 => {
                let (to_bright, to_colours) = out.split_at_mut(PIXELS);
                to_bright.copy_from_slice(bright);
                let (blues, reds) = to_colours.split_at_mut(PIXELS / 4);
                for ((pair, blue), red) in colours.as_chunks::<2>().0.iter().zip(blues).zip(reds) {
                    [*blue, *red] = *pair;
                }
            }
            Self::Yuy2 => {
                let rows = out.as_chunks_mut::<{ WIDTH * 2 }>().0.iter_mut().zip(bright.as_chunks::<WIDTH>().0);
                for (row, (to, bright)) in rows.enumerate() {
                    let colours = &colours.as_chunks::<WIDTH>().0[row / 2];
                    let pairs = bright.as_chunks::<2>().0.iter().zip(colours.as_chunks::<2>().0);
                    for (to, (&[left, right], &[blue, red])) in to.as_chunks_mut::<4>().0.iter_mut().zip(pairs) {
                        *to = [left, blue, right, red];
                    }
                }
            }
        }
    }
}

/// A plain dark picture, for the moment until the phone films.
pub fn dark() -> Vec<u8> {
    let mut picture = vec![DARK; PICTURE];
    picture[PIXELS..].fill(128);
    picture
}

/// The picture that says what to do when nothing sends any.
pub fn still() -> Vec<u8> {
    let mut picture = dark();
    let top = (HEIGHT - WORDS_HEIGHT) / 2;
    for (row, words) in picture.as_chunks_mut::<WIDTH>().0.iter_mut().skip(top).zip(WORDS.as_chunks::<WORDS_WIDTH>().0) {
        for (pixel, &word) in row[(WIDTH - WORDS_WIDTH) / 2..].iter_mut().zip(words) {
            *pixel = DARK + (u32::from(word) * BRIGHTER / 255) as u8;
        }
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each byte tells where it is from.
    fn picture() -> Vec<u8> {
        (0..PICTURE).map(|at| (at % 251) as u8).collect()
    }

    #[test]
    fn each_format_holds_the_same_picture() {
        let picture = picture();
        let written = Format::ALL.map(|format| {
            let mut out = vec![0; format.size()];
            format.write(&picture, &mut out);
            out
        });
        let [yuy2, nv12, i420] = &written;
        assert_eq!(nv12, &picture);
        for (x, y) in [(0, 0), (1, 0), (2, 1), (1279, 719), (640, 361), (333, 718)] {
            let colour = PIXELS + y / 2 * WIDTH + x / 2 * 2;
            let expected = [picture[y * WIDTH + x], picture[colour], picture[colour + 1]];
            let pair = (y * WIDTH + x / 2 * 2) * 2;
            assert_eq!([yuy2[pair + x % 2 * 2], yuy2[pair + 1], yuy2[pair + 3]], expected, "YUY2 at {x}, {y}");
            let quarter = PIXELS + y / 2 * WIDTH / 2 + x / 2;
            assert_eq!([i420[y * WIDTH + x], i420[quarter], i420[quarter + PIXELS / 4]], expected, "I420 at {x}, {y}");
        }
    }

    #[test]
    fn other_sizes_write_nothing() {
        for format in Format::ALL {
            let mut out = vec![9; format.size() + 1];
            format.write(&picture(), &mut out);
            format.write(&[1; 7], &mut out[..format.size()]);
            format.write(&[], &mut []);
            assert!(out.iter().all(|&byte| byte == 9));
        }
    }

    #[test]
    fn the_still_picture_says_something_in_its_middle_only() {
        let (dark, still) = (dark(), still());
        assert_eq!(still.len(), PICTURE);
        let differs: Vec<_> = (0..PICTURE).filter(|&at| dark[at] != still[at]).collect();
        assert!(differs.len() > 5_000);
        assert!(differs.iter().all(|at| (300..420).contains(&(at / WIDTH)) && (190..1090).contains(&(at % WIDTH))));
        assert!(still[..PIXELS].iter().any(|&bright| bright > 200) && still[..PIXELS].iter().all(|&bright| (16..=235).contains(&bright)));
    }
}
