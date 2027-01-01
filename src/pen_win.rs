//! Windows pen barrel-button / eraser detection.
//!
//! winit 0.30 turns pens into touch/pointer events and drops the `POINTER_PEN_INFO` flags, so the
//! pen's side button (barrel button = 触控笔右键) and eraser tail never reach egui. We subclass
//! the app window's WndProc and peek at `WM_POINTER*` messages: when the pointer is a pen
//! (`GetPointerType == PT_PEN`), `GetPointerPenInfo` gives `penFlags` with `PEN_FLAG_BARREL`,
//! `PEN_FLAG_INVERTED` and `PEN_FLAG_ERASER`. All messages are still forwarded to the original
//! WndProc, so normal mouse / touch / pen drawing is unaffected.
#![cfg(windows)]

use std::sync::atomic::Ordering;

const PEN_FLAG_BARREL: u32 = 0x1;
const PEN_FLAG_INVERTED: u32 = 0x2;
const PEN_FLAG_ERASER: u32 = 0x4;
const PEN_MASK_TILT_X: u32 = 0x10;
const PEN_MASK_TILT_Y: u32 = 0x20;
const PT_PEN: i32 = 3;
const WM_POINTERUPDATE: u32 = 0x0245;
const WM_POINTERDOWN: u32 = 0x0246;
const WM_POINTERUP: u32 = 0x0247;
const GWLP_WNDPROC: i32 = -4;

type WndProc = unsafe extern "system" fn(isize, u32, usize, isize) -> isize;

#[link(name = "user32")]
extern "system" {
    fn GetPointerType(pointer_id: u32, pointer_type: *mut i32) -> i32;
    fn GetPointerPenInfo(pointer_id: u32, info: *mut PenInfo) -> i32;
    fn SetWindowLongPtrW(hwnd: isize, index: i32, new_long: isize) -> isize;
    fn CallWindowProcW(prev: isize, hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
}

/// Layout of Win32 `POINTER_PEN_INFO` (POINTER_INFO + pen fields).
#[repr(C)]
struct PointerInfo {
    pointer_type: u32,
    pointer_id: u32,
    frame_id: u32,
    pointer_flags: u32,
    source_device: isize,
    hwnd_target: isize,
    pt_pixel_location: [i32; 2],
    pt_himetric_location: [i32; 2],
    pt_pixel_location_raw: [i32; 2],
    pt_himetric_location_raw: [i32; 2],
    dw_time: u32,
    history_count: u32,
    input_data: i32,
    key_states: u32,
    performance_count: u64,
    button_change_type: u32,
}

#[repr(C)]
struct PenInfo {
    pointer_info: PointerInfo,
    pen_flags: u32,
    pen_mask: u32,
    pressure: u32,
    rotation: u32,
    tilt_x: i32,
    tilt_y: i32,
}

static mut OLD_PROC: isize = 0;

unsafe extern "system" fn subclass_proc(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize {
    if msg == WM_POINTERUPDATE || msg == WM_POINTERDOWN || msg == WM_POINTERUP {
        let id = (wparam & 0xFFFF) as u32;
        let mut ptype: i32 = 0;
        if GetPointerType(id, &mut ptype) != 0 && ptype == PT_PEN {
            let mut info: PenInfo = std::mem::zeroed();
            if GetPointerPenInfo(id, &mut info) != 0 {
                let flags = info.pen_flags;
                let barrel = (flags & PEN_FLAG_BARREL) != 0;
                let eraser = (flags & (PEN_FLAG_INVERTED | PEN_FLAG_ERASER)) != 0;
                let prev = crate::tablet::WIN_BARREL.swap(barrel, Ordering::SeqCst);
                if barrel && !prev && crate::tablet::SIDE1_MODE.load(Ordering::Relaxed) == 0 {
                    crate::tablet::RIGHT_PRESSES.fetch_add(1, Ordering::SeqCst);
                }
                if barrel != prev {
                    crate::tablet::PEN_EXTRA_SEEN.store(true, Ordering::Relaxed);
                }
                let prev_e = crate::tablet::WIN_ERASER.swap(eraser, Ordering::SeqCst);
                if eraser != prev_e {
                    crate::tablet::PEN_EXTRA_SEEN.store(true, Ordering::Relaxed);
                }
                // Tilt (倾斜): degrees, -90..90. Only trust the axis when its mask bit is set.
                let has_x = info.pen_mask & PEN_MASK_TILT_X != 0;
                let has_y = info.pen_mask & PEN_MASK_TILT_Y != 0;
                if has_x || has_y {
                    let tx = if has_x { info.tilt_x as f32 } else { 0.0 };
                    let ty = if has_y { info.tilt_y as f32 } else { 0.0 };
                    crate::tablet::set_device_tilt(tx, ty);
                }
            }
        }
    }
    if OLD_PROC != 0 {
        CallWindowProcW(OLD_PROC, hwnd, msg, wparam, lparam)
    } else {
        0
    }
}

/// Install the WndProc subclass for the given HWND (idempotent).
pub fn install(hwnd: isize) {
    if hwnd == 0 || unsafe { OLD_PROC } != 0 {
        return;
    }
    unsafe {
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, subclass_proc as usize as isize);
        if prev != 0 {
            OLD_PROC = prev;
        }
    }
}
