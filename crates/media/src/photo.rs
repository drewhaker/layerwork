use crate::{checkpoint, open_local};
use anyhow::{ensure, Context, Result};
use image::{
    codecs::jpeg::JpegEncoder, imageops, DynamicImage, ImageDecoder, ImageFormat, ImageReader,
    Limits, Rgb, RgbImage,
};
use std::{
    io::{self, BufReader, Cursor, Read, Seek, SeekFrom},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub(super) const PHOTO_BYTES: u64 = 16 * 1024 * 1024;
const PHOTO_SIDE: u32 = 8192;
pub(super) const PHOTO_PIXELS: u64 = 16_000_000;
const MAX_EDGE: u32 = 2048;
const DECODE_TIME: Duration = Duration::from_secs(15);

/// Coordinates in the currently displayed, orientation-corrected image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone)]
pub struct Preview {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone)]
pub struct Photo {
    rgb: Arc<RgbImage>,
    area: Crop,
}

impl std::fmt::Debug for Photo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Photo")
            .field("area", &self.area)
            .finish_non_exhaustive()
    }
}

impl Photo {
    pub fn dimensions(&self) -> [u32; 2] {
        [self.area.width, self.area.height]
    }

    /// A crop shares its immutable source. A nested crop can only make the
    /// review area smaller, including at the exact right and bottom edges.
    pub fn crop(&self, crop: Crop) -> Result<Self> {
        ensure!(
            crop.width > 0
                && crop.height > 0
                && crop
                    .x
                    .checked_add(crop.width)
                    .is_some_and(|r| r <= self.area.width)
                && crop
                    .y
                    .checked_add(crop.height)
                    .is_some_and(|b| b <= self.area.height),
            "Choose a nonempty crop within the photo"
        );
        Ok(Self {
            rgb: self.rgb.clone(),
            area: Crop {
                x: self.area.x + crop.x,
                y: self.area.y + crop.y,
                ..crop
            },
        })
    }

    fn render(&self, max_edge: u32) -> RgbImage {
        let Crop {
            x,
            y,
            width,
            height,
        } = self.area;
        let view = imageops::crop_imm(self.rgb.as_ref(), x, y, width, height);
        let edge = max_edge.clamp(1, MAX_EDGE);
        let longest = width.max(height);
        if longest <= edge {
            return view.to_image();
        }
        let scaled = |n: u32| ((n * edge + longest / 2) / longest).max(1);
        imageops::thumbnail(&*view, scaled(width), scaled(height))
    }

    pub fn thumbnail(&self, max_edge: u32) -> Preview {
        let pixels = DynamicImage::ImageRgb8(self.render(max_edge)).into_rgba8();
        Preview {
            width: pixels.width(),
            height: pixels.height(),
            rgba: pixels.into_raw(),
        }
    }

    /// Encode the reviewed crop as a fresh JPEG. Do not forward original bytes.
    pub fn jpeg(&self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 90).encode_image(&self.render(MAX_EDGE))?;
        ensure!(
            bytes.len() <= 8 * 1024 * 1024,
            "Choose a smaller crop for this attachment"
        );
        Ok(bytes)
    }
}

// Check every read and seek in addition to checkpoints around bounded CPU work.
struct PhotoReader<'a> {
    cursor: Cursor<&'a [u8]>,
    cancel: &'a AtomicBool,
    deadline: Instant,
}

impl PhotoReader<'_> {
    fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            // Read::read_exact retries Interrupted errors. Use a terminal error.
            return Err(io::Error::other("Photo decoding canceled"));
        }
        if Instant::now() >= self.deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }
}
impl Read for PhotoReader<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.cursor.read(bytes)
    }
}
impl Seek for PhotoReader<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.check()?;
        self.cursor.seek(position)
    }
}

pub fn load_photo(path: &Path, cancel: &AtomicBool) -> Result<Photo> {
    let deadline = Instant::now() + DECODE_TIME;
    checkpoint(cancel, deadline)?;
    let input = open_local(path, PHOTO_BYTES)?;
    let mut bytes = Vec::new();
    input.take(PHOTO_BYTES + 1).read_to_end(&mut bytes)?;
    decode(&bytes, cancel, deadline)
}

pub fn decode_photo(bytes: &[u8], cancel: &AtomicBool) -> Result<Photo> {
    decode(bytes, cancel, Instant::now() + DECODE_TIME)
}

fn decode(bytes: &[u8], cancel: &AtomicBool, deadline: Instant) -> Result<Photo> {
    checkpoint(cancel, deadline)?;
    ensure!(
        bytes.len() as u64 <= PHOTO_BYTES,
        "Choose an image up to 16 MiB"
    );
    let format = image::guess_format(bytes).context("Choose a JPEG, PNG or WebP photo")?;
    ensure!(
        matches!(
            format,
            ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
        ),
        "Choose a JPEG, PNG or WebP photo"
    );
    let source = PhotoReader {
        cursor: Cursor::new(bytes),
        cancel,
        deadline,
    };
    let mut reader = ImageReader::with_format(BufReader::new(source), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(PHOTO_SIDE);
    limits.max_image_height = Some(PHOTO_SIDE);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    ensure!(
        (1..=PHOTO_PIXELS).contains(&(width as u64 * height as u64)),
        "Choose a photo up to 16 megapixels"
    );
    let orientation = decoder.orientation()?;
    checkpoint(cancel, deadline)?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    checkpoint(cancel, deadline)?;
    image.apply_orientation(orientation);

    // A transparent pixel can contain invisible private RGB values. Compose it
    // over the same white background for the review and the encoded attachment.
    let rgb = if image.color().has_alpha() {
        let pixels = image.into_rgba8();
        let mut visible = RgbImage::new(pixels.width(), pixels.height());
        for (in_row, out_row) in pixels.rows().zip(visible.rows_mut()) {
            checkpoint(cancel, deadline)?;
            for (input, output) in in_row.zip(out_row) {
                let [r, g, b, a] = input.0;
                *output =
                    Rgb([r, g, b].map(|c| 255 - (((255 - c) as u16 * a as u16 + 127) / 255) as u8));
            }
        }
        visible
    } else {
        image.into_rgb8()
    };
    checkpoint(cancel, deadline)?;
    let area = Crop {
        x: 0,
        y: 0,
        width: rgb.width(),
        height: rgb.height(),
    };
    Ok(Photo {
        rgb: Arc::new(rgb),
        area,
    })
}
