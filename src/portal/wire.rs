use super::*;

pub(super) fn align_vec(buf: &mut Vec<u8>, align: usize) {
    while buf.len() % align != 0 {
        buf.push(0);
    }
}

pub(super) fn write_signature(buf: &mut Vec<u8>, signature: &str) {
    buf.push(signature.len() as u8);
    buf.extend_from_slice(signature.as_bytes());
    buf.push(0);
}

pub(super) fn write_string_raw(buf: &mut Vec<u8>, value: &str) {
    align_vec(buf, 4);
    buf.extend_from_slice(&(value.len() as u32).to_le_bytes());
    buf.extend_from_slice(value.as_bytes());
    buf.push(0);
}

pub(super) fn header_field_string(buf: &mut Vec<u8>, code: u8, signature: &str, value: &str) {
    align_vec(buf, 8);
    buf.push(code);
    write_signature(buf, signature);
    write_string_raw(buf, value);
}

pub(super) fn header_field_u32(buf: &mut Vec<u8>, code: u8, signature: &str, value: u32) {
    align_vec(buf, 8);
    buf.push(code);
    write_signature(buf, signature);
    align_vec(buf, 4);
    buf.extend_from_slice(&value.to_le_bytes());
}

pub(super) fn header_field_signature(buf: &mut Vec<u8>, code: u8, value: &str) {
    align_vec(buf, 8);
    buf.push(code);
    write_signature(buf, "g");
    write_signature(buf, value);
}

pub(super) fn finish_message(mut buf: Vec<u8>, msg_type: u8, serial: u32, body: &[u8]) -> Vec<u8> {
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

pub(super) fn build_method_call(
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

pub(super) fn build_method_return(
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

pub(super) fn build_error(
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
pub(super) struct Encoder {
    pub(super) buf: Vec<u8>,
}

impl Encoder {
    pub(super) fn new() -> Self {
        Self { buf: Vec::new() }
    }
    pub(super) fn align(&mut self, align: usize) {
        align_vec(&mut self.buf, align);
    }
    pub(super) fn u32(&mut self, value: u32) {
        self.align(4);
        self.buf.extend_from_slice(&value.to_le_bytes());
    }
    pub(super) fn string(&mut self, value: &str) {
        write_string_raw(&mut self.buf, value);
    }
    pub(super) fn signature(&mut self, value: &str) {
        write_signature(&mut self.buf, value);
    }
    pub(super) fn string_array(&mut self, values: &[String]) {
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
    pub(super) fn results(&mut self, uris: &[String]) {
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

pub(super) fn key_value<F: FnOnce(&mut Encoder)>(enc: &mut Encoder, key: &str, value: F) {
    enc.align(8);
    enc.string(key);
    value(enc);
}

pub(super) fn encode_selector_reply(response: u32, uris: &[String]) -> Vec<u8> {
    let mut enc = Encoder::new();
    enc.u32(response);
    enc.results(uris);
    enc.buf
}
