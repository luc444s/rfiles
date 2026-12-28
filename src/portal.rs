//! Minimal `org.freedesktop.impl.portal.FileChooser` backend for
//! xdg-desktop-portal. It speaks the small D-Bus subset needed by the portal
//! service over the session bus, then launches `rfiles --picker` for each
//! OpenFile request. No asynchronous runtime is required.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.rfiles";
const OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE_FILE_CHOOSER: &str = "org.freedesktop.impl.portal.FileChooser";
const INTERFACE_REQUEST: &str = "org.freedesktop.impl.portal.Request";
const INTERFACE_PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const INTERFACE_PEER: &str = "org.freedesktop.DBus.Peer";
const INTERFACE_INTROSPECTABLE: &str = "org.freedesktop.DBus.Introspectable";

const MSG_METHOD_CALL: u8 = 1;
const MSG_METHOD_RETURN: u8 = 2;
const MSG_ERROR: u8 = 3;

const FIELD_PATH: u8 = 1;
const FIELD_INTERFACE: u8 = 2;
const FIELD_MEMBER: u8 = 3;
const FIELD_ERROR_NAME: u8 = 4;
const FIELD_REPLY_SERIAL: u8 = 5;
const FIELD_DESTINATION: u8 = 6;
const FIELD_SENDER: u8 = 7;
const FIELD_SIGNATURE: u8 = 8;

const RESPONSE_SUCCESS: u32 = 0;
const RESPONSE_CANCELLED: u32 = 1;
const RESPONSE_OTHER: u32 = 2;

static PICKER_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Default, Clone, Debug)]
struct HeaderFields {
    path: Option<String>,
    interface: Option<String>,
    member: Option<String>,
    sender: Option<String>,
    signature: Option<String>,
    reply_serial: Option<u32>,
}

#[derive(Clone, Debug)]
struct Message {
    msg_type: u8,
    serial: u32,
    fields: HeaderFields,
    body: Vec<u8>,
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct OpenOptions {
    multiple: bool,
    directory: bool,
    accept_label: Option<String>,
    current_folder: Option<PathBuf>,
    current_name: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct OpenRequest {
    title: String,
    options: OpenOptions,
}

fn align_vec(buf: &mut Vec<u8>, align: usize) {
    while buf.len() % align != 0 {
        buf.push(0);
    }
}

fn write_signature(buf: &mut Vec<u8>, signature: &str) {
    buf.push(signature.len() as u8);
    buf.extend_from_slice(signature.as_bytes());
    buf.push(0);
}

fn write_string_raw(buf: &mut Vec<u8>, value: &str) {
    align_vec(buf, 4);
    buf.extend_from_slice(&(value.len() as u32).to_le_bytes());
    buf.extend_from_slice(value.as_bytes());
    buf.push(0);
}

fn header_field_string(buf: &mut Vec<u8>, code: u8, signature: &str, value: &str) {
    align_vec(buf, 8);
    buf.push(code);
    write_signature(buf, signature);
    write_string_raw(buf, value);
}

fn header_field_u32(buf: &mut Vec<u8>, code: u8, signature: &str, value: u32) {
    align_vec(buf, 8);
    buf.push(code);
    write_signature(buf, signature);
    align_vec(buf, 4);
    buf.extend_from_slice(&value.to_le_bytes());
}

fn header_field_signature(buf: &mut Vec<u8>, code: u8, value: &str) {
    align_vec(buf, 8);
    buf.push(code);
    write_signature(buf, "g");
    write_signature(buf, value);
}

fn finish_message(mut buf: Vec<u8>, msg_type: u8, serial: u32, body: &[u8]) -> Vec<u8> {
    let fields_len = (buf.len() - 16) as u32;
    buf[12..16].copy_from_slice(&fields_len.to_le_bytes());
    align_vec(&mut buf, 8);
    buf.extend_from_slice(body);
    buf[0] = b'l';
    buf[1] = msg_type;
    buf[2] = 0;
    buf[3] = 1;
    buf[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
    buf[8..12].copy_from_slice(&serial.to_le_bytes());
    buf
}

fn build_method_call(
    serial: u32,
    path: &str,
    interface: &str,
    member: &str,
    destination: &str,
    signature: Option<&str>,
    body: &[u8],
) -> Vec<u8> {
    let mut buf = vec![0u8; 16];
    header_field_string(&mut buf, FIELD_PATH, "o", path);
    header_field_string(&mut buf, FIELD_INTERFACE, "s", interface);
    header_field_string(&mut buf, FIELD_MEMBER, "s", member);
    header_field_string(&mut buf, FIELD_DESTINATION, "s", destination);
    if let Some(signature) = signature.filter(|s| !s.is_empty()) {
        header_field_signature(&mut buf, FIELD_SIGNATURE, signature);
    }
    finish_message(buf, MSG_METHOD_CALL, serial, body)
}

fn build_method_return(
    serial: u32,
    reply_serial: u32,
    destination: Option<&str>,
    signature: Option<&str>,
    body: &[u8],
) -> Vec<u8> {
    let mut buf = vec![0u8; 16];
    if let Some(destination) = destination {
        header_field_string(&mut buf, FIELD_DESTINATION, "s", destination);
    }
    header_field_u32(&mut buf, FIELD_REPLY_SERIAL, "u", reply_serial);
    if let Some(signature) = signature.filter(|s| !s.is_empty()) {
        header_field_signature(&mut buf, FIELD_SIGNATURE, signature);
    }
    finish_message(buf, MSG_METHOD_RETURN, serial, body)
}

fn build_error(
    serial: u32,
    reply_serial: u32,
    destination: Option<&str>,
    error_name: &str,
    message: &str,
) -> Vec<u8> {
    let mut buf = vec![0u8; 16];
    if let Some(destination) = destination {
        header_field_string(&mut buf, FIELD_DESTINATION, "s", destination);
    }
    header_field_u32(&mut buf, FIELD_REPLY_SERIAL, "u", reply_serial);
    header_field_string(&mut buf, FIELD_ERROR_NAME, "s", error_name);
    header_field_signature(&mut buf, FIELD_SIGNATURE, "s");
    let mut body = Vec::new();
    write_string_raw(&mut body, message);
    finish_message(buf, MSG_ERROR, serial, &body)
}

struct Encoder {
    buf: Vec<u8>,
}

impl Encoder {
    fn new() -> Self {
        Self { buf: Vec::new() }
    }
    fn align(&mut self, align: usize) {
        align_vec(&mut self.buf, align);
    }
    fn u32(&mut self, value: u32) {
        self.align(4);
        self.buf.extend_from_slice(&value.to_le_bytes());
    }
    fn string(&mut self, value: &str) {
        write_string_raw(&mut self.buf, value);
    }
    fn signature(&mut self, value: &str) {
        write_signature(&mut self.buf, value);
    }
    fn string_array(&mut self, values: &[String]) {
        self.align(4);
        let length_pos = self.buf.len();
        self.buf.extend_from_slice(&0u32.to_le_bytes());
        let start = self.buf.len();
        for value in values {
            self.string(value);
        }
        let length = (self.buf.len() - start) as u32;
        self.buf[length_pos..length_pos + 4].copy_from_slice(&length.to_le_bytes());
    }
    fn results(&mut self, uris: &[String]) {
        self.align(4);
        let length_pos = self.buf.len();
        self.buf.extend_from_slice(&0u32.to_le_bytes());
        self.align(8);
        let start = self.buf.len();
        if !uris.is_empty() {
            key_value(self, "uris", |enc| {
                enc.signature("as");
                enc.string_array(uris);
            });
        }
        let length = (self.buf.len() - start) as u32;
        self.buf[length_pos..length_pos + 4].copy_from_slice(&length.to_le_bytes());
    }
}

fn key_value<F: FnOnce(&mut Encoder)>(enc: &mut Encoder, key: &str, value: F) {
    enc.align(8);
    enc.string(key);
    value(enc);
}

fn encode_selector_reply(response: u32, uris: &[String]) -> Vec<u8> {
    let mut enc = Encoder::new();
    enc.u32(response);
    enc.results(uris);
    enc.buf
}

struct Decoder<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Decoder<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn align(&mut self, align: usize) -> Result<(), String> {
        let next = (self.pos + align - 1) & !(align - 1);
        if next > self.data.len() {
            return Err("truncated D-Bus alignment padding".into());
        }
        self.pos = next;
        Ok(())
    }
    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(len).ok_or("D-Bus length overflow")?;
        if end > self.data.len() {
            return Err("truncated D-Bus value".into());
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        self.align(4)?;
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
    fn boolean(&mut self) -> Result<bool, String> {
        Ok(self.u32()? != 0)
    }
    fn string(&mut self) -> Result<String, String> {
        self.align(4)?;
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        let nul = self.u8()?;
        if nul != 0 || bytes.contains(&0) {
            return Err("invalid D-Bus string".into());
        }
        String::from_utf8(bytes.to_vec()).map_err(|_| "D-Bus string is not UTF-8".into())
    }
    fn signature(&mut self) -> Result<String, String> {
        let len = self.u8()? as usize;
        let bytes = self.take(len)?;
        let nul = self.u8()?;
        if nul != 0 {
            return Err("invalid D-Bus signature".into());
        }
        String::from_utf8(bytes.to_vec()).map_err(|_| "D-Bus signature is not UTF-8".into())
    }
    fn skip_value(&mut self, signature: &str) -> Result<(), String> {
        let mut rest = signature;
        self.skip_one(&mut rest)?;
        if !rest.is_empty() {
            return Err("D-Bus value has multiple types".into());
        }
        Ok(())
    }
    fn skip_one(&mut self, signature: &mut &str) -> Result<(), String> {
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
    fn read_options(&mut self) -> Result<OpenOptions, String> {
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

fn first_complete_type(signature: &str) -> Result<&str, String> {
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

fn alignment_of(signature: &str) -> usize {
    match signature.as_bytes().first().copied().unwrap_or(b'y') as char {
        'y' | 'g' | 'v' => 1,
        'n' | 'q' => 2,
        'b' | 'i' | 'u' | 'h' | 's' | 'o' | 'a' => 4,
        'x' | 't' | 'd' | '(' | '{' => 8,
        _ => 1,
    }
}

fn parse_header_fields(data: &[u8]) -> Result<HeaderFields, String> {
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

fn read_full(stream: &mut UnixStream, buf: &mut [u8]) -> io::Result<bool> {
    let mut filled = 0usize;
    while filled < buf.len() {
        match stream.read(&mut buf[filled..]) {
            Ok(0) if filled == 0 => return Ok(false),
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "truncated D-Bus message",
                ))
            }
            Ok(n) => filled += n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

fn read_message(stream: &mut UnixStream) -> io::Result<Option<Message>> {
    let mut fixed = [0u8; 16];
    if !read_full(stream, &mut fixed)? {
        return Ok(None);
    }
    if fixed[0] != b'l' {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unsupported big-endian D-Bus message",
        ));
    }
    let msg_type = fixed[1];
    let body_len = u32::from_le_bytes([fixed[4], fixed[5], fixed[6], fixed[7]]) as usize;
    let serial = u32::from_le_bytes([fixed[8], fixed[9], fixed[10], fixed[11]]);
    let fields_len = u32::from_le_bytes([fixed[12], fixed[13], fixed[14], fixed[15]]) as usize;
    let mut fields_data = vec![0u8; fields_len];
    if fields_len > 0 && !read_full(stream, &mut fields_data)? {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated D-Bus header fields",
        ));
    }
    let padding = (8 - ((16 + fields_len) % 8)) % 8;
    if padding > 0 {
        let mut skip = [0u8; 8];
        if !read_full(stream, &mut skip[..padding])? {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated D-Bus header padding",
            ));
        }
    }
    let mut body = vec![0u8; body_len];
    if body_len > 0 && !read_full(stream, &mut body)? {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated D-Bus body",
        ));
    }
    let fields = parse_header_fields(&fields_data)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(Some(Message {
        msg_type,
        serial,
        fields,
        body,
    }))
}

fn parse_open_file(signature: &str, body: &[u8]) -> Result<OpenRequest, String> {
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

fn percent_decode_address(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16)?;
            let low = (bytes[index + 2] as char).to_digit(16)?;
            out.push(((high << 4) | low) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn session_bus_address() -> String {
    std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_else(|_| {
        let uid = unsafe { libc::geteuid() };
        format!("unix:path=/run/user/{uid}/bus")
    })
}

fn connect_session_bus() -> io::Result<UnixStream> {
    let address = session_bus_address();
    let mut last_error = None;
    for entry in address.split(';') {
        let Some(rest) = entry.strip_prefix("unix:") else {
            continue;
        };
        for pair in rest.split(',') {
            if let Some(path) = pair.strip_prefix("path=") {
                let path = percent_decode_address(path).unwrap_or_else(|| path.to_string());
                match UnixStream::connect(&path) {
                    Ok(stream) => return Ok(stream),
                    Err(error) => last_error = Some(error),
                }
            }
        }
    }
    Err(last_error.unwrap_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("no usable unix socket in DBUS_SESSION_BUS_ADDRESS={address}"),
        )
    }))
}

fn read_line(stream: &mut UnixStream) -> io::Result<String> {
    let mut line = Vec::new();
    loop {
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte)?;
        if byte[0] == b'\n' {
            break;
        }
        if byte[0] != b'\r' {
            line.push(byte[0]);
        }
        if line.len() > 4096 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "overlong D-Bus auth line",
            ));
        }
    }
    String::from_utf8(line)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid D-Bus auth line"))
}

fn authenticate(stream: &mut UnixStream) -> io::Result<()> {
    stream.write_all(&[0])?;
    let uid = unsafe { libc::geteuid() }.to_string();
    let uid_hex: String = uid.bytes().map(|byte| format!("{byte:02X}")).collect();
    write!(stream, "AUTH EXTERNAL {uid_hex}\r\n")?;
    loop {
        let line = read_line(stream)?;
        if line.starts_with("OK ") {
            break;
        }
        if line.starts_with("DATA ") || line == "DATA" {
            stream.write_all(b"DATA\r\n")?;
            continue;
        }
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("D-Bus authentication rejected: {line}"),
        ));
    }
    stream.write_all(b"BEGIN\r\n")?;
    stream.flush()
}

struct BusClient {
    stream: UnixStream,
    serial: u32,
}

impl BusClient {
    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1).max(1);
        self.serial
    }
    fn send(&mut self, data: &[u8]) -> io::Result<()> {
        self.stream.write_all(data)
    }
    fn wait_reply(&mut self, reply_serial: u32) -> io::Result<Message> {
        loop {
            let msg = read_message(&mut self.stream)?.ok_or_else(|| {
                io::Error::new(io::ErrorKind::UnexpectedEof, "session bus closed")
            })?;
            if msg.msg_type == MSG_ERROR && msg.fields.reply_serial == Some(reply_serial) {
                return Err(io::Error::new(
                    io::ErrorKind::Other,
                    "D-Bus call returned an error",
                ));
            }
            if msg.msg_type == MSG_METHOD_RETURN && msg.fields.reply_serial == Some(reply_serial)
            {
                return Ok(msg);
            }
        }
    }
    fn call_hello(&mut self) -> io::Result<()> {
        let serial = self.next_serial();
        let msg = build_method_call(
            serial,
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            "org.freedesktop.DBus",
            None,
            &[],
        );
        self.send(&msg)?;
        let _ = self.wait_reply(serial)?;
        Ok(())
    }
    fn request_name(&mut self, name: &str) -> io::Result<bool> {
        let serial = self.next_serial();
        let mut enc = Encoder::new();
        enc.string(name);
        // DO_NOT_QUEUE = 4; avoids displacing an existing owner.
        enc.u32(4);
        let msg = build_method_call(
            serial,
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            "org.freedesktop.DBus",
            Some("su"),
            &enc.buf,
        );
        self.send(&msg)?;
        let reply = self.wait_reply(serial)?;
        let mut decoder = Decoder::new(&reply.body);
        let code = decoder.u32().unwrap_or(0);
        // 1 = primary owner, 4 = already owner.
        Ok(code == 1 || code == 4)
    }
    fn send_return(
        &mut self,
        call: &Message,
        signature: Option<&str>,
        body: &[u8],
    ) -> io::Result<()> {
        let serial = self.next_serial();
        let msg = build_method_return(
            serial,
            call.serial,
            call.fields.sender.as_deref(),
            signature,
            body,
        );
        self.send(&msg)
    }
    fn send_error(&mut self, call: &Message, name: &str, text: &str) -> io::Result<()> {
        let serial = self.next_serial();
        let msg = build_error(
            serial,
            call.serial,
            call.fields.sender.as_deref(),
            name,
            text,
        );
        self.send(&msg)
    }
}

fn find_wayland_display() -> Option<OsString> {
    if let Ok(display) = std::env::var("WAYLAND_DISPLAY") {
        if !display.is_empty() {
            return Some(OsString::from(display));
        }
    }
    let mut dirs = Vec::new();
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        dirs.push(PathBuf::from(runtime));
    }
    let uid = unsafe { libc::geteuid() };
    dirs.push(PathBuf::from(format!("/run/user/{uid}")));
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .ok()?
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.starts_with("wayland-") && !name.ends_with(".lock"))
            .collect();
        names.sort();
        if let Some(name) = names.into_iter().next() {
            return Some(OsString::from(name));
        }
    }
    None
}

fn ensure_gui_environment(command: &mut Command) {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        if let Some(display) = find_wayland_display() {
            command.env("WAYLAND_DISPLAY", display);
        }
    }
    if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        let uid = unsafe { libc::geteuid() };
        let candidate = PathBuf::from(format!("/run/user/{uid}"));
        if candidate.is_dir() {
            command.env("XDG_RUNTIME_DIR", candidate);
        }
    }
}

fn picker_executable(path: PathBuf) -> PathBuf {
    // cargo install atomically replaces the executable while the portal
    // service remains alive. /proc/self/exe then points to the old inode;
    // prefer the new executable at the original path for future pickers.
    if let Some(original) = path.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        let replacement = PathBuf::from(original);
        if replacement.is_file() {
            return replacement;
        }
    }
    if path.is_file() {
        path
    } else {
        PathBuf::from("/proc/self/exe")
    }
}

fn launch_picker(title: &str, options: &OpenOptions, save: bool) -> Result<Vec<String>, String> {
    let executable = picker_executable(
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("/proc/self/exe")),
    );
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let sequence = PICKER_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let output = runtime.join(format!(
        "rfiles-picker-{}-{}.uri",
        std::process::id(),
        sequence
    ));
    let _ = std::fs::remove_file(&output);
    let mut command = Command::new(executable);
    command
        .arg("--picker")
        .arg("--output")
        .arg(&output)
        .stdin(Stdio::null());
    if save {
        command.arg("--save");
        if let Some(name) = &options.current_name {
            command.arg("--name").arg(name);
        }
    } else {
        if options.multiple {
            command.arg("--multiple");
        }
        if options.directory {
            command.arg("--directory");
        }
    }
    if let Some(label) = &options.accept_label {
        command.arg("--accept-label").arg(label);
    }
    if !title.trim().is_empty() {
        command.arg("--title").arg(title);
    }
    if let Some(folder) = &options.current_folder {
        if folder.is_dir() {
            command.arg(folder);
        }
    }
    ensure_gui_environment(&mut command);
    let status = command
        .status()
        .map_err(|error| format!("cannot launch rfiles picker: {error}"))?;
    let data = std::fs::read(&output).ok();
    let _ = std::fs::remove_file(&output);
    if status.success() {
        let data = data.ok_or_else(|| "picker exited without writing a selection".to_string())?;
        let uris = data
            .split(|byte| *byte == b'\n')
            .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
            .filter(|line| !line.is_empty())
            .map(|line| {
                String::from_utf8(line.to_vec())
                    .map_err(|_| "picker wrote a non-UTF-8 URI".to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(uris)
    } else if status.code() == Some(1) || status.code().is_none() {
        Ok(Vec::new())
    } else {
        Err(format!("picker failed: {status}"))
    }
}

fn introspect_xml() -> &'static str {
    r#"<!DOCTYPE node PUBLIC "-//freedesktop//DTD D-BUS Object Introspection 1.0//EN"
"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd">
<node>
  <interface name="org.freedesktop.impl.portal.FileChooser">
    <method name="OpenFile">
      <arg type="o" name="handle" direction="in"/>
      <arg type="s" name="app_id" direction="in"/>
      <arg type="s" name="parent_window" direction="in"/>
      <arg type="s" name="title" direction="in"/>
      <arg type="a{sv}" name="options" direction="in"/>
      <arg type="u" name="response" direction="out"/>
      <arg type="a{sv}" name="results" direction="out"/>
    </method>
    <method name="SaveFile">
      <arg type="o" name="handle" direction="in"/>
      <arg type="s" name="app_id" direction="in"/>
      <arg type="s" name="parent_window" direction="in"/>
      <arg type="s" name="title" direction="in"/>
      <arg type="a{sv}" name="options" direction="in"/>
      <arg type="u" name="response" direction="out"/>
      <arg type="a{sv}" name="results" direction="out"/>
    </method>
  </interface>
  <interface name="org.freedesktop.DBus.Properties">
    <method name="GetAll">
      <arg type="s" name="interface_name" direction="in"/>
      <arg type="a{sv}" name="properties" direction="out"/>
    </method>
  </interface>
  <interface name="org.freedesktop.DBus.Peer">
    <method name="Ping"/>
  </interface>
</node>
"#
}

fn handle_message(client: &mut BusClient, message: Message) -> io::Result<()> {
    if message.msg_type != MSG_METHOD_CALL {
        return Ok(());
    }
    let interface = message.fields.interface.as_deref().unwrap_or("");
    let member = message.fields.member.as_deref().unwrap_or("");
    let path = message.fields.path.as_deref().unwrap_or("");
    match (interface, member) {
        (INTERFACE_PEER, "Ping") => {
            client.send_return(&message, None, &[])?;
        }
        (INTERFACE_INTROSPECTABLE, "Introspect") => {
            let xml = introspect_xml().to_string();
            let mut enc = Encoder::new();
            enc.string(&xml);
            client.send_return(&message, Some("s"), &enc.buf)?;
        }
        (INTERFACE_PROPERTIES, "GetAll") => {
            let mut enc = Encoder::new();
            enc.results(&[]);
            client.send_return(&message, Some("a{sv}"), &enc.buf)?;
        }
        (INTERFACE_FILE_CHOOSER, "OpenFile") if path == OBJECT_PATH => {
            let signature = message.fields.signature.as_deref().unwrap_or("");
            let request = match parse_open_file(signature, &message.body) {
                Ok(request) => request,
                Err(error) => {
                    eprintln!("rfiles portal: invalid OpenFile request: {error}");
                    let body = encode_selector_reply(RESPONSE_OTHER, &[]);
                    client.send_return(&message, Some("ua{sv}"), &body)?;
                    return Ok(());
                }
            };
            let response = match launch_picker(&request.title, &request.options, false) {
                Ok(uris) if !uris.is_empty() => encode_selector_reply(RESPONSE_SUCCESS, &uris),
                Ok(_) => encode_selector_reply(RESPONSE_CANCELLED, &[]),
                Err(error) => {
                    eprintln!("rfiles portal: OpenFile failed: {error}");
                    encode_selector_reply(RESPONSE_OTHER, &[])
                }
            };
            client.send_return(&message, Some("ua{sv}"), &response)?;
        }
        (INTERFACE_FILE_CHOOSER, "SaveFile" | "SaveFiles") if path == OBJECT_PATH => {
            let signature = message.fields.signature.as_deref().unwrap_or("");
            let request = match parse_open_file(signature, &message.body) {
                Ok(request) => request,
                Err(error) => {
                    eprintln!("rfiles portal: invalid SaveFile request: {error}");
                    let body = encode_selector_reply(RESPONSE_OTHER, &[]);
                    client.send_return(&message, Some("ua{sv}"), &body)?;
                    return Ok(());
                }
            };
            let response = match launch_picker(&request.title, &request.options, true) {
                Ok(uris) if !uris.is_empty() => encode_selector_reply(RESPONSE_SUCCESS, &uris),
                Ok(_) => encode_selector_reply(RESPONSE_CANCELLED, &[]),
                Err(error) => {
                    eprintln!("rfiles portal: SaveFile failed: {error}");
                    encode_selector_reply(RESPONSE_OTHER, &[])
                }
            };
            client.send_return(&message, Some("ua{sv}"), &response)?;
        }
        (INTERFACE_REQUEST, "Close") => {
            client.send_return(&message, None, &[])?;
        }
        _ => {
            if interface == INTERFACE_FILE_CHOOSER {
                let body = encode_selector_reply(RESPONSE_OTHER, &[]);
                client.send_return(&message, Some("ua{sv}"), &body)?;
            } else {
                client.send_error(
                    &message,
                    "org.freedesktop.DBus.Error.UnknownMethod",
                    "Unknown method",
                )?;
            }
        }
    }
    Ok(())
}

fn portal_session() -> io::Result<()> {
    let mut stream = connect_session_bus()?;
    authenticate(&mut stream)?;
    let mut client = BusClient { stream, serial: 0 };
    client.call_hello()?;
    if !client.request_name(BUS_NAME)? {
        return Ok(());
    }
    loop {
        match read_message(&mut client.stream)? {
            Some(message) => handle_message(&mut client, message)?,
            None => return Ok(()),
        }
    }
}

pub(crate) fn run_portal() -> io::Result<()> {
    portal_session()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_uses_reinstalled_binary_instead_of_deleted_portal_inode() {
        let dir = std::env::temp_dir().join(format!("rfiles-portal-bin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let binary = dir.join("rfiles");
        std::fs::write(&binary, b"new").unwrap();
        assert_eq!(
            picker_executable(PathBuf::from(format!("{} (deleted)", binary.display()))),
            binary
        );
        std::fs::remove_file(&binary).unwrap();
        assert_eq!(
            picker_executable(PathBuf::from(format!("{} (deleted)", binary.display()))),
            PathBuf::from("/proc/self/exe")
        );
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn selector_reply_round_trips() {
        let uris = vec![
            "file:///tmp/hello%20world.txt".to_string(),
            "file:///tmp/otro.txt".to_string(),
        ];
        let body = encode_selector_reply(RESPONSE_SUCCESS, &uris);
        let mut decoder = Decoder::new(&body);
        assert_eq!(decoder.u32().unwrap(), RESPONSE_SUCCESS);
        let len = decoder.u32().unwrap() as usize;
        decoder.align(8).unwrap();
        let end = decoder.pos + len;
        decoder.align(8).unwrap();
        assert_eq!(decoder.string().unwrap(), "uris");
        assert_eq!(decoder.signature().unwrap(), "as");
        let array_len = decoder.u32().unwrap() as usize;
        let array_start = decoder.pos;
        assert_eq!(decoder.string().unwrap(), uris[0]);
        assert_eq!(decoder.string().unwrap(), uris[1]);
        assert_eq!(decoder.pos - array_start, array_len);
        assert_eq!(decoder.pos, end);
    }

    #[test]
    fn empty_reply_has_empty_results() {
        let body = encode_selector_reply(RESPONSE_CANCELLED, &[]);
        let mut decoder = Decoder::new(&body);
        assert_eq!(decoder.u32().unwrap(), RESPONSE_CANCELLED);
        let len = decoder.u32().unwrap() as usize;
        decoder.align(8).unwrap();
        assert_eq!(len, 0);
    }

    fn encode_open_body(signature: &str, title: &str, options: &OpenOptions) -> Vec<u8> {
        let mut enc = Encoder::new();
        enc.string("/org/freedesktop/portal/desktop/request/1/test");
        let prefix = signature.split('a').next().unwrap_or("");
        let string_count = prefix.chars().filter(|ch| *ch == 's').count();
        if string_count == 4 {
            enc.string("/org/freedesktop/portal/desktop/session/1/test");
        }
        enc.string("org.example.App");
        enc.string("wayland:");
        enc.string(title);
        assert!(signature.ends_with("a{sv}"));
        enc.align(4);
        let len_pos = enc.buf.len();
        enc.buf.extend_from_slice(&0u32.to_le_bytes());
        enc.align(8);
        let start = enc.buf.len();
        key_value(&mut enc, "handle_token", |enc| {
            enc.signature("s");
            enc.string("test");
        });
        key_value(&mut enc, "multiple", |enc| {
            enc.signature("b");
            enc.u32(u32::from(options.multiple));
        });
        key_value(&mut enc, "directory", |enc| {
            enc.signature("b");
            enc.u32(u32::from(options.directory));
        });
        if let Some(label) = &options.accept_label {
            key_value(&mut enc, "accept_label", |enc| {
                enc.signature("s");
                enc.string(label);
            });
        }
        if let Some(name) = &options.current_name {
            key_value(&mut enc, "current_name", |enc| {
                enc.signature("s");
                enc.string(name);
            });
        }
        if let Some(folder) = &options.current_folder {
            key_value(&mut enc, "current_folder", |enc| {
                enc.signature("ay");
                let mut bytes = folder.as_os_str().as_encoded_bytes().to_vec();
                bytes.push(0);
                enc.align(4);
                enc.buf
                    .extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                enc.buf.extend_from_slice(&bytes);
            });
        }
        key_value(&mut enc, "filters", |enc| {
            enc.signature("a(sa{sv})");
            enc.align(4);
            let len_pos = enc.buf.len();
            enc.buf.extend_from_slice(&0u32.to_le_bytes());
            enc.align(8);
            let start = enc.buf.len();
            enc.align(8);
            enc.string("Text files");
            enc.signature("a{sv}");
            enc.align(4);
            let inner_len = enc.buf.len();
            enc.buf.extend_from_slice(&0u32.to_le_bytes());
            enc.align(8);
            let inner_start = enc.buf.len();
            key_value(enc, "glob", |enc| {
                enc.signature("s");
                enc.string("*.txt");
            });
            let inner = (enc.buf.len() - inner_start) as u32;
            enc.buf[inner_len..inner_len + 4].copy_from_slice(&inner.to_le_bytes());
            let len = (enc.buf.len() - start) as u32;
            enc.buf[len_pos..len_pos + 4].copy_from_slice(&len.to_le_bytes());
        });
        let len = (enc.buf.len() - start) as u32;
        enc.buf[len_pos..len_pos + 4].copy_from_slice(&len.to_le_bytes());
        enc.buf
    }

    #[test]
    fn parses_open_file_options() {
        let expected = OpenOptions {
            multiple: true,
            directory: false,
            accept_label: Some("Upload".into()),
            current_folder: Some(PathBuf::from("/tmp")),
            current_name: None,
        };
        let body = encode_open_body("osssa{sv}", "Upload File", &expected);
        let request = parse_open_file("osssa{sv}", &body).unwrap();
        assert_eq!(request.title, "Upload File");
        assert_eq!(request.options, expected);

        // Newer portal versions include session_handle before app_id.
        let body = encode_open_body("ossssa{sv}", "Subir archivo", &expected);
        let request = parse_open_file("ossssa{sv}", &body).unwrap();
        assert_eq!(request.title, "Subir archivo");
        assert_eq!(request.options, expected);

        let save = OpenOptions {
            multiple: false,
            directory: false,
            accept_label: Some("Save".into()),
            current_folder: Some(PathBuf::from("/home/user/Downloads")),
            current_name: Some("informe.pdf".into()),
        };
        let body = encode_open_body("osssa{sv}", "Save As", &save);
        let request = parse_open_file("osssa{sv}", &body).unwrap();
        assert_eq!(request.title, "Save As");
        assert_eq!(request.options, save);
    }

    #[test]
    fn builds_and_parses_hello_message() {
        let msg = build_method_call(
            7,
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            "org.freedesktop.DBus",
            None,
            &[],
        );
        assert_eq!(msg[0], b'l');
        assert_eq!(msg[1], MSG_METHOD_CALL);
        assert_eq!(u32::from_le_bytes([msg[8], msg[9], msg[10], msg[11]]), 7);
        let fields_len = u32::from_le_bytes([msg[12], msg[13], msg[14], msg[15]]) as usize;
        let fields = parse_header_fields(&msg[16..16 + fields_len]).unwrap();
        assert_eq!(fields.path.as_deref(), Some("/org/freedesktop/DBus"));
        assert_eq!(fields.interface.as_deref(), Some("org.freedesktop.DBus"));
        assert_eq!(fields.member.as_deref(), Some("Hello"));
        assert_eq!(fields.sender, None);
    }
}
