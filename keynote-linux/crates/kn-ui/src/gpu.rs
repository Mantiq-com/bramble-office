//! Starting on a graphics system that works: when the window can't be created on the one wgpu
//! picked (DirectX 12 under Wine, or with an old driver), the app starts again on the next one,
//! Vulkan and then OpenGL, with the same files.

/// The wgpu setup for Settings > Performance (#33): `power` "high" or "low" picks the dedicated
/// or the built-in graphics on computers with both ("auto": wgpu's choice, or WGPU_POWER_PREF);
/// `backend` (Windows) "dx12", "vulkan" or "gl" picks the graphics system, unless WGPU_BACKEND is
/// set (as retry_other_backend does when one fails).
pub fn wgpu_options(power: &str, backend: &str) -> eframe::egui_wgpu::WgpuConfiguration {
    let mut cfg = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut cfg.wgpu_setup {
        match power {
            "high" => create.power_preference = eframe::wgpu::PowerPreference::HighPerformance,
            "low" => create.power_preference = eframe::wgpu::PowerPreference::LowPower,
            _ => {}
        }
        #[cfg(target_os = "windows")]
        if std::env::var_os("WGPU_BACKEND").is_none() {
            match backend {
                "dx12" => create.instance_descriptor.backends = eframe::wgpu::Backends::DX12,
                "vulkan" => create.instance_descriptor.backends = eframe::wgpu::Backends::VULKAN,
                "gl" => create.instance_descriptor.backends = eframe::wgpu::Backends::GL,
                _ => {}
            }
        }
    }
    let _ = backend;
    cfg
}

static ADAPTER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Once, early in the first frame: note the graphics card the window got.
pub fn note_adapter(frame: &eframe::Frame) {
    if ADAPTER.get().is_none()
        && let Some(rs) = frame.wgpu_render_state()
    {
        let info = rs.adapter.get_info();
        let _ = ADAPTER.set(format!("{} ({:?})", info.name, info.backend));
    }
}

/// The graphics card the window draws with, and its graphics system ("Intel(R) Graphics (Vulkan)").
pub fn adapter() -> Option<String> {
    ADAPTER.get().cloned()
}

/// Pass the app's `eframe::run_native` result through this.
pub fn retry_other_backend(r: eframe::Result) -> eframe::Result {
    #[cfg(target_arch = "wasm32")]
    {
        r
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Err(e) = &r else { return r };
        let next = match std::env::var("WGPU_BACKEND").ok().as_deref() {
            None => "vulkan",
            Some("vulkan") => "gl",
            _ => return r,
        };
        eprintln!("couldn't start the window ({e}); trying {next}");
        let Ok(exe) = std::env::current_exe() else { return r };
        match std::process::Command::new(exe).args(std::env::args_os().skip(1)).env("WGPU_BACKEND", next).status() {
            Ok(s) => std::process::exit(s.code().unwrap_or(1)),
            Err(_) => r,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui_wgpu::WgpuSetup;
    use eframe::wgpu::PowerPreference;

    fn power(cfg: eframe::egui_wgpu::WgpuConfiguration) -> PowerPreference {
        match cfg.wgpu_setup {
            WgpuSetup::CreateNew(c) => c.power_preference,
            _ => panic!("expected CreateNew"),
        }
    }

    #[test]
    fn power_preference_from_settings() {
        assert_eq!(power(wgpu_options("high", "auto")), PowerPreference::HighPerformance);
        assert_eq!(power(wgpu_options("low", "auto")), PowerPreference::LowPower);
        // automatic: eframe's own choice, untouched
        assert_eq!(power(wgpu_options("auto", "auto")), power(eframe::egui_wgpu::WgpuConfiguration::default()));
    }
}
