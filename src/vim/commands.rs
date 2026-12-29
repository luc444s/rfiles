//! Shell-free ex command splitting. The remainder is a single path argument.
pub(crate) fn parse(input: &str) -> (&str, &str) {
    let text = input.trim();
    let split = text.find(char::is_whitespace).unwrap_or(text.len());
    let verb = &text[..split];
    let argument = text[split..].trim();
    let argument = if argument.len() >= 2
        && ((argument.starts_with('"') && argument.ends_with('"'))
            || (argument.starts_with('\'') && argument.ends_with('\'')))
    {
        &argument[1..argument.len() - 1]
    } else {
        argument
    };
    (verb, argument)
}

#[cfg(test)]
mod tests {
    use super::parse;
    #[test]
    fn unicode_and_spaces() {
        assert_eq!(parse("cd \"Fotos de año\""), ("cd", "Fotos de año"));
        assert_eq!(
            parse(" tabnew /ruta con espacios "),
            ("tabnew", "/ruta con espacios")
        );
        assert_eq!(parse("pwd"), ("pwd", ""));
        assert_eq!(parse("icons use Papirus"), ("icons", "use Papirus"));
        assert_eq!(parse("icons info \"My Pack\""), ("icons", "info \"My Pack\""));
    }
}
