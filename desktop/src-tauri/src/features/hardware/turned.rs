//! The phone's pictures the right way up. A camera's sensor lies across the phone, so what it
//! gives lies on its side while the phone stands upright. The phone says how far to turn it.

use orither_viewer::{Frame, Plane};

use super::picture::Size;

/// How far a picture has to be turned, clockwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Not,
    Right,
    Around,
    Left,
}

impl Turn {
    /// As the phone says it.
    pub fn quarters(quarters: u8) -> Self {
        [Self::Not, Self::Right, Self::Around, Self::Left][usize::from(quarters % 4)]
    }
}

/// The frame turned. One that changes between lying and standing is also made smaller until all
/// of it is within `most`: a webcam's picture lies, and would cut most of a standing one off.
pub fn turned(frame: Frame, turn: Turn, most: Size) -> Frame {
    let own = Size { width: frame.width, height: frame.height };
    let size = match turn {
        Turn::Not => return frame,
        Turn::Around => own,
        Turn::Right | Turn::Left => whole(Size { width: own.height, height: own.width }, most),
    };
    let mut sizes = own.planes().into_iter().zip(size.planes());
    let planes = frame.planes.map(|plane| {
        let (own, size) = sizes.next().expect("a size for each plane");
        let data = match turn {
            Turn::Right => quarter(&plane, own, size, true),
            Turn::Left => quarter(&plane, own, size, false),
            Turn::Not | Turn::Around => around(&plane, own),
        };
        Plane { data, stride: size.0 }
    });
    Frame { width: size.width, height: size.height, planes }
}

/// `size` made smaller, if it has to be, until it is within `most`. The other side becomes even,
/// as the colour planes have half of it.
fn whole(size: Size, most: Size) -> Size {
    let even = |side: u32, of: u32, by: u32| ((side * of).div_ceil(by) + 1) & !1;
    if size.width <= most.width && size.height <= most.height {
        size
    } else if size.width * most.height > most.width * size.height {
        Size { width: most.width, height: even(size.height, most.width, size.width).min(most.height) }
    } else {
        Size { width: even(size.width, most.height, size.height).min(most.width), height: most.height }
    }
}

fn around(plane: &Plane, (across, down): (usize, usize)) -> Vec<u8> {
    let mut picture = Vec::with_capacity(across * down);
    for row in plane.data.chunks(plane.stride).take(down).rev() {
        picture.extend_from_slice(&row[..across]);
        let start = picture.len() - across;
        picture[start..].reverse();
    }
    picture
}

/// The plane turned by a quarter, to the `right` or the left, and made `width` by `height`. Only
/// ever whole rows are mixed, which a processor does many pixels at a time: first those that
/// become columns, then the others once they stand.
fn quarter(plane: &Plane, (across, down): (usize, usize), (width, height): (usize, usize), right: bool) -> Vec<u8> {
    let lying = fewer_rows(&plane.data, plane.stride, (across, down), width);
    let mut standing = vec![0; lying.len()];
    for (y, row) in standing.chunks_exact_mut(width).enumerate() {
        let column = lying[if right { y } else { across - 1 - y }..].iter().step_by(across);
        if right {
            row.iter_mut().rev().zip(column).for_each(|(to, &from)| *to = from);
        } else {
            row.iter_mut().zip(column).for_each(|(to, &from)| *to = from);
        }
    }
    fewer_rows(&standing, width, (width, across), height)
}

/// The plane with `rows` rows in place of its `down`, each mixed from those around its place in
/// the plane, so that no detail is skipped and no edge gets steps.
fn fewer_rows(data: &[u8], stride: usize, (across, down): (usize, usize), rows: usize) -> Vec<u8> {
    let mut picture = Vec::with_capacity(across * rows);
    let mut sums = vec![0u16; across];
    for row in 0..rows {
        sums.fill(WHOLE / 2);
        for (from, weight) in weights(row, down, rows) {
            for (sum, &pixel) in sums.iter_mut().zip(&data[from * stride..][..across]) {
                *sum += weight * u16::from(pixel);
            }
        }
        picture.extend(sums.iter().map(|&sum| (sum / WHOLE) as u8));
    }
    picture
}

/// What the weights of one row add up to. With it, the brightest sum still fits 16 bits.
const WHOLE: u16 = 256;

/// The rows that row `to` of `rows` is mixed from, out of `down`, with the weight of each: the
/// most for the one in its place, and none for one a whole row or further off.
fn weights(to: usize, down: usize, rows: usize) -> impl Iterator<Item = (usize, u16)> {
    let high = down as f32 / rows as f32;
    let middle = (to as f32 + 0.5) * high;
    let reach = high.max(1.0);
    let near = move |row: usize| (1.0 - (row as f32 + 0.5 - middle).abs() / reach).max(0.0);
    let around = (middle - reach).max(0.0) as usize..((middle + reach).ceil() as usize).min(down);
    let all: f32 = around.clone().map(near).sum();
    let (mut so_far, mut given) = (0.0, 0);
    // By what they add up to, so that rounding never makes the picture brighter or darker.
    let weights = around.map(move |row| {
        so_far += near(row);
        let before = std::mem::replace(&mut given, (so_far / all * f32::from(WHOLE)).round() as u16);
        (row, given - before)
    });
    weights.filter(|&(_, weight)| weight > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LARGE: Size = Size { width: 100, height: 100 };

    /// Each plane's rows, with `gap` bytes after each that belong to no picture.
    fn frame(width: u32, height: u32, planes: [&[u8]; 3], gap: usize) -> Frame {
        let size = Size { width, height };
        let mut planes = planes.into_iter().zip(size.planes()).map(|(pixels, (across, down))| {
            assert_eq!(pixels.len(), across * down);
            let data = pixels.chunks(across).flat_map(|row| [row, &vec![99; gap]].concat()).collect();
            Plane { data, stride: across + gap }
        });
        let planes = std::array::from_fn(|_| planes.next().unwrap());
        Frame { width, height, planes }
    }

    fn pixels(frame: &Frame) -> [Vec<u8>; 3] {
        let mut sizes = Size { width: frame.width, height: frame.height }.planes().into_iter();
        frame.planes.each_ref().map(|plane| {
            let (across, down) = sizes.next().unwrap();
            plane.data.chunks(plane.stride).take(down).flat_map(|row| row[..across].to_vec()).collect()
        })
    }

    /// 1 2 3 4
    /// 5 6 7 8
    fn small(gap: usize) -> Frame {
        frame(4, 2, [&[1, 2, 3, 4, 5, 6, 7, 8], &[11, 12], &[21, 22]], gap)
    }

    #[test]
    fn each_turn_is_clockwise_and_takes_the_colours_along() {
        let turns: [(_, _, &[u8], &[u8], &[u8]); 4] = [
            (Turn::Not, (4, 2), &[1, 2, 3, 4, 5, 6, 7, 8], &[11, 12], &[21, 22]),
            (Turn::Right, (2, 4), &[5, 1, 6, 2, 7, 3, 8, 4], &[11, 12], &[21, 22]),
            (Turn::Around, (4, 2), &[8, 7, 6, 5, 4, 3, 2, 1], &[12, 11], &[22, 21]),
            (Turn::Left, (2, 4), &[4, 8, 3, 7, 2, 6, 1, 5], &[12, 11], &[22, 21]),
        ];
        for (quarters, (turn, size, brightness, blue, red)) in turns.into_iter().enumerate() {
            assert_eq!(Turn::quarters(quarters as u8), turn);
            for gap in [0, 3] {
                let turned = turned(small(gap), turn, LARGE);
                assert_eq!((turned.width, turned.height), size, "{turn:?}");
                assert_eq!(pixels(&turned), [brightness, blue, red], "{turn:?} with {gap} bytes between rows");
            }
        }
    }

    #[test]
    fn odd_sizes_turn_whole() {
        let brightness: Vec<u8> = (1..=15).collect();
        let odd = || frame(5, 3, [&brightness, &[1, 2, 3, 4, 5, 6], &[7, 8, 9, 10, 11, 12]], 2);
        let right = turned(odd(), Turn::Right, LARGE);
        assert_eq!((right.width, right.height), (3, 5));
        assert_eq!(pixels(&right), [&[11, 6, 1, 12, 7, 2, 13, 8, 3, 14, 9, 4, 15, 10, 5][..], &[4, 1, 5, 2, 6, 3], &[10, 7, 11, 8, 12, 9]]);
        let back = turned(right, Turn::Left, LARGE);
        assert_eq!(pixels(&back), pixels(&odd()));
        let around = turned(turned(odd(), Turn::Around, LARGE), Turn::Around, LARGE);
        assert_eq!(pixels(&around), pixels(&odd()));
    }

    #[test]
    fn a_standing_picture_is_whole_in_a_lying_one() {
        let size = |width, height| Size { width, height };
        assert_eq!(whole(size(720, 1280), size(1280, 720)), size(406, 720));
        assert_eq!(whole(size(960, 1280), size(1280, 960)), size(720, 960));
        assert_eq!(whole(size(960, 1280), size(1280, 720)), size(540, 720));
        // One that is small enough stays as it is, as a lying one does.
        assert_eq!(whole(size(480, 640), size(1280, 720)), size(480, 640));
        for (own, most) in [(size(9, 1), size(4, 3)), (size(3, 100), size(100, 90)), (size(1000, 7), size(5, 5)), (size(3, 4), size(1, 1))] {
            let whole = whole(own, most);
            assert!(whole.width.min(whole.height) > 0 && whole.width <= most.width && whole.height <= most.height, "{own:?} in {most:?}: {whole:?}");
        }
    }

    #[test]
    fn smaller_pictures_lose_no_row_and_keep_their_brightness() {
        for (down, rows) in [(1280, 720), (720, 406), (640, 360), (7, 3), (5, 5), (3, 4), (1, 2), (9, 1)] {
            let mut used = vec![0u32; down];
            for row in 0..rows {
                let weights: Vec<_> = weights(row, down, rows).collect();
                assert_eq!(weights.iter().map(|&(_, weight)| weight).sum::<u16>(), WHOLE, "row {row} of {down} in {rows}");
                weights.iter().for_each(|&(from, weight)| used[from] += u32::from(weight));
            }
            // Each counts about as much as any other.
            let fair = 256.0 * rows as f32 / down as f32;
            assert!(used.iter().all(|&weight| (weight as f32 - fair).abs() <= fair / 2.0), "{down} in {rows}: {used:?}");
        }
        for bright in [0, 16, 128, 235, 255] {
            let plain = frame(64, 36, [&[bright; 64 * 36], &[bright; 32 * 18], &[128; 32 * 18]], 5);
            let small = turned(plain, Turn::Left, Size { width: 64, height: 36 });
            assert_eq!((small.width, small.height), (22, 36));
            assert_eq!(pixels(&small), [vec![bright; 22 * 36], vec![bright; 11 * 18], vec![128; 11 * 18]]);
        }
    }
}
