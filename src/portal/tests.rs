use super::*;
use super::decode::{parse_header_fields, parse_open_file, Decoder};
use super::picker::picker_executable;
use super::wire::{build_method_call, encode_selector_reply, key_value, Encoder};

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
