    use super::*;
    use crate::rthumb::config::{ThumbConfig, ThumbnailQuality};

    fn spec(q: ThumbnailQuality) -> ThumbSpec {
        q.spec()
    }

    fn cancel() -> Arc<AtomicBool> {
        Arc::new(AtomicBool::new(false))
    }

    fn decode_fixture(name: &str, q: ThumbnailQuality) -> Result<DecodeOutcome, DecodeError> {
        let bytes: &[u8] = match name {
            "sample.jpg" => include_bytes!("../../../tests/fixtures/sample.jpg"),
            "orientation6.jpg" => include_bytes!("../../../tests/fixtures/orientation6.jpg"),
            "alpha.png" => include_bytes!("../../../tests/fixtures/alpha.png"),
            "large.png" => include_bytes!("../../../tests/fixtures/large.png"),
            "sample.bmp" => include_bytes!("../../../tests/fixtures/sample.bmp"),
            "anim.gif" => include_bytes!("../../../tests/fixtures/anim.gif"),
            "sample.webp" => include_bytes!("../../../tests/fixtures/sample.webp"),
            "corrupt.png" => include_bytes!("../../../tests/fixtures/corrupt.png"),
            "corrupt.jpg" => include_bytes!("../../../tests/fixtures/corrupt.jpg"),
            "bomb.png" => include_bytes!("../../../tests/fixtures/bomb.png"),
            _ => panic!("unknown fixture {name}"),
        };
        decode_bytes(bytes, spec(q), &cancel())
    }

    #[test]
    fn all_formats_decode_in_economy_balanced_and_high() {
        for q in [
            ThumbnailQuality::Economy,
            ThumbnailQuality::Balanced,
            ThumbnailQuality::HighQuality,
        ] {
            let s = spec(q);
            for name in ["sample.jpg", "alpha.png", "sample.bmp", "anim.gif", "sample.webp", "large.png"] {
                let out = decode_fixture(name, q)
                    .unwrap_or_else(|e| panic!("{name} in {:?} failed: {e:?}", q));
                let t = out.thumbnail;
                assert!(t.width() > 0 && t.height() > 0);
                assert!(t.width() <= s.max_dim && t.height() <= s.max_dim);
                assert_eq!(t.format(), s.format);
                assert_eq!(t.pixels().len(), t.width() as usize * t.height() as usize * s.format.bytes_per_pixel());
                assert!(out.temp_peak <= s.temp_decode_bytes, "{name} {q:?}: {} > {}", out.temp_peak, s.temp_decode_bytes);
                assert!(out.temp_peak > 0);
            }
        }
    }

    #[test]
    fn aspect_ratio_is_preserved_never_cropped_or_stretched() {
        let eco = decode_fixture("sample.jpg", ThumbnailQuality::Economy).unwrap().thumbnail;
        assert_eq!((eco.width(), eco.height()), (32, 16));
        let hq = decode_fixture("alpha.png", ThumbnailQuality::HighQuality).unwrap().thumbnail;
        assert_eq!((hq.width(), hq.height()), (64, 32));
        let big = decode_fixture("large.png", ThumbnailQuality::Balanced).unwrap().thumbnail;
        assert_eq!((big.width(), big.height()), (128, 64));
    }

    #[test]
    fn exif_orientation_is_applied_and_can_swap_dimensions() {
        let out = decode_fixture("orientation6.jpg", ThumbnailQuality::Economy).unwrap();
        // Stored 240x120, orientation 6 -> oriented 120x240, fitted into 32 -> 16x32.
        assert_eq!((out.thumbnail.width(), out.thumbnail.height()), (16, 32));
        assert!(out.scaled);
        // Rotated left red/right blue: after 90 CW, red should be at top.
        let px_top = out.thumbnail.pixels()[..2].to_vec();
        let bottom = (31 * 16) * 2;
        let px_bottom = out.thumbnail.pixels()[bottom..bottom + 2].to_vec();
        let unpack = |p: &[u8]| {
            let v = u16::from_le_bytes([p[0], p[1]]);
            ((v >> 11) & 31, (v >> 5) & 63, v & 31)
        };
        let (rt, gt, bt) = unpack(&px_top);
        let (rb, gb, bb) = unpack(&px_bottom);
        assert!(rt > bt && rt > gt, "top should be red: {px_top:?}");
        assert!(bb > rb && bb > gb, "bottom should be blue: {px_bottom:?}");
    }

    #[test]
    fn alpha_is_preserved_in_rgba_and_composed_on_white_in_rgb565() {
        let hq = decode_fixture("alpha.png", ThumbnailQuality::HighQuality).unwrap().thumbnail;
        // Left half transparent, right half opaque green.
        let left = hq.pixels()[0..4].to_vec();
        let right_x = (hq.width() - 1) as usize;
        let right = hq.pixels()[right_x * 4..right_x * 4 + 4].to_vec();
        assert_eq!(left, vec![0, 0, 0, 0]);
        assert_eq!(right, vec![0, 200, 0, 255]);

        let eco = decode_fixture("alpha.png", ThumbnailQuality::Economy).unwrap().thumbnail;
        let left = &eco.pixels()[0..2];
        let right_x = (eco.width() - 1) as usize;
        let right = &eco.pixels()[right_x * 2..right_x * 2 + 2];
        assert_eq!(left, &[0xff, 0xff]); // transparent composed over white
        let rv = u16::from_le_bytes([right[0], right[1]]);
        assert!(((rv >> 5) & 63) > 40 && (rv >> 11) < 8);
    }

    #[test]
    fn gif_uses_only_the_first_frame() {
        let out = decode_fixture("anim.gif", ThumbnailQuality::Economy).unwrap().thumbnail;
        let v = u16::from_le_bytes([out.pixels()[0], out.pixels()[1]]);
        let r = (v >> 11) & 31;
        let b = v & 31;
        assert!(r > 20 && b < 5, "first frame must be red");
    }

    #[test]
    fn jpeg_uses_reduced_idct_for_large_sources() {
        for q in [ThumbnailQuality::Economy, ThumbnailQuality::Balanced, ThumbnailQuality::HighQuality] {
            let out = decode_fixture("sample.jpg", q).unwrap();
            assert!(out.scaled, "JPEG should use scaled decode in {q:?}");
            assert!(out.temp_peak < 256 * 1024, "scaled peak too high: {}", out.temp_peak);
        }
    }

    #[test]
    fn streaming_png_is_bounded_and_large_input_still_works() {
        let out = decode_fixture("large.png", ThumbnailQuality::Economy).unwrap();
        assert_eq!((out.thumbnail.width(), out.thumbnail.height()), (32, 16));
        // Budget independent of 1200x600*4 full RGBA (~2.8 MiB): only compressed
        // input (~117 KiB) plus tiny output/row accumulators are needed.
        assert!(out.temp_peak < 200 * 1024, "peak={}", out.temp_peak);
    }

    #[test]
    fn corrupt_bombs_and_unsupported_formats_are_rejected_safely() {
        assert!(matches!(decode_fixture("corrupt.png", ThumbnailQuality::Balanced), Err(DecodeError::Corrupt | DecodeError::Io)));
        assert!(matches!(decode_fixture("corrupt.jpg", ThumbnailQuality::Balanced), Err(DecodeError::Corrupt)));
        assert_eq!(decode_fixture("bomb.png", ThumbnailQuality::Balanced).unwrap_err(), DecodeError::TooLarge);
        let junk = vec![0u8; 1024];
        assert_eq!(decode_bytes(&junk, spec(ThumbnailQuality::Economy), &cancel()).unwrap_err(), DecodeError::Unsupported);
        // Truncated PNG must not panic or allocate insanely.
        let trunc = b"\x89PNG\r\n\x1a\n\x00\x00";
        assert!(decode_bytes(trunc, spec(ThumbnailQuality::Economy), &cancel()).is_err());
        // Minimal thresholds reject oversized dimensions before allocation.
        assert!(decode_bytes(&[0xff, 0xd8, 0xff, 0xd9], spec(ThumbnailQuality::Economy), &cancel()).is_err());
    }

    #[test]
    fn cancellation_flag_prevents_decoding_and_result() {
        let cancelled = Arc::new(AtomicBool::new(true));
        let data = include_bytes!("../../../tests/fixtures/sample.jpg");
        assert_eq!(
            decode_bytes(data, spec(ThumbnailQuality::Economy), &cancelled).unwrap_err(),
            DecodeError::Cancelled
        );
    }

    #[test]
    fn file_identity_change_and_deletion_are_detected() {
        use std::os::unix::fs::MetadataExt;
        let base = std::env::temp_dir().join(format!(
            "rfiles-rthumb-decode-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("t").len()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let path = base.join("img.png");
        std::fs::write(&path, include_bytes!("../../../tests/fixtures/alpha.png")).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let s = spec(ThumbnailQuality::Balanced);
        let make_key = |meta: &std::fs::Metadata| {
            ThumbKey::new(
                path.clone(),
                meta.dev(),
                meta.ino(),
                meta.len(),
                meta.mtime(),
                meta.mtime_nsec(),
                s,
            )
        };
        let key = make_key(&meta);
        let out = decode_file(&path, &key, s, &cancel()).unwrap();
        assert_eq!((out.thumbnail.width(), out.thumbnail.height()), (64, 32));

        // Modify contents (and size) after key creation -> Changed.
        std::fs::write(&path, include_bytes!("../../../tests/fixtures/sample.bmp")).unwrap();
        assert_eq!(decode_file(&path, &key, s, &cancel()).unwrap_err(), DecodeError::Changed);

        // Delete after key creation -> Io/Changed, never panic.
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(decode_file(&path, &key, s, &cancel()), Err(DecodeError::Io | DecodeError::Changed)));
        let _ = std::fs::remove_dir_all(&base);
        let _ = ThumbConfig::default();
    }

    #[test]
    fn extension_filter_and_non_regular_files_are_safe() {
        use std::ffi::OsStr;
        assert!(is_supported_image_name(OsStr::new("photo.JPG")));
        assert!(is_supported_image_name(OsStr::new("a.webp")));
        assert!(!is_supported_image_name(OsStr::new("a.txt")));
        assert!(!is_supported_image_name(OsStr::new("a.svg")));
        // Directory with an image extension is rejected rather than opened.
        let dir = std::env::temp_dir().join(format!("rfiles-rthumb-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let meta = std::fs::metadata(&dir).unwrap();
        use std::os::unix::fs::MetadataExt;
        let s = spec(ThumbnailQuality::Economy);
        let key = ThumbKey::new(dir.clone(), meta.dev(), meta.ino(), meta.len(), meta.mtime(), meta.mtime_nsec(), s);
        assert!(matches!(decode_file(&dir, &key, s, &cancel()), Err(DecodeError::Io | DecodeError::Unsupported)));
        let _ = std::fs::remove_dir_all(&dir);
    }
