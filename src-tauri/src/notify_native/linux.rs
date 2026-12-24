//! Linux: the desktop's notification service on the session bus (`org.freedesktop.Notifications`).
//!
//! The service differs per desktop, so it is asked what it can do. One thread owns the connection and does the talking;
//! a second one only waits for clicks and closed entries.

use super::{clicked, Alert};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::OnceLock;
use std::time::Duration;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::Value;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

type Done = Box<dyn FnOnce(Result<(), String>) + Send>;

enum Job {
    Show(Alert, Done),
    Remove(String),
    Clear,
    /// The user or the desktop closed entry `id`.
    Closed(u32),
    Clicked(u32),
    Exit(Sender<()>),
}

static JOBS: OnceLock<Sender<Job>> = OnceLock::new();

fn send(job: Job) {
    let tx = JOBS.get_or_init(|| {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("notify-dbus".into()).spawn(move || work(rx)).ok();
        tx
    });
    if let Err(e) = tx.send(job) {
        if let Job::Show(_, done) = e.0 {
            done(Err("the notification thread is not running".into()));
        }
    }
}

struct Service {
    proxy: Proxy<'static>,
    can: Vec<String>,
}

fn connect() -> zbus::Result<Service> {
    let bus = Connection::session()?;
    let proxy = Proxy::new(&bus, NAME, PATH, NAME)?;
    let can: Vec<String> = proxy.call("GetCapabilities", &())?;
    tracing::info!("[NOTIFY] desktop notification service can: {can:?}");
    let signals = proxy.receive_all_signals()?;
    std::thread::Builder::new()
        .name("notify-dbus-clicks".into())
        .spawn(move || {
            for m in signals {
                let header = m.header();
                match header.member().map(|n| n.as_str()) {
                    Some("ActionInvoked") => {
                        if let Ok((id, _action)) = m.body().deserialize::<(u32, String)>() {
                            send(Job::Clicked(id));
                        }
                    }
                    Some("NotificationClosed") => {
                        if let Ok((id, _why)) = m.body().deserialize::<(u32, u32)>() {
                            send(Job::Closed(id));
                        }
                    }
                    _ => {}
                }
            }
        })
        .map_err(|e| zbus::Error::Failure(e.to_string()))?;
    Ok(Service { proxy, can })
}

/// Some services read the body as markup; the others show it as it is.
fn body_for(can: &[String], body: &str) -> String {
    if can.iter().any(|c| c == "body-markup") {
        body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    } else {
        body.to_string()
    }
}

fn notify(s: &Service, a: &Alert, replaces: u32) -> zbus::Result<u32> {
    let actions: Vec<&str> = if s.can.iter().any(|c| c == "actions") { vec!["default", "Open"] } else { vec![] };
    let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
    hints.insert("urgency", Value::U8(if a.urgent && !a.quiet { 2 } else if a.quiet { 0 } else { 1 }));
    if a.quiet {
        hints.insert("suppress-sound", Value::Bool(true));
    }
    s.proxy.call("Notify", &("NEXUS", replaces, "nexus", a.title.as_str(), body_for(&s.can, &a.body), actions, hints, -1i32))
}

fn close(s: &Service, id: u32) {
    // An entry that is already gone may be answered with an error; that is what was wanted.
    let _ = s.proxy.call::<_, _, ()>("CloseNotification", &(id,));
}

fn work(rx: Receiver<Job>) {
    let mut service: Option<Service> = None;
    // Subject -> (the service's number, event id), for entries that are still up.
    let mut up: HashMap<String, (u32, String)> = HashMap::new();
    for job in rx {
        match job {
            Job::Show(a, done) => {
                let old = up.get(&a.tag).map(|(id, _)| *id);
                if a.quiet && old.is_none() {
                    done(Ok(()));
                    continue;
                }
                if service.is_none() {
                    service = connect().map_err(|e| tracing::warn!("[NOTIFY] no notification service: {e}")).ok();
                }
                let Some(s) = &service else {
                    done(Err("This desktop has no notification service running.".into()));
                    continue;
                };
                match notify(s, &a, old.unwrap_or(0)) {
                    Ok(id) => {
                        up.insert(a.tag, (id, a.event_id));
                        done(Ok(()));
                    }
                    Err(e) => {
                        // Only a dead bus needs a new connection; a restarted service is found again by its name.
                        if matches!(e, zbus::Error::InputOutput(_)) {
                            service = None;
                            up.clear();
                        }
                        done(Err(format!("The desktop did not take the notification: {e}")));
                    }
                }
            }
            Job::Clicked(id) => {
                if let Some(url) = up.values().find(|(n, _)| *n == id).and_then(|(_, ev)| crate::notify_activation::activation_url(ev)) {
                    clicked(&url);
                }
            }
            Job::Closed(id) => up.retain(|_, (n, _)| *n != id),
            Job::Remove(tag) => {
                if let (Some((id, _)), Some(s)) = (up.remove(&tag), &service) {
                    close(s, id);
                }
            }
            Job::Clear => {
                for (_, (id, _)) in up.drain() {
                    service.iter().for_each(|s| close(s, id));
                }
            }
            Job::Exit(ack) => {
                for (_, (id, _)) in up.drain() {
                    service.iter().for_each(|s| close(s, id));
                }
                let _ = ack.send(());
            }
        }
    }
}

pub fn start() {}

pub fn show(alert: Alert, done: Done) {
    send(Job::Show(alert, done));
}

pub fn remove(tag: &str) {
    send(Job::Remove(tag.to_string()));
}

pub fn clear() {
    send(Job::Clear);
}

/// A click after NEXUS is gone reaches nobody here, so its entries go with it.
pub fn at_exit() {
    if JOBS.get().is_some() {
        let (tx, rx) = channel();
        send(Job::Exit(tx));
        let _ = rx.recv_timeout(Duration::from_millis(500));
    }
}
