//! Tablet / stylus pressure source.
//!
//! * Windows: winit translates `WM_POINTER` pen packets into touch events with a normalised
//!   `force`; egui-winit forwards that as `egui::Event::Touch { force: Some(..) }`. The canvas
//!   input handler passes the latest value to [`set_device_pressure`] every frame.
//! * Linux/X11: the X server does not expose pressure through winit, so a small background
//!   thread reads `ABS_PRESSURE` events straight from the pen's evdev node (if one exists).
//! * No tablet attached: [`device_pressure`] returns `None` and the caller uses mouse pressure 1.0.

use std::sync::atomic::{AtomicI32, Ordering};

/// Latest device pressure encoded as `round(p * 10000)`; `-1` = no pen data.
static PRESSURE: AtomicI32 = AtomicI32::new(-1);

/// True once a tablet / pen source has reported at least one pressure value since launch.
static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_device_pressure(p: Option<f32>) {
    match p {
        Some(v) => {
            let v = v.clamp(0.0, 1.0);
            PRESSURE.store((v * 10000.0).round() as i32, Ordering::Relaxed);
            if v > 0.001 {
                SEEN.store(true, Ordering::Relaxed);
            }
        }
        None => {
            PRESSURE.store(-1, Ordering::Relaxed);
        }
    }
}

/// Latest pressure reported by the platform pen backend, if any.
pub fn device_pressure() -> Option<f32> {
    let v = PRESSURE.load(Ordering::Relaxed);
    if v < 0 {
        None
    } else {
        Some(v as f32 / 10000.0)
    }
}

/// Record that a pen event was observed (called by the egui Touch-force path on Windows).
pub fn note_seen() {
    SEEN.store(true, Ordering::Relaxed);
}

/// Whether pen pressure data has been observed during this session.
pub fn device_seen() -> bool {
    SEEN.load(Ordering::Relaxed)
}

/// Start the platform-specific pressure reader (idempotent, safe to call on any OS).
pub fn start_backend() {
    #[cfg(target_os = "linux")]
    {
        linux::start();
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::sync::atomic::{AtomicBool, Ordering};

    static STARTED: AtomicBool = AtomicBool::new(false);

    pub fn start() {
        if STARTED.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("sketchcraft-tablet".into())
            .spawn(|| {
                if let Some((mut file, max)) = open_pen_device() {
                    let mut buf = [0u8; 24];
                    loop {
                        // read_exact handles partial reads; on device unplug it errors and we stop.
                        if file.read_exact(&mut buf).is_err() {
                            break;
                        }
                        if let Some(ev) = parse_input_event(&buf) {
                            match ev {
                                PenEvent::Pressure(v) => {
                                    let p = (v as f32 / max.max(1) as f32).clamp(0.0, 1.0);
                                    if p > 0.0005 {
                                        super::set_device_pressure(Some(p));
                                    } else {
                                        super::set_device_pressure(None);
                                    }
                                }
                                PenEvent::Lift => super::set_device_pressure(None),
                                PenEvent::Ignore => {}
                            }
                        }
                    }
                    super::set_device_pressure(None);
                }
            });
    }

    /// Decode one 64-bit little-endian `struct input_event` record.
    pub enum PenEvent {
        Pressure(i32),
        Lift,
        Ignore,
    }

    pub fn parse_input_event(b: &[u8]) -> Option<PenEvent> {
        if b.len() < 24 {
            return None;
        }
        let ty = u16::from_le_bytes([b[16], b[17]]);
        let code = u16::from_le_bytes([b[18], b[19]]);
        let val = i32::from_le_bytes([b[20], b[21], b[22], b[23]]);
        const EV_ABS: u16 = 3;
        const EV_KEY: u16 = 1;
        const ABS_PRESSURE: u16 = 0x18;
        const BTN_TOOL_PEN: u16 = 0x140;
        const BTN_TOUCH: u16 = 0x14a;
        match (ty, code) {
            (EV_ABS, ABS_PRESSURE) => Some(PenEvent::Pressure(val)),
            (EV_KEY, BTN_TOOL_PEN) | (EV_KEY, BTN_TOUCH) if val == 0 => Some(PenEvent::Lift),
            _ => Some(PenEvent::Ignore),
        }
    }

    /// Parse `/proc/bus/input/devices` and return the event node of the first pen tablet.
    pub fn pick_pen_device(proc_text: &str) -> Option<String> {
        for block in proc_text.split("\n\n") {
            let mut name = String::new();
            let mut event: Option<String> = None;
            let mut abs_words: Vec<u64> = Vec::new();
            let mut key_words: Vec<u64> = Vec::new();
            for line in block.lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("N: Name=") {
                    name = rest.trim_matches('"').to_lowercase();
                } else if let Some(rest) = line.strip_prefix("H: Handlers=") {
                    for tok in rest.split_whitespace() {
                        if tok.starts_with("event") {
                            event = Some(tok.to_string());
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("B: ABS=") {
                    abs_words = rest
                        .split_whitespace()
                        .filter_map(|w| u64::from_str_radix(w, 16).ok())
                        .collect();
                } else if let Some(rest) = line.strip_prefix("B: KEY=") {
                    key_words = rest
                        .split_whitespace()
                        .filter_map(|w| u64::from_str_radix(w, 16).ok())
                        .collect();
                }
            }
            let Some(ev) = event else { continue };
            // Bitmaps are printed from the most-significant word down to word 0.
            let bit = |words: &[u64], code: u32| -> bool {
                let n = words.len() as u32;
                let word_idx_from_low = code / 64;
                if word_idx_from_low >= n {
                    return false;
                }
                let w = words[(n - 1 - word_idx_from_low) as usize];
                (w >> (code % 64)) & 1 == 1
            };
            let has_pressure = bit(&abs_words, 0x18); // ABS_PRESSURE
            let has_pen_btn = bit(&key_words, 0x140) || bit(&key_words, 0x14b); // BTN_TOOL_PEN / BTN_STYLUS
            let name_hint = ["pen", "stylus", "tablet", "wacom", "huion", "xp-pen", "ugee", "gaomon"]
                .iter()
                .any(|k| name.contains(k));
            let touch_hint = name.contains("touchscreen") || name.contains("touch pad");
            if has_pressure && (has_pen_btn || name_hint) && !touch_hint {
                return Some(format!("/dev/input/{ev}"));
            }
        }
        None
    }

    fn open_pen_device() -> Option<(File, i32)> {
        let text = std::fs::read_to_string("/proc/bus/input/devices").ok()?;
        let path = pick_pen_device(&text)?;
        let file = File::open(&path).ok()?;
        let max = abs_max(file.as_raw_fd(), 0x18).unwrap_or(2048);
        Some((file, max))
    }

    #[repr(C)]
    struct InputAbsInfo {
        value: i32,
        minimum: i32,
        maximum: i32,
        fuzz: i32,
        flat: i32,
        resolution: i32,
    }

    extern "C" {
        fn ioctl(fd: i32, request: u64, ...) -> i32;
    }

    /// Query the maximum value for an absolute axis (`EVIOCGABS(code)`).
    fn abs_max(fd: i32, code: u16) -> Option<i32> {
        let size = std::mem::size_of::<InputAbsInfo>() as u64;
        let req: u64 = (2 << 30) | (size << 16) | (0x45 << 8) | (0x40 + code as u64);
        let mut info = InputAbsInfo { value: 0, minimum: 0, maximum: 0, fuzz: 0, flat: 0, resolution: 0 };
        let r = unsafe { ioctl(fd, req, &mut info as *mut InputAbsInfo) };
        if r >= 0 && info.maximum > 0 {
            Some(info.maximum)
        } else {
            None
        }
    }
}

/// Test hook for the Linux `/proc/bus/input/devices` parser.
#[cfg(target_os = "linux")]
pub fn linux_pick_pen_device(proc_text: &str) -> Option<String> {
    linux::pick_pen_device(proc_text)
}
