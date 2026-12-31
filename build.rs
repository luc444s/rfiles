use std::{collections::HashSet, env, fmt::Write, fs, path::PathBuf, process::Command};

const ROLES: &[&str] = &[
    "top",
    "side",
    "list",
    "status",
    "border",
    "text",
    "muted",
    "faint",
    "accent",
    "select",
    "field",
    "folder",
    "folder_tab",
    "paper",
    "paper_edge",
    "close_bg",
    "close_ink",
    "surface",
    "header",
    "cursor",
    "error",
    "on_accent",
];

fn compile_themes(out: &std::path::Path) {
    println!("cargo:rerun-if-changed=themes");
    let mut paths: Vec<_> = fs::read_dir("themes")
        .expect("themes directory is required")
        .map(|entry| entry.expect("invalid themes directory").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    let mut names: HashSet<String> = ["Porcelain", "Dark", "Catppuccin", "Nord"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut code = String::from("const CUSTOM_THEMES: &[(&str, Palette)] = &[\n");
    for path in paths {
        println!("cargo:rerun-if-changed={}", path.display());
        let data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap())
            .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        let obj = data
            .as_object()
            .unwrap_or_else(|| panic!("{}: expected object", path.display()));
        assert!(
            obj.keys().all(|key| key == "name" || key == "colors"),
            "{}: unknown top-level key",
            path.display()
        );
        let name = obj
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| panic!("{}: missing name", path.display()));
        assert!(
            !name.trim().is_empty() && name.len() <= 32 && !name.chars().any(char::is_control),
            "{}: name must be 1–32 characters without control characters",
            path.display()
        );
        assert!(
            names.insert(name.to_owned()),
            "{}: duplicate theme name {name}",
            path.display()
        );
        let colors = obj
            .get("colors")
            .and_then(|v| v.as_object())
            .unwrap_or_else(|| panic!("{}: missing colors object", path.display()));
        assert_eq!(
            colors.len(),
            ROLES.len(),
            "{}: expected exactly {} colors",
            path.display(),
            ROLES.len()
        );
        writeln!(code, "    ({name:?}, Palette {{").unwrap();
        for role in ROLES {
            let hex = colors
                .get(*role)
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| panic!("{}: missing color {role}", path.display()));
            assert!(
                hex.len() == 7
                    && hex.starts_with('#')
                    && hex[1..].bytes().all(|b| b.is_ascii_hexdigit()),
                "{}: {role} must be #RRGGBB",
                path.display()
            );
            let value = u32::from_str_radix(&hex[1..], 16).unwrap();
            writeln!(
                code,
                "        {role}: rgb({}, {}, {}),",
                value >> 16,
                (value >> 8) & 255,
                value & 255
            )
            .unwrap();
        }
        assert!(
            colors.keys().all(|key| ROLES.contains(&key.as_str())),
            "{}: unknown color role",
            path.display()
        );
        code.push_str("    }),\n");
    }
    code.push_str("];\n");
    fs::write(out.join("rfiles_themes.rs"), code).unwrap();
}

fn compile_font(out: &std::path::Path, name: &str, source: &str) {
    println!("cargo:rerun-if-changed={source}");
    let options = rgui_fontc::Options {
        // Logical 12/13/14/16 at integer output scales 1 and 2.
        sizes: vec![12, 13, 14, 16, 24, 26, 28, 32],
        chars: rgui_fontc::charset("latin").unwrap(),
        alpha: 4,
        replacement: '?',
        kerning: false,
    };
    let bytes = rgui_fontc::compile(&fs::read(source).unwrap(), &options).unwrap();
    fs::write(out.join(format!("rfiles-{name}.rfont")), bytes).unwrap();
}

fn build_commit() -> String {
    if let Ok(head) = fs::read_to_string(".git/HEAD") {
        println!("cargo:rerun-if-changed=.git/HEAD");
        if let Some(reference) = head.trim().strip_prefix("ref: ") {
            let path = format!(".git/{reference}");
            if std::path::Path::new(&path).exists() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|hash| hash.trim().to_string())
        .filter(|hash| !hash.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

fn pack_fingerprint(name: &str) -> u64 {
    let path = format!("themes/{name}.rpack");
    println!("cargo:rerun-if-changed={path}");
    let bytes = fs::read(&path).unwrap_or_else(|err| panic!("{path}: {err}"));
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rustc-env=RFILES_BUILD_COMMIT={}", build_commit());
    for (name, var) in [
        ("rfiles", "RFILES_FINGERPRINT_RFILES"),
        ("bootstrap", "RFILES_FINGERPRINT_BOOTSTRAP"),
        ("geometrized", "RFILES_FINGERPRINT_GEOMETRIZED"),
    ] {
        println!("cargo:rustc-env={var}={}", pack_fingerprint(name));
    }
    compile_themes(&out);
    compile_font(&out, "quicksand", "assets/Quicksand-Regular.ttf");
    compile_font(&out, "inter", "assets/fonts/Inter-Regular.otf");
    compile_font(&out, "inter-light", "assets/fonts/Inter-Light.otf");
    compile_font(&out, "dejavu-sans", "assets/fonts/DejaVuSans.ttf");
    compile_font(&out, "dejavu-serif", "assets/fonts/DejaVuSerif.ttf");
    compile_font(&out, "dejavu-mono", "assets/fonts/DejaVuSansMono.ttf");
}
