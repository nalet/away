//! Pack a snapshot of the changed areas while the session keeps handling input.
//! Every area decodes independently, including the hardware encoder's key frames.
//! This lets the session skip intermediate states and repair the picture losslessly.

use std::path::PathBuf;

use image::codecs::jpeg::JpegEncoder;
use image::ExtendedColorType;
use tokio::task::JoinHandle;

use crate::machine::Area;
use crate::shown::Pixels;

/// Formats understood by this browser, and whether it is falling behind.
/// With neither format selected the result is always lossless.
#[derive(Clone, Copy, Default)]
pub(crate) struct Options {
    pub jpeg: bool,
    pub h264: bool,
    pub pressured: bool,
}

pub(crate) fn pack(picture: Pixels<'_>, areas: Vec<Area>, options: Options) -> JoinHandle<Vec<(Area, Vec<u8>)>> {
    let socket = std::env::var_os("AWAY_H264_SOCKET").filter(|path| options.h264 && !path.is_empty()).map(PathBuf::from);
    snapshot(picture, areas, options, socket)
}

// The session owns a live picture. Copy only the rows needed before returning
// control to it, and do all colour conversion and compression on a worker.
fn snapshot(picture: Pixels<'_>, areas: Vec<Area>, options: Options, socket: Option<PathBuf>) -> JoinHandle<Vec<(Area, Vec<u8>)>> {
    let mut cuts = Vec::with_capacity(areas.len());
    let mut cut = |area: Area| {
        let mut bytes = Vec::with_capacity(4 * area.width * area.height);
        for row in area.top..area.top + area.height {
            let from = 4 * (row * picture.width + area.left);
            bytes.extend_from_slice(&picture.pixels[from..from + 4 * area.width]);
        }
        cuts.push((area, bytes));
    };
    for mut area in areas {
        // 4:2:0 needs even dimensions. Keep odd edges as exact strips rather
        // than cropping, scaling or sending pixels from another area.
        if socket.is_some() && video_size(area) {
            if area.width % 2 != 0 {
                area.width -= 1;
                cut(Area { left: area.left + area.width, width: 1, ..area });
            }
            if area.height % 2 != 0 {
                area.height -= 1;
                cut(Area { top: area.top + area.height, height: 1, ..area });
            }
        }
        cut(area);
    }

    tokio::task::spawn_blocking(move || {
        let mut hardware = socket;
        cuts.into_iter()
            .map(|(area, mut bytes)| {
                let rgb = to_rgb(&mut bytes);
                let busy = (options.jpeg || hardware.is_some()) && detailed(rgb, options.pressured);
                let mut frame = None;
                // One attempt per batch also bounds the cost of an unresponsive sidecar.
                if busy && video_size(area) {
                    if let Some(path) = hardware.take() {
                        frame = video(path, area, rgb);
                    }
                }
                if frame.is_none() && busy && options.jpeg {
                    let quality = if options.pressured { 65 } else { 84 };
                    let mut jpeg = Vec::new();
                    if JpegEncoder::new_with_quality(&mut jpeg, quality)
                        .encode(rgb, area.width as u32, area.height as u32, ExtendedColorType::Rgb8)
                        .is_ok()
                    {
                        frame = Some(jpeg);
                    }
                }
                (area, frame.unwrap_or_else(|| exact(area, rgb)))
            })
            .collect()
    })
}

// Convert BGRA to RGB in the same allocation. Each write ends before the next read.
fn to_rgb(bytes: &mut [u8]) -> &[u8] {
    let count = bytes.len() / 4;
    for index in 0..count {
        let pixel = &bytes[index * 4..][..4];
        let rgb = [pixel[2], pixel[1], pixel[0]];
        bytes[index * 3..][..3].copy_from_slice(&rgb);
    }
    &bytes[..count * 3]
}

// Look at at most 2048 adjacent pairs. Small changes, flat backgrounds, and
// line art with a limited palette are usually both smaller and clearer as PNG.
fn detailed(rgb: &[u8], pressured: bool) -> bool {
    let pixels = rgb.as_chunks::<3>().0;
    if pixels.len() < if pressured { 128 * 128 } else { 256 * 256 } {
        return false;
    }
    let step = pixels.len().div_ceil(2048) | 1;
    let mut colours = [false; 256];
    let mut changes = 0;
    let mut sampled = 0;
    for pair in pixels.windows(2).step_by(step) {
        let [r, g, b] = pair[0];
        let [nr, ng, nb] = pair[1];
        colours[(r ^ g.rotate_left(3) ^ b.rotate_left(6)) as usize] = true;
        if r.abs_diff(nr).max(g.abs_diff(ng)).max(b.abs_diff(nb)) >= 4 {
            changes += 1;
        }
        sampled += 1;
    }
    changes * if pressured { 8 } else { 4 } >= sampled && colours.into_iter().filter(|used| *used).count() >= 32
}

fn exact(area: Area, rgb: &[u8]) -> Vec<u8> {
    let mut png = Vec::with_capacity(rgb.len() / 4 + 128);
    {
        let mut encoder = png::Encoder::new(&mut png, area.width as u32, area.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().expect("a non-empty area within the desktop");
        writer.write_image_data(rgb).expect("three bytes for every pixel of the area");
        writer.finish().expect("a picture in memory");
    }
    png
}

fn video_size(area: Area) -> bool {
    (256..=4096).contains(&area.width)
        && (256..=4096).contains(&area.height)
        && (512 * 512..=3840 * 2160).contains(&(area.width * area.height))
}

#[cfg(not(unix))]
fn video(_: PathBuf, _: Area, _: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(unix)]
fn video(path: PathBuf, area: Area, rgb: &[u8]) -> Option<Vec<u8>> {
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::UnixStream;
    use tokio::runtime::Handle;

    // All I/O, including opening the local socket, shares the same deadline.
    let exchange = async {
        let mut stream = UnixStream::connect(path).await.ok()?;
        stream.write_all(b"AW01").await.ok()?;
        stream.write_u16(area.width as u16).await.ok()?;
        stream.write_u16(area.height as u16).await.ok()?;
        stream.write_all(rgb).await.ok()?;
        let length = stream.read_u32().await.ok()? as usize;
        if !(1..=8 * 1024 * 1024).contains(&length) {
            return None;
        }
        let mut frame = vec![0; length];
        stream.read_exact(&mut frame).await.ok()?;
        key_frame(&frame).then_some(frame)
    };
    Handle::current().block_on(async { tokio::time::timeout(Duration::from_millis(120), exchange).await.ok().flatten() })
}

// Annex B, with the parameter sets before the IDR. A frame that depends on a
// previous picture would be unusable after an area was skipped or resized.
#[cfg(unix)]
fn key_frame(frame: &[u8]) -> bool {
    if !frame.starts_with(&[0, 0, 0, 1]) {
        return false;
    }
    let (mut sequence, mut picture, mut idr) = (false, false, false);
    for (at, bytes) in frame.windows(4).enumerate() {
        if let [0, 0, 1, head] = bytes {
            match head & 31 {
                7 if frame.get(at + 4) == Some(&66) && frame.get(at + 6).is_some_and(|level| *level <= 52) => sequence = true,
                8 if sequence => picture = true,
                5 if picture && at + 4 < frame.len() => idr = true,
                6 | 9 | 12 => (),
                _ => return false,
            }
        }
    }
    idr
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(width: usize, height: usize) -> Area {
        Area { left: 0, top: 0, width, height }
    }

    fn picture(pixels: &[u8], width: usize) -> Pixels<'_> {
        Pixels { width, height: pixels.len() / 4 / width, pixels }
    }

    fn texture(area: Area) -> Vec<u8> {
        let mut seed = 17_u32;
        let mut pixels = Vec::with_capacity(area.width * area.height * 4);
        for y in 0..area.height {
            for x in 0..area.width {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let light = (seed >> 27) as u8;
                pixels.extend([(x % 224) as u8 + light, (y % 224) as u8 + light, ((x + y) % 224) as u8 + light, 255]);
            }
        }
        pixels
    }

    fn decoded(png: &[u8]) -> Vec<u8> {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut rgb).unwrap();
        rgb
    }

    #[tokio::test]
    async fn takes_only_the_named_area_and_keeps_colours_exact() {
        let mut bgra = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        let right = Area { left: 1, ..area(1, 2) };
        let frame = pack(picture(&bgra, 2), vec![right], Options { jpeg: true, pressured: true, ..Options::default() });
        bgra.fill(0);
        let rectangles = frame.await.unwrap();
        assert_eq!(rectangles[0].0, right);
        assert_eq!(decoded(&rectangles[0].1), [6, 5, 4, 12, 11, 10]);
    }

    #[tokio::test]
    async fn large_stripes_and_text_stay_sharp() {
        let all = area(512, 512);
        let bgra = [0, 0, 0, 255, 255, 255, 255, 255].repeat(all.width * all.height / 2);
        let rectangles =
            pack(picture(&bgra, all.width), vec![all], Options { jpeg: true, pressured: true, ..Options::default() }).await.unwrap();
        assert_eq!(decoded(&rectangles[0].1), [0, 0, 0, 255, 255, 255].repeat(all.width * all.height / 2));
    }

    #[tokio::test]
    async fn pressure_lowers_the_detail_of_busy_areas_and_the_original_is_always_available() {
        let all = area(256, 256);
        let mut bgra = texture(all);
        let mut sizes = Vec::new();
        for pressured in [false, true] {
            let rectangles =
                pack(picture(&bgra, all.width), vec![all], Options { jpeg: true, pressured, ..Options::default() }).await.unwrap();
            let encoded = &rectangles[0].1;
            assert_eq!(image::load_from_memory_with_format(encoded, image::ImageFormat::Jpeg).unwrap().width(), 256);
            sizes.push(encoded.len());
        }
        let exact = pack(picture(&bgra, all.width), vec![all], Options::default()).await.unwrap();
        assert!(sizes[1] < sizes[0] && sizes[0] < exact[0].1.len());
        assert_eq!(decoded(&exact[0].1), to_rgb(&mut bgra));
    }

    #[tokio::test]
    async fn missing_hardware_loses_neither_the_area_nor_its_odd_edges() {
        let all = area(513, 513);
        let bgra = texture(all);
        let rectangles = snapshot(
            picture(&bgra, all.width),
            vec![all],
            Options { h264: true, ..Options::default() },
            Some(PathBuf::from("/no/encoder")),
        )
        .await
        .unwrap();
        assert_eq!(rectangles.len(), 3);
        let mut drawn = vec![false; all.width * all.height];
        for (area, png) in rectangles {
            let rgb = decoded(&png);
            for y in 0..area.height {
                for x in 0..area.width {
                    let i = (y + area.top) * all.width + x + area.left;
                    let j = 3 * (y * area.width + x);
                    assert!(!drawn[i]);
                    drawn[i] = true;
                    assert_eq!(rgb[j..j + 3], [bgra[4 * i + 2], bgra[4 * i + 1], bgra[4 * i]]);
                }
            }
        }
        assert!(drawn.iter().all(|pixel| *pixel));
    }

    #[cfg(unix)]
    const KEY: &[u8] = &[0, 0, 0, 1, 0x67, 66, 192, 52, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 2];

    #[cfg(unix)]
    #[test]
    fn rejects_partial_dependent_and_unsupported_frames() {
        assert!(key_frame(KEY));
        for prefix in 0..KEY.len() {
            assert!(!key_frame(&KEY[..prefix]));
        }
        for (index, byte) in [(5, 100), (7, 53), (11, 0x65), (16, 0x61)] {
            let mut changed = KEY.to_vec();
            changed[index] = byte;
            assert!(!key_frame(&changed));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn only_waits_briefly_for_a_bounded_frame_on_a_local_socket() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::UnixListener;

        let path = std::env::temp_dir().join(format!("away-video-{:016x}", getrandom::u64().unwrap()));
        let listener = UnixListener::bind(&path).unwrap();
        let worker = tokio::spawn(async move {
            for length in [KEY.len() as u32, u32::MAX, 0] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = [0; 20];
                stream.read_exact(&mut request).await.unwrap();
                assert_eq!(&request[..8], b"AW01\0\x02\0\x02");
                assert_eq!(request[8..], [7; 12]);
                if length == 0 {
                    // Deliberately withhold the reply. The gateway must time out and close.
                    assert_eq!(stream.read(&mut request).await.unwrap(), 0);
                } else {
                    stream.write_u32(length).await.unwrap();
                    if length == KEY.len() as u32 {
                        stream.write_all(KEY).await.unwrap();
                    }
                }
            }
        });
        for expected in [Some(KEY), None, None] {
            let local = path.clone();
            let task = tokio::task::spawn_blocking(move || video(local, area(2, 2), &[7; 12]));
            let reply = tokio::time::timeout(std::time::Duration::from_secs(3), task).await.unwrap().unwrap();
            assert_eq!(reply.as_deref(), expected);
        }
        worker.await.unwrap();
        std::fs::remove_file(path).unwrap();
    }

    /// Compare identical synthetic full-screen changes on the current build.
    #[tokio::test]
    #[ignore = "run in release mode with --ignored --nocapture"]
    async fn compare_busy_frames() {
        for all in [area(1920, 1080), area(3828, 1911)] {
            let pixels = texture(all);
            let mut cases = vec![
                ("PNG", Options::default()),
                ("adaptive", Options { jpeg: true, ..Options::default() }),
                ("under pressure", Options { jpeg: true, pressured: true, ..Options::default() }),
            ];
            if std::env::var_os("AWAY_H264_SOCKET").is_some() {
                cases.push(("hardware", Options { h264: true, ..Options::default() }));
            }
            for (name, options) in cases {
                let start = std::time::Instant::now();
                let work = pack(picture(&pixels, all.width), vec![all], options);
                let copied = start.elapsed();
                let data = work.await.unwrap();
                let elapsed = start.elapsed();
                if options.h264 {
                    assert!(
                        data.iter().any(|(_, bytes)| bytes.starts_with(&[0, 0, 0, 1])),
                        "hardware was requested but returned no key frame"
                    );
                }
                let bytes = data.iter().map(|(_, data)| data.len()).sum::<usize>();
                eprintln!("{}x{} {name}: {bytes} bytes, snapshot {copied:.1?}, total {elapsed:.1?}", all.width, all.height);
            }
        }
    }
}
