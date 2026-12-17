//! The calls between the Rust app and `ios/PhotoLight/PhotoLightPhotos.swift`: choosing photos,
//! receiving drops and saving exports to Photos.

// The C boundary with Swift needs `unsafe`; it is kept to this module.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};

use lightcraft_ui_egui::pick::{PickKind, PickRequest};

/// Woken when Swift answers, since an idle app does not draw.
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
/// The answer channel of the photo picker that is up.
static PICK: Mutex<Option<Sender<Vec<String>>>> = Mutex::new(None);
/// Files dropped on the app and not yet handed to it.
static DROPPED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static SLIDER_EVENTS: Mutex<Vec<NativeSliderEvent>> = Mutex::new(Vec::new());
/// The latest Apple Pencil hover: `Some(Some(point))` while hovering, `Some(None)` once it left.
/// Set by the keyboard bar's Done key, taken by the host to end the edit.
static KEYBOARD_DONE: AtomicBool = AtomicBool::new(false);
/// The answer to the first-launch low-memory question: 0 none yet, 1 no, 2 yes.
static LOW_MEMORY_ANSWER: AtomicU8 = AtomicU8::new(0);
/// Set when the app icon's quick action asks to flip low-memory mode.
static LOW_MEMORY_TOGGLE: AtomicBool = AtomicBool::new(false);
/// Set when the system reports a new battery level or state.
static BATTERY_CHANGED: AtomicBool = AtomicBool::new(false);
static HOVER: Mutex<Option<Option<(f32, f32)>>> = Mutex::new(None);

#[derive(Clone, Debug)]
pub struct NativeSliderEvent {
    pub id: String,
    /// A position along the track, 0 to 1 (see `ControlSpec::value_at`), not a control value.
    pub value: f64,
    /// 0 = begin, 1 = update, 2 = commit, 3 = cancel.
    pub phase: u32,
}

#[cfg(target_os = "ios")]
mod swift {
    use std::ffi::c_char;

    unsafe extern "C" {
        pub safe fn photolight_present_picker();
        pub fn photolight_get_seen_version(buffer: *mut c_char, capacity: usize) -> usize;
        pub fn photolight_set_seen_version(version: *const c_char);
        pub safe fn photolight_attach_drop() -> bool;
        /// `path` must be a NUL-terminated string.
        pub fn photolight_save_to_photos(path: *const c_char) -> i32;
        pub fn photolight_begin_native_slider_frame();
        pub fn photolight_sync_native_slider(
            id: *const c_char,
            min: f64,
            max: f64,
            value: f64,
            x: f32,
            y: f32,
            width: f32,
            track_y: f32,
            enabled: i32,
        );
        pub fn photolight_finish_native_slider_frame();
        pub safe fn photolight_attach_hover() -> bool;
        pub safe fn photolight_set_numeric_keyboard(numeric: bool, x: f32, y: f32, width: f32, height: f32) -> bool;
        pub safe fn photolight_low_memory_state() -> i32;
        pub fn photolight_status_text(buffer: *mut u8, capacity: i32) -> i32;
        pub safe fn photolight_battery_percent() -> i32;
        pub safe fn photolight_battery_charging() -> bool;
        pub safe fn photolight_save_low_memory(on: bool);
        pub safe fn photolight_ask_low_memory() -> bool;
        pub safe fn photolight_update_shortcut(on: bool);
        pub safe fn photolight_install_safe_area_hook() -> bool;
        pub safe fn photolight_safe_area_inset(edge: i32) -> f32;
    }
}

/// The startup-tour version persisted by the iOS host in UserDefaults.
pub fn seen_version() -> Option<String> {
    #[cfg(target_os = "ios")]
    {
        let mut buffer = [0 as c_char; 128];
        // SAFETY: Swift writes at most `capacity - 1` bytes and always NUL-terminates.
        let length = unsafe { swift::photolight_get_seen_version(buffer.as_mut_ptr(), buffer.len()) };
        if length == 0 || length >= buffer.len() {
            return None;
        }
        // SAFETY: the Swift function guarantees a NUL-terminated buffer.
        return Some(unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned());
    }
    #[cfg(not(target_os = "ios"))]
    None
}

/// Persist the version after the startup dialog has actually been presented.
pub fn set_seen_version(version: &str) {
    #[cfg(target_os = "ios")]
    if let Ok(version) = std::ffi::CString::new(version) {
        // SAFETY: the string is NUL-terminated and remains alive for the call.
        unsafe { swift::photolight_set_seen_version(version.as_ptr()) };
    }
    #[cfg(not(target_os = "ios"))]
    let _ = version;
}

pub fn set_context(context: egui::Context) {
    let _ = CONTEXT.set(context);
}

fn wake() {
    if let Some(context) = CONTEXT.get() {
        context.request_repaint();
    }
}

/// The app's file picker. Only choosing photos is supported.
pub fn pick(request: PickRequest) -> Result<Receiver<Vec<String>>, String> {
    if request.kind != PickKind::Files || request.filter.is_none_or(|(_, extensions)| extensions != lightcraft_engine::import::EXTENSIONS) {
        return Err("PhotoLight can only choose photos so far".into());
    }
    let (sender, receiver) = channel();
    *PICK.lock().map_err(|e| e.to_string())? = Some(sender);
    #[cfg(target_os = "ios")]
    swift::photolight_present_picker();
    Ok(receiver)
}

/// Accept drops once the window exists. False means try again on a later frame.
pub fn attach_drop() -> bool {
    #[cfg(target_os = "ios")]
    return swift::photolight_attach_drop();
    #[cfg(not(target_os = "ios"))]
    true
}

pub fn take_dropped() -> Vec<PathBuf> {
    DROPPED.lock().map(|mut files| std::mem::take(&mut *files)).unwrap_or_default()
}

/// Synchronize every visible UIKit slider with the current egui layout. `zoom` is egui's zoom factor:
/// UIKit points are egui points times it. The sliders work in positions along the track (0 to 1), so a
/// curved scale (the Kelvin temperature) follows the finger as its painted thumb does.
pub fn sync_sliders(sliders: &[lightcraft_ui_egui::widgets::NativeSlider], zoom: f32) {
    #[cfg(target_os = "ios")]
    {
        // UIKit hides controls not seen in this frame after all visible sliders are synchronized.
        unsafe { swift::photolight_begin_native_slider_frame() };
        for slider in sliders.iter().filter(|slider| slider.rect.width() > 0.0 && slider.rect.height() > 0.0) {
            let Ok(id) = std::ffi::CString::new(slider.id.as_str()) else { continue };
            // SAFETY: the string remains alive for the call; Swift copies it.
            unsafe {
                swift::photolight_sync_native_slider(
                    id.as_ptr(),
                    0.0,
                    1.0,
                    slider.position,
                    slider.rect.min.x * zoom,
                    slider.rect.min.y * zoom,
                    slider.rect.width() * zoom,
                    slider.track_y * zoom,
                    if slider.enabled { 1 } else { 0 },
                );
            }
        }
        unsafe { swift::photolight_finish_native_slider_frame() };
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (sliders, zoom);
}

/// Report Apple Pencil hover to the app. False means try again on a later frame.
pub fn attach_hover() -> bool {
    #[cfg(target_os = "ios")]
    return swift::photolight_attach_hover();
    #[cfg(not(target_os = "ios"))]
    true
}

/// Report no safe area to winit, so the drawable, egui's layout and touches share one coordinate space.
/// False means try again on a later frame.
pub fn hook_safe_area() -> bool {
    #[cfg(target_os = "ios")]
    return swift::photolight_install_safe_area_hook();
    #[cfg(not(target_os = "ios"))]
    true
}

/// The window's real safe area in points, once [`hook_safe_area`] has hidden it from winit.
pub fn safe_area() -> Option<egui::epaint::MarginF32> {
    #[cfg(target_os = "ios")]
    {
        let inset = |edge| swift::photolight_safe_area_inset(edge);
        Some(egui::epaint::MarginF32 { top: inset(0), left: inset(1), bottom: inset(2), right: inset(3) })
    }
    #[cfg(not(target_os = "ios"))]
    None
}

/// Show the number pad beside `field` (x, y, width, height in window points) while `numeric`, and take
/// it away otherwise. False means the view is not ready: try again later.
pub fn set_numeric_keyboard(numeric: bool, field: [f32; 4]) -> bool {
    #[cfg(target_os = "ios")]
    return swift::photolight_set_numeric_keyboard(numeric, field[0], field[1], field[2], field[3]);
    #[cfg(not(target_os = "ios"))]
    {
        let _ = (numeric, field);
        true
    }
}

/// The time and date as the person's settings write them, for the top bar.
pub fn status_text() -> String {
    #[cfg(target_os = "ios")]
    {
        let mut buffer = [0u8; 64];
        // SAFETY: the buffer is 64 bytes and that is the capacity passed; Swift writes at most that many.
        let written = unsafe { swift::photolight_status_text(buffer.as_mut_ptr(), buffer.len() as i32) };
        let len = usize::try_from(written).unwrap_or(0).min(buffer.len());
        return String::from_utf8_lossy(&buffer[..len]).into_owned();
    }
    #[cfg(not(target_os = "ios"))]
    String::new()
}

/// The battery's charge (0 to 100) when known, and whether it is charging.
pub fn battery() -> (Option<u8>, bool) {
    #[cfg(target_os = "ios")]
    {
        let percent = swift::photolight_battery_percent();
        return (u8::try_from(percent).ok().map(|p| p.min(100)), swift::photolight_battery_charging());
    }
    #[cfg(not(target_os = "ios"))]
    (None, false)
}

/// The saved low-memory choice: `None` until the person has been asked or has chosen.
pub fn low_memory_state() -> Option<bool> {
    #[cfg(target_os = "ios")]
    return match swift::photolight_low_memory_state() {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    #[cfg(not(target_os = "ios"))]
    None
}

pub fn save_low_memory(on: bool) {
    #[cfg(target_os = "ios")]
    swift::photolight_save_low_memory(on);
    #[cfg(not(target_os = "ios"))]
    let _ = on;
}

/// Show the first-launch question. False means it could not be shown yet: try again later.
pub fn ask_low_memory() -> bool {
    #[cfg(target_os = "ios")]
    return swift::photolight_ask_low_memory();
    #[cfg(not(target_os = "ios"))]
    false
}

/// Keep the app icon's quick action titled for what it would do now.
pub fn update_shortcut(on: bool) {
    #[cfg(target_os = "ios")]
    swift::photolight_update_shortcut(on);
    #[cfg(not(target_os = "ios"))]
    let _ = on;
}

/// The answer to the first-launch question, once given.
pub fn take_low_memory_answer() -> Option<bool> {
    match LOW_MEMORY_ANSWER.swap(0, Ordering::Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Whether the quick action asked to flip low-memory mode since the last call.
/// Whether the system reported a new battery level or state since the last call.
pub fn take_battery_changed() -> bool {
    BATTERY_CHANGED.swap(false, Ordering::Relaxed)
}

pub fn take_low_memory_toggle() -> bool {
    LOW_MEMORY_TOGGLE.swap(false, Ordering::Relaxed)
}

/// Whether Done was pressed on the keyboard bar since the last call.
pub fn take_keyboard_done() -> bool {
    KEYBOARD_DONE.swap(false, Ordering::Relaxed)
}

/// The pencil's latest hover since the last call.
pub fn take_hover() -> Option<Option<(f32, f32)>> {
    HOVER.lock().ok().and_then(|mut hover| hover.take())
}

/// Drain touch events produced by the native UIKit slider.
pub fn take_slider_events() -> Vec<NativeSliderEvent> {
    SLIDER_EVENTS.lock().map(|mut events| std::mem::take(&mut *events)).unwrap_or_default()
}

/// # Safety
/// `paths` must be null or a NUL-terminated string that stays valid for this call.
unsafe fn lines(paths: *const c_char) -> Vec<String> {
    if paths.is_null() {
        return Vec::new();
    }
    // SAFETY: not null, and NUL-terminated by this function's contract.
    let text = unsafe { CStr::from_ptr(paths) }.to_string_lossy();
    text.lines().filter(|line| !line.is_empty()).map(str::to_string).collect()
}

/// Swift's answer from the photo picker; an empty string means cancelled.
///
/// # Safety
/// `paths` must be null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn photolight_picked(paths: *const c_char) {
    // SAFETY: the caller's contract is the one `lines` asks for.
    let paths = unsafe { lines(paths) };
    if let Some(sender) = PICK.lock().ok().and_then(|mut pick| pick.take()) {
        let _ = sender.send(paths);
    }
    wake();
}

/// Files dropped on the app, already copied into its folder.
///
/// # Safety
/// `paths` must be null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn photolight_dropped(paths: *const c_char) {
    // SAFETY: the caller's contract is the one `lines` asks for.
    let paths = unsafe { lines(paths) };
    if let Ok(mut files) = DROPPED.lock() {
        files.extend(paths.into_iter().map(PathBuf::from));
    }
    wake();
}

/// The app's export writer: the file goes to the "PhotoLight Exports" album, whatever folder the
/// export named.
pub fn save_export(path: &str, bytes: &[u8]) -> Result<(), String> {
    let path = Path::new(path);
    let name = path.file_name().ok_or("the export has no file name")?;
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !matches!(extension.as_str(), "jpg" | "jpeg" | "png" | "tif" | "tiff") {
        return Err("PhotoLight can only save JPEG, PNG and TIFF exports to Photos so far".into());
    }
    let staged = std::env::temp_dir().join(name);
    std::fs::write(&staged, bytes).map_err(|e| format!("can't prepare the export: {e}"))?;
    let saved = add_to_photos(&staged);
    let _ = std::fs::remove_file(&staged);
    saved
}

#[cfg(target_os = "ios")]
fn add_to_photos(file: &Path) -> Result<(), String> {
    let path = std::ffi::CString::new(file.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: `path` is NUL-terminated and outlives the call, which does not keep the pointer.
    match unsafe { swift::photolight_save_to_photos(path.as_ptr()) } {
        0 => Ok(()),
        1 => Err("allow PhotoLight full access to Photos in Settings, then export again".into()),
        _ => Err("Photos could not save the export".into()),
    }
}

#[cfg(not(target_os = "ios"))]
fn add_to_photos(_file: &Path) -> Result<(), String> {
    Err("Photos is only available on iOS".into())
}

/// A native UIKit slider's touch/value event.
///
/// # Safety
/// `id` must be null or a NUL-terminated string valid for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn photolight_slider_event(id: *const c_char, value: f64, phase: u32) {
    if id.is_null() || !value.is_finite() {
        return;
    }
    // SAFETY: null was rejected and the Swift caller supplies a NUL-terminated string.
    let id = unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned();
    if phase > 3 {
        return;
    }
    if let Ok(mut events) = SLIDER_EVENTS.lock() {
        events.push(NativeSliderEvent { id, value, phase });
    }
    wake();
}

/// Apple Pencil hover from the window's hover recogniser: `phase` 1 is a position, 0 means it left.
#[unsafe(no_mangle)]
pub extern "C" fn photolight_hover(x: f32, y: f32, phase: u32) {
    let at = (phase == 1 && x.is_finite() && y.is_finite()).then_some((x, y));
    if let Ok(mut hover) = HOVER.lock() {
        *hover = Some(at);
    }
    wake();
}

#[unsafe(no_mangle)]
pub extern "C" fn photolight_keyboard_done() {
    KEYBOARD_DONE.store(true, Ordering::Relaxed);
    wake();
}

#[unsafe(no_mangle)]
pub extern "C" fn photolight_low_memory_answer(on: bool) {
    LOW_MEMORY_ANSWER.store(if on { 2 } else { 1 }, Ordering::Relaxed);
    wake();
}

#[unsafe(no_mangle)]
pub extern "C" fn photolight_battery_changed() {
    BATTERY_CHANGED.store(true, Ordering::Relaxed);
    wake();
}

#[unsafe(no_mangle)]
pub extern "C" fn photolight_toggle_low_memory() {
    LOW_MEMORY_TOGGLE.store(true, Ordering::Relaxed);
    wake();
}
