use super::*;
use super::bus::{portal_session, BusClient};
use super::decode::parse_open_file;
use super::picker::launch_picker;
use super::wire::{encode_selector_reply, Encoder};

pub(super) fn introspect_xml() -> &'static str {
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

pub(super) fn handle_message(client: &mut BusClient, message: Message) -> io::Result<()> {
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
pub(crate) fn run_portal() -> io::Result<()> {
    portal_session()
}
