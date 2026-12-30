use super::*;

    #[test]
    fn failures_are_recorded_without_infinite_retries_and_can_retry() {
        let dir = temp_dir("failures");
        let corrupt = dir.join("broken.png");
        fs::write(&corrupt, include_bytes!("../../../../tests/fixtures/corrupt.png")).unwrap();
        let unsupported = dir.join("not-image.png");
        fs::write(&unsupported, b"hello world not an image").unwrap();
        let bomb = dir.join("bomb.png");
        fs::write(&bomb, include_bytes!("../../../../tests/fixtures/bomb.png")).unwrap();
        let (wake_a, _wake_b) = crate::wake::WakeWriter::pair().unwrap();
        let mut config = ThumbConfig::default();
        config.quality = ThumbnailQuality::Economy;
        let mut manager = ThumbnailManager::new(config, wake_a).unwrap();
        let spec = manager.spec();
        let k_corrupt = key_for(corrupt.clone(), spec);
        let k_unsupported = key_for(unsupported.clone(), spec);
        let k_bomb = key_for(bomb.clone(), spec);
        let desired = vec![
            (k_corrupt.clone(), 0),
            (k_unsupported.clone(), 1),
            (k_bomb.clone(), 2),
        ];
        manager.update_desired(&desired);
        let ok = wait_until(Duration::from_secs(3), || {
            manager.handle_results();
            manager.metrics().failures == 3 && !manager.worker_alive()
        });
        assert!(ok, "expected three recorded failures");
        assert_eq!(manager.metrics().cache_entries, 0);
        assert_eq!(manager.state(&k_corrupt), Some(crate::rthumb::ThumbnailState::Failed));
        assert_eq!(manager.state(&k_unsupported), Some(crate::rthumb::ThumbnailState::Unsupported));
        assert_eq!(manager.state(&k_bomb), Some(crate::rthumb::ThumbnailState::Failed));

        let decoded_before = manager.metrics().decoded;
        // Repeated sync/result cycles must not re-decode failed keys.
        for _ in 0..10 {
            manager.update_desired(&desired);
            manager.handle_results();
        }
        std::thread::sleep(Duration::from_millis(20));
        manager.handle_results();
        assert_eq!(manager.metrics().decoded, decoded_before);
        assert_eq!(manager.metrics().queued, 0);
        assert_eq!(manager.metrics().failures, 3);

        // Explicit retry (user refresh) clears the temporary failure record.
        manager.retry_key(&k_corrupt);
        manager.update_desired(&desired);
        let ok = wait_until(Duration::from_secs(2), || {
            manager.handle_results();
            manager.metrics().decoded > decoded_before
        });
        assert!(ok, "retry should attempt decoding again");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rapid_scroll_tabs_zoom_and_mode_changes_stay_bounded() {
        let dir = temp_dir("scroll");
        let source = include_bytes!("../../../../tests/fixtures/alpha.png");
        let mut paths = Vec::new();
        for i in 0..160 {
            let path = dir.join(format!("s-{i:03}.png"));
            fs::write(&path, source).unwrap();
            paths.push(path);
        }
        let (wake_a, _wake_b) = crate::wake::WakeWriter::pair().unwrap();
        let mut config = ThumbConfig::default();
        config.quality = ThumbnailQuality::Economy;
        let mut manager = ThumbnailManager::new(config, wake_a).unwrap();
        let spec = manager.spec();
        let keys: Vec<ThumbKey> = paths.iter().map(|p| key_for(p.clone(), spec)).collect();
        for step in 0..400usize {
            // Simulate 30-entry visible windows scrolling rapidly.
            let start = (step * 7) % (keys.len() - 30);
            let desired: Vec<(ThumbKey, i64)> = keys[start..start + 30]
                .iter()
                .enumerate()
                .map(|(i, key)| (key.clone(), i as i64))
                .collect();
            manager.update_desired(&desired);
            if step % 17 == 0 {
                manager.handle_results();
            }
            if step % 23 == 0 {
                // Zoom/tab resize: generation invalidation must discard old work.
                manager.invalidate(false);
            }
            if step % 41 == 0 {
                // Rapid mode switching including disable.
                let mut c = manager.config().clone();
                c.quality = if c.quality == ThumbnailQuality::Economy {
                    ThumbnailQuality::Disabled
                } else {
                    ThumbnailQuality::Economy
                };
                manager.set_config(c);
                if !manager.enabled() {
                    assert_eq!(manager.metrics().cache_bytes, 0);
                    assert_eq!(manager.metrics().queued, 0);
                    let mut c = manager.config().clone();
                    c.quality = ThumbnailQuality::Economy;
                    manager.set_config(c);
                }
            }
            assert!(manager.metrics().queued <= 32);
            assert!(manager.metrics().cache_bytes <= manager.spec().cache_bytes);
        }
        // Settle on the final window; ensure no accumulation or leaked worker.
        let desired: Vec<(ThumbKey, i64)> = keys[40..70]
            .iter()
            .enumerate()
            .map(|(i, key)| (key.clone(), i as i64))
            .collect();
        manager.invalidate(false);
        manager.update_desired(&desired);
        let ok = wait_until(Duration::from_secs(5), || {
            manager.handle_results();
            manager.metrics().cache_entries >= 30
        });
        assert!(ok, "final window did not settle metrics={:?} enabled={}", manager.metrics(), manager.enabled());
        let ok = wait_until(Duration::from_secs(3), || !manager.worker_alive());
        assert!(ok, "worker should exit after queue drains");
        manager.handle_results();
        let m = manager.metrics();
        assert!(m.queued <= 32);
        assert!(m.cache_bytes <= spec.cache_bytes);
        assert!(m.states <= 30 + 4, "stale states accumulated: {}", m.states);
        let _ = fs::remove_dir_all(&dir);
    }

