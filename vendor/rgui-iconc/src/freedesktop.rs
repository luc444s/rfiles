//! FreeDesktop index.theme metadata; no theme scan or SVG work at runtime.
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectoryType {
    Fixed,
    Scalable,
    Threshold,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconDirectory {
    pub path: String,
    pub size: u32,
    pub scale: u32,
    pub kind: DirectoryType,
    pub context: Option<String>,
    pub min_size: u32,
    pub max_size: u32,
    pub threshold: u32,
}

impl IconDirectory {
    /// Distance in physical pixels as defined by Icon Theme Directory Matching.
    pub fn distance(&self, size: u32, scale: u32) -> u64 {
        let requested = u64::from(size) * u64::from(scale);
        let base = u64::from(self.scale);
        let (min, max) = match self.kind {
            DirectoryType::Fixed => (u64::from(self.size) * base, u64::from(self.size) * base),
            DirectoryType::Scalable => (
                u64::from(self.min_size) * base,
                u64::from(self.max_size) * base,
            ),
            DirectoryType::Threshold => (
                u64::from(self.size.saturating_sub(self.threshold)) * base,
                u64::from(self.size.saturating_add(self.threshold)) * base,
            ),
        };
        if requested < min {
            min - requested
        } else {
            requested.saturating_sub(max)
        }
    }
}

#[derive(Clone, Debug)]
pub struct ThemeIndex {
    pub name: String,
    pub comment: Option<String>,
    pub inherits: Vec<String>,
    pub hidden: bool,
    pub example: Option<String>,
    pub directories: Vec<IconDirectory>,
}

#[derive(Clone, Debug)]
pub struct DetectedTheme {
    pub path: PathBuf,
    pub name: String,
    pub hidden: bool,
}

/// Enumerate only immediate theme directories, reading index.theme on demand.
pub fn detect_in(roots: &[PathBuf]) -> Vec<DetectedTheme> {
    let mut found = Vec::new();
    let mut paths = BTreeSet::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.take(4096).flatten() {
            let path = entry.path();
            if !path.is_dir() || !paths.insert(path.clone()) {
                continue;
            }
            let index_path = path.join("index.theme");
            let Ok(meta) = fs::metadata(&index_path) else {
                continue;
            };
            if !meta.is_file() || meta.len() > 256 * 1024 {
                continue;
            }
            let Ok(contents) = fs::read_to_string(index_path) else {
                continue;
            };
            let Ok(theme) = ThemeIndex::parse(&contents) else {
                continue;
            };
            found.push(DetectedTheme {
                path,
                name: theme.name,
                hidden: theme.hidden,
            });
        }
    }
    found
}

/// FreeDesktop search roots; this does not enumerate them until `detect_in`.
pub fn system_icon_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(home) = &home {
        roots.push(home.join(".icons"));
    }
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| Path::new(value).is_absolute())
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".local/share")));
    if let Some(data_home) = data_home {
        roots.push(data_home.join("icons"));
    }
    let dirs = std::env::var_os("XDG_DATA_DIRS")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for path in std::env::split_paths(&dirs) {
        if path.is_absolute() {
            roots.push(path.join("icons"));
        }
    }
    roots.push(PathBuf::from("/usr/share/pixmaps"));
    roots
}

/// Compile one explicitly chosen theme plus inherited sibling themes at a
/// requested size and scale. It never reads outside the theme's parent folder,
/// installs anything, or emits aliases that escape the theme root.
pub fn compile_theme(
    root: &Path,
    size: u32,
    scale: u32,
    license: &str,
    license_text: &str,
) -> Result<Vec<u8>> {
    if size == 0 || scale == 0 || size > 4096 || scale > 16 {
        return Err("invalid icon size or scale".into());
    }
    if license.is_empty() || license_text.is_empty() {
        return Err("license identifier and text are required".into());
    }
    let canonical = root.canonicalize()?;
    let root_name = canonical
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| safe_component(name) && !name.contains('/'))
        .ok_or("invalid theme directory name")?
        .to_owned();
    let index_path = canonical.join("index.theme");
    if fs::metadata(&index_path)?.len() > 256 * 1024 {
        return Err("index.theme exceeds size limit".into());
    }
    let index = ThemeIndex::parse(&fs::read_to_string(index_path)?)?;
    let parent = canonical
        .parent()
        .ok_or("theme directory has no parent")?
        .canonicalize()?;
    let mut loaded = BTreeMap::new();
    loaded.insert(root_name.clone(), (canonical.clone(), index));
    let chain = inheritance_chain(&root_name, |name| {
        if !name.is_empty() && name.len() <= 128 && safe_component(name) && !name.contains('/') {
            let candidate = parent.join(name);
            if let Ok(actual) = candidate.canonicalize() {
                if actual.parent() == Some(parent.as_path()) && !loaded.contains_key(name) {
                    let index_path = actual.join("index.theme");
                    if fs::metadata(&index_path)
                        .is_ok_and(|meta| meta.is_file() && meta.len() <= 256 * 1024)
                    {
                        if let Ok(text) = fs::read_to_string(&index_path) {
                            if let Ok(theme) = ThemeIndex::parse(&text) {
                                loaded.insert(name.to_owned(), (actual, theme));
                            }
                        }
                    }
                }
            }
        }
        loaded.get(name).map(|(_, theme)| theme.clone())
    });
    let mut names = BTreeSet::new();
    let mut alias_candidates = BTreeMap::new();
    for name in &chain {
        let Some((theme_root, theme)) = loaded.get(name) else {
            continue;
        };
        for directory in &theme.directories {
            let candidate = theme_root.join(&directory.path);
            let Ok(actual) = candidate.canonicalize() else {
                continue;
            };
            if !actual.starts_with(theme_root) {
                continue;
            }
            let Ok(entries) = fs::read_dir(actual) else {
                continue;
            };
            for entry in entries.take(65_536).flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|ext| ext != "svg") {
                    continue;
                }
                let Some(icon_name) = path.file_stem().and_then(|name| name.to_str()) else {
                    continue;
                };
                if !safe_component(icon_name) || icon_name.contains('/') || icon_name.len() > 255 {
                    continue;
                }
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_symlink() {
                    let Ok(target) = path.canonicalize() else {
                        continue;
                    };
                    if !target.starts_with(theme_root)
                        || !fs::metadata(&target).is_ok_and(|meta| meta.is_file())
                    {
                        continue;
                    }
                    let Some(target_name) = target.file_stem().and_then(|name| name.to_str())
                    else {
                        continue;
                    };
                    if safe_component(target_name)
                        && !target_name.contains('/')
                        && target_name.len() <= 255
                    {
                        alias_candidates
                            .entry(icon_name.to_owned())
                            .or_insert_with(|| target_name.to_owned());
                    }
                } else if file_type.is_file() {
                    names.insert(icon_name.to_owned());
                }
            }
        }
    }
    if names.is_empty() || names.len() > 65_535 {
        return Err("no supported SVG icons".into());
    }
    let mut icons = Vec::new();
    for name in names {
        for chain_name in &chain {
            let Some((theme_root, theme)) = loaded.get(chain_name) else {
                continue;
            };
            let Some(path) = theme.resolve_svg(theme_root, &name, size, scale) else {
                continue;
            };
            if path.starts_with(theme_root) {
                icons.push((name, fs::read_to_string(path)?));
                break;
            }
        }
    }
    if icons.is_empty() {
        return Err("no supported SVG icons".into());
    }
    let present: BTreeSet<&str> = icons.iter().map(|(name, _)| name.as_str()).collect();
    let aliases: Vec<(&str, &str)> = alias_candidates
        .iter()
        .filter(|(alias, target)| {
            !present.contains(alias.as_str()) && present.contains(target.as_str())
        })
        .map(|(alias, target)| (alias.as_str(), target.as_str()))
        .collect();
    let borrowed: Vec<_> = icons
        .iter()
        .map(|(name, svg)| (name.as_str(), svg.as_str()))
        .collect();
    let mut metadata = crate::PackMetadata::new(loaded[&root_name].1.name.clone(), license)
        .license_text(license_text);
    metadata.size = size as u16;
    metadata.scale = scale as u16;
    crate::compile_pack_with(&borrowed, &aliases, &metadata)
}

fn names(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn safe_component(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && name
            .split('/')
            .all(|part| part != "." && part != ".." && !part.is_empty())
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.contains(':')
}

fn integer(section: &BTreeMap<String, String>, key: &str, default: u32) -> Result<u32> {
    Ok(section
        .get(key)
        .map_or(Ok(default), |value| value.parse::<u32>())?)
}

impl ThemeIndex {
    pub fn parse(input: &str) -> Result<Self> {
        if input.len() > 256 * 1024 {
            return Err("index.theme exceeds size limit".into());
        }
        let mut sections = BTreeMap::<String, BTreeMap<String, String>>::new();
        let mut current: Option<String> = None;
        for line in input.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                let section = line
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .ok_or("invalid theme section")?;
                if sections.len() > 4096 || !safe_component(section) {
                    return Err("invalid theme section path".into());
                }
                if sections.insert(section.into(), BTreeMap::new()).is_some() {
                    return Err("duplicate theme section".into());
                }
                current = Some(section.into());
                continue;
            }
            let (key, value) = line.split_once('=').ok_or("invalid theme property")?;
            let key = key.trim();
            let section = sections
                .get_mut(current.as_ref().ok_or("property before section")?)
                .ok_or("missing theme section")?;
            if section.insert(key.into(), value.trim().into()).is_some() {
                return Err(format!("duplicate theme property: {key}").into());
            }
        }
        let main = sections
            .get("Icon Theme")
            .ok_or("missing Icon Theme section")?;
        let name = main.get("Name").ok_or("missing Name")?.clone();
        let mut paths = names(main.get("Directories").map_or("", String::as_str));
        paths.extend(names(
            main.get("ScaledDirectories").map_or("", String::as_str),
        ));
        if paths.len() > 4096 {
            return Err("too many theme directories".into());
        }
        let mut seen = BTreeSet::new();
        let mut directories = Vec::with_capacity(paths.len());
        for path in paths {
            if !safe_component(&path) || !seen.insert(path.clone()) {
                return Err("invalid or duplicated theme directory".into());
            }
            let section = sections.get(&path).ok_or("undeclared theme directory")?;
            let size = integer(section, "Size", 0)?;
            let scale = integer(section, "Scale", 1)?;
            let kind = match section
                .get("Type")
                .map(String::as_str)
                .unwrap_or("Threshold")
            {
                "Fixed" => DirectoryType::Fixed,
                "Scalable" => DirectoryType::Scalable,
                "Threshold" => DirectoryType::Threshold,
                _ => return Err("unsupported theme directory type".into()),
            };
            let min_size = integer(section, "MinSize", size)?;
            let max_size = integer(section, "MaxSize", size)?;
            let threshold = integer(section, "Threshold", 2)?;
            if size == 0
                || scale == 0
                || scale > 16
                || min_size == 0
                || max_size < min_size
                || max_size > 4096
                || size > 4096
                || threshold > 4096
            {
                return Err("invalid directory sizing".into());
            }
            directories.push(IconDirectory {
                path,
                size,
                scale,
                kind,
                context: section.get("Context").cloned(),
                min_size,
                max_size,
                threshold,
            });
        }
        let inherits = names(main.get("Inherits").map_or("", String::as_str));
        if inherits.iter().any(|name| !safe_component(name)) {
            return Err("invalid inherited theme name".into());
        }
        let hidden = match main.get("Hidden").map(String::as_str).unwrap_or("false") {
            "true" => true,
            "false" => false,
            _ => return Err("invalid Hidden value".into()),
        };
        Ok(Self {
            name,
            comment: main.get("Comment").cloned(),
            inherits,
            hidden,
            example: main.get("Example").cloned(),
            directories,
        })
    }

    pub fn best_directory(&self, size: u32, scale: u32) -> Option<&IconDirectory> {
        self.directories
            .iter()
            .min_by_key(|entry| (u8::from(entry.scale != scale), entry.distance(size, scale)))
    }

    /// Resolve only an SVG declared by this theme; never follow an alias
    /// outside the theme root. Raster-only icons are left for fallbacks.
    pub fn resolve_svg(&self, root: &Path, icon: &str, size: u32, scale: u32) -> Option<PathBuf> {
        if icon.is_empty() || !safe_component(icon) || icon.contains('/') {
            return None;
        }
        let root = root.canonicalize().ok()?;
        let mut dirs: Vec<_> = self.directories.iter().collect();
        dirs.sort_by_key(|entry| (u8::from(entry.scale != scale), entry.distance(size, scale)));
        for directory in dirs {
            let candidate = root.join(&directory.path).join(format!("{icon}.svg"));
            let Ok(actual) = candidate.canonicalize() else {
                continue;
            };
            if !actual.starts_with(&root) {
                continue;
            }
            if fs::metadata(&actual).is_ok_and(|meta| meta.is_file() && meta.len() <= 256 * 1024) {
                return Some(actual);
            }
        }
        None
    }
}

/// Order declared inheritance depth-first, finally hicolor; cycles terminate.
pub fn inheritance_chain(
    root: &str,
    mut load: impl FnMut(&str) -> Option<ThemeIndex>,
) -> Vec<String> {
    fn visit(
        name: &str,
        seen: &mut BTreeSet<String>,
        result: &mut Vec<String>,
        load: &mut impl FnMut(&str) -> Option<ThemeIndex>,
    ) {
        if !seen.insert(name.into()) || result.len() >= 256 {
            return;
        }
        result.push(name.into());
        if let Some(theme) = load(name) {
            for inherited in theme.inherits {
                visit(&inherited, seen, result, load);
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    visit(root, &mut seen, &mut result, &mut load);
    visit("hicolor", &mut seen, &mut result, &mut load);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = "[Icon Theme]\nName=Demo\nComment=Sample\nInherits=other,hicolor\nDirectories=16x16/apps,scalable/apps\nScaledDirectories=32x32@2/apps\nHidden=false\nExample=folder\n\
        [16x16/apps]\nSize=16\nType=Fixed\nContext=Applications\n\
        [scalable/apps]\nSize=48\nMinSize=16\nMaxSize=128\nType=Scalable\n\
        [32x32@2/apps]\nSize=32\nScale=2\nType=Fixed\n";

    #[test]
    fn parses_directories_and_scaled_matches() {
        let theme = ThemeIndex::parse(SAMPLE).unwrap();
        assert_eq!(theme.name, "Demo");
        assert_eq!(theme.directories.len(), 3);
        assert_eq!(theme.best_directory(32, 2).unwrap().path, "32x32@2/apps");
        assert_eq!(theme.best_directory(16, 1).unwrap().path, "16x16/apps");
    }

    #[test]
    fn rejects_traversal_and_bad_indices() {
        assert!(ThemeIndex::parse(&SAMPLE.replace("16x16/apps", "../escape")).is_err());
        assert!(ThemeIndex::parse(&SAMPLE.replace("Size=16", "Size=0")).is_err());
        assert!(ThemeIndex::parse("[Icon Theme]\nDirectories=48x48/apps\n").is_err());
    }

    #[test]
    fn inheritance_cycles_and_hicolor_are_bounded() {
        let chain = inheritance_chain("one", |name| {
            Some(ThemeIndex {
                name: name.into(),
                comment: None,
                inherits: vec![if name == "one" { "two" } else { "one" }.into()],
                hidden: false,
                example: None,
                directories: Vec::new(),
            })
        });
        assert_eq!(chain, ["one", "two", "hicolor"]);
    }

    #[test]
    fn detection_looks_only_at_immediate_valid_theme_metadata() {
        let root =
            PathBuf::from("/tmp/opencode").join(format!("rgui-detect-test-{}", std::process::id()));
        let theme = root.join("example");
        fs::create_dir_all(&theme).unwrap();
        fs::write(theme.join("index.theme"), SAMPLE).unwrap();
        let found = detect_in(&[root.clone()]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Demo");
        fs::remove_file(theme.join("index.theme")).unwrap();
        fs::remove_dir(theme).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn resolver_uses_declared_directory_and_rejects_escape() {
        let root = PathBuf::from("/tmp/opencode")
            .join(format!("rgui-resolve-test-{}", std::process::id()));
        let declared = root.join("16x16/apps");
        fs::create_dir_all(&declared).unwrap();
        let icon = declared.join("folder.svg");
        fs::write(&icon, "<svg></svg>").unwrap();
        let theme = ThemeIndex::parse(SAMPLE).unwrap();
        assert_eq!(
            theme.resolve_svg(&root, "folder", 16, 1),
            Some(icon.clone())
        );
        assert!(theme.resolve_svg(&root, "../folder", 16, 1).is_none());
        #[cfg(unix)]
        {
            let alias = declared.join("outside.svg");
            std::os::unix::fs::symlink("/etc/passwd", &alias).unwrap();
            assert!(theme.resolve_svg(&root, "outside", 16, 1).is_none());
            fs::remove_file(alias).unwrap();
        }
        fs::remove_file(icon).unwrap();
        fs::remove_dir(declared).unwrap();
        fs::remove_dir(root.join("16x16")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn compiles_inherited_sibling_theme_and_contained_alias() {
        let root = PathBuf::from("/tmp/opencode").join(format!(
            "rgui-inherit-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let svg =
            r##"<svg viewBox="0 0 48 48"><rect width="48" height="48" fill="#123456"/></svg>"##;
        for (theme, inherits, icon) in [
            ("Base", None, "doc"),
            ("Child", Some("Base,Child"), "folder"),
        ] {
            let app_dir = root.join(theme).join("48x48/apps");
            fs::create_dir_all(&app_dir).unwrap();
            let mut index = format!("[Icon Theme]\nName={theme}\nDirectories=48x48/apps\n");
            if let Some(inherits) = inherits {
                index.push_str(&format!("Inherits={inherits}\n"));
            }
            index.push_str("[48x48/apps]\nSize=48\nType=Fixed\n");
            fs::write(root.join(theme).join("index.theme"), index).unwrap();
            fs::write(app_dir.join(format!("{icon}.svg")), svg).unwrap();
        }
        std::os::unix::fs::symlink("folder.svg", root.join("Child/48x48/apps/bicolor.svg"))
            .unwrap();
        std::os::unix::fs::symlink("/etc/passwd", root.join("Child/48x48/apps/escape.svg"))
            .unwrap();
        let pack = rgui_icons::IconPack::from_bytes(
            compile_theme(&root.join("Child"), 48, 1, "CC0-1.0", "Fixture license").unwrap(),
        )
        .unwrap();
        assert_eq!(pack.title(), "Child");
        assert_eq!(pack.len(), 2);
        assert_eq!(pack.alias_count(), 1);
        assert!(pack.resolve("folder").is_some());
        assert!(pack.resolve("bicolor").is_some());
        assert!(pack.resolve("doc").is_some());
        assert!(pack.resolve("escape").is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn compiles_declared_svg_into_pack_with_metadata() {
        let root = PathBuf::from("/tmp/opencode").join(format!(
            "rgui-theme-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let declared = root.join("16x16/apps");
        fs::create_dir_all(&declared).unwrap();
        fs::write(root.join("index.theme"), SAMPLE).unwrap();
        fs::write(
            declared.join("folder.svg"),
            r##"<svg><rect width="2" height="2" fill="#ffffff"/></svg>"##,
        )
        .unwrap();
        fs::write(
            root.join("outside.svg"),
            r##"<svg><rect width="2" height="2" fill="#ffffff"/></svg>"##,
        )
        .unwrap();
        fs::write(declared.join("raster.png"), b"not an SVG").unwrap();
        let pack = rgui_icons::IconPack::from_bytes(
            compile_theme(&root, 16, 1, "CC0-1.0", "Fixture license").unwrap(),
        )
        .unwrap();
        assert_eq!(pack.len(), 1);
        assert!(pack.resolve("folder").is_some());
        assert!(pack.resolve("outside").is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
