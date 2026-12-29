//! Ensures the bundled RFiles RPACK is present in the user's pack directory.
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

struct BundledPack {
    name: &'static str,
    pack: &'static [u8],
    license: &'static [u8],
}

const BUNDLED_PACKS: &[BundledPack] = &[
    BundledPack {
        name: "RFiles",
        pack: include_bytes!("../themes/rfiles.rpack"),
        license: include_bytes!("../LICENSE"),
    },
    BundledPack {
        name: "Bootstrap",
        pack: include_bytes!("../themes/bootstrap.rpack"),
        license: include_bytes!("../themes/bootstrap/LICENSE"),
    },
];

fn ensure_at(root: &Path, name: &str, pack: &[u8], license: &[u8]) -> Result<bool, String> {
    let target = root.join(name);
    if fs::read(target.join("icons.rpack"))
        .ok()
        .is_some_and(|installed| installed == pack)
    {
        return Ok(false);
    }
    fs::create_dir_all(root).map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    if fs::symlink_metadata(&target).is_ok() {
        rgui_iconc::install::remove_at(root, name)
            .map_err(|error| error.to_string())?;
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let pack_tmp = root.join(format!(".bundled-{}-{stamp}.rpack", std::process::id()));
    let license_tmp = root.join(format!(".bundled-{}-{stamp}.license", std::process::id()));
    let result = (|| -> Result<(), String> {
        fs::write(&pack_tmp, pack).map_err(|error| error.to_string())?;
        fs::write(&license_tmp, license).map_err(|error| error.to_string())?;
        rgui_iconc::install::install_at(root, name, &pack_tmp, &license_tmp)
            .map_err(|error| error.to_string())?;
        Ok(())
    })();
    let _ = fs::remove_file(&pack_tmp);
    let _ = fs::remove_file(&license_tmp);
    result?;
    Ok(true)
}

/// Installs or refreshes the bundled packs. Warnings are returned on failure so
/// rfiles can keep opening with Native fallback instead of aborting.
pub(crate) fn ensure_installed() -> Option<String> {
    let root = match rgui_iconc::install::default_pack_dir() {
        Ok(root) => root,
        Err(error) => return Some(format!("Bundled icon packs: {error}")),
    };
    let warnings: Vec<String> = BUNDLED_PACKS
        .iter()
        .filter_map(|entry| {
            ensure_at(&root, entry.name, entry.pack, entry.license)
                .err()
                .map(|error| format!("Bundled icon pack {}: {error}", entry.name))
        })
        .collect();
    (!warnings.is_empty()).then(|| warnings.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "rfiles-bundled-pack-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn installs_once_and_refreshes_bundled_pack() {
        let root = temp_root("install");
        let changed = ensure_at(&root, "RFiles", BUNDLED_PACKS[0].pack, BUNDLED_PACKS[0].license).unwrap();
        assert!(changed);
        let target = root.join("RFiles");
        assert_eq!(
            fs::read(target.join("icons.rpack")).unwrap(),
            BUNDLED_PACKS[0].pack
        );
        assert_eq!(
            fs::read(target.join("licenses/LICENSE")).unwrap(),
            BUNDLED_PACKS[0].license
        );
        let manifest = fs::read_to_string(target.join("manifest.json")).unwrap();
        assert!(manifest.contains("\"name\":\"RFiles\""));
        assert!(manifest.contains("\"format\":\"rpack-v2\""));

        assert!(!ensure_at(&root, "RFiles", BUNDLED_PACKS[0].pack, BUNDLED_PACKS[0].license).unwrap());

        let old_pack = rgui_iconc::compile_pack_with(
            &[(
                "folder",
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><rect x=\"1\" y=\"1\" width=\"8\" height=\"8\" fill=\"#000000\"/></svg>",
            )],
            &[],
            &rgui_iconc::PackMetadata::new("Old RFiles", "MIT").license_text("MIT"),
        )
        .unwrap();
        fs::write(target.join("icons.rpack"), old_pack).unwrap();
        assert!(ensure_at(&root, "RFiles", BUNDLED_PACKS[0].pack, BUNDLED_PACKS[0].license).unwrap());
        assert_eq!(fs::read(target.join("icons.rpack")).unwrap(), BUNDLED_PACKS[0].pack);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn installs_every_bundled_pack() {
        let root = temp_root("all");
        for entry in BUNDLED_PACKS {
            assert!(ensure_at(&root, entry.name, entry.pack, entry.license).unwrap());
            let target = root.join(entry.name);
            assert_eq!(fs::read(target.join("icons.rpack")).unwrap(), entry.pack);
            assert!(!ensure_at(&root, entry.name, entry.pack, entry.license).unwrap());
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn refuses_to_delete_unexpected_files_in_pack_dir() {
        let root = temp_root("unexpected");
        let target = root.join("RFiles");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("notes.txt"), b"user data").unwrap();
        assert!(ensure_at(&root, "RFiles", BUNDLED_PACKS[0].pack, BUNDLED_PACKS[0].license).is_err());
        assert!(target.join("notes.txt").is_file());
        let _ = fs::remove_dir_all(root);
    }
}
