//! Zwischenablage für Text und Bilder unter X11.
//!
//! X11 kennt keine „Ablage": Der Inhalt gehört dem Prozess, der die
//! CLIPBOARD-Selection besitzt, und verschwindet mit ihm. Damit ein kopiertes
//! Bild auch nach dem Schließen von Lichtschnitt eingefügt werden kann,
//! startet `copy_*` einen winzigen Helferprozess (`--clipboard-host`), der die
//! Selection hält, Anfragen bedient (inkl. INCR für große PNGs) und sich
//! beendet, sobald ein anderes Programm die Zwischenablage übernimmt.

use std::error::Error;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME};

/// Ab dieser Größe wird der PNG-Inhalt per INCR in Häppchen übertragen.
const DIRECT_LIMIT: usize = 60_000;
const CHUNK_SIZE: usize = 64 * 1024;

fn payload_dir() -> PathBuf {
    crate::config::runtime_dir().join("lichtschnitt")
}

fn nanos() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// Entfernt alte Ablage-Dateien (älter als 24 Stunden).
fn cleanup_old(dir: &Path) {
    let cutoff = Duration::from_secs(24 * 60 * 60);
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if modified.elapsed().map(|age| age > cutoff).unwrap_or(false) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Legt Text in die Zwischenablage (mit Helferprozess).
pub fn copy_text(text: &str) -> Result<(), String> {
    let dir = payload_dir();
    fs::create_dir_all(&dir).map_err(|err| format!("Ablageordner nicht anlegbar: {err}"))?;
    cleanup_old(&dir);
    let path = dir.join(format!("clip-{}-{}.txt", std::process::id(), nanos()));
    fs::write(&path, text).map_err(|err| format!("Text nicht ablegbar: {err}"))?;
    spawn_host("text", &path)
}

/// Legt PNG-Bytes in die Zwischenablage (mit Helferprozess).
pub fn copy_png(png: &[u8]) -> Result<(), String> {
    let dir = payload_dir();
    fs::create_dir_all(&dir).map_err(|err| format!("Ablageordner nicht anlegbar: {err}"))?;
    cleanup_old(&dir);
    let path = dir.join(format!("clip-{}-{}.png", std::process::id(), nanos()));
    fs::write(&path, png).map_err(|err| format!("Bild nicht ablegbar: {err}"))?;
    spawn_host("image", &path)
}

fn spawn_host(kind: &str, path: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|err| format!("Eigener Pfad unbekannt: {err}"))?;
    Command::new(exe)
        .arg("--clipboard-host")
        .arg(kind)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|err| format!("Zwischenablage-Helfer startet nicht: {err}"))?;
    // Kurz warten, bis der Helfer die Selection übernommen hat, bevor der
    // Aufrufer sein Fenster schließt.
    std::thread::sleep(Duration::from_millis(70));
    Ok(())
}

enum Payload {
    Text(String),
    Png(Vec<u8>),
}

struct Atoms {
    clipboard: Atom,
    targets: Atom,
    utf8_string: Atom,
    text_plain_utf8: Atom,
    text_plain: Atom,
    string: Atom,
    text: Atom,
    image_png: Atom,
    incr: Atom,
    atom: Atom,
}

fn intern(conn: &impl Connection, name: &[u8]) -> Result<Atom, Box<dyn Error>> {
    Ok(conn.intern_atom(false, name)?.reply()?.atom)
}

impl Atoms {
    fn new(conn: &impl Connection) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            clipboard: intern(conn, b"CLIPBOARD")?,
            targets: intern(conn, b"TARGETS")?,
            utf8_string: intern(conn, b"UTF8_STRING")?,
            text_plain_utf8: intern(conn, b"text/plain;charset=utf-8")?,
            text_plain: intern(conn, b"text/plain")?,
            string: intern(conn, b"STRING")?,
            text: intern(conn, b"TEXT")?,
            image_png: intern(conn, b"image/png")?,
            incr: intern(conn, b"INCR")?,
            atom: intern(conn, b"ATOM")?,
        })
    }
}

struct Incr {
    requestor: Window,
    property: Atom,
    data: Vec<u8>,
    sent: usize,
    ty: Atom,
    finish_sent: bool,
}

/// Einstiegspunkt des Helferprozesses: übernimmt die Zwischenablage und
/// bedient Anfragen, bis ein anderes Programm sie übernimmt.
pub fn run_host(kind: &str, path: &Path) -> Result<(), Box<dyn Error>> {
    let payload = match kind {
        "text" => Payload::Text(fs::read_to_string(path)?),
        "image" => Payload::Png(fs::read(path)?),
        other => return Err(format!("Unbekannter Zwischenablage-Typ: {other}").into()),
    };
    let (conn, screen_num) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen_num].root;
    let atoms = Atoms::new(&conn)?;
    let win = conn.generate_id()?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        win,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        COPY_FROM_PARENT,
        &CreateWindowAux::new(),
    )?;
    conn.set_selection_owner(win, atoms.clipboard, CURRENT_TIME)?;
    conn.flush()?;
    if conn.get_selection_owner(atoms.clipboard)?.reply()?.owner != win {
        return Err("Zwischenablage ließ sich nicht übernehmen".into());
    }

    let mut incr: Option<Incr> = None;
    loop {
        let event = conn.wait_for_event()?;
        match event {
            Event::SelectionRequest(req) => {
                handle_request(&conn, &req, &atoms, &payload, &mut incr)?;
            }
            Event::SelectionClear(clear) if clear.selection == atoms.clipboard => break,
            Event::PropertyNotify(pn) if pn.state == Property::DELETE => {
                continue_incr(&conn, &atoms, &pn, &mut incr)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn handle_request(
    conn: &impl Connection,
    req: &SelectionRequestEvent,
    atoms: &Atoms,
    payload: &Payload,
    incr: &mut Option<Incr>,
) -> Result<(), Box<dyn Error>> {
    let none: Atom = 0;
    if req.selection != atoms.clipboard {
        return send_notify(conn, req, none);
    }
    // Alte Clients lassen `property` leer und erwarten den Target-Namen.
    let property = if req.property == none {
        req.target
    } else {
        req.property
    };

    if req.target == atoms.targets {
        let mut targets: Vec<u32> = vec![atoms.targets];
        match payload {
            Payload::Text(_) => targets.extend([
                atoms.utf8_string,
                atoms.text_plain_utf8,
                atoms.text_plain,
                atoms.string,
                atoms.text,
            ]),
            Payload::Png(_) => targets.push(atoms.image_png),
        }
        change_prop32(conn, req.requestor, property, atoms.atom, &targets)?;
        return send_notify(conn, req, property);
    }

    match payload {
        Payload::Text(text) => {
            let is_utf8 = req.target == atoms.utf8_string
                || req.target == atoms.text_plain_utf8
                || req.target == atoms.text_plain
                || req.target == atoms.text;
            if req.target == atoms.string || req.target == atoms.text {
                // STRING/TEXT sind laut ICCCM Latin-1.
                let latin1: Vec<u8> = text
                    .chars()
                    .map(|c| if (c as u32) <= 0xFF { c as u8 } else { b'?' })
                    .collect();
                change_prop8(conn, req.requestor, property, atoms.string, &latin1)?;
                return send_notify(conn, req, property);
            }
            if is_utf8 {
                change_prop8(
                    conn,
                    req.requestor,
                    property,
                    atoms.utf8_string,
                    text.as_bytes(),
                )?;
                return send_notify(conn, req, property);
            }
            send_notify(conn, req, none)
        }
        Payload::Png(bytes) => {
            if req.target != atoms.image_png {
                return send_notify(conn, req, none);
            }
            if bytes.len() <= DIRECT_LIMIT {
                change_prop8(conn, req.requestor, property, atoms.image_png, bytes)?;
                return send_notify(conn, req, property);
            }
            if incr.is_some() {
                return send_notify(conn, req, none);
            }
            // INCR: erst Typ + Gesamtlänge, Daten folgen häppchenweise,
            // sobald der Empfänger das Property jeweils gelöscht hat.
            conn.change_window_attributes(
                req.requestor,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )?;
            change_prop32(
                conn,
                req.requestor,
                property,
                atoms.incr,
                &[bytes.len() as u32],
            )?;
            send_notify(conn, req, property)?;
            *incr = Some(Incr {
                requestor: req.requestor,
                property,
                data: bytes.clone(),
                sent: 0,
                ty: atoms.image_png,
                finish_sent: false,
            });
            Ok(())
        }
    }
}

fn continue_incr(
    conn: &impl Connection,
    atoms: &Atoms,
    pn: &PropertyNotifyEvent,
    incr: &mut Option<Incr>,
) -> Result<(), Box<dyn Error>> {
    let Some(state) = incr.as_mut() else {
        return Ok(());
    };
    if pn.window != state.requestor || pn.atom != state.property {
        return Ok(());
    }
    if state.finish_sent {
        // Abschluss: leeres Property signalisiert das Ende der Übertragung.
        change_prop8(conn, state.requestor, state.property, state.ty, &[])?;
        conn.flush()?;
        *incr = None;
        return Ok(());
    }
    let remaining = state.data.len().saturating_sub(state.sent);
    let len = remaining.min(CHUNK_SIZE);
    let start = state.sent;
    let end = start + len;
    change_prop8(
        conn,
        state.requestor,
        state.property,
        state.ty,
        &state.data[start..end],
    )?;
    conn.flush()?;
    state.sent = end;
    if state.sent >= state.data.len() {
        state.finish_sent = true;
    }
    let _ = atoms; // Atoms bleiben für spätere Erweiterungen (z. B. TIMESTAMP) im Signaturbild
    Ok(())
}

fn change_prop8(
    conn: &impl Connection,
    window: Window,
    property: Atom,
    ty: Atom,
    data: &[u8],
) -> Result<(), Box<dyn Error>> {
    conn.change_property(
        PropMode::REPLACE,
        window,
        property,
        ty,
        8,
        data.len() as u32,
        data,
    )?;
    conn.flush()?;
    Ok(())
}

fn change_prop32(
    conn: &impl Connection,
    window: Window,
    property: Atom,
    ty: Atom,
    data: &[u32],
) -> Result<(), Box<dyn Error>> {
    // X11 nutzt die Byte-Reihenfolge des Clients; x11rb erwartet native Bytes.
    let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_ne_bytes()).collect();
    conn.change_property(
        PropMode::REPLACE,
        window,
        property,
        ty,
        32,
        data.len() as u32,
        &bytes,
    )?;
    conn.flush()?;
    Ok(())
}

fn send_notify(
    conn: &impl Connection,
    req: &SelectionRequestEvent,
    property: Atom,
) -> Result<(), Box<dyn Error>> {
    let event = SelectionNotifyEvent {
        response_type: SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: req.time,
        requestor: req.requestor,
        selection: req.selection,
        target: req.target,
        property,
    };
    conn.send_event(false, req.requestor, EventMask::NO_EVENT, event)?;
    conn.flush()?;
    Ok(())
}
