//! A picture as webcams take them: YU12, of one size whatever the phone films.

use orither_viewer::Frame;
use serde::{Deserialize, Serialize};

/// The size of a picture, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    /// How many bytes across and down each plane of a YU12 picture has: brightness, then
    /// the two colour planes at half the size each way.
    pub fn planes(self) -> [(usize, usize); 3] {
        let (width, height) = (self.width as usize, self.height as usize);
        let half = (width.div_ceil(2), height.div_ceil(2));
        [(width, height), half, half]
    }

    pub fn bytes(self) -> usize {
        self.planes().iter().map(|(across, down)| across * down).sum()
    }
}

/// A picture from the phone, fitted to the webcam.
pub struct Picture {
    /// The size the phone took it at, which a webcam on Linux takes on.
    #[cfg_attr(windows, expect(dead_code))]
    pub size: Size,
    pub bytes: Vec<u8>,
}

/// Black in YU12, plane by plane: the lowest brightness video uses, and no colour.
const BLACK: [u8; 3] = [16, 128, 128];

/// The frame as YU12 at `size`: centred, with black where it falls short and its edges
/// cut off where it is bigger. At the frame's own size this only takes out the gaps
/// between its rows.
pub fn fitted(frame: &Frame, size: Size) -> Vec<u8> {
    let own = Size { width: frame.width, height: frame.height };
    // Even shifts keep the half-size colour planes lined up with the brightness.
    let shift = |own: u32, wanted: u32| ((own.abs_diff(wanted) / 2) & !1) as usize;
    let (across, down) = (shift(own.width, size.width), shift(own.height, size.height));
    let mut bytes = Vec::with_capacity(size.bytes());
    for (index, (plane, (own, wanted))) in frame.planes.iter().zip(own.planes().into_iter().zip(size.planes())).enumerate() {
        let scale = if index == 0 { 1 } else { 2 };
        let (from_x, to_x, columns) = overlap(own.0, wanted.0, across / scale);
        let (from_y, to_y, rows) = overlap(own.1, wanted.1, down / scale);
        let start = bytes.len();
        bytes.resize(start + wanted.0 * wanted.1, BLACK[index]);
        for row in 0..rows {
            let source = &plane.data[(from_y + row) * plane.stride + from_x..][..columns];
            let target = start + (to_y + row) * wanted.0 + to_x;
            bytes[target..target + columns].copy_from_slice(source);
        }
    }
    bytes
}

/// For a line of `own` pixels centred on a line of `wanted`, `shift` apart: where the
/// copy starts in the first, where it lands in the second, and how many pixels it takes.
fn overlap(own: usize, wanted: usize, shift: usize) -> (usize, usize, usize) {
    if own >= wanted { (shift, 0, wanted) } else { (0, shift, own) }
}

/// A YU12 picture as NV12, which Windows' cameras take: the two colours of each four pixels are
/// side by side there.
#[cfg(any(windows, test))]
pub fn nv12(yu12: &[u8], size: Size) -> Vec<u8> {
    let (brightness, colours) = yu12.split_at((size.width * size.height) as usize);
    let (blue, red) = colours.split_at(colours.len() / 2);
    let mut picture = Vec::with_capacity(yu12.len());
    picture.extend_from_slice(brightness);
    picture.extend(blue.iter().zip(red).flat_map(|(&blue, &red)| [blue, red]));
    picture
}

#[cfg(any(not(windows), test))]
pub fn black(size: Size) -> Vec<u8> {
    let planes = size.planes().into_iter().zip(BLACK);
    planes.flat_map(|((across, down), black)| std::iter::repeat_n(black, across * down)).collect()
}

#[cfg(test)]
mod tests {
    use orither_viewer::Plane;

    use super::*;

    fn frame(width: u32, height: u32, planes: [(&[u8], usize); 3]) -> Frame {
        let planes = planes.map(|(data, stride)| Plane { data: data.to_vec(), stride });
        Frame { width, height, planes }
    }

    #[test]
    fn fitting_at_the_same_size_drops_row_padding() {
        let frame = frame(2, 2, [(&[1, 2, 0, 3, 4, 0], 3), (&[5, 0], 2), (&[6, 0], 2)]);
        assert_eq!(fitted(&frame, Size { width: 2, height: 2 }), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn fitting_a_narrow_picture_centres_it_on_black() {
        let frame = frame(2, 2, [(&[1, 2, 3, 4], 2), (&[5], 1), (&[6], 1)]);
        let fitted = fitted(&frame, Size { width: 6, height: 2 });
        let expected = [16, 16, 1, 2, 16, 16, 16, 16, 3, 4, 16, 16, 128, 5, 128, 128, 6, 128];
        assert_eq!(fitted, expected);
    }

    #[test]
    fn fitting_a_wide_picture_cuts_its_edges() {
        let brightness: Vec<u8> = (0..12).collect();
        let frame = frame(6, 2, [(&brightness, 6), (&[12, 13, 14], 3), (&[15, 16, 17], 3)]);
        assert_eq!(fitted(&frame, Size { width: 2, height: 2 }), [2, 3, 8, 9, 13, 16]);
    }

    #[test]
    fn nv12_puts_the_colours_side_by_side() {
        let yu12 = [1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 20, 21];
        assert_eq!(nv12(&yu12, Size { width: 4, height: 2 }), [1, 2, 3, 4, 5, 6, 7, 8, 10, 20, 11, 21]);
    }

    #[test]
    fn black_fills_every_plane() {
        assert_eq!(black(Size { width: 2, height: 2 }), [16, 16, 16, 16, 128, 128]);
    }
}
