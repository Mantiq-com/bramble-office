//! Calculator for Linux/Windows/macOS: draws calc-core's layouts and themes with egui.

mod anim;
mod app;
mod chrome;
mod convert;
mod draw;
mod fonts;
mod history;
mod menu;
mod notes;
mod png;
mod settings;

fn main() -> eframe::Result {
    kn_ui::update::init(kn_ui::update::AppInfo { name: "Calculator", version: env!("CARGO_PKG_VERSION"), bin: "calculator", appimage: "Calculator-x86_64.AppImage", mac_bundle: "Calculator.app" });
    let hooks = app::Hooks::from_env();
    // the suite's own window frame (Letters, Notes): no system title bar, a soft shadow in a
    // transparent margin round the window (GNOME on Wayland), rounded corners; snapshots skip
    // the margin so the picture is exactly the window
    let _ = kn_ui::winframe::SYSTEM_TITLE_BAR.set(false);
    let snapping = std::env::var_os("CALC_SNAP").is_some() && std::env::var_os("CALC_MARGIN").is_none();
    if !snapping {
        kn_ui::winframe::request_margin();
    }
    let m = if snapping || !cfg!(target_os = "linux") { 0.0 } else { kn_ui::winframe::SHADOW_MARGIN as f32 };
    // the Mac's basic window (229 × 405 pt); the app resizes it for the saved mode
    let (w, h) = hooks.size.unwrap_or((calc_core::layout::MAC_BASIC_SIZE.0, calc_core::layout::MAC_BASIC_SIZE.1));
    let viewport = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_transparent(true)
        .with_title("Calculator")
        .with_app_id(std::env::var("FLATPAK_ID").unwrap_or_else(|_| "app.bramble.calculator".into())) // (in a Flatpak, its app id, so the desktop finds the icon)
        // the app icon (tools/icon.py), raw 256×256 RGBA
        .with_icon(egui::IconData { rgba: include_bytes!("../assets/icon/icon-256.rgba").to_vec(), width: 256, height: 256 })
        .with_inner_size([w + 2.0 * m, h + 2.0 * m])
        .with_min_inner_size([160.0 + 2.0 * m, 260.0 + 2.0 * m]);
    let mut opts = eframe::NativeOptions { viewport, ..Default::default() };
    // one frame queued, not two: a key press shows a frame sooner (eframe's default favours
    // throughput, which this light UI doesn't need)
    opts.wgpu_options.surface = eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY;
    eframe::run_native("Calculator", opts, Box::new(move |cc| Ok(Box::new(app::App::new(cc, hooks)))))
}
