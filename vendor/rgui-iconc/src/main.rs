fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::{env, fs, path::Path};
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("compile") => {
            let directory = args
                .next()
                .ok_or("usage: rgui-iconc compile DIR -o OUT.rpack")?;
            if args.next().as_deref() != Some("-o") {
                return Err("usage: rgui-iconc compile DIR -o OUT.rpack".into());
            }
            let output = args.next().ok_or("missing output path")?;
            if args.next().is_some() {
                return Err("unexpected argument".into());
            }
            let mut files = Vec::new();
            for entry in fs::read_dir(&directory)? {
                let entry = entry?;
                if entry.file_type()?.is_symlink() {
                    return Err("symlink SVG sources are not accepted".into());
                }
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "svg") {
                    if !entry.file_type()?.is_file() || entry.metadata()?.len() > 256 * 1024 {
                        return Err(format!("invalid SVG source: {}", path.display()).into());
                    }
                    files.push(path);
                }
            }
            files.sort();
            if files.is_empty() || files.len() > rgui_icons::MAX_ICONS {
                return Err("invalid number of SVG sources".into());
            }
            let mut sources = Vec::with_capacity(files.len());
            for path in &files {
                let name = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .ok_or("invalid icon name")?;
                sources.push((name, fs::read_to_string(path)?));
            }
            let refs: Vec<_> = sources
                .iter()
                .map(|(name, svg)| (*name, svg.as_str()))
                .collect();
            let bytes = rgui_iconc::compile_pack(&refs)?;
            fs::write(Path::new(&output), bytes)?;
            eprintln!("RPACK geometry written; format is provisional and lacks licenses/metadata");
            Ok(())
        }
        Some("compile-theme") => {
            let directory = args
                .next()
                .ok_or("usage: rgui-iconc compile-theme DIR --size N --scale N -o OUT.rpack")?;
            if args.next().as_deref() != Some("--size") {
                return Err("missing --size".into());
            }
            let size: u32 = args.next().ok_or("missing size")?.parse()?;
            if args.next().as_deref() != Some("--scale") {
                return Err("missing --scale".into());
            }
            let scale: u32 = args.next().ok_or("missing scale")?.parse()?;
            if args.next().as_deref() != Some("-o") {
                return Err("missing -o".into());
            }
            let output = args.next().ok_or("missing output")?;
            if args.next().is_some() {
                return Err("unexpected argument".into());
            }
            let bytes = rgui_iconc::freedesktop::compile_theme(Path::new(&directory), size, scale)?;
            fs::write(output, bytes)?;
            eprintln!(
                "Selected FreeDesktop SVG geometry compiled; metadata/variants are not embedded"
            );
            Ok(())
        }
        Some("import") => {
            let source = args.next().ok_or(
                "usage: rgui-iconc import DIR --license FILE [--theme NAME] [--size N] [--scale N]",
            )?;
            let (mut theme, mut license, mut size, mut scale) = (None, None, 48u32, 1u32);
            while let Some(option) = args.next() {
                match option.as_str() {
                    "--theme" => theme = Some(args.next().ok_or("missing theme name")?),
                    "--license" => license = Some(args.next().ok_or("missing license file")?),
                    "--size" => size = args.next().ok_or("missing size")?.parse()?,
                    "--scale" => scale = args.next().ok_or("missing scale")?.parse()?,
                    _ => return Err(format!("unknown import option: {option}").into()),
                }
            }
            let license = license.ok_or("import requires --license FILE")?;
            let path = rgui_iconc::importer::import_directory(
                Path::new(&source),
                theme.as_deref(),
                Path::new(&license),
                size,
                scale,
                &rgui_iconc::install::default_pack_dir()?,
            )?;
            println!("{}", path.display());
            Ok(())
        }
        Some("verify") => {
            let path = args.next().ok_or("usage: rgui-iconc verify FILE.rpack")?;
            if args.next().is_some() {
                return Err("unexpected argument".into());
            }
            let pack = rgui_icons::IconPack::open(path)?;
            println!("valid provisional RPACK: {} icons", pack.len());
            Ok(())
        }
        Some("detect") => {
            if args.next().is_some() {
                return Err("usage: rgui-iconc detect".into());
            }
            for theme in
                rgui_iconc::freedesktop::detect_in(&rgui_iconc::freedesktop::system_icon_roots())
            {
                println!("{}\t{}", theme.name, theme.path.display());
            }
            Ok(())
        }
        Some("install") => {
            let pack = args
                .next()
                .ok_or("usage: rgui-iconc install FILE.rpack --name NAME --license FILE")?;
            if args.next().as_deref() != Some("--name") {
                return Err("missing --name".into());
            }
            let name = args.next().ok_or("missing pack name")?;
            if args.next().as_deref() != Some("--license") {
                return Err("missing --license".into());
            }
            let license = args.next().ok_or("missing license file")?;
            if args.next().is_some() {
                return Err("unexpected argument".into());
            }
            let root = rgui_iconc::install::default_pack_dir()?;
            let path = rgui_iconc::install::install_at(
                &root,
                &name,
                Path::new(&pack),
                Path::new(&license),
            )?;
            println!("{}", path.display());
            Ok(())
        }
        Some("list") => {
            if args.next().is_some() {
                return Err("usage: rgui-iconc list".into());
            }
            for path in
                rgui_iconc::install::installed_at(&rgui_iconc::install::default_pack_dir()?)?
            {
                println!("{}", path.display());
            }
            Ok(())
        }
        Some("remove") => {
            let name = args.next().ok_or("usage: rgui-iconc remove NAME")?;
            if args.next().is_some() {
                return Err("unexpected argument".into());
            }
            rgui_iconc::install::remove_at(&rgui_iconc::install::default_pack_dir()?, &name)?;
            Ok(())
        }
        Some("inspect") => {
            let name = args.next().ok_or("usage: rgui-iconc inspect NAME")?;
            if args.next().is_some() {
                return Err("unexpected argument".into());
            }
            let path =
                rgui_iconc::install::installed_at(&rgui_iconc::install::default_pack_dir()?)?
                    .into_iter()
                    .find(|path| path.file_name().is_some_and(|part| part == name.as_str()))
                    .ok_or("pack not installed")?;
            let pack = rgui_icons::IconPack::open(path.join("icons.rpack"))?;
            println!("{}\t{} icons\t{} bytes", name, pack.len(), pack.bytes_len());
            Ok(())
        }
        _ => rgui_iconc::compile_directory(),
    }
}
