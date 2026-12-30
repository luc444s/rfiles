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

mod wire;
mod decode;
mod bus;
mod picker;
mod service;
#[cfg(test)]
mod tests;

pub(crate) use service::run_portal;
