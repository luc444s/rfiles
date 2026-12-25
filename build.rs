use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/Quicksand-Regular.ttf");
    let options = rgui_fontc::Options {
        // Logical 12/14/16 at integer output scales 1 and 2.
        sizes: vec![12, 14, 16, 24, 28, 32],
        chars: rgui_fontc::charset("latin").unwrap(),
        alpha: 4,
        replacement: '?',
        kerning: false,
    };
    let bytes =
        rgui_fontc::compile(&fs::read("assets/Quicksand-Regular.ttf").unwrap(), &options).unwrap();
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("rfiles.rfont"),
        bytes,
    )
    .unwrap();
}
