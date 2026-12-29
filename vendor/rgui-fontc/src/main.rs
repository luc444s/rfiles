use rgui_fontc::{add_range, charset, compile, Options};
use std::{collections::BTreeSet, env, error::Error, fs};
fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let input = args.next().ok_or("usage: rgui-fontc FONT.ttf --sizes 12,14 --charset latin --alpha 4 --output FONT.rfont [--range HEX-HEX] [--chars TEXT] [--replacement CHAR] [--kerning]")?;
    let mut o = Options::default();
    let mut custom = BTreeSet::new();
    let mut output = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--sizes" => {
                o.sizes = args
                    .next()
                    .ok_or("missing sizes")?
                    .split(',')
                    .map(str::parse)
                    .collect::<Result<Vec<_>, _>>()?
            }
            "--charset" => o.chars = charset(&args.next().ok_or("missing charset")?)?,
            "--alpha" => o.alpha = args.next().ok_or("missing alpha")?.parse()?,
            "--output" => output = Some(args.next().ok_or("missing output")?),
            "--chars" => custom.extend(args.next().ok_or("missing characters")?.chars()),
            "--range" => {
                let value = args.next().ok_or("missing range")?;
                let (a, b) = value.split_once('-').ok_or("range must be HEX-HEX")?;
                add_range(
                    &mut custom,
                    u32::from_str_radix(a, 16)?,
                    u32::from_str_radix(b, 16)?,
                )?;
            }
            "--replacement" => {
                let v = args.next().ok_or("missing replacement")?;
                let mut chars = v.chars();
                o.replacement = chars.next().ok_or("empty replacement")?;
                if chars.next().is_some() {
                    return Err("replacement must be one scalar".into());
                }
            }
            "--kerning" => o.kerning = true,
            _ => return Err(format!("unknown argument: {flag}").into()),
        }
    }
    o.chars.extend(custom);
    let output = output.ok_or("missing --output")?;
    fs::write(output, compile(&fs::read(input)?, &o)?)?;
    Ok(())
}
