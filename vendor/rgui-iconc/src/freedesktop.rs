//! FreeDesktop index.theme metadata; no theme scan or SVG work at runtime.
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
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
}
