use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{AttachStatus, Attacher};

fn client_candidates(home: Option<PathBuf>) -> impl Iterator<Item = PathBuf> {
    std::iter::once(PathBuf::from(
        "/Applications/usbip.app/Contents/MacOS/usbip-macos",
    ))
    .chain(home.map(|h| h.join("Applications/usbip.app/Contents/MacOS/usbip-macos")))
}

fn client_exe() -> Option<PathBuf> {
    client_candidates(std::env::var_os("HOME").map(PathBuf::from)).find(|p| p.is_file())
}

pub(super) fn platform_unsupported() -> Option<String> {
    client_exe().is_none().then(|| {
        "Install the signed usbip.app from https://github.com/karstx/usbip-macos/releases \
         in /Applications or ~/Applications, then restart the emulator. No sudo or SIP changes needed."
            .into()
    })
}

fn attach_command(exe: PathBuf, port: u16) -> Command {
    let mut command = Command::new(exe);
    command.args([
        "-r",
        "127.0.0.1",
        "--tcp-port",
        &port.to_string(),
        "attach",
        "--busid",
        crate::usbip::BUSID,
    ]);
    command
}

#[derive(Default)]
pub(super) struct Client {
    child: Option<Child>,
    stderr: Option<JoinHandle<String>>,
}

impl Client {
    fn start(&mut self, mut command: Command) -> std::io::Result<()> {
        self.stop();
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stderr = child.stderr.take().expect("piped");
        self.stderr = Some(thread::spawn(move || {
            let mut diagnostic = Vec::new();
            let mut buf = [0; 1024];
            while let Ok(n) = stderr.read(&mut buf) {
                if n == 0 {
                    break;
                }
                diagnostic.extend_from_slice(&buf[..n]);
                if diagnostic.len() > 4096 {
                    diagnostic.drain(..diagnostic.len() - 4096);
                }
            }
            String::from_utf8_lossy(&diagnostic).trim().to_string()
        }));
        self.child = Some(child);
        Ok(())
    }

    pub(super) fn poll(&mut self) -> Option<String> {
        let child = self.child.as_mut()?;
        match child.try_wait() {
            Ok(None) => None,
            Ok(Some(exit)) => {
                self.child = None;
                let diagnostic = self
                    .stderr
                    .take()
                    .and_then(|t| t.join().ok())
                    .unwrap_or_default();
                Some(
                    format!("usbip-macos exited ({exit}). {diagnostic}")
                        .trim()
                        .to_string(),
                )
            }
            Err(error) => {
                let diagnostic = format!("Couldn't monitor usbip-macos: {error}");
                self.stop();
                Some(diagnostic)
            }
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            // The client handles SIGTERM by disconnecting its virtual controller.
            if matches!(child.try_wait(), Ok(None)) {
                unsafe extern "C" {
                    fn kill(pid: i32, signal: i32) -> i32;
                }
                // SAFETY: this is our unreaped child PID; SIGTERM is 15 on macOS.
                unsafe {
                    kill(child.id() as i32, 15);
                }
                let deadline = Instant::now() + Duration::from_millis(1500);
                while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(10));
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(stderr) = self.stderr.take() {
            let _ = stderr.join();
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Attacher {
    #[must_use]
    pub fn needs_password(&self) -> bool {
        false
    }

    #[must_use]
    pub fn helper_running(&mut self) -> bool {
        true
    }

    pub fn start_helper(&mut self, _password: Option<&str>) -> anyhow::Result<()> {
        Ok(())
    }

    pub fn attach(&mut self, port: u16) -> anyhow::Result<()> {
        let exe =
            client_exe().ok_or_else(|| anyhow::anyhow!("The signed usbip.app is not installed"))?;
        let result = self.client.lock().start(attach_command(exe, port));
        match result {
            Ok(()) => {
                *self.status.lock() = AttachStatus::Working("Connecting with usbip-macos".into());
                Ok(())
            }
            Err(error) => {
                *self.status.lock() =
                    AttachStatus::Failed(format!("Couldn't start usbip-macos: {error}"));
                Err(error.into())
            }
        }
    }

    pub fn stop(&mut self) {
        self.client.lock().stop();
        self.last_generation = 0;
        *self.status.lock() =
            platform_unsupported().map_or(AttachStatus::Idle, AttachStatus::Unsupported);
    }
}

#[cfg(test)]
mod tests;
