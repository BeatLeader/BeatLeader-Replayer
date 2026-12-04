use std::collections::HashMap;
use std::sync::OnceLock;

use zbus::zvariant::OwnedValue;

use super::file_uri::file_uri;
use crate::integration::requests::{link_for_log, local_path, Request};
use crate::platform::forwarded_message::decode;
use crate::platform::{Claim, Incoming};

/// The desktop entry specification's interface.
struct Application {
    deliver: fn(Incoming),
}

#[zbus::interface(name = "org.freedesktop.Application")]
impl Application {
    async fn activate(
        &self,
        _platform_data: HashMap<String, OwnedValue>,
        #[zbus(header)] h: zbus::message::Header<'_>,
        #[zbus(connection)] c: &zbus::Connection,
    ) {
        let pid = sender_pid(c, &h).await;
        (self.deliver)(Incoming {
            request: Request::Activate,
            from_pid: pid,
            via: "dbus",
        });
    }

    async fn open(
        &self,
        uris: Vec<String>,
        _platform_data: HashMap<String, OwnedValue>,
        #[zbus(header)] h: zbus::message::Header<'_>,
        #[zbus(connection)] c: &zbus::Connection,
    ) {
        let pid = sender_pid(c, &h).await;
        let mut files = Vec::new();
        for u in uris {
            if crate::integration::deeplink::is_link(&u) {
                (self.deliver)(Incoming {
                    request: Request::Url(u),
                    from_pid: pid,
                    via: "dbus",
                });
            } else if let Some(p) = local_path(&u) {
                files.push(p);
            } else {
                println!(
                    "{}",
                    serde_json::json!({"event": "forwardRefused", "via": "dbus", "fromPid": pid, "reason": "neither a file nor a link", "uri": link_for_log(&u)})
                );
            }
        }
        if !files.is_empty() {
            (self.deliver)(Incoming {
                request: Request::Files(files),
                from_pid: pid,
                via: "dbus",
            });
        }
    }

    async fn activate_action(
        &self,
        action: String,
        _parameter: Vec<OwnedValue>,
        _platform_data: HashMap<String, OwnedValue>,
        #[zbus(header)] h: zbus::message::Header<'_>,
        #[zbus(connection)] c: &zbus::Connection,
    ) {
        let pid = sender_pid(c, &h).await;
        println!(
            "{}",
            serde_json::json!({"event": "forwardRefused", "via": "dbus", "fromPid": pid, "reason": format!("no action {action}")})
        );
    }
}

async fn sender_pid(c: &zbus::Connection, h: &zbus::message::Header<'_>) -> Option<u32> {
    let sender = h.sender()?.to_owned();
    let proxy = zbus::fdo::DBusProxy::new(c).await.ok()?;
    proxy
        .get_connection_unix_process_id(sender.into())
        .await
        .ok()
}

/// (the bus name, the object path)
fn names(part: Option<&str>) -> (String, String) {
    match part {
        Some(p) => (
            format!("com.beatleader.replay.{p}"),
            format!("/com/beatleader/replay/{p}"),
        ),
        None => (
            "com.beatleader.replay".to_owned(),
            "/com/beatleader/replay".to_owned(),
        ),
    }
}

/// Kept for the process' life: the name and the interface live with it.
static CONNECTION: OnceLock<zbus::blocking::Connection> = OnceLock::new();

/// The session bus name com.beatleader.replay[.<name>] with org.freedesktop.Application.
pub(crate) fn claim_instance(
    part: Option<&str>,
    messages: &[String],
    forward: bool,
    deliver: fn(Incoming),
) -> Claim {
    let (name, path) = names(part);
    let e = |e: zbus::Error| e.to_string();
    let conn = match zbus::blocking::connection::Builder::session()
        .and_then(|b| b.serve_at(path.as_str(), Application { deliver }))
        .and_then(|b| b.build())
    {
        Ok(c) => c,
        Err(err) => return Claim::Alone(format!("no session bus ({})", e(err))),
    };
    match conn.request_name_with_flags(
        name.as_str(),
        zbus::fdo::RequestNameFlags::DoNotQueue.into(),
    ) {
        Ok(zbus::fdo::RequestNameReply::PrimaryOwner)
        | Ok(zbus::fdo::RequestNameReply::AlreadyOwner) => {
            let _ = CONNECTION.set(conn);
            return Claim::Primary;
        }
        // zbus reports RequestName's Exists as NameTaken
        Ok(_) | Err(zbus::Error::NameTaken) => {}
        Err(err) => return Claim::Alone(format!("RequestName {name}: {}", e(err))),
    }
    if !forward {
        return Claim::Alone("another app runs; this launch's form is not forwarded".into());
    }
    let pid = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetConnectionUnixProcessID",
            &(name.as_str(),),
        )
        .ok()
        .and_then(|m| m.body().deserialize::<u32>().ok());
    let mut platform: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
    for (key, var) in [
        ("activation-token", "XDG_ACTIVATION_TOKEN"),
        ("desktop-startup-id", "DESKTOP_STARTUP_ID"),
    ] {
        if let Ok(v) = std::env::var(var) {
            platform.insert(key, zbus::zvariant::Value::from(v));
        }
    }
    for m in messages {
        let r = match decode(m.as_bytes()) {
            Ok(Request::Url(u)) => conn
                .call_method(
                    Some(name.as_str()),
                    path.as_str(),
                    Some("org.freedesktop.Application"),
                    "Open",
                    &(vec![u], &platform),
                )
                .map(|_| ()),
            Ok(Request::Files(f)) => {
                let uris: Vec<String> = f.iter().map(|p| file_uri(p)).collect();
                conn.call_method(
                    Some(name.as_str()),
                    path.as_str(),
                    Some("org.freedesktop.Application"),
                    "Open",
                    &(uris, &platform),
                )
                .map(|_| ())
            }
            Ok(Request::Activate) => conn
                .call_method(
                    Some(name.as_str()),
                    path.as_str(),
                    Some("org.freedesktop.Application"),
                    "Activate",
                    &(&platform,),
                )
                .map(|_| ()),
            Err(err) => return Claim::Alone(err),
        };
        if let Err(err) = r {
            return Claim::Alone(format!("forwarding failed: {}", e(err)));
        }
    }
    Claim::Forwarded(pid)
}
