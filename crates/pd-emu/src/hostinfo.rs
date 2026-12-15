//! What the host operating system turned the attached board into
//! (`/dev/ttyACM0`, a disk, a camera...). Linux only: read from sysfs.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsDevice {
    /// "Serial port", "Disk", "Camera", "Input", "Sound", "HID"
    pub kind: &'static str,
    /// e.g. `/dev/ttyACM0`
    pub path: String,
    pub detail: String,
}

/// Devices created by the kernel for the board attached through vhci_hcd.
#[must_use]
pub fn os_devices() -> Vec<OsDevice> {
    #[cfg(target_os = "linux")]
    {
        linux::scan()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

/// Path of the board's first CDC serial port, if the OS created one.
#[must_use]
pub fn serial_port() -> Option<String> {
    os_devices().into_iter().find(|d| d.kind == "Serial port").map(|d| d.path)
}

/// Running inside Windows Subsystem for Linux?
#[must_use]
pub fn is_wsl() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|r| r.to_lowercase().contains("microsoft"))
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::OsDevice;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn through_vhci(p: &Path) -> bool {
        fs::canonicalize(p).map(|r| r.to_string_lossy().contains("vhci_hcd")).unwrap_or(false)
    }

    fn read(p: impl AsRef<Path>) -> String {
        fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
    }

    fn entries(dir: &str) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = fs::read_dir(dir)
            .map(|d| d.filter_map(Result::ok).map(|e| e.path()).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    pub(super) fn scan() -> Vec<OsDevice> {
        let mut out = Vec::new();
        for p in entries("/sys/class/tty") {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if (name.starts_with("ttyACM") || name.starts_with("ttyUSB")) && through_vhci(&p.join("device")) {
                out.push(OsDevice { kind: "Serial port", path: format!("/dev/{name}"), detail: "USB CDC".into() });
            }
        }
        let labels: Vec<(String, String)> = entries("/dev/disk/by-label")
            .into_iter()
            .filter_map(|l| {
                let target = fs::canonicalize(&l).ok()?;
                Some((target.file_name()?.to_string_lossy().to_string(), l.file_name()?.to_string_lossy().replace("\\x20", " ")))
            })
            .collect();
        for p in entries("/sys/block") {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if !through_vhci(&p.join("device")) {
                continue;
            }
            let sectors: u64 = read(p.join("size")).parse().unwrap_or(0);
            if sectors == 0 {
                continue; // e.g. CircuitPython's empty SD-card LUN
            }
            let label = labels
                .iter()
                .find(|(dev, _)| dev == &name || dev.starts_with(&name))
                .map(|(_, l)| format!(" \"{l}\""))
                .unwrap_or_default();
            out.push(OsDevice {
                kind: "Disk",
                path: format!("/dev/{name}"),
                detail: format!("{}{label}", human(sectors * 512)),
            });
        }
        for p in entries("/sys/class/video4linux") {
            if through_vhci(&p.join("device")) {
                let name = p.file_name().unwrap().to_string_lossy().to_string();
                out.push(OsDevice { kind: "Camera", path: format!("/dev/{name}"), detail: read(p.join("name")) });
            }
        }
        for p in entries("/sys/class/input") {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if name.starts_with("event") && through_vhci(&p.join("device")) {
                out.push(OsDevice { kind: "Input", path: format!("/dev/input/{name}"), detail: read(p.join("device/name")) });
            }
        }
        for p in entries("/sys/class/sound") {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if name.starts_with("card") && through_vhci(&p.join("device")) {
                out.push(OsDevice { kind: "Sound/MIDI", path: format!("/dev/snd ({name})"), detail: read(p.join("id")) });
            }
        }
        out
    }

    fn human(bytes: u64) -> String {
        if bytes >= 1 << 30 {
            format!("{:.1} GB", bytes as f64 / f64::from(1u32 << 30))
        } else if bytes >= 1 << 20 {
            format!("{:.1} MB", bytes as f64 / f64::from(1u32 << 20))
        } else {
            format!("{} KB", bytes / 1024)
        }
    }
}
