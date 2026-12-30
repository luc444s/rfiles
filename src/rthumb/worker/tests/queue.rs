use super::*;

    #[test]
    fn worker_is_lazy_bounded_prioritised_and_exits_when_queue_drains() {
        let dir = temp_dir("lazy");
        let source = include_bytes!("../../../../tests/fixtures/alpha.png");
        let mut paths = Vec::new();
        for i in 0..100 {
            let path = dir.join(format!("img-{i:03}.png"));
            fs::write(&path, source).unwrap();
            paths.push(path);
        }
        let (wake_a, _wake_b) = crate::wake::WakeWriter::pair().unwrap();
        let mut scheduler = Scheduler::new(wake_a).unwrap();
        assert!(!scheduler.worker_alive());
        assert_eq!(scheduler.metrics.worker_starts, 0);
        let spec = ThumbnailQuality::Economy.spec();
        let keys: Vec<(ThumbKey, i64)> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| (key_for(p.clone(), spec), i as i64))
            .collect();
        // Desired 100 keys; queue must stay <= 32 and prioritise the front.
        scheduler
            .sync_desired(1, &keys, spec, false, 0)
            .unwrap();
        assert!(scheduler.queue_len() <= MAX_QUEUED_REQUESTS);
        assert!(scheduler.worker_alive());
        assert_eq!(scheduler.metrics.worker_starts, 1);
        let mut ready = 0usize;
        let mut completed = std::collections::HashSet::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while ready < keys.len() && Instant::now() < deadline {
            for result in scheduler.drain_results() {
                if matches!(result.outcome, ThumbOutcome::Ready(_)) {
                    completed.insert(result.key.clone());
                }
            }
            ready = completed.len();
            if ready < keys.len() {
                // Reconcile pending keys only, as the UI manager does.
                let remaining: Vec<_> = keys
                    .iter()
                    .filter(|(key, _)| !completed.contains(key))
                    .cloned()
                    .collect();
                scheduler
                    .sync_desired(1, &remaining, spec, false, 0)
                    .unwrap();
                assert!(scheduler.queue_len() <= MAX_QUEUED_REQUESTS);
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert_eq!(ready, keys.len());
        assert!(scheduler.metrics.worker_starts <= keys.len() as u64 + 1);
        assert!(scheduler.metrics.max_queue_seen <= MAX_QUEUED_REQUESTS);
        // Queue empty -> worker exits on its own.
        assert!(
            wait_until(Duration::from_secs(3), || !scheduler.worker_alive()),
            "worker did not exit after queue emptied"
        );
        scheduler.reap_finished();
        std::thread::sleep(Duration::from_millis(5));
        scheduler.reap_finished();
        assert_eq!(scheduler.metrics.worker_exits, scheduler.metrics.worker_starts);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancellation_and_obsolete_generation_results_are_discarded() {
        let dir = temp_dir("cancel");
        let source = include_bytes!("../../../../tests/fixtures/large.png");
        let mut paths = Vec::new();
        for i in 0..40 {
            let path = dir.join(format!("big-{i:02}.png"));
            fs::write(&path, source).unwrap();
            paths.push(path);
        }
        let (wake_a, _wake_b) = crate::wake::WakeWriter::pair().unwrap();
        let config = ThumbConfig {
            quality: ThumbnailQuality::Balanced,
            disk_cache: false,
            disk_cache_bytes: 1024,
        };
        let mut manager = ThumbnailManager::new(config, wake_a).unwrap();
        let spec = manager.spec();
        let keys: Vec<(ThumbKey, i64)> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| (key_for(p.clone(), spec), i as i64))
            .collect();
        manager.update_desired(&keys);
        assert!(manager.metrics().queued <= 32);
        // Immediately invalidate (e.g. directory/tab change). Generation bumps
        // and queued/active work is cancelled.
        manager.invalidate(true);
        let generation = manager.generation();
        // Even if a result arrives for the old generation it must be ignored.
        std::thread::sleep(Duration::from_millis(20));
        let _ = manager.handle_results();
        assert_eq!(manager.metrics().cache_entries, 0);
        assert_eq!(manager.generation(), generation);
        assert!(manager.metrics().desired == 0);
        // Re-request only the first image in the new generation and wait.
        let new_keys = vec![keys[0].clone()];
        manager.update_desired(&new_keys);
        let ok = wait_until(Duration::from_secs(5), || {
            manager.handle_results();
            manager.cache_contains(&new_keys[0].0)
        });
        assert!(ok, "new generation request did not complete");
        assert_eq!(manager.metrics().cache_entries, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mode_switching_releases_cache_memory_and_respects_budgets() {
        let dir = temp_dir("modes");
        let source = include_bytes!("../../../../tests/fixtures/sample.jpg");
        let mut keys_by_mode = Vec::new();
        for i in 0..8 {
            let path = dir.join(format!("p-{i}.jpg"));
            fs::write(&path, source).unwrap();
            keys_by_mode.push(path);
        }
        let (wake_a, _wake_b) = crate::wake::WakeWriter::pair().unwrap();
        let mut manager = ThumbnailManager::new(ThumbConfig::default(), wake_a).unwrap();
        for quality in [
            ThumbnailQuality::Economy,
            ThumbnailQuality::Balanced,
            ThumbnailQuality::HighQuality,
            ThumbnailQuality::Disabled,
            ThumbnailQuality::Economy,
            ThumbnailQuality::Disabled,
        ] {
            let mut config = manager.config().clone();
            config.quality = quality;
            let changed = manager.set_config(config);
            if quality == ThumbnailQuality::Disabled {
                assert!(changed || !manager.enabled());
                assert!(!manager.enabled());
                assert_eq!(manager.metrics().cache_bytes, 0);
                assert_eq!(manager.metrics().cache_entries, 0);
                assert_eq!(manager.metrics().queued, 0);
                continue;
            }
            let spec = manager.spec();
            assert_eq!(spec.cache_bytes, quality.spec().cache_bytes);
            let desired: Vec<_> = keys_by_mode
                .iter()
                .enumerate()
                .map(|(i, p)| (key_for(p.clone(), spec), i as i64))
                .collect();
            manager.update_desired(&desired);
            let ok = wait_until(Duration::from_secs(5), || {
                manager.handle_results();
                manager.metrics().cache_entries >= 4
            });
            assert!(ok, "no thumbnails decoded in {quality:?}");
            let m = manager.metrics();
            assert!(m.cache_bytes <= spec.cache_bytes);
            assert!(m.temp_max <= spec.temp_decode_bytes);
            assert!(m.queued <= 32);
            // Change quality directly without disabling: old cache must be freed.
            let mut next = manager.config().clone();
            next.quality = ThumbnailQuality::Disabled;
            manager.set_config(next);
            assert_eq!(manager.metrics().cache_bytes, 0);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn enable_disable_cycles_leave_no_thread_or_cache_growth() {
        let dir = temp_dir("cycles");
        let source = include_bytes!("../../../../tests/fixtures/alpha.png");
        let path = dir.join("one.png");
        fs::write(&path, source).unwrap();
        let (wake_a, _wake_b) = crate::wake::WakeWriter::pair().unwrap();
        let mut manager = ThumbnailManager::new(ThumbConfig::default(), wake_a).unwrap();
        for _ in 0..100 {
            let mut config = manager.config().clone();
            config.quality = ThumbnailQuality::Economy;
            manager.set_config(config);
            let spec = manager.spec();
            let key = key_for(path.clone(), spec);
            manager.update_desired(&[(key.clone(), 0)]);
            let _ = wait_until(Duration::from_secs(2), || {
                manager.handle_results();
                manager.cache_contains(&key) || manager.metrics().failures > 0
            });
            let mut config = manager.config().clone();
            config.quality = ThumbnailQuality::Disabled;
            manager.set_config(config);
            assert_eq!(manager.metrics().cache_bytes, 0);
            assert_eq!(manager.metrics().queued, 0);
        }
        // Give any finishing worker a moment to be reaped.
        let _ = wait_until(Duration::from_secs(2), || {
            !manager.worker_alive()
        });
        assert!(!manager.worker_alive());
        let _ = fs::remove_dir_all(&dir);
    }
