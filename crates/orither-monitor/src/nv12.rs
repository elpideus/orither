//! The colours H.264 encoders take, NV12, from those a Windows desktop is drawn in: a whole
//! picture of brightness, then one of colour at half the size, in video's narrower range
//! (BT.709).

use std::thread;

/// A picture this many rows high or lower is not worth a second thread.
const ROWS_PER_THREAD: usize = 270;
const MOST_THREADS: usize = 4;

/// The bytes of a picture this size, both sides even.
pub fn size(width: usize, height: usize) -> usize {
    width * height * 3 / 2
}

/// What share of a picture differs from another of the same size, by its brightness. Every
/// fourth row is looked at, a stretch at a time, which finds all that is larger than a pointer.
pub fn changed(before: &[u8], now: &[u8], (width, height): (usize, usize)) -> f64 {
    const STRETCH: usize = 32;
    if before.len() != now.len() {
        return 1.0;
    }
    fn stretches(picture: &[u8], (width, height): (usize, usize)) -> impl Iterator<Item = &[u8]> {
        picture.chunks_exact(width).take(height).step_by(4).flat_map(|row| row.chunks(STRETCH))
    }
    let size = (width, height);
    let differ = stretches(before, size).zip(stretches(now, size)).filter(|(before, now)| before != now).count();
    differ as f64 / stretches(now, size).count() as f64
}

/// Half the picture in each direction, for one larger than encoders take. The rows of `out`
/// follow each other.
pub fn halve(bgra: &[u8], stride: usize, (width, height): (usize, usize), out: &mut Vec<u8>) {
    out.clear();
    out.reserve((width / 2) * (height / 2) * 4);
    for pair in 0..height / 2 {
        let upper = &bgra[pair * 2 * stride..][..width / 2 * 8];
        let lower = &bgra[(pair * 2 + 1) * stride..][..width / 2 * 8];
        for (upper, lower) in upper.as_chunks::<8>().0.iter().zip(lower.as_chunks::<8>().0) {
            out.extend((0..4).map(|at| {
                ((u32::from(upper[at]) + u32::from(upper[at + 4]) + u32::from(lower[at]) + u32::from(lower[at + 4]) + 2) >> 2) as u8
            }));
        }
    }
}

/// Turns blue, green, red and unused bytes, in rows `stride` bytes apart, into `out`, whose
/// rows follow each other. Both sides are even.
pub fn from_bgra(bgra: &[u8], stride: usize, (width, height): (usize, usize), out: &mut [u8]) {
    let (brightness, colour) = out[..size(width, height)].split_at_mut(width * height);
    let threads = (height / ROWS_PER_THREAD).clamp(1, MOST_THREADS);
    // Pairs of rows, as they share one row of colour.
    let pairs = (height / 2).div_ceil(threads);
    thread::scope(|scope| {
        let parts = brightness.chunks_mut(pairs * 2 * width).zip(colour.chunks_mut(pairs * width));
        for (part, (brightness, colour)) in parts.enumerate() {
            let bgra = &bgra[part * pairs * 2 * stride..];
            let mut work = move || rows(bgra, stride, width, brightness, colour);
            if threads == 1 {
                work();
            } else {
                scope.spawn(work);
            }
        }
    });
}

fn rows(bgra: &[u8], stride: usize, width: usize, brightness: &mut [u8], colour: &mut [u8]) {
    for (pair, (brightness, colour)) in brightness.chunks_exact_mut(2 * width).zip(colour.chunks_exact_mut(width)).enumerate() {
        let upper = &bgra[pair * 2 * stride..][..width * 4];
        let lower = &bgra[(pair * 2 + 1) * stride..][..width * 4];
        let (first, second) = brightness.split_at_mut(width);
        bright(upper, first);
        bright(lower, second);
        for ((upper, lower), out) in upper.as_chunks::<8>().0.iter().zip(lower.as_chunks::<8>().0).zip(colour.as_chunks_mut::<2>().0) {
            let mean = |at: usize| (i32::from(upper[at]) + i32::from(upper[at + 4]) + i32::from(lower[at]) + i32::from(lower[at + 4]) + 2) >> 2;
            let (b, g, r) = (mean(0), mean(1), mean(2));
            out[0] = (((-26 * r - 86 * g + 112 * b + 128) >> 8) + 128) as u8;
            out[1] = (((112 * r - 102 * g - 10 * b + 128) >> 8) + 128) as u8;
        }
    }
}

fn bright(bgra: &[u8], out: &mut [u8]) {
    for ([b, g, r, _], out) in bgra.as_chunks().0.iter().zip(out) {
        let (b, g, r) = (u32::from(*b), u32::from(*g), u32::from(*r));
        *out = (((47 * r + 157 * g + 16 * b + 128) >> 8) + 16) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_how_much_of_a_picture_changed() {
        let picture = vec![16; size(64, 16)];
        let mut other = picture.clone();
        assert_eq!(changed(&picture, &other, (64, 16)), 0.0);
        // The right half of the second row looked at, of four, and then all of it.
        other[4 * 64 + 40] = 17;
        assert_eq!(changed(&picture, &other, (64, 16)), 1.0 / 8.0);
        assert_eq!(changed(&picture, &vec![90; size(64, 16)], (64, 16)), 1.0);
        assert_eq!(changed(&[], &picture, (64, 16)), 1.0);
    }

    /// A picture whose rows are `gap` bytes longer than they need to be.
    fn picture(width: usize, height: usize, gap: usize, colour: impl Fn(usize, usize) -> [u8; 3]) -> (Vec<u8>, usize) {
        let mut bgra = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let [r, g, b] = colour(x, y);
                bgra.extend([b, g, r, 0]);
            }
            bgra.extend(vec![0xEE; gap]);
        }
        (bgra, width * 4 + gap)
    }

    fn converted(width: usize, height: usize, gap: usize, colour: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        let (bgra, stride) = picture(width, height, gap, colour);
        let mut out = vec![0; size(width, height)];
        from_bgra(&bgra, stride, (width, height), &mut out);
        out
    }

    #[test]
    fn black_white_and_the_primaries_are_where_video_keeps_them() {
        let one = |colour| {
            let out = converted(2, 2, 0, |_, _| colour);
            (out[0], out[4], out[5])
        };
        assert_eq!(one([0, 0, 0]), (16, 128, 128));
        assert_eq!(one([255, 255, 255]), (235, 128, 128));
        assert_eq!(one([255, 0, 0]), (63, 102, 240));
        assert_eq!(one([0, 255, 0]), (172, 42, 26));
        assert_eq!(one([0, 0, 255]), (32, 240, 118));
    }

    #[test]
    fn rows_longer_than_the_picture_are_read_right() {
        let halves = |x: usize, _| if x < 2 { [0, 0, 0] } else { [255, 255, 255] };
        assert_eq!(converted(4, 2, 0, halves), converted(4, 2, 12, halves));
        assert_eq!(converted(4, 2, 12, halves)[..8], [16, 16, 235, 235, 16, 16, 235, 235]);
    }

    #[test]
    fn half_a_picture_mixes_each_four_pixels() {
        let (bgra, stride) = picture(4, 2, 8, |x, y| if x < 2 { [100, 0, 0] } else { [0, 40 * y as u8, 8] });
        let mut out = vec![1, 2, 3];
        halve(&bgra, stride, (4, 2), &mut out);
        assert_eq!(out, [0, 0, 100, 0, 8, 20, 0, 0]);
    }

    #[test]
    fn a_picture_split_over_threads_is_the_same_picture() {
        // High enough for four threads, with an uneven last part.
        let (width, height) = (16, 1082);
        let shades = |x: usize, y: usize| [(x * 16) as u8, (y % 256) as u8, ((x + y) % 256) as u8];
        let out = converted(width, height, 4, shades);
        let (bgra, stride) = picture(width, height, 4, shades);
        let mut plain = vec![0; size(width, height)];
        let (brightness, colour) = plain.split_at_mut(width * height);
        rows(&bgra, stride, width, brightness, colour);
        assert!(out == plain);
    }
}
