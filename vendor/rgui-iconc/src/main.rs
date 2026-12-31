fn parse_hex_color(value: &str) -> Result<rgui_core::Color, Box<dyn std::error::Error>> {
    let hex = value.strip_prefix('#').ok_or("color must be #rrggbb")?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("color must be #rrggbb".into());
    }
    let rgb = u32::from_str_radix(hex, 16)?;
    Ok(rgui_core::Color::rgb(
        (rgb >> 16) as u8,
        (rgb >> 8) as u8,
        rgb as u8,
    ))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::{env, fs, path::Path};
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("geometrize") => {
            let input = args.next().ok_or("usage: rgui-iconc geometrize INPUT -o OUTPUT [--threshold N] [--quantize N] [--max-nodes N] [--flat-colors] [--tint #rrggbb]")?;
            let mut output = None;
            let mut options = rgui_iconc::GeometrizeOptions::default();
            while let Some(option) = args.next() {
                match option.as_str() {
                    "-o" => output = Some(args.next().ok_or("missing output")?),
                    "--threshold" => options.threshold = args.next().ok_or("missing threshold")?.parse()?,
                    "--quantize" => options.quantize = args.next().ok_or("missing quantize")?.parse()?,
                    "--max-nodes" => options.max_nodes = args.next().ok_or("missing max-nodes")?.parse()?,
                    "--flat-colors" => options.flat_colors = true,
                    "--tint" => options.tint = Some(parse_hex_color(&args.next().ok_or("missing tint color")?)?),
                    _ => return Err(format!("unknown geometrize option: {option}").into()),
                }
            }
            let output = output.ok_or("missing -o OUTPUT")?;
            let input = Path::new(&input);
            let output = Path::new(&output);
            if input.is_dir() {
                fs::create_dir_all(output)?;
                for entry in fs::read_dir(input)? {
                    let entry = entry?;
                    if entry.path().extension().is_some_and(|ext| ext == "svg") {
                        if !entry.file_type()?.is_file() || entry.metadata()?.len() > 256 * 1024 {
                            return Err("invalid SVG source".into());
                        }
                        let svg = rgui_iconc::geometrize_svg(&fs::read_to_string(entry.path())?, options)?;
                        fs::write(output.join(entry.file_name()), svg)?;
                    }
                }
            } else {
                let svg = rgui_iconc::geometrize_svg(&fs::read_to_string(input)?, options)?;
                fs::write(output, svg)?;
            }
            Ok(())
        }
        Some("compile") => {
            let directory = args.next().ok_or(
                "usage: rgui-iconc compile DIR --license FILE [--license-id ID] [--title NAME] [--size N] [--scale N] [--current-color #rrggbb] [--tint] -o OUT.rpack",
            )?;
            let (mut output, mut license, mut license_id, mut title) = (None, None, None, None);
            let (mut size, mut scale) = (48u16, 1u16);
            let mut current_color = rgui_core::Color::rgb(0, 0, 0);
            let mut tint = false;
            while let Some(option) = args.next() {
                match option.as_str() {
                    "-o" => output = Some(args.next().ok_or("missing output")?),
                    "--license" => license = Some(args.next().ok_or("missing license file")?),
                    "--license-id" => license_id = Some(args.next().ok_or("missing license id")?),
                    "--title" => title = Some(args.next().ok_or("missing title")?),
                    "--size" => size = args.next().ok_or("missing size")?.parse()?,
                    "--scale" => scale = args.next().ok_or("missing scale")?.parse()?,
                    "--current-color" => {
                        current_color =
                            parse_hex_color(&args.next().ok_or("missing current color")?)?;
                    }
                    "--tint" => tint = true,
                    _ => return Err(format!("unknown compile option: {option}").into()),
                }
            }
            let output = output.ok_or("missing -o OUT.rpack")?;
            let license = license.ok_or("compile requires --license FILE")?;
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
            sources.sort_by(|left, right| left.0.cmp(right.0));
            let refs: Vec<_> = sources
                .iter()
                .map(|(name, svg)| (*name, svg.as_str()))
                .collect();
            let title = title.unwrap_or_else(|| {
                Path::new(&directory)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Icon pack")
                    .to_owned()
            });
            let license_id = license_id.unwrap_or_else(|| {
                Path::new(&license)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Provided license")
                    .to_owned()
            });
            let mut metadata = rgui_iconc::PackMetadata::new(title, license_id)
                .license_text(rgui_iconc::install::read_license_text(Path::new(&license))?);
            metadata.size = size;
            metadata.scale = scale;
            metadata.tint = tint;
            let bytes = rgui_iconc::compile_pack_with_color(&refs, &[], &metadata, current_color)?;
            fs::write(Path::new(&output), bytes)?;
            eprintln!("RPACK v2 (beta) written with embedded viewBox, size and license");
            Ok(())
        }
        Some("compile-theme") => {
            let directory = args.next().ok_or(
                "usage: rgui-iconc compile-theme DIR --size N --scale N --license FILE [--license-id ID] -o OUT.rpack",
            )?;
            let (mut output, mut license, mut license_id) = (None, None, None);
            let (mut size, mut scale) = (None, None);
            while let Some(option) = args.next() {
                match option.as_str() {
                    "--size" => size = Some(args.next().ok_or("missing size")?.parse::<u32>()?),
                    "--scale" => scale = Some(args.next().ok_or("missing scale")?.parse::<u32>()?),
                    "--license" => license = Some(args.next().ok_or("missing license file")?),
                    "--license-id" => license_id = Some(args.next().ok_or("missing license id")?),
                    "-o" => output = Some(args.next().ok_or("missing output")?),
                    _ => return Err(format!("unknown compile-theme option: {option}").into()),
                }
            }
            let size = size.ok_or("missing --size")?;
            let scale = scale.ok_or("missing --scale")?;
            let output = output.ok_or("missing -o")?;
            let license = license.ok_or("compile-theme requires --license FILE")?;
            let license_id = license_id.unwrap_or_else(|| {
                Path::new(&license)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Provided license")
                    .to_owned()
            });
            let text = rgui_iconc::install::read_license_text(Path::new(&license))?;
            let bytes = rgui_iconc::freedesktop::compile_theme(
                Path::new(&directory),
                size,
                scale,
                &license_id,
                &text,
            )?;
            fs::write(output, bytes)?;
            eprintln!("Selected FreeDesktop geometry compiled into RPACK v2 (beta)");
            Ok(())
        }
        Some("import") => {
            let source = args.next().ok_or(
                "usage: rgui-iconc import PATH --license FILE [--license-id ID] [--theme NAME] [--size N] [--scale N]",
            )?;
            let (mut theme, mut license, mut license_id) = (None, None, None);
            let (mut size, mut scale) = (48u32, 1u32);
            while let Some(option) = args.next() {
                match option.as_str() {
                    "--theme" => theme = Some(args.next().ok_or("missing theme name")?),
                    "--license" => license = Some(args.next().ok_or("missing license file")?),
                    "--license-id" => license_id = Some(args.next().ok_or("missing license id")?),
                    "--size" => size = args.next().ok_or("missing size")?.parse()?,
                    "--scale" => scale = args.next().ok_or("missing scale")?.parse()?,
                    _ => return Err(format!("unknown import option: {option}").into()),
                }
            }
            let license = license.ok_or("import requires --license FILE")?;
            let path = rgui_iconc::importer::import_path(
                Path::new(&source),
                theme.as_deref(),
                Path::new(&license),
                license_id.as_deref(),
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
            println!(
                "valid RPACK v2 (beta): {} icons, {} aliases, title {:?}, license {:?}, embedded text {}",
                pack.len(),
                pack.alias_count(),
                pack.title(),
                pack.license(),
                pack.license_text().is_some()
            );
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
            println!(
                "{}\t{}\ticons\t{}\tbytes\t{}",
                name,
                pack.len(),
                pack.bytes_len(),
                pack.license()
            );
            Ok(())
        }
        _ => rgui_iconc::compile_directory(),
    }
}
