use super::*;
use super::decode::{parse_header_fields, Decoder};
use super::service::handle_message;
use super::wire::{build_error, build_method_call, build_method_return, Encoder};

pub(super) fn read_full(stream: &mut UnixStream, buf: &mut [u8]) -> io::Result<bool> {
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

pub(super) fn read_message(stream: &mut UnixStream) -> io::Result<Option<Message>> {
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
pub(super) fn percent_decode_address(value: &str) -> Option<String> {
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

pub(super) fn session_bus_address() -> String {
    std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_else(|_| {
        let uid = unsafe { libc::geteuid() };
        format!("unix:path=/run/user/{uid}/bus")
    })
}

pub(super) fn connect_session_bus() -> io::Result<UnixStream> {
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

pub(super) fn read_line(stream: &mut UnixStream) -> io::Result<String> {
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

pub(super) fn authenticate(stream: &mut UnixStream) -> io::Result<()> {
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

pub(super) struct BusClient {
    stream: UnixStream,
    serial: u32,
}

impl BusClient {
    pub(super) fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1).max(1);
        self.serial
    }
    pub(super) fn send(&mut self, data: &[u8]) -> io::Result<()> {
        self.stream.write_all(data)
    }
    pub(super) fn wait_reply(&mut self, reply_serial: u32) -> io::Result<Message> {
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
    pub(super) fn call_hello(&mut self) -> io::Result<()> {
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
    pub(super) fn request_name(&mut self, name: &str) -> io::Result<bool> {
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
    pub(super) fn send_return(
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
    pub(super) fn send_error(&mut self, call: &Message, name: &str, text: &str) -> io::Result<()> {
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
pub(super) fn portal_session() -> io::Result<()> {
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
