//! Makes phone decoders show each picture as soon as it is decoded.
//!
//! A decoder that does not know how many pictures it must hold back before showing one
//! holds as many as the level allows: measured on Android's software AVC decoder with
//! NVENC's stream at 1920×1200, 14 pictures and 220 ms, with or without `KEY_LOW_LATENCY`.
//! The SPS says it in its VUI's bitstream restriction (`max_num_reorder_frames`,
//! `max_dec_frame_buffering`), which NVENC leaves out. With no B-frames nothing is ever
//! reordered, so the computer writes it in: no reordering, and a buffer of exactly the
//! reference frames. Moonlight does the same on the phone.

/// What an SPS says, for checks and for the stats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub profile: u8,
    pub level: u8,
    pub refs: u32,
    pub width_mbs: u32,
    pub height_map_units: u32,
    /// `max_num_reorder_frames` and `max_dec_frame_buffering`, when given.
    pub restriction: Option<(u32, u32)>,
}

/// Removes emulation prevention bytes: `00 00 03` carries `00 00`.
fn unescape(data: &[u8]) -> Vec<u8> {
    let (mut out, mut zeros) = (Vec::with_capacity(data.len()), 0);
    for &byte in data {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

/// Inserts them again, so that no start code appears inside.
fn escape(data: &[u8]) -> Vec<u8> {
    let (mut out, mut zeros) = (Vec::with_capacity(data.len() + 4), 0);
    for &byte in data {
        if zeros >= 2 && byte <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn u(&mut self, n: u32) -> Option<u32> {
        let mut value = 0u64;
        for _ in 0..n {
            let byte = *self.data.get(self.at / 8)?;
            value = (value << 1) | u64::from((byte >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        Some(value as u32)
    }

    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.u(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some(((1u64 << zeros) - 1 + u64::from(self.u(zeros)?)) as u32)
    }
}

#[derive(Default)]
struct Out {
    bytes: Vec<u8>,
    bits: usize,
}

impl Out {
    fn u(&mut self, n: u32, value: u32) {
        for i in (0..n).rev() {
            if self.bits.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if (value >> i) & 1 == 1 {
                *self.bytes.last_mut().unwrap() |= 1 << (7 - self.bits % 8);
            }
            self.bits += 1;
        }
    }

    fn ue(&mut self, value: u32) {
        let coded = u64::from(value) + 1;
        let length = 64 - coded.leading_zeros();
        self.u(length - 1, 0);
        for i in (0..length).rev() {
            self.u(1, ((coded >> i) & 1) as u32);
        }
    }
}

/// Reads fields and writes them out again as they were.
struct Copy<'a> {
    bits: Bits<'a>,
    out: Out,
}

impl Copy<'_> {
    fn u(&mut self, n: u32) -> Option<u32> {
        let value = self.bits.u(n)?;
        self.out.u(n, value);
        Some(value)
    }

    fn ue(&mut self) -> Option<u32> {
        let value = self.bits.ue()?;
        self.out.ue(value);
        Some(value)
    }

    fn se(&mut self) -> Option<i32> {
        let code = self.ue()?;
        Some(if code % 2 == 1 { code.div_ceil(2) as i32 } else { -((code / 2) as i32) })
    }

    fn hrd(&mut self) -> Option<()> {
        let count = self.ue()?;
        self.u(4)?;
        self.u(4)?;
        for _ in 0..=count {
            self.ue()?;
            self.ue()?;
            self.u(1)?;
        }
        self.u(20)?;
        Some(())
    }
}

const HIGH_PROFILES: [u8; 13] = [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135];

/// Parses an SPS NAL (its header byte first) and writes it again with a bitstream
/// restriction of no reordering. Returns what the original said, and the new NAL.
fn rewrite(nal: &[u8]) -> Option<(Info, Vec<u8>)> {
    let (&header, body) = nal.split_first()?;
    if header & 0x1f != 7 {
        return None;
    }
    let rbsp = unescape(body);
    let mut c = Copy { bits: Bits { data: &rbsp, at: 0 }, out: Out::default() };
    let profile = c.u(8)? as u8;
    c.u(8)?;
    let level = c.u(8)? as u8;
    c.ue()?;
    if HIGH_PROFILES.contains(&profile) {
        let chroma = c.ue()?;
        if chroma == 3 {
            c.u(1)?;
        }
        c.ue()?;
        c.ue()?;
        c.u(1)?;
        if c.u(1)? == 1 {
            for list in 0..if chroma == 3 { 12 } else { 8 } {
                if c.u(1)? == 1 {
                    let (mut last, mut next) = (8i32, 8i32);
                    for _ in 0..if list < 6 { 16 } else { 64 } {
                        if next != 0 {
                            next = (last + c.se()? + 256) % 256;
                        }
                        if next != 0 {
                            last = next;
                        }
                    }
                }
            }
        }
    }
    c.ue()?;
    match c.ue()? {
        0 => {
            c.ue()?;
        }
        1 => {
            c.u(1)?;
            c.se()?;
            c.se()?;
            for _ in 0..c.ue()? {
                c.se()?;
            }
        }
        _ => {}
    }
    let refs = c.ue()?;
    c.u(1)?;
    let width_mbs = c.ue()? + 1;
    let height_map_units = c.ue()? + 1;
    if c.u(1)? == 0 {
        c.u(1)?;
    }
    c.u(1)?;
    if c.u(1)? == 1 {
        for _ in 0..4 {
            c.ue()?;
        }
    }
    // From here the VUI is written anew: copied up to its bitstream restriction.
    let had_vui = c.bits.u(1)? == 1;
    c.out.u(1, 1);
    let mut restriction = None;
    if had_vui {
        if c.u(1)? == 1 && c.u(8)? == 255 {
            c.u(32)?;
        }
        if c.u(1)? == 1 {
            c.u(1)?;
        }
        if c.u(1)? == 1 {
            c.u(4)?;
            if c.u(1)? == 1 {
                c.u(24)?;
            }
        }
        if c.u(1)? == 1 {
            c.ue()?;
            c.ue()?;
        }
        if c.u(1)? == 1 {
            c.u(32)?;
            c.u(32)?;
            c.u(1)?;
        }
        let nal_hrd = c.u(1)? == 1;
        if nal_hrd {
            c.hrd()?;
        }
        let vcl_hrd = c.u(1)? == 1;
        if vcl_hrd {
            c.hrd()?;
        }
        if nal_hrd || vcl_hrd {
            c.u(1)?;
        }
        c.u(1)?;
        if c.bits.u(1)? == 1 {
            c.bits.u(1)?;
            for _ in 0..4 {
                c.bits.ue()?;
            }
            restriction = Some((c.bits.ue()?, c.bits.ue()?));
        }
    } else {
        // aspect ratio, overscan, video signal, chroma location, timing, NAL HRD,
        // VCL HRD and picture structure: none.
        c.out.u(8, 0);
    }
    let out = &mut c.out;
    out.u(1, 1); // bitstream_restriction_flag
    out.u(1, 1); // motion_vectors_over_pic_boundaries_flag
    out.ue(2); // max_bytes_per_pic_denom, as when absent
    out.ue(1); // max_bits_per_mb_denom, as when absent
    out.ue(15); // log2_max_mv_length_horizontal, as when absent
    out.ue(15); // log2_max_mv_length_vertical
    out.ue(0); // max_num_reorder_frames
    out.ue(refs.max(1)); // max_dec_frame_buffering
    out.u(1, 1); // rbsp_stop_one_bit, then zeros to the byte
    let mut nal = vec![header];
    nal.extend(escape(&c.out.bytes));
    Some((Info { profile, level, refs, width_mbs, height_map_units, restriction }, nal))
}

/// What an SPS NAL says.
pub fn info(nal: &[u8]) -> Option<Info> {
    rewrite(nal).map(|(info, _)| info)
}

/// Rewrites every SPS in an Annex B buffer (the config packet), leaving the rest. An SPS
/// that does not parse stays as it was.
pub fn low_latency(annex_b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(annex_b.len() + 8);
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= annex_b.len() {
        if annex_b[i] == 0 && annex_b[i + 1] == 0 && annex_b[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut copied = 0;
    for (n, &start) in starts.iter().enumerate() {
        let mut end = starts.get(n + 1).map_or(annex_b.len(), |next| next - 3);
        // A four-byte start code's leading zero belongs to it, not to this NAL.
        if n + 1 < starts.len() && end > start && annex_b[end - 1] == 0 {
            end -= 1;
        }
        if annex_b.get(start).is_some_and(|header| header & 0x1f == 7)
            && let Some((_, nal)) = rewrite(&annex_b[start..end])
        {
            out.extend_from_slice(&annex_b[copied..start]);
            out.extend(nal);
            copied = end;
        }
    }
    out.extend_from_slice(&annex_b[copied..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
    }

    /// The SPS each encoder wrote at 1920×1200 in the spike.
    const NVENC: &str = "6742c0329590078025ec05a808080a000007d00003a98108";
    const VA: &str = "27640032ac11128078025effc000400044000003000400000301e27682010b80";
    const X264_444: &str = "67f4003291968078025ec05a808080a0000003002000000f11e30654";

    #[test]
    fn nvenc_gets_a_restriction_and_keeps_the_rest() {
        let before = info(&hex(NVENC)).unwrap();
        assert_eq!((before.profile, before.level, before.refs), (66, 50, 3));
        assert_eq!((before.width_mbs, before.height_map_units), (120, 75));
        assert_eq!(before.restriction, None);
        let (_, after) = rewrite(&hex(NVENC)).unwrap();
        let after = info(&after).unwrap();
        assert_eq!(after.restriction, Some((0, 3)));
        assert_eq!(Info { restriction: None, ..after }, before);
    }

    #[test]
    fn an_existing_restriction_is_replaced() {
        let before = info(&hex(VA)).unwrap();
        assert_eq!((before.profile, before.refs, before.restriction), (100, 1, Some((0, 2))));
        let (_, after) = rewrite(&hex(VA)).unwrap();
        assert_eq!(info(&after).unwrap().restriction, Some((0, 1)));
    }

    #[test]
    fn high_444_with_its_extra_fields_parses() {
        let before = info(&hex(X264_444)).unwrap();
        assert_eq!((before.profile, before.width_mbs, before.restriction), (244, 120, Some((0, 1))));
    }

    #[test]
    fn rewriting_twice_changes_nothing_more() {
        let (_, once) = rewrite(&hex(NVENC)).unwrap();
        let (_, twice) = rewrite(&once).unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn a_config_packet_keeps_its_pps() {
        let mut config = vec![0, 0, 0, 1];
        config.extend(hex(NVENC));
        config.extend([0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80]);
        let fixed = low_latency(&config);
        assert!(fixed.ends_with(&[0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80]));
        assert!(fixed.starts_with(&[0, 0, 0, 1, 0x67]));
        let sps_end = fixed.len() - 8;
        assert_eq!(info(&fixed[4..sps_end]).unwrap().restriction, Some((0, 3)));
    }

    #[test]
    fn escaping_round_trips() {
        let raw = [0u8, 0, 1, 0, 0, 0, 0, 0, 3, 7];
        let escaped = escape(&raw);
        assert!(!escaped.windows(3).any(|w| w == [0, 0, 1] || w == [0, 0, 0]));
        assert_eq!(unescape(&escaped), raw);
    }
}
