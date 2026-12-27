//! Microbenchmark for rthumb decoders and CPU-only thumbnail blitting.
use rfiles::rthumb::{
    cache::ThumbKey,
    config::ThumbnailQuality,
    decoder::decode_file,
    format::Thumbnail,
    ImageView, ScaleFilter,
};
use rgui_core::{Color, Rect};
use rgui_draw::Canvas;
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn percentile(sorted: &[u64], p: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let index = ((sorted.len() - 1) * p + 99) / 100;
    sorted[index.min(sorted.len() - 1)]
}

fn report(label: &str, mut times: Vec<u64>) {
    times.sort_unstable();
    let sum: u64 = times.iter().sum();
    println!(
        "{label} n={} mean_us={} p50_us={} p95_us={} p99_us={} max_us={}",
        times.len(),
        sum / times.len().max(1) as u64,
        percentile(&times, 50),
        percentile(&times, 95),
        percentile(&times, 99),
        times.last().copied().unwrap_or(0)
    );
}

fn main() {
    let formats = [
        ("jpeg", "sample.jpg"),
        ("jpeg_orientation", "orientation6.jpg"),
        ("png_alpha", "alpha.png"),
        ("png_stream", "large.png"),
        ("bmp", "sample.bmp"),
        ("gif_first", "anim.gif"),
        ("webp", "sample.webp"),
    ];
    let modes = [
        ("economy", ThumbnailQuality::Economy),
        ("balanced", ThumbnailQuality::Balanced),
        ("high", ThumbnailQuality::HighQuality),
    ];
    let cancel = Arc::new(AtomicBool::new(false));
    let mut sources = Vec::new();
    for (format, file) in formats {
        let path = fixture(file);
        let meta = std::fs::metadata(&path).unwrap();
        for (mode, quality) in modes {
            let spec = quality.spec();
            let key = ThumbKey::new(
                path.clone(),
                meta.dev(),
                meta.ino(),
                meta.len(),
                meta.mtime(),
                meta.mtime_nsec(),
                spec,
            );
            let iterations = if format == "png_stream" { 20 } else { 80 };
            let mut times = Vec::with_capacity(iterations);
            let mut peak = 0usize;
            let mut scaled = false;
            let mut ok = true;
            for _ in 0..iterations {
                let start = Instant::now();
                match decode_file(&path, &key, spec, &cancel) {
                    Ok(out) => {
                        peak = peak.max(out.temp_peak);
                        scaled = out.scaled;
                        times.push(start.elapsed().as_micros() as u64);
                    }
                    Err(_) => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                report(
                    &format!("decode mode={mode} format={format} scaled={scaled} temp_peak={peak}"),
                    times,
                );
            } else {
                println!("decode mode={mode} format={format} error");
            }
            // Keep one representative thumbnail per mode for draw benchmarks.
            if file == "sample.jpg" {
                if let Ok(out) = decode_file(&path, &key, spec, &cancel) {
                    sources.push((mode, quality, out.thumbnail));
                }
            }
        }
    }

    // Simulate repaint of 24 grid cells at 2x output scale, 84 logical px box.
    for (mode, quality, thumbnail) in &sources {
        let spec = quality.spec();
        let filter = if spec.filter == ScaleFilter::Bilinear {
            ScaleFilter::Bilinear
        } else {
            ScaleFilter::Nearest
        };
        let draw = |canvas: &mut Canvas<'_>, thumb: &Thumbnail, cells: usize| {
            for i in 0..cells {
                let x = (i % 8) as i32 * 168;
                let y = (i / 8) as i32 * 168;
                let rect = Rect::new(x, y, 168, 168);
                canvas.clip(rect);
                canvas.fill(rect, Color::rgb(255, 255, 255));
                let tw = thumb.width() as i64;
                let th = thumb.height() as i64;
                let (dw, dh) = if tw >= th {
                    (168i64, ((th * 168 + tw / 2) / tw).max(1))
                } else {
                    (((tw * 168 + th / 2) / th).max(1), 168i64)
                };
                let dst = Rect::new(
                    x + (168 - dw as i32) / 2,
                    y + (168 - dh as i32) / 2,
                    dw as u32,
                    dh as u32,
                );
                if let Some(view) =
                    ImageView::new(thumb.pixels(), thumb.width(), thumb.height(), thumb.format())
                {
                    canvas.draw_image(view, dst, filter);
                }
            }
        };
        let mut pixels = vec![0u8; 1344 * 504 * 4];
        let mut canvas = Canvas::new(&mut pixels, 1344, 504).unwrap();
        let mut times = Vec::with_capacity(300);
        for _ in 0..300 {
            let start = Instant::now();
            draw(&mut canvas, thumbnail, 24);
            times.push(start.elapsed().as_micros() as u64);
        }
        report(
            &format!("interaction mode={mode} cells=24 scale=2 filter={:?}", filter),
            times,
        );
    }
}
