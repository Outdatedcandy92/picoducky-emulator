//! Serial console that talks to the board through the *operating system's*
//! serial port (`/dev/ttyACM0`, `COM5`...), exactly like any terminal program
//! would. Nothing here is emulated.

use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

pub struct SerialConsole {
    pub port: Option<String>,
    conn: Option<Conn>,
    pub text: String,
    pub input: String,
    pub error: Option<String>,
    pub auto: bool,
    history: Vec<String>,
    hist_pos: Option<usize>,
    last_probe: Option<Instant>,
    seen_since: Option<Instant>,
    esc: EscState,
}

struct Conn {
    rx: Receiver<Vec<u8>>,
    tx: Sender<Vec<u8>>,
    alive: Arc<AtomicBool>,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum EscState {
    #[default]
    Text,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

impl Default for SerialConsole {
    fn default() -> Self {
        Self {
            port: None,
            conn: None,
            text: String::new(),
            input: String::new(),
            error: None,
            auto: true,
            history: Vec::new(),
            hist_pos: None,
            last_probe: None,
            seen_since: None,
            esc: EscState::Text,
        }
    }
}

impl SerialConsole {
    #[must_use]
    pub fn connected(&self) -> bool {
        self.conn.as_ref().is_some_and(|c| c.alive.load(Ordering::Relaxed))
    }

    /// Called every frame. `vid_pid` identifies the attached board.
    pub fn poll(&mut self, device_live: bool, vid_pid: Option<(u16, u16)>) {
        // Drain incoming bytes.
        let mut incoming = Vec::new();
        if let Some(c) = &self.conn {
            while let Ok(b) = c.rx.try_recv() {
                incoming.extend_from_slice(&b);
            }
            if !c.alive.load(Ordering::Relaxed) {
                self.conn = None;
                self.port = None;
            }
        }
        if !incoming.is_empty() {
            self.feed(&incoming);
        }
        if !device_live {
            if self.conn.is_some() {
                self.disconnect();
            }
            self.seen_since = None;
            return;
        }
        if self.auto && self.conn.is_none() {
            let due = self.last_probe.is_none_or(|t| t.elapsed() > Duration::from_millis(700));
            if due {
                self.last_probe = Some(Instant::now());
                if let Some(name) = find_port(vid_pid) {
                    // Give udev / the driver a moment to finish setting it up.
                    let since = *self.seen_since.get_or_insert_with(Instant::now);
                    if since.elapsed() > Duration::from_millis(400) {
                        self.open(&name);
                    }
                } else {
                    self.seen_since = None;
                }
            }
        }
    }

    pub fn open(&mut self, name: &str) {
        self.disconnect();
        match serialport::new(name, 115_200)
            .timeout(Duration::from_millis(50))
            .open()
        {
            Ok(mut port) => {
                let _ = port.write_data_terminal_ready(true);
                let mut reader = match port.try_clone() {
                    Ok(r) => r,
                    Err(e) => {
                        self.error = Some(format!("{name}: {e}"));
                        return;
                    }
                };
                let alive = Arc::new(AtomicBool::new(true));
                let (in_tx, in_rx) = channel::<Vec<u8>>();
                let (out_tx, out_rx) = channel::<Vec<u8>>();
                let a = Arc::clone(&alive);
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    while a.load(Ordering::Relaxed) {
                        match reader.read(&mut buf) {
                            Ok(0) => {}
                            Ok(n) => {
                                if in_tx.send(buf[..n].to_vec()).is_err() {
                                    break;
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                            Err(_) => break,
                        }
                    }
                    a.store(false, Ordering::Relaxed);
                });
                let a = Arc::clone(&alive);
                std::thread::spawn(move || {
                    while let Ok(data) = out_rx.recv() {
                        if port.write_all(&data).is_err() {
                            break;
                        }
                        let _ = port.flush();
                    }
                    a.store(false, Ordering::Relaxed);
                });
                self.conn = Some(Conn { rx: in_rx, tx: out_tx, alive });
                self.port = Some(name.to_string());
                self.error = None;
            }
            Err(e) => {
                self.error = Some(format!("Couldn't open {name}: {e}"));
                self.last_probe = Some(Instant::now() + Duration::from_secs(2));
            }
        }
    }

    pub fn disconnect(&mut self) {
        if let Some(c) = self.conn.take() {
            c.alive.store(false, Ordering::Relaxed);
        }
        self.port = None;
    }

    pub fn send(&mut self, bytes: &[u8]) {
        if let Some(c) = &self.conn {
            let _ = c.tx.send(bytes.to_vec());
        }
    }

    pub fn submit_line(&mut self) {
        let line = std::mem::take(&mut self.input);
        let mut data = line.clone().into_bytes();
        data.extend_from_slice(b"\r\n");
        self.send(&data);
        if !line.is_empty() && self.history.last() != Some(&line) {
            self.history.push(line);
        }
        self.hist_pos = None;
    }

    pub fn history_step(&mut self, up: bool) {
        if self.history.is_empty() {
            return;
        }
        let n = self.history.len();
        let pos = match (self.hist_pos, up) {
            (None, true) => n - 1,
            (None, false) => return,
            (Some(p), true) => p.saturating_sub(1),
            (Some(p), false) if p + 1 >= n => {
                self.hist_pos = None;
                self.input.clear();
                return;
            }
            (Some(p), false) => p + 1,
        };
        self.hist_pos = Some(pos);
        self.input = self.history[pos].clone();
    }

    /// Append device output, dropping terminal escape sequences (CircuitPython
    /// sets the window title with OSC sequences) and applying backspaces.
    fn feed(&mut self, bytes: &[u8]) {
        let s = String::from_utf8_lossy(bytes);
        for ch in s.chars() {
            self.esc = match (self.esc, ch) {
                (EscState::Text, '\u{1b}') => EscState::Esc,
                (EscState::Text, '\r') => EscState::Text,
                (EscState::Text, '\u{8}') => {
                    if !self.text.ends_with('\n') {
                        self.text.pop();
                    }
                    EscState::Text
                }
                (EscState::Text, c) => {
                    if c == '\n' || c == '\t' || !c.is_control() {
                        self.text.push(c);
                    }
                    EscState::Text
                }
                (EscState::Esc, '[') => EscState::Csi,
                (EscState::Esc, ']') => EscState::Osc,
                (EscState::Esc, _) => EscState::Text,
                (EscState::Csi, c) if c.is_ascii_alphabetic() || c == '~' => EscState::Text,
                (EscState::Csi, _) => EscState::Csi,
                (EscState::Osc, '\u{7}') => EscState::Text,
                (EscState::Osc, '\u{1b}') => EscState::OscEsc,
                (EscState::Osc, _) => EscState::Osc,
                (EscState::OscEsc, _) => EscState::Text,
            };
        }
        const MAX: usize = 200_000;
        if self.text.len() > MAX {
            let cut = self.text.len() - MAX;
            let cut = self.text.char_indices().map(|(i, _)| i).find(|&i| i >= cut).unwrap_or(cut);
            self.text.drain(..cut);
        }
    }
}

/// Find the OS serial port belonging to the attached board.
fn find_port(vid_pid: Option<(u16, u16)>) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let _ = vid_pid;
        pd_emu::hostinfo::serial_port()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let (vid, pid) = vid_pid?;
        serialport::available_ports().ok()?.into_iter().find_map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) if u.vid == vid && u.pid == pid => Some(p.port_name),
            _ => None,
        })
    }
}
