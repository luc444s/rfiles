//! `:icons` actions on the existing Vim ex command line.
use crate::{external_icons, gui::App, state::Files, vim::commands};
use rgui_icons::IconPack;

pub(crate) fn installed() -> Result<Vec<std::path::PathBuf>, String> {
    let root = rgui_iconc::install::default_pack_dir().map_err(|error| error.to_string())?;
    rgui_iconc::install::installed_at(&root).map_err(|error| error.to_string())
}

fn find(name: &str) -> Result<std::path::PathBuf, String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        return Err("Invalid icon pack name".into());
    }
    installed()?
        .into_iter()
        .find(|path| path.file_name().is_some_and(|part| part == name))
        .ok_or_else(|| "Icon pack not installed".into())
}

pub(crate) fn execute(files: &mut Files, app: &mut App, arg: &str) {
    let (action, name) = commands::parse(arg);
    let result: Result<String, String> = match action {
        "" => Ok(external_icons::current()
            .and_then(|path| {
                path.parent()?
                    .file_name()
                    .map(|name| format!("Icon pack: {}", name.to_string_lossy()))
            })
            .unwrap_or_else(|| "Icon pack: Native".into())),
        "list" => installed().map(|packs| {
            if packs.is_empty() {
                "Icon packs: Native".into()
            } else {
                let names: Vec<_> = packs
                    .into_iter()
                    .filter_map(|path| {
                        path.file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                    })
                    .collect();
                format!("Icon packs: Native, {}", names.join(", "))
            }
        }),
        "use" => find(name).and_then(|_| {
            external_icons::select_installed(name)?;
            Ok(format!("Icon pack: {name}"))
        }),
        "reload" => external_icons::reload()
            .map(|()| "Icon pack reloaded".into())
            .map_err(str::to_owned),
        "reset" => external_icons::reset_native().map(|()| "Icon pack: Native".into()),
        "info" => find(name).and_then(|path| {
            IconPack::open(path.join("icons.rpack"))
                .map(|pack| format!("{name}: {} icons, {} bytes", pack.len(), pack.bytes_len()))
                .map_err(|error| error.to_string())
        }),
        "remove" => find(name).and_then(|path| {
            let selected = external_icons::current()
                .is_some_and(|current| current == path.join("icons.rpack"));
            let root =
                rgui_iconc::install::default_pack_dir().map_err(|error| error.to_string())?;
            rgui_iconc::install::remove_at(&root, name).map_err(|error| error.to_string())?;
            let mut suffix = String::new();
            if selected {
                if let Err(error) = external_icons::reset_native() {
                    suffix = format!(" ({error})");
                }
            }
            Ok(format!("Removed icon pack: {name}{suffix}"))
        }),
        _ => Err("Usage: :icons [list|use NAME|info NAME|remove NAME|reload|reset]".into()),
    };
    files.status_notice(
        app,
        &result.unwrap_or_else(|error| format!("icons: {error}")),
    );
    app.request_repaint(files.layout.list);
    app.request_repaint(files.layout.sidebar);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unsafe_pack_names() {
        for name in ["../other", "/absolute", "", "a/b"] {
            assert!(find(name).is_err());
        }
    }
}
