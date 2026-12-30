use super::*;
pub(crate) fn breadcrumb_trail(
    path: &std::path::Path,
    places: &[Place],
) -> Vec<(String, PathBuf)> {
    let shortcut = places
        .iter()
        .filter(|place| {
            place.kind == PlaceKind::Partition
                || place.kind == PlaceKind::Home
                || place.kind == PlaceKind::RecycleBin
                || place.kind.is_home_child()
        })
        .filter(|place| path.starts_with(&place.path))
        .max_by_key(|place| {
            (
                place.path.components().count(),
                place.path.as_os_str().len(),
            )
        });
    if let Some(place) = shortcut {
        let mut segments = vec![(place.label.clone(), place.path.clone())];
        let mut prefix = place.path.clone();
        if let Ok(rest) = path.strip_prefix(&place.path) {
            for component in rest.components() {
                if let std::path::Component::Normal(part) = component {
                    prefix.push(part);
                    segments.push((part.to_string_lossy().into_owned(), prefix.clone()));
                }
            }
        }
        return segments;
    }
    let mut segments = Vec::new();
    let mut prefix = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                prefix.push(component.as_os_str());
            }
            std::path::Component::Normal(part) => {
                prefix.push(part);
                segments.push((part.to_string_lossy().into_owned(), prefix.clone()));
            }
            _ => {}
        }
    }
    if segments.is_empty() {
        segments.push(("System".to_string(), path.to_path_buf()));
    }
    segments
}
pub(crate) fn this_pc_path() -> PathBuf {
    PathBuf::from("\0This PC")
}

pub(crate) fn is_this_pc_path(path: &std::path::Path) -> bool {
    path.as_os_str().as_encoded_bytes() == b"\0This PC"
}
