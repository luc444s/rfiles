//! Persistent thumbnail preferences and quality-mode resource limits.
use super::format::PixelFormat;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const MIB: usize = 1024 * 1024;
pub const DEFAULT_DISK_CACHE_BYTES: u64 = 64 * MIB as u64;
pub const MIN_DISK_CACHE_BYTES: u64 = 8 * MIB as u64;
pub const MAX_DISK_CACHE_BYTES: u64 = 4096 * MIB as u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThumbnailQuality {
    #[default]
    Disabled,
    Economy,
    Balanced,
    HighQuality,
}

impl ThumbnailQuality {
    pub const ALL: [Self; 4] = [
        Self::Disabled,
        Self::Economy,
        Self::Balanced,
        Self::HighQuality,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "Disabled",
            Self::Economy => "Economy",
            Self::Balanced => "Balanced",
            Self::HighQuality => "High Quality",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Disabled" | "disabled" | "off" => Some(Self::Disabled),
            "Economy" | "economy" => Some(Self::Economy),
            "Balanced" | "balanced" => Some(Self::Balanced),
            "HighQuality" | "high" | "High Quality" | "high_quality" => Some(Self::HighQuality),
            _ => None,
        }
    }

    pub const fn spec(self) -> ThumbSpec {
        match self {
            Self::Disabled => ThumbSpec {
                max_dim: 0,
                format: PixelFormat::Rgb565,
                cache_bytes: 0,
                temp_decode_bytes: 0,
                filter: rgui_draw::ScaleFilter::Nearest,
            },
            Self::Economy => ThumbSpec {
                max_dim: 32,
                format: PixelFormat::Rgb565,
                cache_bytes: 1 * MIB,
                temp_decode_bytes: 4 * MIB,
                filter: rgui_draw::ScaleFilter::Nearest,
            },
            Self::Balanced => ThumbSpec {
                max_dim: 128,
                format: PixelFormat::Rgb565,
                cache_bytes: 4 * MIB,
                temp_decode_bytes: 12 * MIB,
                filter: rgui_draw::ScaleFilter::Bilinear,
            },
            Self::HighQuality => ThumbSpec {
                max_dim: 256,
                format: PixelFormat::Rgba8888,
                cache_bytes: 16 * MIB,
                temp_decode_bytes: 24 * MIB,
                filter: rgui_draw::ScaleFilter::Bilinear,
            },
        }
    }

    /// Resolution cap for the Space+click quick image preview. Disabled and
    /// Economy keep the lightweight 480 px preview; Balanced and High Quality
    /// raise it to 720 and 1080 px respectively.
    pub const fn preview_max_dim(self) -> u32 {
        match self {
            Self::Disabled | Self::Economy => 480,
            Self::Balanced => 720,
            Self::HighQuality => 1080,
        }
    }

    /// Standalone decode contract for the quick preview. It is independent of
    /// the grid thumbnail cache and works even when grid thumbnails are off.
    pub const fn preview_spec(self) -> ThumbSpec {
        ThumbSpec {
            max_dim: self.preview_max_dim(),
            format: PixelFormat::Rgba8888,
            // The preview scheduler does not keep an LRU cache; the non-zero
            // value only satisfies the shared decode contract.
            cache_bytes: 8 * MIB,
            temp_decode_bytes: 96 * MIB,
            filter: rgui_draw::ScaleFilter::Bilinear,
        }
    }
}

/// Resource contract for one thumbnail quality mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThumbSpec {
    pub max_dim: u32,
    pub format: PixelFormat,
    pub cache_bytes: usize,
    /// Upper bound for temporary decoding memory held by the single worker.
    pub temp_decode_bytes: usize,
    pub filter: rgui_draw::ScaleFilter,
}

impl ThumbSpec {
    pub const fn enabled(self) -> bool {
        self.max_dim > 0 && self.cache_bytes > 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThumbConfig {
    pub quality: ThumbnailQuality,
    pub disk_cache: bool,
    pub disk_cache_bytes: u64,
}

impl Default for ThumbConfig {
    fn default() -> Self {
        Self {
            quality: ThumbnailQuality::Disabled,
            disk_cache: false,
            disk_cache_bytes: DEFAULT_DISK_CACHE_BYTES,
        }
    }
}

impl ThumbConfig {
    pub const fn spec(&self) -> ThumbSpec {
        self.quality.spec()
    }

    pub fn disk_cache_bytes_clamped(&self) -> u64 {
        self.disk_cache_bytes
            .clamp(MIN_DISK_CACHE_BYTES, MAX_DISK_CACHE_BYTES)
    }

    pub fn parse(text: &str) -> Self {
        let mut config = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').unwrap_or((line, ""));
            let value = value.trim();
            match key.trim() {
                "quality" | "mode" => {
                    if let Some(q) = ThumbnailQuality::from_name(value) {
                        config.quality = q;
                    }
                }
                "disk_cache" | "disk" => {
                    config.disk_cache = matches!(value, "1" | "true" | "on" | "yes");
                }
                "disk_cache_mb" | "disk_cache_bytes" => {
                    let number = value.parse::<u64>().ok();
                    if let Some(n) = number {
                        config.disk_cache_bytes = if key.trim() == "disk_cache_mb" {
                            n.saturating_mul(MIB as u64)
                                .clamp(MIN_DISK_CACHE_BYTES, MAX_DISK_CACHE_BYTES)
                        } else {
                            n.clamp(MIN_DISK_CACHE_BYTES, MAX_DISK_CACHE_BYTES)
                        };
                    }
                }
                _ => {}
            }
        }
        config
    }

    pub fn serialize(&self) -> String {
        format!(
            "quality={}\ndisk_cache={}\ndisk_cache_mb={}\n",
            self.quality.label(),
            u8::from(self.disk_cache),
            self.disk_cache_bytes_clamped() / MIB as u64,
        )
    }

    pub fn preference_path() -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
            })?;
        Some(config.join("rfiles").join("thumbnails.conf"))
    }

    pub fn load() -> Self {
        Self::preference_path()
            .map(|path| load_from(&path))
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let path = Self::preference_path().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "HOME or XDG_CONFIG_HOME is required",
            )
        })?;
        save_to(&path, self)
    }
}

fn load_from(path: &Path) -> ThumbConfig {
    fs::read_to_string(path)
        .ok()
        .map(|text| ThumbConfig::parse(&text))
        .unwrap_or_default()
}

fn save_to(path: &Path, config: &ThumbConfig) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
    let result = (|| {
        fs::write(&temporary, config.serialize())?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_match_resource_contract() {
        let disabled = ThumbnailQuality::Disabled.spec();
        assert!(!disabled.enabled());
        assert_eq!(disabled.max_dim, 0);
        assert_eq!(disabled.cache_bytes, 0);

        let economy = ThumbnailQuality::Economy.spec();
        assert_eq!((economy.max_dim, economy.cache_bytes), (32, 1 * MIB));
        assert_eq!(economy.format, PixelFormat::Rgb565);

        let balanced = ThumbnailQuality::Balanced.spec();
        assert_eq!((balanced.max_dim, balanced.cache_bytes), (128, 4 * MIB));
        assert_eq!(balanced.format, PixelFormat::Rgb565);

        let high = ThumbnailQuality::HighQuality.spec();
        assert_eq!((high.max_dim, high.cache_bytes), (256, 16 * MIB));
        assert_eq!(high.format, PixelFormat::Rgba8888);
    }

    #[test]
    fn config_roundtrips_and_clamps_disk_budget() {
        let config = ThumbConfig {
            quality: ThumbnailQuality::Balanced,
            disk_cache: true,
            disk_cache_bytes: 96 * MIB as u64,
        };
        assert_eq!(ThumbConfig::parse(&config.serialize()), config);
        let parsed = ThumbConfig::parse("quality=HighQuality\ndisk_cache=true\ndisk_cache_mb=999999\n");
        assert_eq!(parsed.quality, ThumbnailQuality::HighQuality);
        assert!(parsed.disk_cache);
        assert_eq!(parsed.disk_cache_bytes_clamped(), MAX_DISK_CACHE_BYTES);
        let invalid = ThumbConfig::parse("quality=Nope\ndisk_cache=maybe\n");
        assert_eq!(invalid, ThumbConfig::default());
    }

    #[test]
    fn preferences_are_persisted_atomically() {
        let dir = std::env::temp_dir().join(format!(
            "rfiles-thumb-config-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("t").len()
        ));
        let path = dir.join("rfiles").join("thumbnails.conf");
        let _ = fs::remove_dir_all(&dir);
        let config = ThumbConfig {
            quality: ThumbnailQuality::Balanced,
            disk_cache: true,
            disk_cache_bytes: 48 * MIB as u64,
        };
        save_to(&path, &config).unwrap();
        assert_eq!(load_from(&path), config);
        // Temporary file must not be left behind and corrupted values fail safe.
        let leftovers = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains("tmp"))
            .count();
        assert_eq!(leftovers, 0);
        fs::write(&path, "quality=garbage\n").unwrap();
        assert_eq!(load_from(&path), ThumbConfig::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn disabled_is_the_default() {
        assert_eq!(ThumbConfig::default().quality, ThumbnailQuality::Disabled);
        assert!(!ThumbConfig::default().spec().enabled());
    }

    #[test]
    fn preview_resolution_follows_thumbnail_quality() {
        assert_eq!(ThumbnailQuality::Disabled.preview_max_dim(), 480);
        assert_eq!(ThumbnailQuality::Economy.preview_max_dim(), 480);
        assert_eq!(ThumbnailQuality::Balanced.preview_max_dim(), 720);
        assert_eq!(ThumbnailQuality::HighQuality.preview_max_dim(), 1080);
        for quality in ThumbnailQuality::ALL {
            let spec = quality.preview_spec();
            assert_eq!(spec.max_dim, quality.preview_max_dim());
            assert!(spec.enabled());
            assert_eq!(spec.format, PixelFormat::Rgba8888);
        }
    }
}
