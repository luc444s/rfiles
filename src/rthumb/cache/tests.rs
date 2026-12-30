use super::disk_fs::{collect_files, TEMP_COUNTER};
use super::*;
use crate::rthumb::format::{PixelFormat, Thumbnail};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::Ordering,
};

    use crate::rthumb::config::{ThumbnailQuality, ThumbSpec};

    fn spec() -> ThumbSpec {
        ThumbnailQuality::Economy.spec()
    }

    fn key(index: u64) -> ThumbKey {
        ThumbKey::new(
            PathBuf::from(format!("/tmp/image-{index}.png")),
            1,
            index,
            100,
            2,
            3,
            spec(),
        )
    }

    fn make_thumb(value: u8) -> Thumbnail {
        let pixels = vec![value; 32 * 32 * 2];
        Thumbnail::from_pixels(32, 32, PixelFormat::Rgb565, pixels).unwrap()
    }

    #[test]
    fn lru_evicts_by_accounted_bytes_not_count() {
        let small = 32 * 32 * 2;
        let budget = small * 4 + 900;
        let mut cache = ThumbCache::new(budget);
        for i in 0..8 {
            assert!(cache.insert(key(i), make_thumb(i as u8)));
            assert!(cache.bytes() <= budget);
        }
        assert!(cache.len() < 8);
        assert!(cache.evictions() > 0);
        let first = key(0);
        if cache.get(&first).is_some() {
            cache.insert(key(99), make_thumb(1));
            assert!(cache.get(&first).is_some());
        }
        assert!(cache.bytes() <= cache.budget());
    }

    #[test]
    fn oversized_entry_is_rejected_and_budget_shrink_releases_memory() {
        let mut cache = ThumbCache::new(1 * 1024 * 1024);
        for i in 0..50 {
            cache.insert(key(i), make_thumb(i as u8));
        }
        assert!(cache.bytes() > 0);
        cache.set_budget(128 * 1024);
        assert!(cache.bytes() <= 128 * 1024);
        cache.set_budget(0);
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
        assert_eq!(cache.entries.capacity(), 0);
        assert!(!cache.insert(key(1), make_thumb(1)));
    }

    #[test]
    fn key_hash_changes_with_identity_and_config() {
        let base = key(1);
        let mut changed = base.clone();
        changed.mtime_nsec += 1;
        assert_ne!(base.stable_hash(), changed.stable_hash());
        let mut resized = base.clone();
        resized.max_dim = 128;
        assert_ne!(base.stable_hash(), resized.stable_hash());
        let mut other_format = base.clone();
        other_format.format = PixelFormat::Rgba8888;
        assert_ne!(base.stable_hash(), other_format.stable_hash());
        use std::os::unix::ffi::OsStringExt;
        let raw = ThumbKey::new(
            PathBuf::from(std::ffi::OsString::from_vec(vec![b'/', 0xff, 0xfe])),
            0,
            0,
            1,
            0,
            0,
            spec(),
        );
        assert!(raw.path.as_os_str().as_encoded_bytes().contains(&0xff));
        let mut uniq = raw.clone();
        uniq.path = PathBuf::from(std::ffi::OsString::from_vec(vec![b'/', 0xfe, 0xfe]));
        assert_ne!(raw.stable_hash(), uniq.stable_hash());
    }

    #[test]
    fn disk_cache_roundtrip_eviction_and_symlink_safety() {
        let base = std::env::temp_dir().join(format!(
            "rfiles-rthumb-disk-test-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("rfiles").join("thumbnails");
        let mut cache = DiskCache::with_root(root.clone(), 16 * 1024);
        assert!(cache.enabled());

        let k = key(7);
        let t = make_thumb(42);
        cache.write(&k, &t).unwrap();
        let loaded = cache.read(&k).expect("disk cache hit");
        assert_eq!(loaded.pixels(), t.pixels());
        assert_eq!(loaded.width(), t.width());
        assert_eq!(cache.writes(), 1);
        assert_eq!(cache.hits(), 1);

        let name = k.disk_name();
        let path = root.join(&name[..2]).join(format!("{name}.rtn"));
        fs::write(&path, b"bad").unwrap();
        assert!(cache.read(&k).is_none());

        for i in 0..20 {
            cache.write(&key(100 + i), &make_thumb(i as u8)).unwrap();
        }
        let mut files = Vec::new();
        collect_files(&root, &mut files);
        let total: u64 = files.iter().map(|f| f.2).sum();
        assert!(total <= 16 * 1024);
        assert!(cache.writes() > 1);

        let other = base.join("other");
        fs::create_dir_all(&other).unwrap();
        let link_base = base.join("linkbase");
        fs::create_dir_all(&link_base).unwrap();
        std::os::unix::fs::symlink(&other, link_base.join("rfiles")).unwrap();
        let mut unsafe_cache =
            DiskCache::with_root(link_base.join("rfiles").join("thumbnails"), 16 * 1024);
        assert!(unsafe_cache.write(&key(8), &make_thumb(1)).is_err());
        assert!(fs::read_dir(&other).unwrap().next().is_none());

        let disabled = DiskCache::with_root(root, 0);
        assert!(!disabled.enabled());
        let _ = fs::remove_dir_all(&base);
    }
