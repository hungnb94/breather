//! The icon of the app, breathing circles from teal to blue, drawn pixel by
//! pixel and packed with `iconutil`.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::bundle::run;

/// The name in `Info.plist` and of the file in `Resources`.
pub const NAME: &str = "AppIcon";

/// The sizes that `iconutil` takes, in points; each also at twice as many
/// pixels.
const POINTS: [u32; 5] = [16, 32, 128, 256, 512];

const TEAL: [f64; 3] = [20.0, 184.0, 166.0];
const BLUE: [f64; 3] = [37.0, 99.0, 235.0];
/// The rounded square of a macOS icon, on a side of 1.
const SQUARE_HALF: f64 = 412.0 / 1024.0;
const SQUARE_CORNER: f64 = 185.0 / 1024.0;
/// The circles from the outer one in, as radius and how white each is.
const CIRCLES: [(f64, f64); 3] = [(0.32, 0.18), (0.235, 0.32), (0.15, 0.92)];

/// Writes `AppIcon.icns` into `resources`, building it in `scratch`.
pub fn write(resources: &Path, scratch: &Path) -> Result<(), Box<dyn Error>> {
    let iconset = scratch.join(format!("{NAME}.iconset"));
    fs::create_dir_all(&iconset)?;
    for points in POINTS {
        for (pixels, suffix) in [(points, ""), (points * 2, "@2x")] {
            let file = iconset.join(format!("icon_{points}x{points}{suffix}.png"));
            fs::write(file, png(pixels, &draw(pixels)))?;
        }
    }
    let icns = resources.join(format!("{NAME}.icns"));
    run(Command::new("iconutil")
        .args(["--convert", "icns", "--output"])
        .arg(icns)
        .arg(&iconset))?;
    fs::remove_dir_all(iconset)?;
    Ok(())
}

/// The RGBA pixels of a square of `side` pixels, row by row from the top.
fn draw(side: u32) -> Vec<u8> {
    let step = 1.0 / f64::from(side);
    let mut pixels = Vec::new();
    for row in 0..side {
        for column in 0..side {
            let x = (f64::from(column) + 0.5) * step;
            let y = (f64::from(row) + 0.5) * step;
            pixels.extend(color_at(x, y, step));
        }
    }
    pixels
}

/// How much of a pixel of `size` lies inside a shape whose edge is `distance`
/// away, negative inside.
fn coverage(distance: f64, size: f64) -> f64 {
    (0.5 - distance / size).clamp(0.0, 1.0)
}

/// The color at `x`, `y` of the icon, on a side of 1.
fn color_at(x: f64, y: f64, pixel: f64) -> [u8; 4] {
    let (from_x, from_y) = (x - 0.5, y - 0.5);
    let straight = SQUARE_HALF - SQUARE_CORNER;
    let beyond_x = (from_x.abs() - straight).max(0.0);
    let beyond_y = (from_y.abs() - straight).max(0.0);
    let square = beyond_x.hypot(beyond_y) - SQUARE_CORNER;

    // Along the diagonal of the square, from its top left corner.
    let along = ((from_x + from_y) / (4.0 * SQUARE_HALF) + 0.5).clamp(0.0, 1.0);
    let mut color = [0, 1, 2].map(|i| TEAL[i] + (BLUE[i] - TEAL[i]) * along);
    let center = from_x.hypot(from_y);
    for (radius, white) in CIRCLES {
        let strength = white * coverage(center - radius, pixel);
        color = color.map(|part| part + (255.0 - part) * strength);
    }
    let [red, green, blue] = color.map(|part| part.round() as u8);
    let alpha = (255.0 * coverage(square, pixel)).round() as u8;
    [red, green, blue, alpha]
}

/// A PNG of a square of `side` RGBA pixels. Its data is stored, not
/// compressed, which `iconutil` takes as well.
fn png(side: u32, pixels: &[u8]) -> Vec<u8> {
    let mut header = Vec::new();
    header.extend(side.to_be_bytes());
    header.extend(side.to_be_bytes());
    // 8 bits of RGBA, without interlacing.
    header.extend([8, 6, 0, 0, 0]);
    let mut lines = Vec::new();
    for line in pixels.chunks(side as usize * 4) {
        // No filter.
        lines.push(0);
        lines.extend(line);
    }
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut file, *b"IHDR", &header);
    chunk(&mut file, *b"IDAT", &zlib_stored(&lines));
    chunk(&mut file, *b"IEND", &[]);
    file
}

fn chunk(file: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    let length = u32::try_from(data.len()).unwrap_or(u32::MAX);
    file.extend(length.to_be_bytes());
    let start = file.len();
    file.extend(kind);
    file.extend(data);
    let check = crc32(&file[start..]);
    file.extend(check.to_be_bytes());
}

/// A zlib stream of stored blocks.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    const LARGEST_BLOCK: usize = u16::MAX as usize;
    let mut stream = vec![0x78, 0x01];
    let mut blocks = data.chunks(LARGEST_BLOCK).peekable();
    while let Some(block) = blocks.next() {
        stream.push(u8::from(blocks.peek().is_none()));
        let length = u16::try_from(block.len()).unwrap_or(u16::MAX);
        stream.extend(length.to_le_bytes());
        stream.extend((!length).to_le_bytes());
        stream.extend(block);
    }
    stream.extend(adler32(data).to_be_bytes());
    stream
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(u32::MAX, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 * (crc & 1))
        })
    })
}

fn adler32(data: &[u8]) -> u32 {
    const PRIME: u32 = 65_521;
    let (low, high) = data.iter().fold((1, 0), |(low, high), &byte| {
        let low = (low + u32::from(byte)) % PRIME;
        (low, (high + low) % PRIME)
    });
    high << 16 | low
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIXEL: f64 = 1.0 / 1024.0;

    #[test]
    fn the_checksums_match_known_values() {
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }

    #[test]
    fn the_icon_is_rounded_circles_from_teal_to_blue() {
        let at = |x, y| color_at(x, y, PIXEL);

        assert_eq!(at(0.01, 0.01)[3], 0);
        assert_eq!(at(0.12, 0.12)[3], 0, "outside the round corner");
        assert_eq!(at(0.5, 0.11)[3], 255);
        let [_, green, blue, _] = at(0.2, 0.2);
        assert!(green > 150 && green > blue - 40, "teal at the top left");
        let [_, green, blue, _] = at(0.8, 0.8);
        assert!(blue > 200 && green < 130, "blue at the bottom right");
        let [red, _, _, _] = at(0.5, 0.5);
        assert!(red > 230, "the inner circle is nearly white");
    }

    #[test]
    fn macos_reads_the_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("icon.png");
        // More than one stored block.
        fs::write(&file, png(256, &draw(256))).unwrap();

        let read = Command::new("sips")
            .args(["--getProperty", "pixelWidth"])
            .arg(&file)
            .output()
            .unwrap();

        assert!(String::from_utf8_lossy(&read.stdout).contains("pixelWidth: 256"));
    }
}
