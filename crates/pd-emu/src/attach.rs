//! Getting the operating system to import the exported board.
//!
//! * Linux: the kernel's own USB/IP client (`vhci_hcd`). Attaching needs root,
//!   so the app starts a tiny helper (this same executable with
//!   `--usbip-helper`) through `sudo` once per session; the helper loads the
//!   module, performs `OP_REQ_IMPORT` and hands the socket to the kernel via
//!   `/sys/devices/platform/vhci_hcd.0/attach` - exactly what `usbip attach`
//!   does.
//! * Windows: usbip-win2's `usbip.exe attach`.
//! * macOS: the separately installed, signed usbip-macos app bundle.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::platform_unsupported;

#[cfg(target_os = "linux")]
use std::io::{BufRead, BufReader, Write};
#[cfg(target_os = "linux")]
use std::process::{Child, ChildStdin};
#[cfg(any(target_os = "linux", windows))]
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(target_os = "linux", windows))]
use std::thread;

use parking_lot::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachStatus {
    /// Nothing attempted yet.
    Idle,
    /// Root is needed and no helper is running: ask the user for a password.
    NeedPassword,
    Working(String),
    Attached(String),
    Failed(String),
    /// This machine can't import USB/IP devices; the string says why / what to install.
    Unsupported(String),
}

pub struct Attacher {
    status: Arc<Mutex<AttachStatus>>,
    /// The privileged helper finished starting and accepts commands.
    ready: Arc<AtomicBool>,
    #[cfg(target_os = "linux")]
    helper: Option<(Child, ChildStdin)>,
    #[cfg(target_os = "macos")]
    client: Mutex<macos::Client>,
    pub last_generation: u64,
}

impl Default for Attacher {
    fn default() -> Self {
        Self::new()
    }
}

impl Attacher {
    #[must_use]
    pub fn new() -> Self {
        let a = Self {
            status: Arc::new(Mutex::new(AttachStatus::Idle)),
            ready: Arc::new(AtomicBool::new(cfg!(any(windows, target_os = "macos")))),
            #[cfg(target_os = "linux")]
            helper: None,
            #[cfg(target_os = "macos")]
            client: Mutex::new(macos::Client::default()),
            last_generation: 0,
        };
        if let Some(why) = platform_unsupported() {
            *a.status.lock() = AttachStatus::Unsupported(why);
        }
        a
    }

    #[must_use]
    pub fn status(&self) -> AttachStatus {
        #[cfg(target_os = "macos")]
        if let Some(error) = self.client.lock().poll() {
            *self.status.lock() = AttachStatus::Failed(error);
        }
        self.status.lock().clone()
    }

    pub fn set_status(&self, s: AttachStatus) {
        *self.status.lock() = s;
    }

    /// Whether the helper is up and will accept an attach request.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::Relaxed)
    }
}

// ---------------------------------------------------------------- Linux ----

#[cfg(target_os = "linux")]
fn platform_unsupported() -> Option<String> {
    let has_module = std::path::Path::new("/sys/devices/platform/vhci_hcd.0").exists()
        || std::fs::read_to_string("/proc/modules")
            .map(|m| m.contains("vhci_hcd"))
            .unwrap_or(false)
        || kernel_has_vhci_module();
    if has_module {
        None
    } else {
        Some(
            "This Linux kernel has no USB/IP client (vhci-hcd). Install your distro's \
             linux-modules-extra / usbip package."
                .into(),
        )
    }
}

#[cfg(target_os = "linux")]
fn kernel_has_vhci_module() -> bool {
    let Ok(rel) = std::fs::read_to_string("/proc/sys/kernel/osrelease") else {
        return false;
    };
    let dir = format!("/lib/modules/{}/", rel.trim());
    std::process::Command::new("find")
        .args([&dir, "-name", "vhci-hcd.ko*"])
        .output()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
impl Attacher {
    /// Whether attaching will need a password (no helper yet and sudo would ask).
    #[must_use]
    pub fn needs_password(&self) -> bool {
        if self.helper.is_some() || is_root() {
            return false;
        }
        !Command::new("sudo")
            .args(["-n", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    #[must_use]
    pub fn helper_running(&mut self) -> bool {
        if let Some((child, _)) = &mut self.helper {
            if let Ok(Some(_)) = child.try_wait() {
                self.helper = None;
            }
        }
        self.helper.is_some()
    }

    /// Start the root helper. `password` is fed to `sudo -S`.
    pub fn start_helper(&mut self, password: Option<&str>) -> anyhow::Result<()> {
        if self.helper_running() {
            return Ok(());
        }
        let exe = std::env::current_exe()?;
        let mut cmd = if is_root() {
            let mut c = Command::new(&exe);
            c.arg("--usbip-helper");
            c
        } else {
            let mut c = Command::new("sudo");
            c.args(["-S", "-p", "", "--"]).arg(&exe).arg("--usbip-helper");
            c
        };
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().expect("piped");
        if let Some(pw) = password {
            stdin.write_all(pw.as_bytes())?;
            stdin.write_all(b"\n")?;
        }
        stdin.flush()?;
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let status = Arc::clone(&self.status);
        let ready = Arc::clone(&self.ready);
        ready.store(false, Ordering::Relaxed);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let mut s = status.lock();
                if let Some(rest) = line.strip_prefix("ok ") {
                    *s = AttachStatus::Attached(rest.to_string());
                } else if let Some(rest) = line.strip_prefix("err ") {
                    *s = AttachStatus::Failed(rest.to_string());
                } else if let Some(rest) = line.strip_prefix("info ") {
                    if rest.contains("ready") {
                        ready.store(true, Ordering::Relaxed);
                    }
                    *s = AttachStatus::Working(rest.to_string());
                }
            }
            ready.store(false, Ordering::Relaxed);
        });
        let status = Arc::clone(&self.status);
        thread::spawn(move || {
            let mut text = String::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(line.trim());
                let lower = text.to_lowercase();
                if lower.contains("incorrect password") || lower.contains("sorry, try again")
                    || lower.contains("no password was provided")
                {
                    *status.lock() = AttachStatus::Failed("Wrong password".into());
                } else if lower.contains("not in the sudoers") {
                    *status.lock() =
                        AttachStatus::Failed("Your user isn't allowed to use sudo".into());
                }
            }
        });
        self.helper = Some((child, stdin));
        *self.status.lock() = AttachStatus::Working("Starting USB helper".into());
        Ok(())
    }

    /// Ask the helper to import the device from our USB/IP server.
    pub fn attach(&mut self, port: u16) -> anyhow::Result<()> {
        if !self.helper_running() {
            *self.status.lock() = AttachStatus::NeedPassword;
            anyhow::bail!("helper not running");
        }
        if !self.ready() {
            anyhow::bail!("helper still starting");
        }
        let (_, stdin) = self.helper.as_mut().expect("checked");
        writeln!(stdin, "attach 127.0.0.1 {port} {}", crate::usbip::BUSID)?;
        stdin.flush()?;
        *self.status.lock() = AttachStatus::Working("Attaching to the kernel".into());
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some((mut child, stdin)) = self.helper.take() {
            // EOF makes the helper detach what it attached and exit; if sudo
            // is still waiting for a password it exits too.
            drop(stdin);
            for _ in 0..20 {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                thread::sleep(std::time::Duration::from_millis(25));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        self.ready.store(false, Ordering::Relaxed);
    }
}

#[cfg(target_os = "linux")]
fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions.
    unsafe { libc_geteuid() == 0 }
}

#[cfg(target_os = "linux")]
unsafe extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}

/// Entry point of `--usbip-helper` (runs as root on Linux).
#[cfg(target_os = "linux")]
pub fn run_helper() -> i32 {
    use std::io::stdout;
    use std::net::TcpStream;
    use std::os::unix::io::AsRawFd;

    let say = |s: &str| {
        let mut o = stdout();
        let _ = writeln!(o, "{s}");
        let _ = o.flush();
    };
    if !is_root() {
        say("err helper is not running as root");
        return 1;
    }
    let vhci = std::path::Path::new("/sys/devices/platform/vhci_hcd.0");
    if !vhci.exists() {
        let ok = Command::new("modprobe")
            .arg("vhci-hcd")
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok || !vhci.exists() {
            say("err couldn't load the vhci-hcd kernel module");
            return 1;
        }
    }
    say("info USB helper ready");
    let mut attached: Vec<u32> = Vec::new();
    let stdin = std::io::stdin();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["attach", host, port, busid] => {
                let result = (|| -> anyhow::Result<u32> {
                    let mut sock = TcpStream::connect(format!("{host}:{port}"))?;
                    let devid = crate::usbip::client_import(&mut sock, busid)?;
                    let vport = free_vhci_port(vhci)?;
                    let msg = format!(
                        "{vport} {} {devid} {}",
                        sock.as_raw_fd(),
                        crate::usbip::SPEED_FULL
                    );
                    std::fs::write(vhci.join("attach"), msg)?;
                    Ok(vport)
                })();
                match result {
                    Ok(p) => {
                        attached.push(p);
                        say(&format!("ok port {p}"));
                    }
                    Err(e) => say(&format!("err {e}")),
                }
            }
            ["detach", p] => {
                let _ = std::fs::write(vhci.join("detach"), p);
            }
            _ => {} // e.g. a password line when sudo didn't need one
        }
    }
    // Parent went away: unplug everything we attached.
    for p in attached {
        let _ = std::fs::write(vhci.join("detach"), p.to_string());
    }
    0
}

#[cfg(target_os = "linux")]
fn free_vhci_port(vhci: &std::path::Path) -> anyhow::Result<u32> {
    let status = std::fs::read_to_string(vhci.join("status"))?;
    for line in status.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        // hub port sta spd dev sockfd local_busid
        if cols.len() >= 3 && cols[0] == "hs" && cols[2] == "004" {
            if let Ok(p) = cols[1].parse::<u32>() {
                return Ok(p);
            }
        }
    }
    anyhow::bail!("no free USB/IP port (all vhci ports busy)")
}

// -------------------------------------------------------------- Windows ----

#[cfg(windows)]
fn usbip_exe() -> Option<std::path::PathBuf> {
    let candidates = [
        std::env::var_os("ProgramFiles").map(|p| std::path::Path::new(&p).join("USBip").join("usbip.exe")),
        std::env::var_os("ProgramW6432").map(|p| std::path::Path::new(&p).join("USBip").join("usbip.exe")),
    ];
    for c in candidates.into_iter().flatten() {
        if c.exists() {
            return Some(c);
        }
    }
    // On PATH?
    if Command::new("usbip.exe").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok() {
        return Some("usbip.exe".into());
    }
    None
}

#[cfg(windows)]
fn platform_unsupported() -> Option<String> {
    if usbip_exe().is_some() {
        None
    } else {
        Some("Install usbip-win2 (github.com/vadimgrn/usbip-win2) so Windows can see the board.".into())
    }
}

#[cfg(windows)]
fn usbip_cmd(port: u16, args: &[&str]) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = usbip_exe().ok_or_else(|| std::io::Error::other("usbip-win2 is not installed"))?;
    let mut full = vec!["--tcp-port".to_string(), port.to_string()];
    full.extend(args.iter().map(|a| (*a).to_string()));
    Command::new(exe).args(&full).creation_flags(CREATE_NO_WINDOW).output()
}

#[cfg(windows)]
static WIN_PORT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);

#[cfg(windows)]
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
    /// usbip-win2 keeps re-attaching an attached device by itself (e.g. after
    /// the emulated board resets), so one successful attach per session is
    /// enough; "already attached" counts as success.
    pub fn attach(&mut self, port: u16) -> anyhow::Result<()> {
        if usbip_exe().is_none() {
            anyhow::bail!("usbip-win2 is not installed");
        }
        if WIN_PORT.load(Ordering::Relaxed) == port {
            *self.status.lock() = AttachStatus::Attached("Windows".into());
            return Ok(());
        }
        let status = Arc::clone(&self.status);
        *status.lock() = AttachStatus::Working("Attaching with usbip-win2".into());
        thread::spawn(move || {
            let out = usbip_cmd(port, &["attach", "-r", "127.0.0.1", "-b", crate::usbip::BUSID]);
            let mut s = status.lock();
            *s = match out {
                Ok(o) => {
                    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
                    if o.status.success() || text.to_lowercase().contains("already") {
                        WIN_PORT.store(port, Ordering::Relaxed);
                        AttachStatus::Attached("Windows".into())
                    } else {
                        AttachStatus::Failed(text.trim().to_string())
                    }
                }
                Err(e) => AttachStatus::Failed(e.to_string()),
            };
        });
        Ok(())
    }
    /// Stop usbip-win2's automatic re-attach attempts (unplug / quit).
    pub fn stop(&mut self) {
        let port = WIN_PORT.swap(0, Ordering::Relaxed);
        if port != 0 {
            let _ = usbip_cmd(port, &["attach", "--stop", "-r", "127.0.0.1", "-b", crate::usbip::BUSID]);
            let _ = usbip_cmd(port, &["detach", "--all"]);
        }
    }
}

#[cfg(windows)]
pub fn run_helper() -> i32 {
    0
}

// ---------------------------------------------------------------- other ----

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn platform_unsupported() -> Option<String> {
    Some("This OS has no USB/IP client, so the board can't appear as a real USB device here.".into())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
impl Attacher {
    #[must_use]
    pub fn needs_password(&self) -> bool {
        false
    }
    #[must_use]
    pub fn helper_running(&mut self) -> bool {
        false
    }
    pub fn start_helper(&mut self, _password: Option<&str>) -> anyhow::Result<()> {
        anyhow::bail!("unsupported")
    }
    pub fn attach(&mut self, _port: u16) -> anyhow::Result<()> {
        anyhow::bail!("unsupported")
    }
    pub fn stop(&mut self) {}
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn run_helper() -> i32 {
    1
}
