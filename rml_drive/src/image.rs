//! Captures: read from xwd, written to and read from PNG, compared.
//!
//! The regions masked in a capture (what changes by itself) are kept in its PNG file, in a
//! text chunk: two captures are compared outside the masked regions of both.

use crate::state::Rect;
use std::path::Path;

/// The PNG text chunk keeping the masked regions: `x y w h` separated by `;`.
const MASK_KEYWORD: &str = "rml-drive-mask";

/// An RGB image.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// 3 bytes a pixel, row after row.
    pub rgb: Vec<u8>,
}

/// A region of an image, in whole pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Region {
    /// The pixels of `rect` (in pixels of the window) inside an image of `width` × `height`
    /// whose top left corner is at `origin` in the window. A pixel is in when its center is.
    pub fn of(rect: &Rect, origin: (f32, f32), width: u32, height: u32) -> Option<Region> {
        let x0 = (rect.x - origin.0).round().max(0.0) as u32;
        let y0 = (rect.y - origin.1).round().max(0.0) as u32;
        let x1 = ((rect.x + rect.w - origin.0).round().max(0.0) as u32).min(width);
        let y1 = ((rect.y + rect.h - origin.1).round().max(0.0) as u32).min(height);
        (x1 > x0 && y1 > y0).then_some(Region { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
    }

    fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

fn be32(data: &[u8], at: usize) -> Result<u32, String> {
    let bytes = data.get(at..at + 4).ok_or("xwd: the file is cut short")?;
    Ok(u32::from_be_bytes(bytes.try_into().expect("4 bytes")))
}

impl Image {
    pub fn new(width: u32, height: u32) -> Image {
        Image { width, height, rgb: vec![0; width as usize * height as usize * 3] }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let i = (y as usize * self.width as usize + x as usize) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    fn set(&mut self, x: u32, y: u32, p: [u8; 3]) {
        let i = (y as usize * self.width as usize + x as usize) * 3;
        self.rgb[i..i + 3].copy_from_slice(&p);
    }

    /// Decode what `xwd` writes (a ZPixmap of a TrueColor or DirectColor visual, 24 or 32
    /// bits a pixel).
    pub fn from_xwd(data: &[u8]) -> Result<Image, String> {
        let field = |i: usize| be32(data, i * 4);
        let (header_size, version, format) = (field(0)?, field(1)?, field(2)?);
        if version != 7 || format != 2 {
            return Err(format!("xwd: version {version} format {format}, expected 7 and 2 (ZPixmap)"));
        }
        let (width, height, byte_order) = (field(4)?, field(5)?, field(7)?);
        let (bits_per_pixel, bytes_per_line) = (field(11)?, field(12)? as usize);
        let masks = [field(14)?, field(15)?, field(16)?];
        let ncolors = field(19)? as usize;
        // The stride says how many bytes a pixel takes (xwd may say 24 bits for 4 bytes).
        let size = match bits_per_pixel {
            32 => 4,
            24 if bytes_per_line >= width as usize * 4 => 4,
            24 => 3,
            other => return Err(format!("xwd: {other} bits a pixel, expected 24 or 32")),
        };
        if masks.contains(&0) {
            return Err("xwd: no color masks (not a TrueColor visual)".into());
        }
        let start = header_size as usize + ncolors * 12;
        let end = start + bytes_per_line * height as usize;
        let pixels = data.get(start..end).ok_or("xwd: the file is cut short")?;
        let mut image = Image::new(width, height);
        for y in 0..height as usize {
            let row = &pixels[y * bytes_per_line..];
            for x in 0..width as usize {
                let bytes = &row[x * size..x * size + size];
                let value = if byte_order == 0 {
                    bytes.iter().rev().fold(0u32, |v, &b| v << 8 | u32::from(b))
                } else {
                    bytes.iter().fold(0u32, |v, &b| v << 8 | u32::from(b))
                };
                let channel = |mask: u32| ((value & mask) >> mask.trailing_zeros()) as u8;
                image.set(x as u32, y as u32, [channel(masks[0]), channel(masks[1]), channel(masks[2])]);
            }
        }
        Ok(image)
    }

    /// The part of the image in `region`.
    pub fn crop(&self, region: Region) -> Image {
        let mut out = Image::new(region.w, region.h);
        for y in 0..region.h {
            let from = ((region.y + y) as usize * self.width as usize + region.x as usize) * 3;
            let to = y as usize * region.w as usize * 3;
            out.rgb[to..to + region.w as usize * 3].copy_from_slice(&self.rgb[from..from + region.w as usize * 3]);
        }
        out
    }

    /// Write the image as a PNG, with its masked regions.
    pub fn write_png(&self, path: &Path, masks: &[Region]) -> Result<(), String> {
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let file = std::fs::File::create(path).map_err(|e| fail(&e))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        if !masks.is_empty() {
            let text: Vec<String> = masks.iter().map(|m| format!("{} {} {} {}", m.x, m.y, m.w, m.h)).collect();
            encoder.add_text_chunk(MASK_KEYWORD.into(), text.join(";")).map_err(|e| fail(&e))?;
        }
        let mut writer = encoder.write_header().map_err(|e| fail(&e))?;
        writer.write_image_data(&self.rgb).map_err(|e| fail(&e))?;
        writer.finish().map_err(|e| fail(&e))
    }

    /// Read a PNG and its masked regions.
    pub fn read_png(path: &Path) -> Result<(Image, Vec<Region>), String> {
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let file = std::fs::File::open(path).map_err(|e| fail(&e))?;
        let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|e| fail(&e))?;
        let mut buf = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut buf).map_err(|e| fail(&e))?;
        let info = reader.info();
        let mut masks = Vec::new();
        for chunk in info.uncompressed_latin1_text.iter().filter(|c| c.keyword == MASK_KEYWORD) {
            for part in chunk.text.split(';') {
                let v: Vec<u32> = part.split(' ').filter_map(|n| n.parse().ok()).collect();
                if let [x, y, w, h] = v[..] {
                    masks.push(Region { x, y, w, h });
                }
            }
        }
        let (width, height) = (frame.width, frame.height);
        let channels = frame.color_type.samples();
        let mut image = Image::new(width, height);
        for (i, px) in buf[..frame.buffer_size()].chunks_exact(channels).enumerate() {
            let p = match channels {
                1 | 2 => [px[0]; 3],
                _ => [px[0], px[1], px[2]],
            };
            image.rgb[i * 3..i * 3 + 3].copy_from_slice(&p);
        }
        Ok((image, masks))
    }
}

/// How two captures differ.
#[derive(Debug, Clone, PartialEq)]
pub enum Difference {
    /// The same outside the masked regions, or within the tolerance.
    Same { differing: u64 },
    /// Of different sizes.
    Size { expected: (u32, u32), actual: (u32, u32) },
    /// Too many pixels differ.
    Pixels { differing: u64, compared: u64, percent: f64, max_delta: u8 },
}

impl std::fmt::Display for Difference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Difference::Same { differing: 0 } => write!(f, "same"),
            Difference::Same { differing } => write!(f, "same within the tolerance ({differing} pixels differ)"),
            Difference::Size { expected, actual } => {
                write!(f, "size {}x{} instead of {}x{}", actual.0, actual.1, expected.0, expected.1)
            }
            Difference::Pixels { differing, percent, max_delta, .. } => {
                write!(f, "{differing} pixels differ ({percent:.3}%, by up to {max_delta})")
            }
        }
    }
}

/// Compare `actual` with `expected` outside `masks`: a pixel differs when a channel differs
/// by more than `threshold`; the captures differ when more than `tolerance` percent of the
/// pixels compared differ. Also gives an image of the differences when there are some: the
/// actual capture faded, the pixels that differ in red, the masked regions in blue.
pub fn compare(expected: &Image, actual: &Image, masks: &[Region], threshold: u8, tolerance: f64) -> (Difference, Option<Image>) {
    if (expected.width, expected.height) != (actual.width, actual.height) {
        let size = Difference::Size { expected: (expected.width, expected.height), actual: (actual.width, actual.height) };
        return (size, None);
    }
    let mut diff = Image::new(actual.width, actual.height);
    let (mut differing, mut compared, mut max_delta) = (0u64, 0u64, 0u8);
    for y in 0..actual.height {
        for x in 0..actual.width {
            let (a, b) = (expected.pixel(x, y), actual.pixel(x, y));
            let faded = b.map(|c| 160 + c / 4);
            if masks.iter().any(|m| m.contains(x, y)) {
                diff.set(x, y, [faded[0] / 2, faded[1] / 2, 255]);
                continue;
            }
            compared += 1;
            let delta = (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
            if delta > threshold {
                differing += 1;
                max_delta = max_delta.max(delta);
                diff.set(x, y, [255, 0, 0]);
            } else {
                diff.set(x, y, faded);
            }
        }
    }
    let percent = if compared == 0 { 0.0 } else { differing as f64 * 100.0 / compared as f64 };
    if differing == 0 {
        (Difference::Same { differing }, None)
    } else if percent <= tolerance {
        (Difference::Same { differing }, Some(diff))
    } else {
        (Difference::Pixels { differing, compared, percent, max_delta }, Some(diff))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An xwd file of a 2×1 image, 32 bits a pixel, least significant byte first.
    fn xwd(pixels: &[[u8; 4]]) -> Vec<u8> {
        let name = b"w\0";
        let header_size = 100 + name.len() as u32;
        let mut fields = [0u32; 25];
        fields[0] = header_size;
        fields[1] = 7;
        fields[2] = 2;
        fields[3] = 24;
        fields[4] = pixels.len() as u32;
        fields[5] = 1;
        fields[11] = 32;
        fields[12] = pixels.len() as u32 * 4;
        fields[14] = 0xff0000;
        fields[15] = 0xff00;
        fields[16] = 0xff;
        fields[19] = 1;
        let mut data: Vec<u8> = fields.iter().flat_map(|f| f.to_be_bytes()).collect();
        data.extend_from_slice(name);
        data.extend_from_slice(&[0; 12]);
        for p in pixels {
            data.extend_from_slice(p);
        }
        data
    }

    #[test]
    fn an_xwd_capture_is_decoded() {
        // B, G, R, unused.
        let image = Image::from_xwd(&xwd(&[[1, 2, 3, 0], [30, 20, 10, 0]])).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgb, [3, 2, 1, 10, 20, 30]);
        assert!(Image::from_xwd(&xwd(&[[0; 4]])[..90]).unwrap_err().contains("cut short"));
    }

    #[test]
    fn a_png_keeps_its_masks_and_the_masks_are_not_compared() {
        let mut a = Image::new(4, 4);
        a.set(1, 1, [200, 0, 0]);
        let masks = [Region { x: 0, y: 0, w: 2, h: 2 }];
        let path = std::env::temp_dir().join(format!("rml_drive_png_{}.png", std::process::id()));
        a.write_png(&path, &masks).unwrap();
        let (read, read_masks) = Image::read_png(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(read, a);
        assert_eq!(read_masks, masks);

        let b = Image::new(4, 4);
        assert_eq!(compare(&a, &b, &masks, 0, 0.0).0, Difference::Same { differing: 0 });
        let (difference, diff) = compare(&a, &b, &[], 0, 0.0);
        assert_eq!(difference, Difference::Pixels { differing: 1, compared: 16, percent: 6.25, max_delta: 200 });
        assert_eq!(diff.unwrap().pixel(1, 1), [255, 0, 0]);
        // Within the tolerance, or the threshold.
        assert_eq!(compare(&a, &b, &[], 0, 10.0).0, Difference::Same { differing: 1 });
        assert_eq!(compare(&a, &b, &[], 200, 0.0).0, Difference::Same { differing: 0 });
        let size = compare(&a, &Image::new(3, 4), &[], 0, 0.0).0;
        assert_eq!(size.to_string(), "size 3x4 instead of 4x4");
    }

    #[test]
    fn a_region_is_the_pixels_whose_center_is_in_the_rect() {
        let rect = Rect { x: 10.4, y: 5.0, w: 20.0, h: 100.0 };
        assert_eq!(Region::of(&rect, (0.0, 0.0), 25, 50), Some(Region { x: 10, y: 5, w: 15, h: 45 }));
        assert_eq!(Region::of(&rect, (8.0, 0.0), 100, 200), Some(Region { x: 2, y: 5, w: 20, h: 100 }));
        assert_eq!(Region::of(&rect, (40.0, 0.0), 100, 200), None);
    }
}
