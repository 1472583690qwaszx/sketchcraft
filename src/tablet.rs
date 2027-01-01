//! Tablet / stylus pressure source.
//!
//! * Windows: winit translates `WM_POINTER` pen packets into touch events with a normalised
//!   `force`; egui-winit forwards that as `egui::Event::Touch { force: Some(..) }`. The canvas
//!   input handler passes the latest value to [`set_device_pressure`] every frame.
//! * Linux/X11: the X server does not expose pressure through winit, so a small background
//!   thread reads `ABS_PRESSURE` events straight from the pen's evdev node (if one exists).
//! * No tablet attached: [`device_pressure`] returns `None` and the caller uses mouse pressure 1.0.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU8, Ordering};

/// Latest device pressure encoded as `round(p * 10000)`; `-1` = no pen data.
static PRESSURE: AtomicI32 = AtomicI32::new(-1);

/// Latest pen tilt in degrees ×100 (x = left/right, y = front/back); `i32::MIN` = no tilt data.
static TILT_X: AtomicI32 = AtomicI32::new(i32::MIN);
static TILT_Y: AtomicI32 = AtomicI32::new(i32::MIN);

/// True once a tablet / pen source has reported at least one pressure value since launch.
static SEEN: AtomicBool = AtomicBool::new(false);

// ---- round-12: pen side buttons / eraser (触控笔侧键、橡皮擦) ----
/// Behaviour assigned to the pen's two side buttons: 0 = right click (opens puck rings / menus),
/// 1 = temporary eraser, 2 = ignored. Default: button 1 = right click, button 2 = eraser.
pub(crate) static SIDE1_MODE: AtomicU8 = AtomicU8::new(0);
pub(crate) static SIDE2_MODE: AtomicU8 = AtomicU8::new(1);
/// Whether the eraser tip (笔尾) automatically switches to the eraser tool.
pub(crate) static ERASER_AUTO: AtomicBool = AtomicBool::new(true);
/// Live side-button state (set by the platform readers).
pub(crate) static SIDE1_DOWN: AtomicBool = AtomicBool::new(false);
pub(crate) static SIDE2_DOWN: AtomicBool = AtomicBool::new(false);
/// Live eraser-tip state (BTN_TOOL_RUBBER on Linux, PEN_FLAG_INVERTED/ERASER on Windows).
pub(crate) static ERASER_TIP: AtomicBool = AtomicBool::new(false);
/// Incremented on every right-click press coming from the pen (consumed by the UI loop).
pub(crate) static RIGHT_PRESSES: AtomicU32 = AtomicU32::new(0);
/// Windows WM_POINTER barrel button state.
pub(crate) static WIN_BARREL: AtomicBool = AtomicBool::new(false);
/// Windows WM_POINTER eraser (inverted) pen flag.
pub(crate) static WIN_ERASER: AtomicBool = AtomicBool::new(false);
/// True once any pen side button / eraser data was observed.
pub(crate) static PEN_EXTRA_SEEN: AtomicBool = AtomicBool::new(false);

/// Configure how pen side buttons and the eraser tip behave (called from preferences / startup).
pub fn configure(side1: u8, side2: u8, eraser_auto: bool) {
    SIDE1_MODE.store(side1.min(2), Ordering::Relaxed);
    SIDE2_MODE.store(side2.min(2), Ordering::Relaxed);
    ERASER_AUTO.store(eraser_auto, Ordering::Relaxed);
}

/// Take a pending synthetic right-click press produced by the pen (one-shot).
pub fn take_pen_right_press() -> bool {
    RIGHT_PRESSES.swap(0, Ordering::SeqCst) > 0
}

/// Whether the pen's right-click button is currently held down.
pub fn pen_right_held() -> bool {
    let side = (SIDE1_DOWN.load(Ordering::Relaxed) && SIDE1_MODE.load(Ordering::Relaxed) == 0)
        || (SIDE2_DOWN.load(Ordering::Relaxed) && SIDE2_MODE.load(Ordering::Relaxed) == 0);
    side || (WIN_BARREL.load(Ordering::Relaxed) && SIDE1_MODE.load(Ordering::Relaxed) == 0)
}

/// Whether an eraser (pen tail / side button mapped to eraser / Windows inverted pen) is active.
pub fn pen_eraser_active() -> bool {
    let auto = ERASER_AUTO.load(Ordering::Relaxed);
    (auto && ERASER_TIP.load(Ordering::Relaxed))
        || (auto && WIN_ERASER.load(Ordering::Relaxed))
        || (SIDE1_DOWN.load(Ordering::Relaxed) && SIDE1_MODE.load(Ordering::Relaxed) == 1)
        || (SIDE2_DOWN.load(Ordering::Relaxed) && SIDE2_MODE.load(Ordering::Relaxed) == 1)
        || (WIN_BARREL.load(Ordering::Relaxed) && SIDE1_MODE.load(Ordering::Relaxed) == 1)
}

/// Raw side-button state for the preferences read-out.
pub fn side_buttons_down() -> (bool, bool) {
    (SIDE1_DOWN.load(Ordering::Relaxed), SIDE2_DOWN.load(Ordering::Relaxed))
}

/// True when a side button / eraser tip has ever been observed this session.
pub fn extra_seen() -> bool {
    PEN_EXTRA_SEEN.load(Ordering::Relaxed)
}

#[cfg(any(target_os = "linux", windows))]
fn note_button(which: u8, down: bool) {
    let flag = if which == 0 { &SIDE1_DOWN } else { &SIDE2_DOWN };
    let was = flag.swap(down, Ordering::SeqCst);
    if down && !was {
        let mode = if which == 0 { SIDE1_MODE.load(Ordering::Relaxed) } else { SIDE2_MODE.load(Ordering::Relaxed) };
        if mode == 0 {
            RIGHT_PRESSES.fetch_add(1, Ordering::SeqCst);
        }
    }
    PEN_EXTRA_SEEN.store(true, Ordering::Relaxed);
}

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

/// Record the pen tilt in degrees (Linux: ABS_TILT_X/Y, Windows: POINTER_PEN_INFO tiltX/tiltY).
pub fn set_device_tilt(x_deg: f32, y_deg: f32) {
    TILT_X.store((x_deg.clamp(-90.0, 90.0) * 100.0) as i32, Ordering::Relaxed);
    TILT_Y.store((y_deg.clamp(-90.0, 90.0) * 100.0) as i32, Ordering::Relaxed);
    SEEN.store(true, Ordering::Relaxed);
}

/// Forget the current tilt (pen lifted / left proximity).
pub fn clear_device_tilt() {
    TILT_X.store(i32::MIN, Ordering::Relaxed);
    TILT_Y.store(i32::MIN, Ordering::Relaxed);
}

/// Latest pen tilt in degrees `(x, y)` if the device reports one (uses `set_device_tilt`).
pub fn device_tilt() -> Option<(f32, f32)> {
    let x = TILT_X.load(Ordering::Relaxed);
    let y = TILT_Y.load(Ordering::Relaxed);
    if x == i32::MIN && y == i32::MIN {
        None
    } else {
        Some((x as f32 / 100.0, y as f32 / 100.0))
    }
}

/// Whether the device has reported tilt during this session.
pub fn tilt_seen() -> bool {
    TILT_X.load(Ordering::Relaxed) != i32::MIN || TILT_Y.load(Ordering::Relaxed) != i32::MIN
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
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        // No platform pen reader: nothing to start.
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
                    let mut tilt_x = 0.0f32;
                    let mut tilt_y = 0.0f32;
                    let mut tilt_known = false;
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
                                PenEvent::TiltX(v) => {
                                    tilt_x = v as f32;
                                    tilt_known = true;
                                    super::set_device_tilt(tilt_x, tilt_y);
                                }
                                PenEvent::TiltY(v) => {
                                    tilt_y = v as f32;
                                    tilt_known = true;
                                    super::set_device_tilt(tilt_x, tilt_y);
                                }
                                PenEvent::Lift => {
                                    super::set_device_pressure(None);
                                    super::note_button(0, false);
                                    super::note_button(1, false);
                                    super::ERASER_TIP.store(false, Ordering::Relaxed);
                                    if tilt_known {
                                        tilt_x = 0.0;
                                        tilt_y = 0.0;
                                        super::set_device_tilt(0.0, 0.0);
                                    }
                                }
                                PenEvent::Button(i, down) => super::note_button(i, down),
                                PenEvent::Rubber(on) => {
                                    super::ERASER_TIP.store(on, Ordering::Relaxed);
                                    if on {
                                        super::PEN_EXTRA_SEEN.store(true, Ordering::Relaxed);
                                    }
                                }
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
        /// ABS_TILT_X / ABS_TILT_Y value in degrees (wacom: -64..63).
        TiltX(i32),
        TiltY(i32),
        Lift,
        /// Side button `i` (0 = BTN_STYLUS 第一侧键, 1 = BTN_STYLUS2 第二侧键) pressed/released.
        Button(u8, bool),
        /// Eraser tip (BTN_TOOL_RUBBER) entered / left proximity.
        Rubber(bool),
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
        const ABS_TILT_X: u16 = 0x1a;
        const ABS_TILT_Y: u16 = 0x1b;
        const BTN_TOOL_PEN: u16 = 0x140;
        const BTN_TOOL_RUBBER: u16 = 0x141;
        const BTN_TOUCH: u16 = 0x14a;
        const BTN_STYLUS: u16 = 0x14b;
        const BTN_STYLUS2: u16 = 0x14c;
        match (ty, code) {
            (EV_ABS, ABS_PRESSURE) => Some(PenEvent::Pressure(val)),
            (EV_ABS, ABS_TILT_X) => Some(PenEvent::TiltX(val)),
            (EV_ABS, ABS_TILT_Y) => Some(PenEvent::TiltY(val)),
            (EV_KEY, BTN_TOOL_PEN) | (EV_KEY, BTN_TOUCH) if val == 0 => Some(PenEvent::Lift),
            (EV_KEY, BTN_STYLUS) => Some(PenEvent::Button(0, val != 0)),
            (EV_KEY, BTN_STYLUS2) => Some(PenEvent::Button(1, val != 0)),
            (EV_KEY, BTN_TOOL_RUBBER) => Some(PenEvent::Rubber(val != 0)),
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

/// Test hook: decode one evdev `input_event` record and tag the parsed variant.
#[cfg(target_os = "linux")]
pub fn linux_parse_event_for_test(b: &[u8]) -> Option<&'static str> {
    match linux::parse_input_event(b)? {
        linux::PenEvent::Pressure(_) => Some("pressure"),
        linux::PenEvent::TiltX(_) => Some("tilt_x"),
        linux::PenEvent::TiltY(_) => Some("tilt_y"),
        linux::PenEvent::Lift => Some("lift"),
        linux::PenEvent::Button(_, _) => Some("button"),
        linux::PenEvent::Rubber(_) => Some("rubber"),
        linux::PenEvent::Ignore => Some("ignore"),
    }
}
