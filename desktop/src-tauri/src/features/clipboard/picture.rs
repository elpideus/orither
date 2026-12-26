//! A picture copied on the phone goes on Windows' clipboard as a picture too, so that it pastes
//! into Paint or Word and not only into Explorer, which takes the file.

use std::{io::Cursor, path::Path};

use anyhow::{Result, ensure};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};

/// More would take a hundred and sixty megabytes to hold, and no one pastes it.
const MOST_PIXELS: u64 = 40_000_000;

/// Whether the file is a picture this can paste, by its name.
#[cfg(windows)]
pub fn is_picture(file: &Path) -> bool {
    let extension = file.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase);
    matches!(extension.as_deref(), Some("png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp"))
}

/// Puts the file, and its picture, on the clipboard.
#[cfg(windows)]
pub fn put(file: &Path) -> Result<()> {
    use anyhow::{Context, anyhow};
    use clipboard_win::{Clipboard, formats, options, raw};

    let (png, dib) = forms(file)?;
    let failed = |err| anyhow!("writing the clipboard: {err}");
    let _open = Clipboard::new_attempts(10).map_err(failed)?;
    raw::empty().map_err(failed)?;
    raw::set_file_list_with(&[file.to_string_lossy()], options::NoClear).map_err(failed)?;
    let format = raw::register_format("PNG").context("no PNG format")?;
    raw::set_without_clear(format.get(), &png).map_err(failed)?;
    raw::set_without_clear(formats::CF_DIB, &dib).map_err(failed)
}

/// The picture in a file, turned the way its camera says, in the two forms programs paste: PNG,
/// which keeps transparency, and a bitmap, which all of them read.
fn forms(file: &Path) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut decoder = ImageReader::open(file)?.with_guessed_format()?.into_decoder()?;
    let (width, height) = decoder.dimensions();
    ensure!(u64::from(width) * u64::from(height) <= MOST_PIXELS, "too large to paste as a picture");
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    let picture = picture.into_rgba8();
    let mut png = Vec::new();
    picture.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
    Ok((png, bitmap(&picture)))
}

/// A device-independent bitmap: its header, then the rows from the bottom up, blue first. It
/// has no transparency, so what would show through is white.
fn bitmap(picture: &RgbaImage) -> Vec<u8> {
    let (width, height) = picture.dimensions();
    let size = width * height * 4;
    let mut bitmap = Vec::with_capacity(40 + size as usize);
    // The header's own size, the width and height, one plane, 32 bits a pixel, no compression.
    for field in [40, width, height] {
        bitmap.extend(field.to_le_bytes());
    }
    bitmap.extend([1u16, 32].iter().flat_map(|field| field.to_le_bytes()));
    for field in [0, size, 0, 0, 0, 0] {
        bitmap.extend(u32::to_le_bytes(field));
    }
    for row in picture.rows().rev() {
        for pixel in row {
            let [red, green, blue, alpha] = pixel.0;
            let on_white = |colour: u8| ((u16::from(colour) * u16::from(alpha) + 255 * (255 - u16::from(alpha)) + 127) / 255) as u8;
            bitmap.extend([on_white(blue), on_white(green), on_white(red), 255]);
        }
    }
    bitmap
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    #[test]
    fn a_bitmap_runs_from_the_bottom_up_in_blue_green_red() {
        let mut picture = RgbaImage::new(1, 2);
        picture.put_pixel(0, 0, Rgba([10, 20, 30, 255]));
        picture.put_pixel(0, 1, Rgba([0, 0, 0, 0]));
        let bitmap = bitmap(&picture);
        assert_eq!(bitmap.len(), 40 + 8);
        assert_eq!(&bitmap[..12], [40, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(&bitmap[40..], [255, 255, 255, 255, 30, 20, 10, 255]);
    }

    #[test]
    fn a_picture_file_becomes_both_forms() {
        let file = std::env::temp_dir().join(format!("orither-picture-{}.jpg", std::process::id()));
        DynamicImage::new_rgb8(4, 2).save(&file).unwrap();
        let (png, bitmap) = forms(&file).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert_eq!(bitmap.len(), 40 + 4 * 2 * 4);
        std::fs::write(&file, b"not a picture").unwrap();
        assert!(forms(&file).is_err());
        std::fs::remove_file(file).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "takes the clipboard"]
    fn a_picture_pastes_as_a_file_and_as_a_picture() {
        let file = std::env::temp_dir().join(format!("orither-paste-{}.png", std::process::id()));
        DynamicImage::new_rgb8(3, 2).save(&file).unwrap();
        put(&file).unwrap();
        let mut clipboard = arboard::Clipboard::new().unwrap();
        assert_eq!(clipboard.get().file_list().unwrap(), std::slice::from_ref(&file));
        let picture = clipboard.get_image().unwrap();
        assert_eq!((picture.width, picture.height), (3, 2));
        std::fs::remove_file(file).unwrap();
    }
}
