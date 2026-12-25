use anyhow::Result;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use layerwork_media::{decode_photo, load_photo, Crop};
use std::{fs, io::Cursor, sync::atomic::AtomicBool};

static RUN: AtomicBool = AtomicBool::new(false);

fn fixture(format: ImageFormat, width: u32, height: u32) -> Result<Vec<u8>> {
    let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(width, height, |x, y| {
        if y == 0 {
            Rgba([17, 223, 88, 0])
        } else if x < width / 2 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 0, 255, 255])
        }
    }));
    let mut bytes = Vec::new();
    image.write_to(&mut Cursor::new(&mut bytes), format)?;
    Ok(bytes)
}

#[test]
fn imports_all_formats_by_content_and_bounds_previews() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("photo with misleading suffix.txt");
    for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
        fs::write(&path, fixture(format, 120, 60)?)?;
        let photo = load_photo(&path, &RUN)?;
        assert_eq!(photo.dimensions(), [120, 60]);
        let thumb = photo.thumbnail(20);
        assert_eq!((thumb.width, thumb.height, thumb.rgba.len()), (20, 10, 800));
        let preview = photo.thumbnail(500);
        assert_eq!((preview.width, preview.height), (120, 60));
        if format != ImageFormat::Jpeg {
            assert_eq!(preview.rgba[..4], [255, 255, 255, 255]);
        }
        assert_eq!(photo.thumbnail(0).rgba.len(), 4);
    }
    Ok(())
}

#[test]
fn only_the_nested_reviewed_region_is_in_the_attachment() -> Result<()> {
    let photo = decode_photo(&fixture(ImageFormat::Png, 96, 48)?, &RUN)?;
    let crop = photo
        .crop(Crop {
            x: 24,
            y: 16,
            width: 72,
            height: 32,
        })?
        .crop(Crop {
            x: 24,
            y: 0,
            width: 48,
            height: 32,
        })?;
    let jpeg = crop.jpeg()?;
    assert_eq!(image::guess_format(&jpeg)?, ImageFormat::Jpeg);
    let decoded = decode_photo(&jpeg, &RUN)?;
    assert_eq!(decoded.dimensions(), [48, 32]);
    for pixel in decoded.thumbnail(100).rgba.chunks_exact(4) {
        assert!(pixel[0] < 4 && pixel[1] < 4 && pixel[2] > 250 && pixel[3] == 255);
    }
    for bad in [
        Crop {
            x: 0,
            y: 0,
            width: 0,
            height: 1,
        },
        Crop {
            x: u32::MAX,
            y: 0,
            width: 1,
            height: 1,
        },
        Crop {
            x: 0,
            y: 31,
            width: 1,
            height: 2,
        },
        Crop {
            x: 0,
            y: 0,
            width: 49,
            height: 2,
        },
    ] {
        assert!(crop.crop(bad).is_err());
    }
    assert_eq!(photo.dimensions(), [96, 48]);
    Ok(())
}

#[test]
fn orientation_is_baked_in_and_exif_is_stripped() -> Result<()> {
    let mut jpeg = fixture(ImageFormat::Jpeg, 96, 48)?;
    // EXIF orientation 6 (90 degrees clockwise), then a private marker.
    let exif =
        b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0PrivateMarker";
    let length = (exif.len() as u16 + 2).to_be_bytes();
    jpeg.splice(2..2, [&b"\xff\xe1"[..], &length, exif].concat());
    let photo = decode_photo(&jpeg, &RUN)?;
    assert_eq!(photo.dimensions(), [48, 96]);
    let attachment = photo.jpeg()?;
    assert!(!attachment.windows(4).any(|x| x == b"Exif" || x == b"Priv"));
    assert_eq!(decode_photo(&attachment, &RUN)?.dimensions(), [48, 96]);
    Ok(())
}

#[test]
fn rejects_special_files_oversized_invalid_and_canceled_photos() -> Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    file.as_file().set_len(16 * 1024 * 1024 + 1)?;
    assert!(load_photo(file.path(), &RUN).is_err());
    #[cfg(unix)]
    assert!(load_photo(std::path::Path::new("/dev/null"), &RUN).is_err());
    assert!(decode_photo(b"GIF89a", &RUN).is_err());
    assert!(decode_photo(b"\xff\xd8\xff", &RUN).is_err());
    assert!(decode_photo(&fixture(ImageFormat::Png, 8193, 1)?, &RUN).is_err());
    let bytes = fixture(ImageFormat::Png, 32, 16)?;
    assert!(decode_photo(&bytes, &AtomicBool::new(true)).is_err());
    let dir = tempfile::tempdir()?;
    assert!(load_photo(dir.path(), &RUN).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_to_a_valid_photo_is_rejected() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("original.png");
    let link = dir.path().join("link.png");
    fs::write(&source, fixture(ImageFormat::Png, 32, 16)?)?;
    std::os::unix::fs::symlink(&source, &link)?;
    assert!(load_photo(&link, &RUN).is_err());
    Ok(())
}
