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
            app.library_problem = problem;
            app.try_install_framework(&cc.egui_ctx)?;
            Ok(Box::new(PhotoLightHost { app, saved_seen_version: seen_version, accepts_drops: false, hover_attached: false, safe_area_hooked: false }))
        }),
    );

    if let Err(error) = result {
        log::error!("PhotoLight failed to start: {error}");
    }
}
