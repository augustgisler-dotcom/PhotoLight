//! iOS static-library host for PhotoLight.
//!
//! `main.swift` calls this exported entry point before UIKit is running, so Winit can call
//! UIApplicationMain and own the rendering surface and lifecycle; the original LightCraft egui frontend is
//! reused without rebuilding its editing interface in SwiftUI.

#![deny(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod library;
mod native;

use std::path::PathBuf;
use std::sync::Arc;

use lightcraft_ui_egui::{LightcraftApp, Services};

/// Points of the bottom safe area the app draws into anyway.
const HOME_INDICATOR_SLACK: f32 = 8.0;

struct PhotoLightHost {
    app: LightcraftApp,
    saved_seen_version: Option<String>,
    accepts_drops: bool,
    hover_attached: bool,
    safe_area_hooked: bool,
    /// Whether the text field being edited takes a number, decided once per edit, and whether the
    /// number pad is what Swift was last told to show (false until the view could be told).
    numeric_context: Option<((egui::Id, u64), bool)>,
    numeric_keyboard: Option<(bool, [i32; 4])>,
    /// Low-memory mode: the value last seen (a change counts as the person having chosen), whether
    /// the first-launch question is settled or showing, and what the app icon's action says.
    low_memory_seen: bool,
    low_memory_settled: bool,
    low_memory_asking: bool,
    shortcut_for: Option<bool>,
    /// When the clock and battery were last read.
    status_at: Option<std::time::Instant>,
}

/// A file iPadOS dropped on the app, in the form egui's own drops take.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn services() -> Services {
    Services {
        picker: Some(Box::new(native::pick)),
        write: Some(Box::new(native::save_export)),
        write_shared: Some(Arc::new(native::save_export)),
        ..Services::default()
    }
}

/// Whether the text being edited is a number: digits with at most signs, separators and a unit.
fn is_numeric_text(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_digit()) && text.chars().all(|c| c.is_ascii_digit() || ".,-+\u{2212}\u{b0}% K".contains(c))
}

impl PhotoLightHost {
    /// The time and battery the top bar shows, since the system status bar is hidden: read every few
    /// seconds, and the frame asked for again so the minute changes on time.
    fn sync_status(&mut self, ctx: &egui::Context) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(5);
        // a new level from the system is shown at once, not at the next timed read
        let changed = native::take_battery_changed();
        if !changed && self.status_at.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        self.status_at = Some(std::time::Instant::now());
        let (battery, charging) = native::battery();
        self.app.ui.system_status = Some(lightcraft_ui_egui::state::SystemStatus { clock: native::status_text(), battery, charging });
        ctx.request_repaint_after(EVERY);
    }

    /// Low-memory mode: the first-launch question, the icon's quick action, and keeping the choice.
    fn sync_low_memory(&mut self, ctx: &egui::Context) {
        if let Some(on) = native::take_low_memory_answer() {
            self.app.ui.settings.low_memory = on;
            self.low_memory_asking = false;
            // either answer settles the question: "Not Now" must not bring it back
            self.low_memory_settled = true;
            self.low_memory_seen = on;
            native::save_low_memory(on);
        }
        if native::take_low_memory_toggle() {
            let on = !self.app.ui.settings.low_memory;
            self.app.ui.settings.low_memory = on;
            self.app.toast(ctx, if on { "Low-Memory Mode On" } else { "Low-Memory Mode Off" });
        }
        let on = self.app.ui.settings.low_memory;
        if on != self.low_memory_seen {
            // a change from anywhere (the question, Settings, the icon) is a choice, and is kept
            self.low_memory_seen = on;
            self.low_memory_settled = true;
            native::save_low_memory(on);
        }
        if self.shortcut_for != Some(on) {
            native::update_shortcut(on);
            self.shortcut_for = Some(on);
        }
        // Ask once, after the tour and any other dialog, so the question is never stacked on one.
        if !self.low_memory_settled
            && !self.low_memory_asking
            && self.app.ui.dialog.is_none()
            && self.app.library_problem.is_none()
            && self.app.ui.seen_version.is_some()
            && native::ask_low_memory()
        {
            self.low_memory_asking = true;
        }
    }

    /// Show the number pad while a number field is being edited, the full keyboard otherwise.
    fn update_keyboard(&mut self, ctx: &egui::Context) {
        let ime = ctx.output(|output| output.ime.clone());
        // where the number being edited is, in window points, to float the pad beside it
        let zoom = ctx.zoom_factor();
        let field = ime.as_ref().map_or([0.0; 4], |ime| {
            let r = ime.rect;
            [r.min.x * zoom, r.min.y * zoom, r.width() * zoom, r.height() * zoom]
        });
        let numeric = match ime {
            None => {
                self.numeric_context = None;
                false
            }
            Some(ime) => {
                let key = (ime.owner, ime.context_generation);
                match self.numeric_context {
                    Some((seen, numeric)) if seen == key => numeric,
                    _ => {
                        // decided from the text the edit began with, so typing letters cannot flip it
                        let numeric = match &ime.surrounding_text {
                            egui::output::IMESurroundingText::Available(text) => is_numeric_text(&text.text),
                            _ => false,
                        };
                        self.numeric_context = Some((key, numeric));
                        numeric
                    }
                }
            }
        };
        let want = (numeric, if numeric { field.map(|v| v.round() as i32) } else { [0; 4] });
        if self.numeric_keyboard != Some(want) && native::set_numeric_keyboard(numeric, field) {
            self.numeric_keyboard = Some(want);
        }
    }
}

impl eframe::App for PhotoLightHost {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // A touch on a UIKit slider goes to the slider row it overlays, which edits as its own drag would.
        for event in native::take_slider_events() {
            lightcraft_ui_egui::widgets::queue_native_slider_event(
                ctx,
                lightcraft_ui_egui::widgets::NativeSliderEvent { id: event.id, position: event.value, phase: event.phase },
            );
        }
        self.app.logic(ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        raw.dropped_files.extend(native::take_dropped().into_iter().map(|path| Arc::new(Dropped(path)) as egui::DroppedFileHandle));
        // The window's own safe area is hidden from winit (see `native::hook_safe_area`): egui gets the real one.
        if self.safe_area_hooked
            && let Some(insets) = native::safe_area()
        {
            // The home indicator needs less than the whole inset: the bottom toolbar sits closer to it.
            let insets = egui::epaint::MarginF32 { bottom: (insets.bottom - HOME_INDICATOR_SLACK).max(0.0), ..insets };
            raw.safe_area_insets = Some(egui::SafeAreaInsets(insets));
        }
        // A hovering Apple Pencil moves the pointer as a mouse would. Touches and the pen's contact come first.
        let touching = ctx.input(|input| input.pointer.any_down())
            || raw.events.iter().any(|event| matches!(event, egui::Event::PointerButton { .. } | egui::Event::Touch { .. }));
        match native::take_hover() {
            Some(Some((x, y))) if !touching => {
                let zoom = ctx.zoom_factor();
                raw.events.push(egui::Event::PointerMoved(egui::pos2(x / zoom, y / zoom)));
            }
            Some(None) if !touching => raw.events.push(egui::Event::PointerGone),
            _ => {}
        }
        // Done on the number pad ends the edit the way Return does.
        if native::take_keyboard_done() {
            for pressed in [true, false] {
                raw.events.push(egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: Some(egui::Key::Enter),
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
        self.app.raw_input_hook(ctx, raw);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // egui's root covers the whole screen. Keep the app clear of the home indicator and
        // other system areas, and fill what is left around it.
        ui.painter().rect_filled(ui.max_rect(), 0.0, ui.visuals().panel_fill);
        let safe_area = ui.ctx().content_rect();
        lightcraft_ui_egui::widgets::begin_native_slider_frame(ui.ctx());
        let mut safe_ui = ui.new_child(egui::UiBuilder::new().max_rect(safe_area));
        self.app.ui(&mut safe_ui);
        if let Some(version) = self.app.ui.seen_version.as_deref()
            && self.saved_seen_version.as_deref() != Some(version)
        {
            native::set_seen_version(version);
            self.saved_seen_version = Some(version.to_string());
        }
        let native_sliders = lightcraft_ui_egui::widgets::take_native_sliders(ui.ctx());
        native::sync_sliders(&native_sliders, ui.ctx().zoom_factor());
        // touches no row took (its panel is not shown) do not wait for the next one
        lightcraft_ui_egui::widgets::discard_native_slider_events(ui.ctx());
        self.update_keyboard(ui.ctx());
        self.sync_low_memory(ui.ctx());
        self.sync_status(ui.ctx());
        if !self.accepts_drops {
            self.accepts_drops = native::attach_drop();
        }
        if !self.hover_attached {
            self.hover_attached = native::attach_hover();
        }
        if !self.safe_area_hooked {
            self.safe_area_hooked = native::hook_safe_area();
        }
    }

    fn on_exit(&mut self) {
        let _ = self.app.shutdown(std::time::Duration::from_secs(2));
        let _ = self.app.session.close_library();
    }
}

/// Called by `main.swift`; does not return, because Winit runs UIApplicationMain.
///
/// # Safety
/// This function is an FFI entry point and takes no pointers or references from the caller.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn start_winit_app() {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_title("PhotoLight").with_inner_size([1024.0, 768.0]),
        ..Default::default()
    };

    let result = eframe::run_native(
        "PhotoLight",
        options,
        Box::new(|cc| {
            // Apps built with Xcode 27 can only hide the status bar from their view controller.
            #[cfg(target_os = "ios")]
            if let Some(window) = cc.winit_window() {
                use winit::platform::ios::{ScreenEdge, WindowExtIOS as _};
                window.set_prefers_status_bar_hidden(true);
                // Give the app's controls priority at the top and bottom edges.
                // iPadOS still allows its system gestures after the follow-up gesture.
                window.set_preferred_screen_edges_deferring_system_gestures(ScreenEdge::TOP | ScreenEdge::BOTTOM);
            }
            native::set_context(cc.egui_ctx.clone());
            let (session, problem) = library::open();
            let seen_version = native::seen_version();
            let mut app = LightcraftApp::new(session, services());
            app.ui.seen_version = seen_version.clone();
            let low_memory = native::low_memory_state();
            app.ui.settings.low_memory = low_memory.unwrap_or(false);
            app.library_problem = problem;
            app.try_install_framework(&cc.egui_ctx)?;
            Ok(Box::new(PhotoLightHost {
                app,
                saved_seen_version: seen_version,
                accepts_drops: false,
                hover_attached: false,
                safe_area_hooked: false,
                numeric_context: None,
                numeric_keyboard: None,
                low_memory_seen: low_memory.unwrap_or(false),
                low_memory_settled: low_memory.is_some(),
                low_memory_asking: false,
                shortcut_for: None,
                status_at: None,
            }))
        }),
    );

    if let Err(error) = result {
        log::error!("PhotoLight failed to start: {error}");
    }
}
