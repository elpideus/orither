//! Pictures that a person chooses for a phone. The file may be anything: it is read here, never by
//! the window, and only a small square of it is kept.

use std::{
    fs,
    io::{self, BufReader, Cursor},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::{DynamicImage, ImageDecoder as _, ImageError, ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder, imageops::FilterType};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::async_runtime::spawn_blocking;

/// How large the kept square is at the most: three times as large as anything shows it.
const KEPT_SIDE: u32 = 480;
/// How large the picture to crop is at the most.
const LOOK_SIDE: u32 = 1200;
/// What a picture may take while it is opened. A photo of 100 megapixels fits.
const MEMORY: u64 = 420 * 1024 * 1024;
const QUALITY: u8 = 88;

const NO_PICTURE: &str = "That is not a picture Orither can open. Choose a JPEG, PNG, WebP, GIF or BMP file.";
const BROKEN: &str = "That picture is damaged and does not open. Choose another one.";
const TOO_LARGE: &str = "That picture is too large. Choose one under 100 megapixels.";

/// The picture at `path`, small enough to crop in the window.
pub async fn look(body: &Value) -> Result<Value> {
    let path = path_in(body)?;
    spawn_blocking(move || {
        let picture = open(&path)?;
        let small = if picture.width().max(picture.height()) > LOOK_SIDE { picture.resize(LOOK_SIDE, LOOK_SIDE, FilterType::Triangle) } else { picture };
        let (bytes, mime) = write(&small)?;
        Ok(json!({ "src": format!("data:{mime};base64,{}", BASE64_STANDARD.encode(bytes)), "width": small.width(), "height": small.height() }))
    })
    .await?
}

/// Keeps a square of the picture at `path` in `folder`, and answers what it is chosen by.
pub async fn crop(folder: PathBuf, body: &Value) -> Result<Value> {
    let (path, square) = (path_in(body)?, Square::deserialize(body)?);
    spawn_blocking(move || {
        let (bytes, _) = write(&square.of(&open(&path)?))?;
        let name = blake3::hash(&bytes).to_hex()[..32].to_owned();
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(&name), bytes).context("keeping the picture")?;
        Ok(json!({ "picture": name }))
    })
    .await?
}

/// Where a kept picture is. Its name comes from the window, and leads nowhere else.
pub fn file(folder: &Path, name: &str) -> Result<PathBuf> {
    ensure!(name.len() == 32 && name.bytes().all(|byte| byte.is_ascii_hexdigit()), "no such picture");
    Ok(folder.join(name))
}

/// Takes away the pictures that no phone has any more, and those that were cropped and not chosen.
pub fn keep_only(folder: &Path, used: &[&str]) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if !entry.file_name().to_str().is_some_and(|name| used.contains(&name)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn path_in(body: &Value) -> Result<PathBuf> {
    Ok(body["path"].as_str().context("no file")?.into())
}

/// A square of a picture: where it begins, in parts of the width and the height, and how long its side
/// is, in parts of the shorter of the two.
#[derive(Deserialize)]
struct Square {
    x: f64,
    y: f64,
    side: f64,
}

impl Square {
    fn of(&self, picture: &DynamicImage) -> DynamicImage {
        let (width, height) = (picture.width(), picture.height());
        let part = |value: f64| if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
        let side = ((part(self.side) * f64::from(width.min(height))).round() as u32).clamp(1, width.min(height));
        let from = |at: f64, whole: u32| ((part(at) * f64::from(whole)).round() as u32).min(whole - side);
        let square = picture.crop_imm(from(self.x, width), from(self.y, height), side, side);
        if side > KEPT_SIDE { square.resize_exact(KEPT_SIDE, KEPT_SIDE, FilterType::Lanczos3) } else { square }
    }
}

fn open(path: &Path) -> Result<DynamicImage> {
    // Asked before it is opened, as Windows refuses to open a folder.
    let file = fs::metadata(path).and_then(|found| if found.is_file() { fs::File::open(path) } else { Err(io::ErrorKind::InvalidInput.into()) });
    let file = file.map_err(|err| match err.kind() {
        io::ErrorKind::NotFound => anyhow::anyhow!("That file is not there any more."),
        io::ErrorKind::InvalidInput | io::ErrorKind::IsADirectory => anyhow::anyhow!(NO_PICTURE),
        _ => anyhow::anyhow!("That file cannot be read: {err}"),
    })?;
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
    // What the file is, not what it is called.
    if reader.format().is_none() {
        bail!(NO_PICTURE);
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(MEMORY);
    reader.limits(limits);
    let picture = reader.into_decoder().and_then(|mut decoder| {
        // How the camera was held.
        let turned = decoder.orientation()?;
        // Asked before a byte of it is read, as not every format looks at the limit for this.
        if decoder.total_bytes() > MEMORY {
            return Err(ImageError::Limits(image::error::LimitError::from_kind(image::error::LimitErrorKind::InsufficientMemory)));
        }
        let mut picture = DynamicImage::from_decoder(decoder)?;
        picture.apply_orientation(turned);
        Ok(picture)
    });
    picture.map_err(|err| match err {
        ImageError::Limits(_) => anyhow::anyhow!(TOO_LARGE),
        ImageError::Unsupported(_) => anyhow::anyhow!(NO_PICTURE),
        _ => anyhow::anyhow!(BROKEN),
    })
}

/// A photo as a JPEG, and one that is see-through in places as a PNG.
fn write(picture: &DynamicImage) -> Result<(Vec<u8>, &'static str)> {
    let mut bytes = Vec::new();
    let clear = picture.color().has_alpha() && picture.to_rgba8().pixels().any(|pixel| pixel[3] < 255);
    if clear {
        picture.to_rgba8().write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?;
        return Ok((bytes, "image/png"));
    }
    picture.to_rgb8().write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, QUALITY))?;
    Ok((bytes, "image/jpeg"))
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;

    /// A folder of its own, gone at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("orither-picture-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            fs::write(self.0.join(name), bytes).unwrap();
            self.0.join(name)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Red on the left half, blue on the right one.
    fn halves(width: u32, height: u32) -> DynamicImage {
        RgbImage::from_fn(width, height, |x, _| if x < width / 2 { Rgb([220, 20, 20]) } else { Rgb([20, 20, 220]) }).into()
    }

    fn png(picture: &DynamicImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        picture.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).unwrap();
        bytes
    }

    fn why(path: &Path) -> String {
        open(path).unwrap_err().to_string()
    }

    #[test]
    fn what_is_no_picture_says_so() {
        let folder = Folder::new("none");
        assert_eq!(why(&folder.file("empty.png", b"")), NO_PICTURE);
        assert_eq!(why(&folder.file("letter.jpg", b"Dear Marta, this is not a picture.")), NO_PICTURE);
        assert_eq!(why(&folder.file("drawing.svg", b"<svg xmlns='http://www.w3.org/2000/svg'/>")), NO_PICTURE);
        assert_eq!(why(&folder.0), NO_PICTURE);
        assert_eq!(why(&folder.0.join("gone.png")), "That file is not there any more.");
    }

    #[test]
    fn a_damaged_picture_says_so() {
        let folder = Folder::new("damaged");
        let whole = png(&halves(64, 64));
        assert_eq!(why(&folder.file("cut.png", &whole[..whole.len() / 2])), BROKEN);
        assert_eq!(why(&folder.file("head.png", &whole[..12])), BROKEN);
        assert_eq!(why(&folder.file("start.jpg", &[0xff, 0xd8, 0xff, 0xe0, 0, 16, b'J', b'F', b'I', b'F'])), BROKEN);
    }

    /// A PNG of a few bytes that says it is as large as a wall is not opened.
    #[test]
    fn a_huge_picture_is_turned_down_before_it_is_opened() {
        let folder = Folder::new("huge");
        let mut bytes = png(&halves(2, 2));
        bytes[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&60_000u32.to_be_bytes());
        let sum = crc(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&sum.to_be_bytes());
        assert_eq!(why(&folder.file("wall.png", &bytes)), TOO_LARGE);
    }

    /// PNG's own checksum.
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |sum, byte| (0..8).fold(sum ^ u32::from(*byte), |sum, _| if sum & 1 == 1 { sum >> 1 ^ 0xedb8_8320 } else { sum >> 1 }))
    }

    #[tokio::test]
    async fn a_square_is_cut_out_and_kept_small() {
        let folder = Folder::new("square");
        let photo = folder.file("photo.png", &png(&halves(2000, 1000)));
        let kept = folder.0.join("kept");
        let answer = crop(kept.clone(), &json!({ "path": photo, "x": 0.5, "y": 0.0, "side": 1.0 })).await.unwrap();
        let name = answer["picture"].as_str().unwrap();
        let square = image::load_from_memory(&fs::read(file(&kept, name).unwrap()).unwrap()).unwrap().to_rgb8();
        assert_eq!((square.width(), square.height()), (KEPT_SIDE, KEPT_SIDE));
        assert!(square.pixels().all(|pixel| pixel[2] > 180 && pixel[0] < 60), "only the right half");

        let looked = look(&json!({ "path": photo })).await.unwrap();
        assert_eq!((looked["width"].as_u64(), looked["height"].as_u64()), (Some(1200), Some(600)));
        assert!(looked["src"].as_str().unwrap().starts_with("data:image/jpeg;base64,"));

        keep_only(&kept, &[name]);
        assert!(file(&kept, name).unwrap().exists());
        keep_only(&kept, &[]);
        assert!(!file(&kept, name).unwrap().exists());
    }

    #[test]
    fn a_square_stays_inside_the_picture() {
        let picture = halves(100, 60);
        for (x, y, side) in [(0.9, 0.9, 1.0), (-3.0, 7.0, 40.0), (f64::NAN, 0.0, f64::INFINITY), (0.0, 0.0, 0.0)] {
            let square = Square { x, y, side }.of(&picture);
            assert!(square.width() == square.height() && square.width() <= 60, "{x} {y} {side}");
        }
    }

    #[test]
    fn what_is_see_through_stays_so() {
        let clear: DynamicImage = RgbaImage::from_pixel(8, 8, Rgba([10, 20, 30, 0])).into();
        assert_eq!(write(&clear).unwrap().1, "image/png");
        let full: DynamicImage = RgbaImage::from_pixel(8, 8, Rgba([10, 20, 30, 255])).into();
        assert_eq!(write(&full).unwrap().1, "image/jpeg");
    }

    #[test]
    fn a_pictures_name_leads_nowhere_else() {
        let folder = Path::new("/kept");
        assert!(file(folder, "0123456789abcdef0123456789abcdef").is_ok());
        for name in ["", "../identity.key", "/etc/passwd", "0123456789abcdef0123456789abcde/", "0123456789abcdef0123456789abcdef0"] {
            assert!(file(folder, name).is_err(), "{name}");
        }
    }
}
