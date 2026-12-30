use super::*;

pub(super) struct Decoder<'a> {
    pub(super) data: &'a [u8],
    pub(super) pos: usize,
}

impl<'a> Decoder<'a> {
    pub(super) fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    pub(super) fn align(&mut self, align: usize) -> Result<(), String> {
        let next = (self.pos + align - 1) & !(align - 1);
        if next > self.data.len() {
            return Err("truncated D-Bus alignment padding".into());
        }
        self.pos = next;
        Ok(())
    }
    pub(super) fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(len).ok_or("D-Bus length overflow")?;
        if end > self.data.len() {
            return Err("truncated D-Bus value".into());
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
    pub(super) fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    pub(super) fn u32(&mut self) -> Result<u32, String> {
        self.align(4)?;
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
    pub(super) fn boolean(&mut self) -> Result<bool, String> {
        Ok(self.u32()? != 0)
    }
    pub(super) fn string(&mut self) -> Result<String, String> {
        self.align(4)?;
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        let nul = self.u8()?;
        if nul != 0 || bytes.contains(&0) {
            return Err("invalid D-Bus string".into());
        }
        String::from_utf8(bytes.to_vec()).map_err(|_| "D-Bus string is not UTF-8".into())
    }
    pub(super) fn signature(&mut self) -> Result<String, String> {
        let len = self.u8()? as usize;
        let bytes = self.take(len)?;
        let nul = self.u8()?;
        if nul != 0 {
            return Err("invalid D-Bus signature".into());
        }
        String::from_utf8(bytes.to_vec()).map_err(|_| "D-Bus signature is not UTF-8".into())
    }
    pub(super) fn skip_value(&mut self, signature: &str) -> Result<(), String> {
        let mut rest = signature;
        self.skip_one(&mut rest)?;
        if !rest.is_empty() {
            return Err("D-Bus value has multiple types".into());
        }
        Ok(())
    }
    pub(super) fn skip_one(&mut self, signature: &mut &str) -> Result<(), String> {
        let ch = signature
            .chars()
            .next()
            .ok_or("unexpected end of D-Bus signature")?;
        *signature = &signature[ch.len_utf8()..];
        match ch {
            'y' => {
                self.take(1)?;
            }
            'n' | 'q' => {
                self.align(2)?;
                self.take(2)?;
            }
            'b' | 'i' | 'u' | 'h' => {
                self.align(4)?;
                self.take(4)?;
            }
            'x' | 't' | 'd' => {
                self.align(8)?;
                self.take(8)?;
            }
            's' | 'o' => {
                self.string()?;
            }
            'g' => {
                self.signature()?;
            }
            'a' => {
                let element = first_complete_type(signature)?;
                let element_align = alignment_of(element);
                let element_len = element.len();
                *signature = &signature[element_len..];
                let len = self.u32()? as usize;
                self.align(element_align)?;
                self.take(len)?;
            }
            '(' | '{' => {
                let close = if ch == '(' { ')' } else { '}' };
                self.align(8)?;
                if ch == '{' {
                    // Dict entries contain exactly key + value.
                }
                while !signature.starts_with(close) {
                    self.skip_one(signature)?;
                }
                *signature = &signature[close.len_utf8()..];
            }
            'v' => {
                let inner = self.signature()?;
                self.skip_value(&inner)?;
            }
            other => return Err(format!("unsupported D-Bus type '{other}'")),
        }
        Ok(())
    }
    pub(super) fn read_options(&mut self) -> Result<OpenOptions, String> {
        self.align(4)?;
        let byte_len = self.u32()? as usize;
        self.align(8)?;
        let end = self
            .pos
            .checked_add(byte_len)
            .ok_or("D-Bus options length overflow")?;
        if end > self.data.len() {
            return Err("truncated D-Bus options".into());
        }
        let mut options = OpenOptions::default();
        while self.pos < end {
            self.align(8)?;
            if self.pos >= end {
                break;
            }
            let key = self.string()?;
            let signature = self.signature()?;
            match (key.as_str(), signature.as_str()) {
                ("multiple", "b") => options.multiple = self.boolean()?,
                ("directory", "b") => options.directory = self.boolean()?,
                ("accept_label", "s") => options.accept_label = Some(self.string()?),
                ("current_folder", "ay") => {
                    let len = self.u32()? as usize;
                    let mut bytes = self.take(len)?.to_vec();
                    while bytes.last() == Some(&0) {
                        bytes.pop();
                    }
                    if !bytes.is_empty() {
                        options.current_folder =
                            Some(PathBuf::from(OsString::from_vec(bytes)));
                    }
                }
                ("current_file", "ay") => {
                    let len = self.u32()? as usize;
                    let mut bytes = self.take(len)?.to_vec();
                    while bytes.last() == Some(&0) {
                        bytes.pop();
                    }
                    if !bytes.is_empty() {
                        let path = PathBuf::from(OsString::from_vec(bytes));
                        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                            if options.current_name.is_none() {
                                options.current_name = Some(name.to_string());
                            }
                        }
                        if options.current_folder.is_none() {
                            options.current_folder = path.parent().map(PathBuf::from);
                        }
                    }
                }
                ("current_name", "s") => options.current_name = Some(self.string()?),
                _ => self.skip_value(&signature)?,
            }
        }
        self.pos = end;
        Ok(options)
    }
}

pub(super) fn first_complete_type(signature: &str) -> Result<&str, String> {
    let bytes = signature.as_bytes();
    if bytes.is_empty() {
        return Err("missing D-Bus type".into());
    }
    match bytes[0] as char {
        'a' => {
            let rest = first_complete_type(&signature[1..])?;
            Ok(&signature[..1 + rest.len()])
        }
        '(' | '{' => {
            let close = if bytes[0] == b'(' { b')' } else { b'}' };
            let mut depth = 0usize;
            let mut index = 0usize;
            for (i, &byte) in bytes.iter().enumerate() {
                if byte == bytes[0] {
                    depth += 1;
                } else if byte == close {
                    depth -= 1;
                    if depth == 0 {
                        index = i + 1;
                        break;
                    }
                }
            }
            if index == 0 {
                return Err("unterminated D-Bus container type".into());
            }
            Ok(&signature[..index])
        }
        _ => Ok(&signature[..1]),
    }
}

pub(super) fn alignment_of(signature: &str) -> usize {
    match signature.as_bytes().first().copied().unwrap_or(b'y') as char {
        'y' | 'g' | 'v' => 1,
        'n' | 'q' => 2,
        'b' | 'i' | 'u' | 'h' | 's' | 'o' | 'a' => 4,
        'x' | 't' | 'd' | '(' | '{' => 8,
        _ => 1,
    }
}

pub(super) fn parse_header_fields(data: &[u8]) -> Result<HeaderFields, String> {
    let mut decoder = Decoder::new(data);
    let mut fields = HeaderFields::default();
    while decoder.pos < data.len() {
        decoder.align(8)?;
        if decoder.pos >= data.len() {
            break;
        }
        let code = decoder.u8()?;
        let signature = decoder.signature()?;
        match code {
            FIELD_SIGNATURE => {
                if signature != "g" {
                    return Err("invalid D-Bus signature header field".into());
                }
                fields.signature = Some(decoder.signature()?);
            }
            FIELD_PATH | FIELD_INTERFACE | FIELD_MEMBER | FIELD_DESTINATION_FIELD
            | FIELD_SENDER => {
                if signature != "s" && signature != "o" {
                    return Err("invalid D-Bus string header field".into());
                }
                let value = decoder.string()?;
                match code {
                    FIELD_PATH => fields.path = Some(value),
                    FIELD_INTERFACE => fields.interface = Some(value),
                    FIELD_MEMBER => fields.member = Some(value),
                    FIELD_SENDER => fields.sender = Some(value),
                    _ => {}
                }
            }
            FIELD_REPLY_SERIAL => {
                let value = decoder.u32()?;
                fields.reply_serial = Some(value);
            }
            _ => decoder.skip_value(&signature)?,
        }
    }
    Ok(fields)
}

// FIELD_DESTINATION shares identity with no struct field we consume.
const FIELD_DESTINATION_FIELD: u8 = FIELD_DESTINATION;
pub(super) fn parse_open_file(signature: &str, body: &[u8]) -> Result<OpenRequest, String> {
    let mut decoder = Decoder::new(body);
    let mut sig = signature;
    if !sig.starts_with('o') {
        return Err(format!("unexpected OpenFile signature: {signature}"));
    }
    sig = &sig[1..];
    let _handle = decoder.string()?;
    let mut strings = Vec::new();
    while let Some(rest) = sig.strip_prefix('s') {
        sig = rest;
        strings.push(decoder.string()?);
    }
    if sig != "a{sv}" {
        return Err(format!("unexpected OpenFile signature: {signature}"));
    }
    let title = strings.last().cloned().unwrap_or_default();
    let options = decoder.read_options()?;
    Ok(OpenRequest { title, options })
}
