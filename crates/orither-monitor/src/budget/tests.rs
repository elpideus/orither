//! The budget with the sizes that Windows' own encoder gave a page of text of 1920x1080, over a
//! link that takes 2 Mbit/s, with the pacer and the bit rate the phone's stream really has.

use std::{sync::mpsc, time::Duration};

use orither_link::{
    rate::BitRate,
    video::{self, Sending},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{Instant, sleep, sleep_until},
};

use super::*;

const SIZE: (u32, u32) = (1920, 1080);

/// Between the two recorded sizes around `at`, in equal parts of the logarithm.
fn recorded(sizes: &[(f64, f64)], at: f64) -> f64 {
    let after = sizes.iter().position(|&(x, _)| x >= at).unwrap_or(sizes.len() - 1).max(1);
    let ((x, low), (to, high)) = (sizes[after - 1], sizes[after]);
    let part = ((at - x) / (to - x)).clamp(0.0, 1.0);
    (low.ln() + (high.ln() - low.ln()) * part).exp()
}

/// Windows' own encoder, as recorded on Windows 11 (build 26100) on 24 December 2026.
#[derive(Default)]
struct Recorded {
    last: Option<f64>,
    /// As it was when it chose for itself, with a bit rate of 20 Mbit/s and then of 2.
    ignores: bool,
    /// Pictures of the fast page so far.
    fast: usize,
    /// The finest quantizer the photo has had: going back to it costs nothing.
    finest: Option<f64>,
}

impl Recorded {
    /// A key frame by its quantizer. The finest is what it gives when nobody chooses.
    const KEY: [(f64, f64); 4] = [(31.0, 231_823.0), (44.0, 55_040.0), (48.0, 33_161.0), (51.0, 22_474.0)];
    /// The page scrolled by six rows.
    const SCROLLED: [(f64, f64); 4] = [(30.0, 4_401.0), (40.0, 2_655.0), (48.0, 2_159.0), (51.0, 1_869.0)];
    /// What part of a key frame it took to sharpen the page by so many steps.
    const SHARPER: [(f64, f64); 4] = [(0.0, 0.001), (3.0, 0.26), (8.0, 0.47), (14.0, 0.54)];

    /// A page that scrolls by a third of the screen's pixels each time, for all of them.
    const FAST: [(f64, f64); 4] = [(23.0, 158_000.0), (40.0, 70_000.0), (47.0, 50_000.0), (51.0, 31_500.0)];
    /// What each picture of it took of that, one after the other.
    const UNEVEN: [f64; 8] = [0.96, 1.08, 1.22, 0.74, 1.0, 1.28, 0.82, 1.05];

    /// Pictures of a page that scrolls while the computer is busy: what each would take in MB were its
    /// quantizer 0 and all of it new. The encoder finds where some moved from, and others not.
    #[rustfmt::skip]
    const UNEASY: [f64; 80] = [
        27.9, 14.5, 27.1, 11.7, 19.4, 10.1, 26.9, 18.0, 13.0, 12.2, 11.9, 21.2, 21.5, 11.7, 14.6, 12.7,
        9.9, 5.2, 7.9, 11.3, 5.3, 3.6, 8.6, 19.9, 4.7, 2.6, 8.9, 7.9, 6.5, 5.9, 5.5, 5.4,
        20.8, 4.5, 3.8, 16.6, 17.9, 23.5, 17.0, 20.2, 13.8, 12.2, 22.7, 12.3, 9.7, 12.8, 21.9, 9.2,
        5.5, 16.9, 11.5, 16.5, 18.3, 7.7, 21.4, 6.0, 5.4, 8.7, 18.7, 12.8, 8.8, 6.5, 9.2, 3.5,
        16.2, 26.1, 2.9, 17.3, 14.7, 7.0, 12.0, 5.9, 5.0, 4.4, 4.0, 8.3, 4.3, 5.3, 3.1, 4.3,
    ];

    /// What it took to sharpen a photo, Windows' wallpaper, from a key frame at 51 to each.
    const PHOTO: [(f64, f64); 11] = [
        (22.0, 579_000.0),
        (23.0, 506_000.0),
        (24.0, 440_000.0),
        (25.0, 403_000.0),
        (27.0, 309_000.0),
        (31.0, 183_000.0),
        (35.0, 98_000.0),
        (39.0, 50_000.0),
        (43.0, 21_000.0),
        (47.0, 5_300.0),
        (51.0, 100.0),
    ];

    fn picture(&mut self, key: bool, quantizer: u32, page: Page) -> usize {
        let scrolled = page != Page::Still;
        if self.ignores {
            return if key { 218_117 } else { 2_213 };
        }
        let quantizer = f64::from(quantizer);
        if page == Page::Photo {
            let finest = self.finest.replace(self.finest.unwrap_or(51.0).min(quantizer)).unwrap_or(51.0);
            let taken = recorded(&Self::PHOTO, quantizer) - recorded(&Self::PHOTO, finest);
            return if key { 14_179 } else { taken.max(120.0) as usize };
        }
        // Finer than what was recorded, by the rule the recorded ones follow.
        let whole = recorded(&Self::KEY, quantizer) * ((31.0 - quantizer).max(0.0) / HALVES_EVERY).exp2();
        let last = self.last.replace(quantizer);
        let Some(last) = last.filter(|_| !key) else { return whole as usize };
        if page == Page::Opens {
            return (whole * page.changed()) as usize;
        }
        if page == Page::Uneasy {
            self.fast += 1;
            return (Self::UNEASY[self.fast % 80] * 1e6 * page.changed() * coarseness(quantizer)) as usize;
        }
        if page == Page::Fast {
            self.fast += 1;
            return (recorded(&Self::FAST, quantizer) * page.changed() * Self::UNEVEN[self.fast % 8]) as usize;
        }
        let sharper = whole * recorded(&Self::SHARPER, last - quantizer);
        (sharper + if scrolled { recorded(&Self::SCROLLED, quantizer) } else { 100.0 }) as usize
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Still,
    /// The same with a photo, which gets far larger as it sharpens.
    Photo,
    /// By six rows with each picture.
    Scrolls,
    /// So far that a third of the pixels are other ones.
    Fast,
    /// The same as the encoder gave it on a busy computer.
    Uneasy,
    /// A window opens over most of it, for a tenth of a second, every 0.7 seconds.
    Opens,
}

impl Page {
    /// What it does at that moment, in microseconds.
    fn at(self, now: u64) -> Self {
        match self {
            Self::Opens if now % 700_000 >= 100_000 => Self::Still,
            other => other,
        }
    }

    fn changed(self) -> f64 {
        match self {
            Self::Opens => 0.7,
            Self::Still | Self::Photo => 0.0,
            Self::Scrolls => 0.9,
            Self::Fast | Self::Uneasy => 0.33,
        }
    }
}

enum Told {
    KeyFrame,
    Kbps(u32),
    Delivers(Duration, f64, u64),
}

struct Steer {
    told: mpsc::Sender<Told>,
    rate: BitRate,
    /// The bit rate counts in the system's time, the test in its own.
    began: (std::time::Instant, Instant),
}

impl Steer {
    fn now(&self) -> std::time::Instant {
        self.began.0 + self.began.1.elapsed()
    }
}

impl Sending for Steer {
    fn key_frame(&mut self) {
        let _ = self.told.send(Told::KeyFrame);
    }

    fn dropped(&mut self) {
        if let Some(bps) = self.rate.dropped(self.now()) {
            let _ = self.told.send(Told::Kbps(bps / 1000));
        }
    }

    fn confirmed(&mut self, late: Duration) {
        if let Some(bps) = self.rate.arrived(late, self.now()) {
            let _ = self.told.send(Told::Kbps(bps / 1000));
        }
    }

    fn delivers(&mut self, late: Duration, rate: f64, waiting: u64) {
        let _ = self.told.send(Told::Delivers(late, rate, waiting));
    }
}

struct Arrived {
    at: Duration,
    late: Duration,
    key: bool,
    bytes: usize,
    quantizer: u32,
}

/// `seconds` of a page over a link of
/// `link` kbit/s while the route's bit rate is `top`: the pictures as they arrive.
async fn watch(top: u32, link: u32, seconds: u64, page: Page, follows: bool) -> Vec<Arrived> {
    watch_by(Duration::ZERO, top, |_| link, seconds, page, follows).await
}

/// The same with a phone whose clock only `ticks` so often, so it takes less than the link gives.
async fn watch_by(ticks: Duration, top: u32, link: impl Fn(u64) -> u32, seconds: u64, page: Page, follows: bool) -> Vec<Arrived> {
    let (mut capture, source) = tokio::io::duplex(1 << 20);
    let (mut to_phone, mut from_computer) = tokio::io::duplex(1 << 20);
    let (mut confirm, confirmations) = tokio::io::duplex(1 << 10);
    let (tell, told) = mpsc::channel();
    let began = Instant::now();
    let steer = Steer { told: tell, rate: BitRate::new(top * 1000, std::time::Instant::now()).unwrap(), began: (std::time::Instant::now(), began) };

    // What the stream's thread does with the screen's pictures, 60 a second.
    let capturing = async move {
        capture.write_all(&video::H264).await.unwrap();
        capture.write_all(&video::session(SIZE.0, SIZE.1)).await.unwrap();
        let (mut budget, mut encoder) = (Budget::new(top, SIZE, follows), Recorded { ignores: !follows, ..Recorded::default() });
        let (mut key, mut fed) = (true, None::<Instant>);
        loop {
            while let Ok(told) = told.try_recv() {
                match told {
                    Told::KeyFrame => {
                        budget.lost();
                        key = true;
                    }
                    Told::Kbps(kbps) => budget.set_kbps(kbps),
                    Told::Delivers(late, rate, waiting) => budget.delivers(late, rate, waiting),
                }
            }
            let now = began.elapsed().as_micros() as u64;
            let page = page.at(now);
            let due = page.changed() > 0.0 || key || fed.is_none_or(|fed| fed.elapsed() >= Duration::from_millis(100));
            if due && budget.room(now) {
                let quantizer = budget.quantizer(key, page.changed());
                let mut bytes = vec![0; encoder.picture(key, quantizer, page)];
                budget.took(bytes.len(), key);
                bytes[0] = quantizer as u8;
                if capture.write_all(&video::packet(false, key, now, &bytes)).await.is_err() {
                    return;
                }
                (key, fed) = (false, Some(Instant::now()));
            }
            // A busy computer takes longer for each, and now and then stands still.
            let takes = match page {
                Page::Uneasy if began.elapsed().as_millis() % 3_000 < 50 => 285_000,
                Page::Uneasy => 40_000,
                _ => 16_667,
            };
            sleep(Duration::from_micros(takes)).await;
        }
    };

    let receiving = async move {
        let mut start = [0; 8];
        from_computer.read_exact(&mut start).await.unwrap();
        let (mut read, mut total, mut free) = (vec![0; 4096], 0u64, Instant::now());
        let (mut held, mut arrived) = (Vec::new(), Vec::new());
        while began.elapsed() < Duration::from_secs(seconds) {
            let Ok(got) = tokio::time::timeout(Duration::from_secs(1), from_computer.read(&mut read)).await else { continue };
            let got = got.unwrap();
            free = free.max(Instant::now()) + Duration::from_secs_f64(got as f64 * 8.0 / f64::from(link(began.elapsed().as_secs())) / 1000.0);
            let mut woken = free - began;
            if !ticks.is_zero() {
                woken = ticks * (woken.as_secs_f64() / ticks.as_secs_f64()).ceil() as u32;
            }
            sleep_until(began + woken).await;
            total += got as u64;
            confirm.write_all(&total.to_be_bytes()).await.unwrap();
            held.extend_from_slice(&read[..got]);
            while held.len() >= 12 {
                let length = if held[0] & 0x80 != 0 { 0 } else { u32::from_be_bytes(held[8..12].try_into().unwrap()) as usize };
                if held.len() < 12 + length {
                    break;
                }
                let packet: Vec<u8> = held.drain(..12 + length).collect();
                if length > 0 {
                    let taken = u64::from_be_bytes(packet[..8].try_into().unwrap()) & ((1 << 61) - 1);
                    let at = began.elapsed();
                    arrived.push(Arrived { at, late: at - Duration::from_micros(taken), key: packet[0] & 0x20 != 0, bytes: length, quantizer: packet[12].into() });
                }
            }
        }
        arrived
    };

    tokio::select! {
        arrived = receiving => arrived,
        () = capturing => unreachable!("the phone went away"),
        sent = video::pace_over(source, &mut to_phone, confirmations, steer) => unreachable!("the pacer stopped: {sent:?}"),
    }
}

fn told(arrived: &[Arrived]) {
    let mut second = 0;
    for part in arrived.chunk_by(|a, b| a.at.as_secs() == b.at.as_secs()) {
        let keys: Vec<_> = part.iter().filter(|one| one.key).map(|one| (one.bytes, one.quantizer)).collect();
        let late = part.iter().map(|one| one.late.as_millis()).max().unwrap();
        second = second.max(part[0].at.as_secs());
        println!("{second:2} s: {:2} pictures, quantizer {:2} to {:2}, {late:4} ms late at most, key frames {keys:?}", part.len(),
            part.iter().map(|one| one.quantizer).min().unwrap(), part.iter().map(|one| one.quantizer).max().unwrap());
    }
}

/// The pictures in each whole second.
fn each_second(arrived: &[Arrived], seconds: u64) -> Vec<usize> {
    (0..seconds).map(|second| arrived.iter().filter(|one| one.at.as_secs() == second).count()).collect()
}

#[tokio::test(start_paused = true)]
async fn a_scrolling_page_keeps_moving_over_a_narrow_link() {
    for (top, page) in [20_000, 8_000, 4_000].into_iter().flat_map(|top| [(top, Page::Scrolls), (top, Page::Fast)]) {
        println!("from {top} kbit/s, {}", if page == Page::Fast { "fast" } else { "slowly" });
        let arrived = watch(top, 2_000, 60, page, true).await;
        told(&arrived);
        assert!(arrived[0].at < Duration::from_millis(150), "the first picture came after {:?}", arrived[0].at);
        let each = each_second(&arrived, 60);
        assert!(each.iter().all(|&pictures| pictures >= 10), "{each:?}");
        let keys: Vec<_> = arrived.iter().filter(|one| one.key).map(|one| one.bytes).collect();
        assert!(keys.iter().all(|&bytes| bytes <= 35_000), "{keys:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_wide_link_shows_a_sharp_page_soon() {
    let arrived = watch(20_000, 100_000, 5, Page::Scrolls, true).await;
    told(&arrived);
    let sharp = arrived.iter().find(|one| one.quantizer <= 26).unwrap();
    assert!(sharp.at < Duration::from_secs(1), "sharp after {:?}", sharp.at);
    assert!(arrived.iter().filter(|one| one.key).count() == 1);
    assert!(each_second(&arrived, 5)[1..].iter().all(|&pictures| pictures >= 55));
}

#[tokio::test(start_paused = true)]
async fn a_page_that_stands_still_gets_sharp_over_a_narrow_link() {
    let arrived = watch(20_000, 2_000, 10, Page::Still, true).await;
    told(&arrived);
    let sharp = arrived.iter().find(|one| one.quantizer <= 29).unwrap();
    assert!(sharp.at < Duration::from_secs(3), "sharp after {:?}", sharp.at);
}

#[tokio::test(start_paused = true)]
async fn an_encoder_that_makes_large_key_frames_anyway_gets_going_too() {
    let arrived = watch(20_000, 2_000, 30, Page::Scrolls, false).await;
    told(&arrived);
    let each = each_second(&arrived, 30);
    assert!(each[4..].iter().all(|&pictures| pictures >= 10), "{each:?}");
}

#[test]
fn a_new_window_after_an_empty_screen_does_not_hold_the_link_for_long() {
    let mut budget = Budget::new(20_000, SIZE, true);
    budget.set_kbps(2_000);
    // An empty desktop, which gets as sharp as it may.
    let mut now = 0;
    for picture in 0..40 {
        assert!(budget.room(now), "at picture {picture}");
        let quantizer = budget.quantizer(picture == 0, 0.0);
        budget.took(if picture == 0 { 3_000 } else { 200 }, picture == 0);
        assert!(picture < 39 || f64::from(quantizer) == FINEST);
        now += 100_000;
    }
    // Then a page full of text over all of it.
    let quantizer = budget.quantizer(false, 1.0);
    let bytes = Recorded::default().picture(true, quantizer, Page::Still);
    let seconds = bytes as f64 * 8.0 / 2_000_000.0;
    assert!(seconds < 0.4, "{bytes} bytes with {quantizer}");
}

#[tokio::test(start_paused = true)]
async fn a_fast_page_keeps_moving_while_the_phone_takes_half_of_a_narrow_link() {
    for top in [20_000, 8_000] {
        println!("from {top} kbit/s");
        let arrived = watch_by(Duration::from_micros(15_625), top, |_| 2_000, 60, Page::Fast, true).await;
        told(&arrived);
        println!("{:.0} kbit/s", arrived.iter().map(|one| one.bytes).sum::<usize>() as f64 * 8.0 / 60_000.0);
        let each = each_second(&arrived, 60);
        assert!(each.iter().all(|&pictures| pictures >= 10), "{each:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_link_that_was_slow_for_a_moment_is_filled_again_soon() {
    for (from, to) in [(0, 2), (4, 6), (4, 5)] {
        println!("slow from {from} to {to} s");
        let arrived = watch_by(Duration::ZERO, 20_000, |second| if (from..to).contains(&second) { 600 } else { 2_000 }, 20, Page::Fast, true).await;
        told(&arrived);
        let each = each_second(&arrived, 20);
        assert!(each[to as usize + 1..].iter().all(|&pictures| pictures >= 15), "{each:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn windows_that_open_show_at_once() {
    for link in [1_000, 2_000, 8_000] {
        let arrived = watch(20_000, link, 10, Page::Opens, true).await;
        println!("{link} kbit/s");
        told(&arrived);
        let gaps = arrived.windows(2).filter(|pair| pair[1].at > Duration::from_secs(1)).map(|pair| pair[1].at - pair[0].at);
        let gap = gaps.max().unwrap();
        assert!(gap < Duration::from_millis(230), "{gap:?} without a new one");
    }
}

/// What is read is sharp, though it sharpens in small steps at first.
#[tokio::test(start_paused = true)]
async fn a_desktop_that_stands_still_gets_sharp() {
    for (link, sharp) in [(1_000, 31), (2_000, 27), (8_000, 23)] {
        let arrived = watch(20_000, link, 4, Page::Still, true).await;
        println!("{link} kbit/s");
        told(&arrived);
        assert!(arrived.last().unwrap().quantizer <= sharp);
    }
}

#[tokio::test(start_paused = true)]
async fn an_uneasy_page_keeps_moving_on_a_busy_computer() {
    for link in [1_000, 2_000, 4_000] {
        let arrived = watch(20_000, link, 12, Page::Uneasy, true).await;
        println!("{link} kbit/s");
        told(&arrived);
        for second in 1..12 {
            let pictures = arrived.iter().filter(|one| one.at.as_secs() == second).count();
            assert!(pictures >= 10, "{pictures} pictures in second {second}");
        }
    }
}

/// Where each step took more than the ones before told.
#[tokio::test(start_paused = true)]
async fn a_photo_sharpens_without_holding_the_link() {
    for (link, longest, sharp) in [(1_000, 380, 33), (2_000, 320, 26), (8_000, 160, 22)] {
        let arrived = watch(20_000, link, 8, Page::Photo, true).await;
        println!("{link} kbit/s");
        told(&arrived);
        let gap = arrived.windows(2).map(|pair| pair[1].at - pair[0].at).max().unwrap();
        assert!(gap < Duration::from_millis(longest), "{gap:?} without a new one");
        let last = arrived.last().unwrap().quantizer;
        assert!(last <= sharp, "{last} in the end");
    }
}

/// Text that opens over a photo is as sharp as anywhere, soon after.
#[test]
fn what_a_photo_taught_goes_with_it() {
    let mut budget = Budget::new(8_000, SIZE, true);
    budget.quantizer(true, 1.0);
    budget.took(14_179, true);
    let plain = budget.step;
    budget.quantizer(false, 0.0);
    budget.took(200_000, false);
    assert!(budget.step > plain * 3.0);
    budget.quantizer(false, 0.01);
    budget.took(500, false);
    assert!(budget.step > plain * 3.0);
    budget.quantizer(false, 1.0);
    budget.took(20_000, false);
    assert_eq!(budget.step, budget.whole * STEP);
}
