//! Dynamic backgrounds drawn by the graphics card (#33, by seargentpepper). The picture is
//! kn_render::motion's (shaders/motion_bg.wgsl is a copy of it), rendered into a texture of the
//! same small size and scaled up by egui the same way, so it looks the same; only the processor
//! is left free (the CPU renderer keeps up to 16 threads busy at 60 frames a second).
//!
//! Used when the window draws with wgpu on a real graphics chip and Settings > Performance's
//! switch is on. Otherwise (no wgpu, the processor drawing everything, effects reduced, or any
//! wgpu error) [`texture`] says None and the processor draws them as before.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui_wgpu;
use eframe::wgpu;
use kn_model::motionbg::MotionBg;

/// Settings > Performance > "Draw dynamic backgrounds on the graphics card".
static ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// The textures hold gamma-encoded colour in plain bytes, like egui's own (egui-wgpu samples and
/// blends in gamma space), so they hold exactly the CPU renderer's bytes.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The shader's parameters (as motion.rs's Params), in 16-byte rows.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    meta0: [f32; 4],
    meta1: [f32; 4],
    shared0: [f32; 4],
    shared1: [f32; 4],
    shared2: [f32; 4],
    noise0: [f32; 4],
    noise1: [f32; 4],
    wave0: [f32; 4],
    wave1: [f32; 4],
    bg_color: [f32; 4],
    stops: [[f32; 4]; 16],
}

fn family_id(family: &str) -> f32 {
    match family {
        "KNGradientTerrainBase" => 1.0,
        "KNGradientTerrainFlyover" => 2.0,
        "KNGradientDiffusionBase" => 3.0,
        "KNWavesBase" => 4.0,
        "KNWavesSymmetrical" => 5.0,
        "KNGraphicSpheresBase" => 6.0,
        _ => 0.0,
    }
}

impl Uniforms {
    fn new(bg: &MotionBg, t: f32, w: u32, h: u32) -> Uniforms {
        let (w, h) = (w.max(2), h.max(2));
        let n = |k: &str, d: f64| bg.num(k, d) as f32;
        let mut stops_vec: Vec<(f32, [f32; 3])> = bg.colors.iter().map(|(f, c)| (*f, [c.r, c.g, c.b])).collect();
        if stops_vec.is_empty() {
            stops_vec = vec![(0.0, [0.2, 0.3, 0.8]), (1.0, [0.9, 0.3, 0.6])];
        }
        stops_vec.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stop_count = stops_vec.len().min(16);
        let mut stops = [[0.0f32; 4]; 16];
        for (i, (frac, rgb)) in stops_vec.into_iter().take(16).enumerate() {
            stops[i] = [rgb[0], rgb[1], rgb[2], frac];
        }
        let bg_c = bg.background_color.map(|c| [c.r, c.g, c.b, 1.0]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let sat = n("saturation", 1.0) * n("color_saturation", 1.0).max(0.0).sqrt();
        let gamma = n("gamma", 1.0) * n("color_gamma", 1.0);
        let noise_scale = n("noise_scale_horizontal", n("noise_scale", 1.0) as f64);
        Uniforms {
            meta0: [family_id(&bg.family), t * kn_render::motion::time_factor(bg), t, w as f32 / h as f32],
            meta1: [w as f32, h as f32, stop_count as f32, 0.0],
            shared0: [n("speed", 50.0), n("scale", 1.0), n("angle", 45.0).to_radians(), n("contrast", 1.0)],
            shared1: [n("brightness", 0.0), sat, gamma, n("grain_intensity", 0.3)],
            shared2: [n("grain_speed", 1.0), n("color_palette_offset", 0.0), n("noise_amplitude", 2.0), n("noise_octaves", 3.0).clamp(1.0, 6.0)],
            noise0: [noise_scale, n("noise_speed", 1.0), n("noise_movement", 0.0), n("fog_distance", 1.0)],
            noise1: [n("fog_power", 6.0), n("zoom", 50.0), n("density", 3.0), n("amplitude", 1.0)],
            wave0: [n("envelope", 0.5), n("y_offset", 0.0), n("blur", 0.5), n("motion_background_opacity", 0.3)],
            wave1: [n("offset", 1.0), if bg.blend_mode.as_deref() == Some("Multiply") { 1.0 } else { 0.0 }, 0.0, 0.0],
            bg_color: bg_c,
            stops,
        }
    }
}

struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

impl Pipeline {
    fn new(device: &wgpu::Device) -> Pipeline {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("motion-bg"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/motion_bg.wgsl").into()),
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("motion-bg-uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("motion-bg"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("motion-bg"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("motion-bg"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("motion-bg"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Pipeline { pipeline, uniforms, bind }
    }

    /// Draw `bg` at `t` into `view` (a w x h texture of FORMAT) and send it to the card.
    fn render(&self, device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView, bg: &MotionBg, t: f32, w: u32, h: u32) {
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&Uniforms::new(bg, t, w, h)));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("motion-bg") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("motion-bg"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(Some(encoder.finish()));
    }
}

fn new_texture(device: &wgpu::Device, w: u32, h: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("motion-bg"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// A finished future's value (wgpu's error scopes finish at once on the desktop; on the web they
/// may not, and are then taken as no error).
fn now<F: std::future::Future>(f: F) -> Option<F::Output> {
    let mut f = std::pin::pin!(f);
    match f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
        std::task::Poll::Ready(v) => Some(v),
        std::task::Poll::Pending => None,
    }
}

/// Run `f` catching wgpu validation and out-of-memory errors (uncaught, wgpu would end the app).
fn checked<T>(device: &wgpu::Device, f: impl FnOnce() -> T) -> Result<T, String> {
    let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let v = f();
    let e1 = now(validation.pop()).flatten();
    let e2 = now(oom.pop()).flatten();
    match e1.or(e2) {
        Some(e) => Err(e.to_string()),
        None => Ok(v),
    }
}

/// A background's texture, kept while it is shown.
struct Slot {
    bg: MotionBg,
    size: (u32, u32),
    /// The frame (1/60 s) in it.
    frame: u32,
    tex: wgpu::Texture,
    id: egui::TextureId,
    /// egui pass it was last asked for.
    used: u64,
}

struct Gpu {
    rs: egui_wgpu::RenderState,
    pipe: Pipeline,
    slots: Vec<Slot>,
}

impl Gpu {
    fn free(&mut self, i: usize) {
        let s = self.slots.remove(i);
        self.rs.renderer.write().free_texture(&s.id);
        s.tex.destroy();
    }
}

thread_local! {
    static GPU: RefCell<Option<Gpu>> = const { RefCell::new(None) };
}

/// At start (wgpu windows only): build the shader. When that fails the processor draws.
pub fn init(rs: &egui_wgpu::RenderState) {
    match checked(&rs.device, || Pipeline::new(&rs.device)) {
        Ok(pipe) => GPU.with_borrow_mut(|g| *g = Some(Gpu { rs: rs.clone(), pipe, slots: Vec::new() })),
        Err(e) => eprintln!("dynamic backgrounds stay on the processor: {e}"),
    }
}

/// Whether dynamic backgrounds are drawn by the graphics card now.
pub fn active() -> bool {
    should_use_gpu(ENABLED.load(Ordering::Relaxed), kn_ui::lite::on(), GPU.with_borrow(|g| g.is_some()))
}

fn should_use_gpu(setting_on: bool, lite: bool, ready: bool) -> bool {
    setting_on && !lite && ready
}

/// `bg` at about time `t`, `w` x `h` pixels, drawn by the graphics card (to be scaled up
/// smoothly, as MotionTex's are), or None: the processor draws it.
pub fn texture(ctx: &egui::Context, bg: &MotionBg, t: f32, w: u32, h: u32) -> Option<egui::TextureId> {
    if !active() {
        return None;
    }
    let (w, h) = (w.max(2), h.max(2));
    // the same steps as MotionTex: 60 frames a second
    let frame = (t * 60.0) as u32;
    let pass = ctx.cumulative_pass_nr();
    GPU.with_borrow_mut(|slot| {
        let g = slot.as_mut()?;
        // textures not shown for a while (a few seconds) go
        while let Some(i) = g.slots.iter().position(|s| pass > s.used + 300) {
            g.free(i);
        }
        let i = match g.slots.iter().position(|s| s.size == (w, h) && s.bg.looks_same(bg)) {
            Some(i) => i,
            None => {
                // (at most a few at once: a transition shows two, the presenter display a third)
                if g.slots.len() >= 4 {
                    if let Some(i) = (0..g.slots.len()).min_by_key(|&i| g.slots[i].used) {
                        g.free(i);
                    }
                }
                let device = g.rs.device.clone();
                let made = checked(&device, || {
                    let tex = new_texture(&device, w, h);
                    let view = tex.create_view(&Default::default());
                    let id = g.rs.renderer.write().register_native_texture(&device, &view, wgpu::FilterMode::Linear);
                    (tex, id)
                });
                let Ok((tex, id)) = made else {
                    eprintln!("dynamic backgrounds go back to the processor: {}", made.err().unwrap_or_default());
                    *slot = None;
                    return None;
                };
                g.slots.push(Slot { bg: bg.clone(), size: (w, h), frame: u32::MAX, tex, id, used: pass });
                g.slots.len() - 1
            }
        };
        let s = &mut g.slots[i];
        s.used = pass;
        if s.frame != frame {
            s.frame = frame;
            let view = s.tex.create_view(&Default::default());
            let (device, queue) = (&g.rs.device, &g.rs.queue);
            if let Err(e) = checked(device, || g.pipe.render(device, queue, &view, bg, frame as f32 / 60.0, w, h)) {
                eprintln!("dynamic backgrounds go back to the processor: {e}");
                *slot = None;
                return None;
            }
        }
        Some(g.slots[i].id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kn_model::Color;
    use std::collections::BTreeMap;

    /// One graphics device and the shader for all the tests, used one test at a time (making and
    /// dropping hundreds of devices from several test threads crashed Mesa's Intel driver).
    fn shared() -> Result<std::sync::MutexGuard<'static, (wgpu::Device, wgpu::Queue, Pipeline)>, String> {
        static GPU: std::sync::OnceLock<Result<std::sync::Mutex<(wgpu::Device, wgpu::Queue, Pipeline)>, String>> = std::sync::OnceLock::new();
        let made = GPU.get_or_init(|| {
            let instance = wgpu::Instance::default();
            let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).map_err(|e| format!("no wgpu adapter: {e}"))?;
            let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).map_err(|e| format!("request_device: {e}"))?;
            eprintln!("[motion_gpu] adapter: {:?}", adapter.get_info().name);
            let pipe = checked(&device, || Pipeline::new(&device))?;
            Ok(std::sync::Mutex::new((device, queue, pipe)))
        });
        match made {
            Ok(m) => Ok(m.lock().unwrap_or_else(|e| e.into_inner())),
            Err(e) => Err(e.clone()),
        }
    }

    /// `bg` drawn by the shader, read back as RGBA bytes (as kn_render::motion::render gives).
    fn render_headless(bg: &MotionBg, t: f32, w: u32, h: u32) -> Result<Vec<u8>, String> {
        let gpu = shared()?;
        let (device, queue, pipe) = (&gpu.0, &gpu.1, &gpu.2);
        let tex = new_texture(device, w, h);
        pipe.render(device, queue, &tex.create_view(&Default::default()), bg, t, w, h);
        let padded = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let staging = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (padded * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &staging, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit(Some(encoder.finish()));
        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().map_err(|e| e.to_string())?.map_err(|e| format!("map_async: {e}"))?;
        let data = slice.get_mapped_range().map_err(|e| format!("mapped range: {e}"))?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for row in 0..h as usize {
            let start = row * padded as usize;
            out.extend_from_slice(&data[start..start + (w * 4) as usize]);
        }
        drop(data);
        staging.unmap();
        tex.destroy();
        Ok(out)
    }

    fn make_bg(family: &str, name: &str) -> MotionBg {
        let mut nums = BTreeMap::new();
        nums.insert("grain_intensity", 0.0);
        MotionBg {
            style: 1,
            name: name.into(),
            family: family.into(),
            colors: vec![
                (0.0, Color { r: 0.1, g: 0.2, b: 0.7, a: 1.0 }),
                (0.5, Color { r: 0.2, g: 0.8, b: 0.6, a: 1.0 }),
                (1.0, Color { r: 0.9, g: 0.3, b: 0.4, a: 1.0 }),
            ],
            nums,
            flags: BTreeMap::new(),
            background_color: Some(Color { r: 0.05, g: 0.07, b: 0.12, a: 1.0 }),
            blend_mode: None,
            poster: None,
        }
    }

    /// The shader's picture against the processor's: on average under 1/255 apart, and 99 % of
    /// the values within 3/255 (float maths differs a little between the two).
    fn assert_parity(bg: &MotionBg, label: &str) {
        let (w, h) = (160, 90);
        for t in [0.0f32, 2.5, 7.0] {
            let cpu = kn_render::motion::render(bg, t, w, h);
            let gpu = match render_headless(bg, t, w, h) {
                Ok(g) => g,
                // (no graphics adapter at all, e.g. a bare build machine: nothing to compare)
                Err(e) if e.starts_with("no wgpu adapter") => {
                    eprintln!("[PARITY] {label}: skipped, {e}");
                    return;
                }
                Err(e) => panic!("{label}: {e}"),
            };
            assert_eq!(cpu.len(), gpu.len());
            let mut diffs: Vec<u8> = cpu.chunks_exact(4).zip(gpu.chunks_exact(4)).flat_map(|(c, g)| (0..3).map(move |ch| c[ch].abs_diff(g[ch]))).collect();
            let mae = diffs.iter().map(|&d| d as f64).sum::<f64>() / diffs.len() as f64;
            diffs.sort_unstable();
            let p99 = diffs[(diffs.len() * 99) / 100];
            let max = *diffs.last().unwrap();
            println!("[PARITY] {label} t={t}: MAE={mae:.3}/255, p99={p99}/255, max={max}/255");
            assert!(mae <= 1.0, "{label} t={t} MAE {mae:.3} > 1.0");
            assert!(p99 <= 3, "{label} t={t} p99 {p99} > 3");
        }
    }

    #[test]
    fn uniforms_are_whole_16_byte_rows() {
        assert_eq!(std::mem::size_of::<Uniforms>() % 16, 0);
    }

    #[test]
    fn gpu_matches_cpu_linear_diffusion_spheres() {
        assert_parity(&make_bg("KNGradientLinearBase", "Rainbow"), "Linear");
        assert_parity(&make_bg("KNGradientDiffusionBase", "Neon Splash"), "Diffusion");
        assert_parity(&make_bg("KNGraphicSpheresBase", "Lava Lamp"), "Spheres");
    }

    #[test]
    fn gpu_matches_cpu_terrain_and_waves() {
        let mut broad = make_bg("KNGradientTerrainBase", "Nebula");
        broad.nums.insert("noise_scale", 0.3);
        assert_parity(&broad, "TerrainBroad");
        let mut ridges = make_bg("KNGradientTerrainBase", "Jade Cliffs");
        ridges.nums.insert("noise_scale", 4.0);
        assert_parity(&ridges, "TerrainRidges");
        assert_parity(&make_bg("KNGradientTerrainFlyover", "Stormy Seas"), "Flyover");
        assert_parity(&make_bg("KNWavesBase", "Ocean Floor"), "Waves");
        assert_parity(&make_bg("KNWavesSymmetrical", "Cool Breeze"), "WavesSym");
        let mut multiply = make_bg("KNWavesBase", "Poolside");
        multiply.blend_mode = Some("Multiply".into());
        assert_parity(&multiply, "WavesMultiply");
    }

    #[test]
    fn gpu_matches_cpu_with_grain_and_grading() {
        let mut bg = make_bg("KNGradientDiffusionBase", "Black Smoke");
        bg.nums.insert("grain_intensity", 30.0);
        bg.nums.insert("contrast", 1.4);
        bg.nums.insert("brightness", 0.05);
        bg.nums.insert("saturation", 1.3);
        bg.nums.insert("gamma", 1.2);
        assert_parity(&bg, "GrainGrading");
    }

    /// The themes' own dynamic backgrounds (every one the built-in themes carry).
    #[test]
    fn gpu_matches_cpu_theme_presets() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/themes");
        let mut n = 0;
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            if e.path().extension().is_none_or(|x| x != "key") {
                continue;
            }
            let Ok(doc) = kn_model::Document::open(e.path()) else { continue };
            for (id, name) in doc.motion_presets() {
                if let Some(bg) = kn_model::motionbg::read(&doc.file, id) {
                    assert_parity(&bg, &format!("{} / {name}", e.path().file_stem().unwrap().to_string_lossy()));
                    n += 1;
                }
            }
        }
        println!("[PARITY] {n} theme backgrounds compared");
    }

    #[test]
    fn fallback_policy() {
        assert!(should_use_gpu(true, false, true));
        assert!(!should_use_gpu(false, false, true));
        assert!(!should_use_gpu(true, true, true));
        assert!(!should_use_gpu(true, false, false));
    }
}
