//! Movie and audio playback in the slideshow through the system `ffmpeg` / `ffplay` binaries.
//!
//! The movie bytes are copied once into `$XDG_CACHE_HOME/keydeck/movies/`. A player owns a
//! background thread that runs `ffmpeg ... -f rawvideo -pix_fmt rgba -` and keeps the latest
//! decoded frame (paced by the wall clock) in a shared slot, plus an `ffplay -nodisp` child for
//! the sound. The UI thread only uploads the newest frame to a texture; it never waits on a child.
//! Dropping a player kills its children (the worker thread reaps them).

use std::collections::{HashSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use web_time::{Duration, Instant};

use egui::{ColorImage, TextureHandle, TextureOptions};
use kn_format::ObjId;
use kn_model::{Document, MovieData};

fn tool_exe_name(name: &str) -> String {
    if cfg!(target_os = "windows") && !name.to_ascii_lowercase().ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn resolve_tool_with(name: &str, env_dir: Option<&Path>, exe_dir: Option<&Path>) -> PathBuf {
    let exe_name = tool_exe_name(name);
    if let Some(dir) = env_dir {
        let p = dir.join(&exe_name);
        if p.is_file() {
            return p;
        }
    }
    if let Some(dir) = exe_dir {
        let p = dir.join("bin").join(&exe_name);
        if p.is_file() {
            return p;
        }
    }
    PathBuf::from(name)
}

/// The `ffmpeg`, `ffprobe` or `ffplay` to run: the one in KEYDECK_FFMPEG_DIR, else one in a
/// `bin` folder next to the app (a portable zip, or a copy that came with the installer), else
/// the system's (PATH).
pub fn resolve_tool(name: &str) -> PathBuf {
    let env_dir = std::env::var_os("KEYDECK_FFMPEG_DIR").map(PathBuf::from);
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    resolve_tool_with(name, env_dir.as_deref(), exe_dir.as_deref())
}

/// What the ffmpeg found can do with the graphics card: decoding (`-hwaccels`) and the
/// encoders it was built with (`-encoders`). An encoder being listed only means ffmpeg knows
/// it; whether the computer's card and driver can run it is found out by trying (and falling
/// back to the processor). NVIDIA was tried on a real card by the author of #33; AMD (AMF) and
/// Intel (Quick Sync) are handled the same way but were not tried on real cards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HwMediaCaps {
    pub ffmpeg_path: Option<PathBuf>,
    pub hwaccels: Vec<String>,
    pub encoders: Vec<String>,
    pub has_d3d11va: bool,
    pub has_cuda: bool,
    pub has_av1_nvenc: bool,
    pub has_hevc_nvenc: bool,
    pub has_h264_nvenc: bool,
    pub has_av1_amf: bool,
    pub has_hevc_amf: bool,
    pub has_h264_amf: bool,
    pub has_av1_qsv: bool,
    pub has_hevc_qsv: bool,
    pub has_h264_qsv: bool,
    pub has_libsvtav1: bool,
    pub has_libx265: bool,
    pub has_libx264: bool,
}

impl HwMediaCaps {
    /// One line for Settings: the graphics-card encoders ffmpeg offers, by maker.
    pub fn summary(&self) -> String {
        if self.ffmpeg_path.is_none() {
            return "ffmpeg not found".into();
        }
        let list = |av1: bool, hevc: bool, h264: bool| {
            let v: Vec<&str> = [(av1, "AV1"), (hevc, "HEVC"), (h264, "H.264")].iter().filter(|c| c.0).map(|c| c.1).collect();
            v.join(", ")
        };
        let mut parts = Vec::new();
        for (name, l) in [
            ("NVIDIA", list(self.has_av1_nvenc, self.has_hevc_nvenc, self.has_h264_nvenc)),
            ("Intel", list(self.has_av1_qsv, self.has_hevc_qsv, self.has_h264_qsv)),
            ("AMD", list(self.has_av1_amf, self.has_hevc_amf, self.has_h264_amf)),
        ] {
            if !l.is_empty() {
                parts.push(format!("{name} ({l})"));
            }
        }
        if parts.is_empty() {
            "ffmpeg has no graphics card encoders".into()
        } else {
            format!("ffmpeg's graphics card encoders: {}", parts.join(", "))
        }
    }
}

/// Reads `ffmpeg -hwaccels` and `ffmpeg -encoders`.
pub fn parse_hw_caps(ffmpeg_path: Option<PathBuf>, hwaccels_stdout: &str, encoders_stdout: &str) -> HwMediaCaps {
    let mut hwaccels = Vec::new();
    for line in hwaccels_stdout.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("Hardware acceleration") {
            continue;
        }
        hwaccels.push(line.to_string());
    }
    let mut encoders = Vec::new();
    for line in encoders_stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Encoders:") || trimmed.starts_with("--") || trimmed.contains(" = ") {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let _flags = parts.next();
        if let Some(name) = parts.next() {
            encoders.push(name.to_string());
        }
    }
    let has_hw = |k: &str| hwaccels.iter().any(|h| h == k);
    let has_enc = |k: &str| encoders.iter().any(|e| e == k);
    HwMediaCaps {
        ffmpeg_path,
        has_d3d11va: has_hw("d3d11va"),
        has_cuda: has_hw("cuda"),
        has_av1_nvenc: has_enc("av1_nvenc"),
        has_hevc_nvenc: has_enc("hevc_nvenc"),
        has_h264_nvenc: has_enc("h264_nvenc"),
        has_av1_amf: has_enc("av1_amf"),
        has_hevc_amf: has_enc("hevc_amf"),
        has_h264_amf: has_enc("h264_amf"),
        has_av1_qsv: has_enc("av1_qsv"),
        has_hevc_qsv: has_enc("hevc_qsv"),
        has_h264_qsv: has_enc("h264_qsv"),
        has_libsvtav1: has_enc("libsvtav1"),
        has_libx265: has_enc("libx265"),
        has_libx264: has_enc("libx264"),
        hwaccels,
        encoders,
    }
}

static HW_CAPS: Mutex<Option<HwMediaCaps>> = Mutex::new(None);
static HW_PROBE_STARTED: AtomicBool = AtomicBool::new(false);

fn run_hw_probe_blocking() -> HwMediaCaps {
    let tool = resolve_tool("ffmpeg");
    let mut hw_cmd = Command::new(&tool);
    crate::no_console(&mut hw_cmd);
    let hw_out = hw_cmd.args(["-hide_banner", "-hwaccels"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok();
    let mut enc_cmd = Command::new(&tool);
    crate::no_console(&mut enc_cmd);
    let enc_out = enc_cmd.args(["-hide_banner", "-encoders"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok();
    let found = hw_out.as_ref().is_some_and(|o| o.status.success()) || enc_out.as_ref().is_some_and(|o| o.status.success());
    let hw_str = hw_out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let enc_str = enc_out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    parse_hw_caps(found.then_some(tool), &hw_str, &enc_str)
}

/// Ask ffmpeg what it can do, once, in the background (Settings, and Windows playback).
pub fn start_hw_probe() {
    if !HW_PROBE_STARTED.swap(true, Ordering::Relaxed) {
        refresh_hw_probe();
    }
}

/// Ask again (ffmpeg or a driver installed meanwhile).
pub fn refresh_hw_probe() {
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(|| {
        let caps = run_hw_probe_blocking();
        if let Ok(mut g) = HW_CAPS.lock() {
            *g = Some(caps);
        }
    });
}

/// What ffmpeg can do, if it was asked already.
pub fn hw_caps() -> Option<HwMediaCaps> {
    HW_CAPS.lock().ok().and_then(|g| g.clone())
}

/// What ffmpeg can do, asking now if it wasn't asked yet (for background threads: it waits for
/// two short ffmpeg runs).
pub fn hw_caps_now() -> HwMediaCaps {
    if let Some(c) = hw_caps() {
        return c;
    }
    HW_PROBE_STARTED.store(true, Ordering::Relaxed);
    let caps = run_hw_probe_blocking();
    if let Ok(mut g) = HW_CAPS.lock() {
        *g = Some(caps.clone());
    }
    caps
}

/// Settings > Performance > Video playback: decoding movies on the graphics card (Windows:
/// DirectX's D3D11VA or NVIDIA's CUDA; elsewhere movies are always decoded by the processor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoHwMode {
    Auto,
    D3d11va,
    Cuda,
    Software,
}

impl VideoHwMode {
    pub fn from_key(k: &str) -> Self {
        match k {
            "d3d11va" => Self::D3d11va,
            "cuda" => Self::Cuda,
            "software" => Self::Software,
            _ => Self::Auto,
        }
    }
}

static VIDEO_HW_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_video_hw_mode(mode: VideoHwMode) {
    let v = match mode {
        VideoHwMode::Auto => 0,
        VideoHwMode::D3d11va => 1,
        VideoHwMode::Cuda => 2,
        VideoHwMode::Software => 3,
    };
    VIDEO_HW_MODE.store(v, Ordering::Relaxed);
}

pub fn video_hw_mode() -> VideoHwMode {
    match VIDEO_HW_MODE.load(Ordering::Relaxed) {
        1 => VideoHwMode::D3d11va,
        2 => VideoHwMode::Cuda,
        3 => VideoHwMode::Software,
        _ => VideoHwMode::Auto,
    }
}

fn hwaccel_args_for_mode(mode: VideoHwMode, caps: Option<&HwMediaCaps>, allow_hw: bool) -> Vec<&'static str> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (mode, caps, allow_hw);
        Vec::new()
    }
    #[cfg(target_os = "windows")]
    {
        if !allow_hw || mode == VideoHwMode::Software {
            return Vec::new();
        }
        match mode {
            VideoHwMode::Cuda => {
                if caps.is_none_or(|c| c.has_cuda) {
                    vec!["-hwaccel", "cuda"]
                } else {
                    Vec::new()
                }
            }
            VideoHwMode::D3d11va => {
                if caps.is_none_or(|c| c.has_d3d11va) {
                    vec!["-hwaccel", "d3d11va"]
                } else {
                    Vec::new()
                }
            }
            VideoHwMode::Auto => match caps {
                Some(c) if c.has_d3d11va => vec!["-hwaccel", "d3d11va"],
                Some(c) if c.has_cuda => vec!["-hwaccel", "cuda"],
                None => vec!["-hwaccel", "d3d11va"],
                _ => Vec::new(),
            },
            VideoHwMode::Software => Vec::new(),
        }
    }
}

#[cfg(target_os = "windows")]
fn set_process_suspended(pid: u32, suspend: bool) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
    use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME};

    // SAFETY: ToolHelp32 snapshot handle is checked against INVALID_HANDLE_VALUE and always closed
    // before returning. `THREADENTRY32.dwSize` is initialized before calling `Thread32First`/`Next`.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return false;
    }
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
    let mut touched = false;
    // SAFETY: `snap` is a valid snapshot handle and `entry` has `dwSize` set.
    if unsafe { Thread32First(snap, &mut entry) } != 0 {
        loop {
            if entry.th32OwnerProcessID == pid {
                // SAFETY: Opening a thread with `THREAD_SUSPEND_RESUME` and closing the handle immediately after.
                let th = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                if !th.is_null() {
                    let prev = if suspend {
                        unsafe { SuspendThread(th) }
                    } else {
                        unsafe { ResumeThread(th) }
                    };
                    if prev != u32::MAX {
                        touched = true;
                    }
                    unsafe { CloseHandle(th) };
                }
            }
            if unsafe { Thread32Next(snap, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe { CloseHandle(snap) };
    touched
}

fn cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("keydeck").join("movies")
}

fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h ^= u64::from(*b);
        *h = h.wrapping_mul(0x100_0000_01b3);
    }
}

/// Files being written by a background thread right now.
fn writing() -> &'static Mutex<HashSet<PathBuf>> {
    static W: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    W.get_or_init(Default::default)
}

/// Where the movie with `data_id` lives on disk; starts copying it there (in the background)
/// if it isn't cached yet. Returns the path and the expected size.
pub fn cache_file(doc: &Document, data_id: u64) -> Option<(PathBuf, u64)> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (doc, data_id);
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let bytes = doc.data(data_id)?;
        let name = doc.data_name(data_id).unwrap_or("movie");
        let base = name.rsplit('/').next().unwrap_or(name);
        let clean: String = base.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect();
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let n = bytes.len();
        fnv(&mut h, &bytes[..n.min(65536)]);
        fnv(&mut h, &bytes[n.saturating_sub(65536)..]);
        fnv(&mut h, &(n as u64).to_le_bytes());
        let path = cache_dir().join(format!("{h:016x}-{clean}"));
        let len = n as u64;
        if std::fs::metadata(&path).is_ok_and(|m| m.len() == len) {
            return Some((path, len));
        }
        let mut w = writing().lock().ok()?;
        if w.insert(path.clone()) {
            let data = bytes.to_vec();
            let p = path.clone();
            std::thread::spawn(move || {
                let tmp = p.with_extension("part");
                let ok = std::fs::create_dir_all(cache_dir()).is_ok() && std::fs::write(&tmp, &data).is_ok() && std::fs::rename(&tmp, &p).is_ok();
                if !ok {
                    eprintln!("couldn't cache movie at {}", p.display());
                }
                if let Ok(mut w) = writing().lock() {
                    w.remove(&p);
                }
            });
        }
        Some((path, len))
    }
}

/// What to play.
#[derive(Clone, Debug)]
pub struct Spec {
    pub path: PathBuf,
    pub len: u64,
    pub start: f32,
    /// End time in seconds (0 = to the end of the file).
    pub end: f32,
    /// 0..1
    pub volume: f32,
    pub looping: bool,
    /// Decoded frame size in pixels (None = sound only).
    pub video: Option<[u32; 2]>,
}

impl Spec {
    pub fn new(path: PathBuf, len: u64, m: &MovieData, video: Option<[u32; 2]>) -> Spec {
        Spec {
            path,
            len,
            start: m.start.max(0.0),
            end: if m.end > m.start + 0.01 { m.end } else { 0.0 },
            volume: m.volume.clamp(0.0, 1.0),
            looping: m.loop_mode != 0,
            video: if m.audio_only { None } else { video.map(|[w, h]| [(w.max(2) + 1) & !1, (h.max(2) + 1) & !1]) },
        }
    }
}

struct Frame {
    seq: u64,
    size: [usize; 2],
    rgba: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    done: AtomicBool,
    frame: Mutex<Option<Frame>>,
    children: Mutex<Vec<Child>>,
    /// Slideshow controls: paused, where to jump (seconds), where it is and how long it is
    /// (milliseconds; length 0 = unknown).
    paused: AtomicBool,
    seek: Mutex<Option<f64>>,
    pos_ms: std::sync::atomic::AtomicU64,
    len_ms: std::sync::atomic::AtomicU64,
}

impl Shared {
    fn kill_all(&self) {
        if let Ok(mut ch) = self.children.lock() {
            for c in ch.iter_mut() {
                let _ = c.kill();
            }
        }
    }

    /// Kill and reap the children (worker thread only: `wait` after `kill` returns at once).
    fn reap(&self) {
        let list: Vec<Child> = self.children.lock().map(|mut c| std::mem::take(&mut *c)).unwrap_or_default();
        for mut c in list {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Freeze (SIGSTOP / SuspendThread) or continue (SIGCONT / ResumeThread) the decoder and sound processes.
    fn signal(&self, stop: bool) {
        if let Ok(ch) = self.children.lock() {
            for c in ch.iter() {
                #[cfg(target_os = "windows")]
                {
                    let _ = set_process_suspended(c.id(), stop);
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = Command::new("kill").arg(if stop { "-STOP" } else { "-CONT" }).arg(c.id().to_string()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
                }
            }
        }
    }

    fn take_seek(&self) -> Option<f64> {
        self.seek.lock().ok().and_then(|mut s| s.take())
    }

    /// While paused: wait (frozen) until resumed, stopped or asked to jump. Returns how long it
    /// was paused.
    fn hold(&self) -> Duration {
        if !self.paused.load(Ordering::Relaxed) {
            return Duration::ZERO;
        }
        let t = Instant::now();
        self.signal(true);
        while self.paused.load(Ordering::Relaxed) && !self.stopped() && self.seek.lock().is_ok_and(|s| s.is_none()) {
            std::thread::sleep(Duration::from_millis(20));
        }
        self.signal(false);
        t.elapsed()
    }
}

/// One playing movie (or sound).
pub struct Player {
    pub drawable: ObjId,
    pub data_id: u64,
    shared: Arc<Shared>,
    tex: Option<TextureHandle>,
    seq: u64,
}

impl Player {
    pub fn start(ctx: &egui::Context, drawable: ObjId, data_id: u64, spec: Spec) -> Player {
        let shared = Arc::new(Shared::default());
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (ctx, spec);
            shared.done.store(true, Ordering::Relaxed);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let sh = shared.clone();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                worker(&sh, &spec, &ctx2);
                sh.reap();
                sh.done.store(true, Ordering::Relaxed);
            });
        }
        Player { drawable, data_id, shared, tex: None, seq: 0 }
    }

    /// Texture with the newest decoded frame (uploads it if it changed). None before the first frame.
    pub fn texture(&mut self, ctx: &egui::Context) -> Option<&TextureHandle> {
        let f = self.shared.frame.lock().ok().and_then(|mut f| f.take());
        if let Some(f) = f {
            if f.seq != self.seq {
                self.seq = f.seq;
                let img = ColorImage::from_rgba_unmultiplied(f.size, &f.rgba);
                match &mut self.tex {
                    Some(t) if t.size() == f.size => t.set(img, TextureOptions::LINEAR),
                    _ => self.tex = Some(ctx.load_texture(format!("movie-{}", self.drawable), img, TextureOptions::LINEAR)),
                }
            }
        }
        self.tex.as_ref()
    }

    /// Live video: the default camera (Video4Linux /dev/video0, through ffmpeg) at `w` x `h`,
    /// filling the frame (cropped to its aspect).
    pub fn camera(ctx: &egui::Context, drawable: ObjId, w: u32, h: u32) -> Player {
        let shared = Arc::new(Shared::default());
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (ctx, w, h);
            shared.done.store(true, Ordering::Relaxed);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let sh = shared.clone();
            let ctx2 = ctx.clone();
            let (w, h) = ((w.max(2) + 1) & !1, (h.max(2) + 1) & !1);
            std::thread::spawn(move || {
                camera_worker(&sh, w, h, &ctx2);
                sh.reap();
                sh.done.store(true, Ordering::Relaxed);
            });
        }
        Player { drawable, data_id: 0, shared, tex: None, seq: 0 }
    }

    pub fn finished(&self) -> bool {
        self.shared.done.load(Ordering::Relaxed)
    }

    pub fn paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, on: bool) {
        self.shared.paused.store(on, Ordering::Relaxed);
    }

    /// Jump to `secs` from the movie's start (clamped to its length).
    pub fn seek(&self, secs: f64) {
        let len = self.length();
        let t = if len > 0.0 { secs.clamp(0.0, (len - 0.05).max(0.0)) } else { secs.max(0.0) };
        if let Ok(mut s) = self.shared.seek.lock() {
            *s = Some(t);
        }
        self.shared.pos_ms.store((t * 1000.0) as u64, Ordering::Relaxed);
    }

    /// Where it is playing (seconds).
    pub fn position(&self) -> f64 {
        self.shared.pos_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }

    /// How long it is (seconds; 0 when unknown).
    pub fn length(&self) -> f64 {
        self.shared.len_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }

    /// A camera or movie that can be paused and moved through (not live video).
    pub fn controllable(&self) -> bool {
        self.length() > 0.0
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.kill_all();
    }
}

/// (frames per second, has video, has audio) from ffprobe.
fn probe(path: &PathBuf) -> (f64, bool, bool) {
    let mut cmd = Command::new(resolve_tool("ffprobe"));
    crate::no_console(&mut cmd);
    let out = cmd
        .args(["-v", "error", "-show_entries", "stream=codec_type,avg_frame_rate", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let Ok(out) = out else { return (30.0, true, true) };
    let text = String::from_utf8_lossy(&out.stdout);
    let (mut fps, mut v, mut a) = (0.0, false, false);
    for line in text.lines() {
        let mut it = line.split(',');
        match (it.next().map(str::trim), it.next().map(str::trim)) {
            (Some("video"), r) => {
                v = true;
                if let Some((n, d)) = r.and_then(|r| r.split_once('/')) {
                    let (n, d) = (n.parse::<f64>().unwrap_or(0.0), d.parse::<f64>().unwrap_or(0.0));
                    if d > 0.0 && fps == 0.0 {
                        fps = n / d;
                    }
                }
            }
            (Some("audio"), _) => a = true,
            _ => {}
        }
    }
    if !(1.0..=240.0).contains(&fps) {
        fps = 30.0;
    }
    (fps, v, a)
}

fn worker(sh: &Shared, spec: &Spec, ctx: &egui::Context) {
    // wait for the cache copy (written by another thread); a stream (web video) has none
    let t0 = Instant::now();
    while spec.len > 0 && !std::fs::metadata(&spec.path).is_ok_and(|m| m.len() == spec.len) {
        if sh.stopped() || t0.elapsed() > Duration::from_secs(60) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let (fps, has_video, has_audio) = probe(&spec.path);
    if sh.stopped() {
        return;
    }
    let total = duration(&spec.path).unwrap_or(0.0);
    let end = if spec.end > spec.start { f64::from(spec.end) } else { total };
    sh.len_ms.store((end.max(0.0) * 1000.0) as u64, Ordering::Relaxed);
    // keep decoding cheap: at most 60 fps
    let fps = if fps > 60.0 { fps / (fps / 60.0).ceil() } else { fps };
    let video = spec.video.filter(|_| has_video);
    let audio = has_audio && spec.volume > 0.001;
    if video.is_none() && !audio {
        return;
    }
    let mut seq = 0u64;
    // where this pass starts (a jump restarts the pass there)
    let mut offset = f64::from(spec.start);
    let mut allow_hw = true;
    'pass: loop {
        if sh.stopped() {
            return;
        }
        let dur = (spec.end > spec.start).then(|| (f64::from(spec.end) - offset).max(0.01));
        sh.pos_ms.store((offset * 1000.0) as u64, Ordering::Relaxed);
        // a jump asked for: kill this pass's processes and start again at `t`
        macro_rules! jump {
            ($t:expr) => {{
                sh.reap();
                offset = $t;
                continue 'pass;
            }};
        }
        if audio {
            let mut c = Command::new(resolve_tool("ffplay"));
            crate::no_console(&mut c);
            c.args(["-nodisp", "-autoexit", "-loglevel", "quiet", "-volume", &format!("{}", (spec.volume * 100.0).round() as u32)]);
            if offset > 0.0 {
                c.args(["-ss", &format!("{:.3}", offset)]);
            }
            if let Some(d) = dur {
                c.args(["-t", &format!("{d:.3}")]);
            }
            c.arg(&spec.path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            match c.spawn() {
                Ok(child) => {
                    if let Ok(mut ch) = sh.children.lock() {
                        ch.push(child);
                    }
                }
                Err(e) => eprintln!("couldn't start ffplay: {e}"),
            }
        }
        let mut hw_used = false;
        let mut decoded_frames = 0u64;
        if let Some([w, h]) = video {
            let mut c = Command::new(resolve_tool("ffmpeg"));
            crate::no_console(&mut c);
            c.args(["-nostdin", "-loglevel", "error", "-threads", "0"]);
            let caps = hw_caps();
            let hw_args = hwaccel_args_for_mode(video_hw_mode(), caps.as_ref(), allow_hw);
            if !hw_args.is_empty() {
                hw_used = true;
                c.args(&hw_args);
            }
            if offset > 0.0 {
                c.args(["-ss", &format!("{:.3}", offset)]);
            }
            if let Some(d) = dur {
                c.args(["-t", &format!("{d:.3}")]);
            }
            c.arg("-i").arg(&spec.path);
            c.args(["-an", "-vf", &format!("fps={fps:.4},scale={w}:{h}:flags=bilinear"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"]);
            c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
            let mut child = match c.spawn() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("couldn't start ffmpeg: {e}");
                    return;
                }
            };
            let mut out = child.stdout.take();
            if let Ok(mut ch) = sh.children.lock() {
                ch.push(child);
            }
            if sh.stopped() {
                return;
            }
            let frame_len = (w * h * 4) as usize;
            let mut buf = vec![0u8; frame_len];
            let mut start: Option<Instant> = None;
            let mut n = 0u64;
            while let Some(o) = out.as_mut() {
                if let Some(t) = sh.take_seek() {
                    jump!(t);
                }
                let held = sh.hold();
                if let Some(t) = sh.take_seek() {
                    jump!(t);
                }
                if let Some(s) = start.as_mut() {
                    *s += held;
                }
                if o.read_exact(&mut buf).is_err() || sh.stopped() {
                    break;
                }
                sh.pos_ms.store(((offset + n as f64 / fps) * 1000.0) as u64, Ordering::Relaxed);
                // pace by the wall clock (the pipe's back-pressure keeps ffmpeg just ahead)
                let s = *start.get_or_insert_with(Instant::now);
                let due = s + Duration::from_secs_f64(n as f64 / fps);
                let now = Instant::now();
                if due > now {
                    std::thread::sleep(due - now);
                }
                n += 1;
                decoded_frames += 1;
                seq += 1;
                if let Ok(mut f) = sh.frame.lock() {
                    let rgba = match f.take() {
                        Some(mut old) if old.rgba.len() == frame_len => {
                            old.rgba.copy_from_slice(&buf);
                            old.rgba
                        }
                        _ => buf.clone(),
                    };
                    *f = Some(Frame { seq, size: [w as usize, h as usize], rgba });
                }
                ctx.request_repaint();
            }
        } else {
            // sound only: wait for ffplay to finish
            let mut began = Instant::now();
            loop {
                if sh.stopped() {
                    return;
                }
                if let Some(t) = sh.take_seek() {
                    jump!(t);
                }
                began += sh.hold();
                if let Some(t) = sh.take_seek() {
                    jump!(t);
                }
                sh.pos_ms.store(((offset + began.elapsed().as_secs_f64()) * 1000.0) as u64, Ordering::Relaxed);
                let running = sh
                    .children
                    .lock()
                    .map(|mut ch| ch.iter_mut().any(|c| matches!(c.try_wait(), Ok(None))))
                    .unwrap_or(false);
                if !running {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        // the graphics card couldn't decode it (no frame came): the pass again, at once (not after
        // its sound has played), decoded by the processor
        if hw_used && decoded_frames == 0 && !sh.stopped() {
            sh.reap();
            allow_hw = false;
            continue 'pass;
        }
        // finished one pass: wait for the sound to end too, then reap
        while !sh.stopped() && sh.children.lock().map(|mut ch| ch.iter_mut().any(|c| matches!(c.try_wait(), Ok(None)))).unwrap_or(false) {
            std::thread::sleep(Duration::from_millis(20));
        }
        sh.reap();
        if let Some(t) = sh.take_seek() {
            offset = t;
            continue;
        }
        if !spec.looping || sh.stopped() {
            // at the end, still there to be moved back through (until the slide changes)
            if sh.stopped() || total <= 0.0 {
                return;
            }
            sh.pos_ms.store((end * 1000.0) as u64, Ordering::Relaxed);
            loop {
                if sh.stopped() {
                    return;
                }
                if let Some(t) = sh.take_seek() {
                    offset = t;
                    sh.paused.store(false, Ordering::Relaxed);
                    continue 'pass;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        offset = f64::from(spec.start);
    }
}

static CAMERA: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The camera live video shows (KN_CAMERA, else the chosen one, else the first).
pub fn camera_device() -> String {
    if let Ok(d) = std::env::var("KN_CAMERA") {
        return d;
    }
    if let Some(d) = CAMERA.lock().ok().and_then(|c| c.clone()).filter(|d| !d.is_empty()) {
        return d;
    }
    cameras().into_iter().next().map(|(d, _)| d).unwrap_or_else(|| if cfg!(target_os = "windows") { String::new() } else { "/dev/video0".into() })
}

pub fn set_camera_device(dev: &str) {
    if let Ok(mut c) = CAMERA.lock() {
        *c = Some(dev.to_string());
    }
}

/// Windows: the cameras in `ffmpeg -list_devices true -f dshow -i dummy` (its error output), as
/// (device, name); DirectShow opens a camera by its name. Both the newer listing ("(video)" after
/// each name) and the older one (a "DirectShow video devices" heading) are read.
pub fn parse_dshow_cameras(stderr: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut in_video_section = false;
    for line in stderr.lines() {
        let trimmed = line.trim();
        if trimmed.contains("DirectShow video devices") {
            in_video_section = true;
            continue;
        }
        if trimmed.contains("DirectShow audio devices") {
            in_video_section = false;
            continue;
        }
        if trimmed.contains("Alternative name") {
            continue;
        }
        let is_video_line = trimmed.ends_with("(video)") || (in_video_section && !trimmed.ends_with("(audio)"));
        if !is_video_line {
            continue;
        }
        if let Some(start) = trimmed.find('"') {
            if let Some(end) = trimmed[start + 1..].find('"') {
                let name = trimmed[start + 1..start + 1 + end].trim().to_string();
                if !name.is_empty() && !out.iter().any(|(d, _)| *d == name) {
                    out.push((name.clone(), name));
                }
            }
        }
    }
    out
}

#[cfg(target_os = "windows")]
static WIN_CAMERAS: OnceLock<Mutex<Vec<(String, String)>>> = OnceLock::new();
#[cfg(target_os = "windows")]
static WIN_CAMERA_PROBE_STARTED: AtomicBool = AtomicBool::new(false);

/// Windows: list the cameras once, in the background (asking ffmpeg takes a moment).
pub fn start_camera_probe() {
    #[cfg(target_os = "windows")]
    if !WIN_CAMERA_PROBE_STARTED.swap(true, Ordering::Relaxed) {
        refresh_cameras();
    }
}

/// Windows: list the cameras again (Format > Live Video > Refresh, after plugging one in).
/// Elsewhere the list is read fresh each time, so there is nothing to do.
pub fn refresh_cameras() {
    #[cfg(target_os = "windows")]
    {
        let slot = WIN_CAMERAS.get_or_init(|| Mutex::new(Vec::new()));
        std::thread::spawn(move || {
            let mut cmd = Command::new(resolve_tool("ffmpeg"));
            crate::no_console(&mut cmd);
            let out = cmd
                .args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .output()
                .ok();
            if let Some(o) = out {
                let list = parse_dshow_cameras(&String::from_utf8_lossy(&o.stderr));
                if let Ok(mut g) = slot.lock() {
                    *g = list;
                }
            }
        });
    }
}

/// Cameras (video capture devices) with their names: from /sys/class/video4linux (a camera
/// often has several nodes, metadata and IR: only the first node of each named device is
/// kept), or on Windows the DirectShow list ffmpeg gave.
pub fn cameras() -> Vec<(String, String)> {
    #[cfg(target_os = "windows")]
    {
        start_camera_probe();
        return WIN_CAMERAS.get().and_then(|m| m.lock().ok().map(|g| g.clone())).unwrap_or_default();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut out: Vec<(String, String)> = Vec::new();
        let Ok(rd) = std::fs::read_dir("/sys/class/video4linux") else { return out };
        let mut nodes: Vec<(u32, String, String)> = rd
            .flatten()
            .filter_map(|e| {
                let node = e.file_name().to_string_lossy().to_string();
                let n: u32 = node.strip_prefix("video")?.parse().ok()?;
                let name = std::fs::read_to_string(e.path().join("name")).ok()?.trim().to_string();
                // index 0 is the capture node of a device (others are metadata)
                let index = std::fs::read_to_string(e.path().join("index")).ok().and_then(|i| i.trim().parse::<u32>().ok()).unwrap_or(0);
                (index == 0).then_some((n, format!("/dev/{node}"), name))
            })
            .collect();
        nodes.sort();
        for (_, dev, name) in nodes {
            if !out.iter().any(|(_, n)| *n == name) {
                out.push((dev, name));
            }
        }
        out
    }
}

/// Windows camera frames: the next BMP picture from ffmpeg's `image2pipe` stream, as RGBA
/// (opaque) in `out_rgba`, with its size. Each frame carries its own header, so a stream that
/// starts mid-frame or has stray bytes finds its way back to the next "BM" instead of showing
/// shifted, tinted pictures as raw frames did. None when the stream ends.
pub fn read_bmp_frame<R: Read>(
    reader: &mut R,
    expected_w: u32,
    expected_h: u32,
    raw_buf: &mut Vec<u8>,
    out_rgba: &mut Vec<u8>,
) -> Option<(u32, u32)> {
    let mut pushback: VecDeque<u8> = VecDeque::new();
    let next_byte = |r: &mut R, pb: &mut VecDeque<u8>| -> Option<u8> {
        if let Some(b) = pb.pop_front() {
            return Some(b);
        }
        let mut b = [0u8; 1];
        r.read_exact(&mut b).ok()?;
        Some(b[0])
    };
    let read_exact_buf = |r: &mut R, pb: &mut VecDeque<u8>, mut dst: &mut [u8]| -> bool {
        while !dst.is_empty() && !pb.is_empty() {
            if let Some(b) = pb.pop_front() {
                dst[0] = b;
                dst = &mut dst[1..];
            }
        }
        if dst.is_empty() {
            return true;
        }
        r.read_exact(dst).is_ok()
    };

    loop {
        let mut b0 = next_byte(reader, &mut pushback)?;
        while b0 != b'B' {
            b0 = next_byte(reader, &mut pushback)?;
        }
        let b1 = next_byte(reader, &mut pushback)?;
        if b1 != b'M' {
            pushback.push_front(b1);
            continue;
        }
        let mut hdr = [0u8; 52];
        if !read_exact_buf(reader, &mut pushback, &mut hdr) {
            return None;
        }

        let file_size = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
        let pixel_offset = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
        let dib_size = u32::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15]]);
        let bmp_w = i32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
        let bmp_h = i32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]);
        let planes = u16::from_le_bytes([hdr[24], hdr[25]]);
        let bpp = u16::from_le_bytes([hdr[26], hdr[27]]);
        let compression = u32::from_le_bytes([hdr[28], hdr[29], hdr[30], hdr[31]]);

        let valid = dib_size >= 40
            && planes == 1
            && compression == 0
            && (bpp == 24 || bpp == 32)
            && bmp_w > 0
            && bmp_h != 0
            && pixel_offset >= 54
            && file_size <= 64 * 1024 * 1024;

        if valid {
            let bw = bmp_w as u32;
            let bh = bmp_h.unsigned_abs();
            let bytes_per_px = (bpp / 8) as usize;
            let row_stride = (bw as usize * bytes_per_px + 3) & !3;
            if let Some(payload_len) = row_stride.checked_mul(bh as usize) {
                if bw == expected_w && bh == expected_h && file_size >= pixel_offset.saturating_add(payload_len) {
                    let mut extra = pixel_offset - 54;
                    while extra > 0 {
                        let _ = next_byte(reader, &mut pushback)?;
                        extra -= 1;
                    }
                    raw_buf.resize(payload_len, 0);
                    if !read_exact_buf(reader, &mut pushback, raw_buf) {
                        return None;
                    }
                    let mut trailing = file_size - pixel_offset - payload_len;
                    while trailing > 0 {
                        let _ = next_byte(reader, &mut pushback)?;
                        trailing -= 1;
                    }
                    let bw_usize = bw as usize;
                    let bh_usize = bh as usize;
                    out_rgba.resize(bw_usize * bh_usize * 4, 0);
                    let top_down = bmp_h < 0;
                    for y in 0..bh_usize {
                        let src_y = if top_down { y } else { bh_usize - 1 - y };
                        let src_row = &raw_buf[src_y * row_stride..src_y * row_stride + bw_usize * bytes_per_px];
                        let dst_row = &mut out_rgba[y * bw_usize * 4..(y + 1) * bw_usize * 4];
                        for x in 0..bw_usize {
                            let s = x * bytes_per_px;
                            let d = x * 4;
                            dst_row[d] = src_row[s + 2];
                            dst_row[d + 1] = src_row[s + 1];
                            dst_row[d + 2] = src_row[s];
                            dst_row[d + 3] = 255;
                        }
                    }
                    return Some((bw, bh));
                }
            }
        }

        // False "BM" sync: push hdr bytes back in order so any real "BM" inside hdr is still scanned.
        for &b in hdr.iter().rev() {
            pushback.push_front(b);
        }
    }
}

fn camera_worker(sh: &Shared, w: u32, h: u32, ctx: &egui::Context) {
    let device = camera_device();
    #[cfg(target_os = "windows")]
    if device.is_empty() || device.starts_with("/dev/") {
        return;
    }
    let mut c = Command::new(resolve_tool("ffmpeg"));
    crate::no_console(&mut c);
    #[cfg(target_os = "windows")]
    c.args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "dshow",
        "-rtbufsize",
        "100M",
        "-i",
        &format!("video={device}"),
        "-an",
        "-vf",
        &format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1"),
        "-f",
        "image2pipe",
        "-vcodec",
        "bmp",
        "-pix_fmt",
        "bgr24",
        "-",
    ]);
    #[cfg(not(target_os = "windows"))]
    c.args([
        "-nostdin",
        "-loglevel",
        "error",
        "-f",
        "v4l2",
        "-i",
        &device,
        "-an",
        "-vf",
        &format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"),
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-",
    ]);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = c.spawn() else { return };
    let mut out = child.stdout.take();
    if let Ok(mut ch) = sh.children.lock() {
        ch.push(child);
    }
    #[cfg(target_os = "windows")]
    {
        let Some(o) = out.take() else { return };
        let mut reader = std::io::BufReader::with_capacity(64 * 1024, o);
        let mut raw_buf = Vec::new();
        let mut rgba_buf = Vec::new();
        let mut seq = 0u64;
        while !sh.stopped() {
            let Some((fw, fh)) = read_bmp_frame(&mut reader, w, h, &mut raw_buf, &mut rgba_buf) else {
                break;
            };
            let frame_len = (fw as usize) * (fh as usize) * 4;
            seq += 1;
            if let Ok(mut f) = sh.frame.lock() {
                let rgba = match f.take() {
                    Some(mut old) if old.rgba.len() == frame_len => {
                        old.rgba.copy_from_slice(&rgba_buf);
                        old.rgba
                    }
                    _ => rgba_buf.clone(),
                };
                *f = Some(Frame { seq, size: [fw as usize, fh as usize], rgba });
            }
            ctx.request_repaint();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let frame_len = (w * h * 4) as usize;
        let mut buf = vec![0u8; frame_len];
        let mut seq = 0u64;
        while let Some(o) = out.as_mut() {
            if o.read_exact(&mut buf).is_err() || sh.stopped() {
                break;
            }
            seq += 1;
            if let Ok(mut f) = sh.frame.lock() {
                *f = Some(Frame { seq, size: [w as usize, h as usize], rgba: buf.clone() });
            }
            ctx.request_repaint();
        }
    }
}

/// Length of a movie file in seconds (ffprobe), if known.
pub fn duration(path: &std::path::Path) -> Option<f64> {
    let mut cmd = Command::new(resolve_tool("ffprobe"));
    crate::no_console(&mut cmd);
    let out = cmd
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// One frame of a movie at `t` seconds, as JPEG (Format > Movie > Poster Frame).
pub fn frame_jpeg(path: &std::path::Path, t: f64) -> Option<Vec<u8>> {
    let mut cmd = Command::new(resolve_tool("ffmpeg"));
    crate::no_console(&mut cmd);
    let out = cmd
        .args(["-v", "error", "-ss", &format!("{t:.3}"), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "image2", "-c:v", "mjpeg", "-q:v", "3", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}

/// Picture size of a movie's video stream (ffprobe).
pub fn video_size(path: &std::path::Path) -> Option<(f32, f32)> {
    let mut cmd = Command::new(resolve_tool("ffprobe"));
    crate::no_console(&mut cmd);
    let out = cmd
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&out.stdout);
    let (w, h) = t.trim().split_once(',')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

pub const MOVIE_EXT: &[&str] = &["mp4", "m4v", "mov", "webm", "mkv", "avi"];
pub const AUDIO_EXT: &[&str] = &["m4a", "mp3", "wav", "aac", "aif", "aiff", "flac", "ogg", "opus"];
pub const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg"];

/// What a picked file becomes on the slide.
pub enum Picked {
    Image(String, Vec<u8>),
    Movie(kn_model::insert::NewMovie),
}

/// Read a picture, movie or sound and work out what Keynote stores with it (size, length,
/// poster still). Runs on a background thread.
pub fn prepare(path: &std::path::Path) -> Result<Picked, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "media".into());
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if IMAGE_EXT.contains(&ext.as_str()) {
        return Ok(Picked::Image(name, bytes));
    }
    let audio_only = AUDIO_EXT.contains(&ext.as_str()) || video_size(path).is_none();
    if !audio_only && !MOVIE_EXT.contains(&ext.as_str()) {
        return Err(format!("\u{201c}{name}\u{201d} isn\u{2019}t a picture, movie or sound Keydeck can use"));
    }
    let duration = duration(path).unwrap_or(0.0) as f32;
    let (natural, poster) = if audio_only { (None, None) } else { (video_size(path), frame_jpeg(path, (duration as f64 * 0.1).min(1.0))) };
    Ok(Picked::Movie(kn_model::insert::NewMovie { bytes, name, poster, natural, duration, audio_only }))
}

/// Insert > Web Video: the playable stream of a YouTube / Vimeo page, looked up once in the
/// background (yt-dlp) and cached. None until it is known (or when it can't be played).
/// The yt-dlp to use: Keydeck's own copy (Help > Update Video Support), a user install, then
/// the system's.
pub fn yt_dlp() -> std::path::PathBuf {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    [home.join(".local/share/keydeck/bin/yt-dlp"), home.join(".local/bin/yt-dlp")].into_iter().find(|p| p.is_file()).unwrap_or_else(|| "yt-dlp".into())
}

/// Why the last web video couldn't play (taken once, to tell the user).
static WEB_ERROR: Mutex<Option<String>> = Mutex::new(None);

pub fn take_web_error() -> Option<String> {
    WEB_ERROR.lock().ok()?.take()
}

/// Keydeck's own JavaScript runtime for yt-dlp (YouTube needs one to unlock its formats).
fn deno() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
    [home.join(".local/share/keydeck/bin/deno"), home.join(".deno/bin/deno")].into_iter().find(|p| p.is_file())
}

/// A YouTube / Vimeo page's video as a local file, downloaded in the background with yt-dlp
/// into ~/.cache/keydeck/web (YouTube serves its streams to yt-dlp only, as separate picture
/// and sound that it merges): None until it's there. Kept, so the next play is instant. A
/// failed download is tried again after 30 s.
pub fn web_stream(page: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = page;
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::collections::HashMap;
        use std::hash::{Hash, Hasher};
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
        let dir = std::env::var_os("XDG_CACHE_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| home.join(".cache")).join("keydeck").join("web");
        let mut h = std::collections::hash_map::DefaultHasher::new();
        page.hash(&mut h);
        let file = dir.join(format!("{:016x}.mp4", h.finish()));
        if file.is_file() {
            return Some(file.to_string_lossy().to_string());
        }
        // page -> when a failed download ended (None while one runs)
        static TRIES: Mutex<Option<HashMap<String, Option<Instant>>>> = Mutex::new(None);
        let mut g = TRIES.lock().ok()?;
        let map = g.get_or_insert_with(HashMap::new);
        match map.get(page) {
            Some(None) => return None,
            Some(Some(t)) if t.elapsed().as_secs() < 30 => return None,
            _ => {}
        }
        map.insert(page.to_string(), None);
        let page = page.to_string();
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&dir);
            let part = file.with_extension("download.mp4");
            let mut cmd = Command::new(yt_dlp());
            if let Some(d) = deno() {
                cmd.arg("--js-runtimes").arg(format!("deno:{}", d.display()));
            }
            // H.264 picture up to 1080p with AAC sound (easy to decode), else whatever plays
            cmd.args(["--no-playlist", "--no-warnings", "-q", "-f", "bv*[height<=1080][vcodec^=avc1]+ba[ext=m4a]/bv*[height<=1080]+ba/b", "--merge-output-format", "mp4", "--force-overwrites", "-o"])
                .arg(&part)
                .arg(&page)
                .stdin(Stdio::null())
                .stdout(Stdio::null());
            let out = cmd.output();
            let ok = out.as_ref().is_ok_and(|o| o.status.success()) && part.is_file() && std::fs::rename(&part, &file).is_ok();
            if !ok {
                let _ = std::fs::remove_file(&part);
                let why = match &out {
                    Err(_) => "Web videos need yt-dlp, which isn't installed. Choose Help > Update Video Support.".to_string(),
                    Ok(o) => {
                        let err = String::from_utf8_lossy(&o.stderr);
                        eprintln!("web video: couldn't get {page}: {}", err.lines().last().unwrap_or(""));
                        // (an out-of-date yt-dlp also says "Unable to download ... HTTP Error 400")
                        let offline = ["Could not resolve", "Temporary failure in name resolution", "Network is unreachable", "No route to host", "timed out", "Connection refused"];
                        if offline.iter().any(|m| err.contains(m)) {
                            "This web video can't play: there's no internet connection.".to_string()
                        } else if err.contains("unavailable") || err.contains("Private video") || err.contains("removed") {
                            "This web video is no longer available.".to_string()
                        } else {
                            "This web video can't play: video support is out of date. Choose Help > Update Video Support.".to_string()
                        }
                    }
                };
                if let Ok(mut e) = WEB_ERROR.lock() {
                    *e = Some(why);
                }
            }
            if let Ok(mut g) = TRIES.lock() {
                if let Some(m) = g.as_mut() {
                    m.insert(page, (!ok).then(Instant::now));
                }
            }
        });
        None
    }
}

/// Help > Update Video Support: the latest yt-dlp from its official releases into Keydeck's
/// own folder (the system's copy is often too old for YouTube). Runs in the background;
/// the result goes to `done`.
/// Mark a downloaded tool runnable (Unix permissions; nothing to do elsewhere).
fn make_executable(p: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        Ok(())
    }
}

pub fn update_yt_dlp(done: std::sync::mpsc::Sender<Result<String, String>>) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = done.send(Err("Video playback is available in the desktop app.".into()));
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
        let dir = home.join(".local/share/keydeck/bin");
        let r = (|| -> Result<String, String> {
            // (the downloads below are the Linux builds)
            if !cfg!(target_os = "linux") {
                return Err("Video support can only be updated automatically on Linux".into());
            }
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let part = dir.join("yt-dlp.part");
            let ok = Command::new("curl")
                .args(["-fsSL", "--max-time", "300", "-o"])
                .arg(&part)
                .arg("https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp")
                .status()
                .map_err(|_| "curl isn't installed".to_string())?
                .success();
            if !ok {
                let _ = std::fs::remove_file(&part);
                return Err("Couldn't download yt-dlp (no internet connection?)".into());
            }
            make_executable(&part).map_err(|e| e.to_string())?;
            let bin = dir.join("yt-dlp");
            std::fs::rename(&part, &bin).map_err(|e| e.to_string())?;
            // YouTube also needs a JavaScript runtime: Deno, from its official releases
            if deno().is_none() {
                let zip = dir.join("deno.zip");
                let got = Command::new("curl")
                    .args(["-fsSL", "--max-time", "600", "-o"])
                    .arg(&zip)
                    .arg("https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip")
                    .status()
                    .is_ok_and(|s| s.success());
                if got {
                    let _ = Command::new("unzip").arg("-o").arg("-q").arg(&zip).arg("-d").arg(&dir).status();
                    let _ = make_executable(&dir.join("deno"));
                }
                let _ = std::fs::remove_file(&zip);
            }
            let v = Command::new(&bin).arg("--version").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
            Ok(format!("Video support updated (yt-dlp {v})"))
        })();
        let _ = done.send(r);
    });
}

/// Web videos (Insert > Web Video): a YouTube / Vimeo page's title, author and poster.
pub mod web {
    /// A fetched web video: page URL, title, author and poster picture (PNG / JPEG bytes).
    pub type Fetched = Result<(String, String, String, Vec<u8>), String>;

    /// Run a command and return its stdout, if it succeeds.
    fn run(cmd: &str, args: &[&str]) -> Option<Vec<u8>> {
        let o = std::process::Command::new(cmd).args(args).stdin(std::process::Stdio::null()).output().ok()?;
        o.status.success().then_some(o.stdout)
    }

    fn json_str(v: &str, key: &str) -> String {
        let pat = format!("\"{key}\"");
        let Some(i) = v.find(&pat) else { return String::new() };
        let rest = v[i + pat.len()..].trim_start().trim_start_matches(':').trim_start();
        let Some(rest) = rest.strip_prefix('"') else { return String::new() };
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).collect();
                        if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                            out.push(c);
                        }
                    }
                    Some(c) => out.push(c),
                    None => break,
                },
                c => out.push(c),
            }
        }
        out
    }

    /// A plain dark poster (with a play triangle) for when the video's picture can't be fetched.
    fn fallback_poster() -> Vec<u8> {
        let (w, h) = (1280u32, 720u32);
        let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([40, 40, 46, 255]));
        let (cx, cy, r) = (w as f32 / 2.0, h as f32 / 2.0, 90.0f32);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                // play triangle pointing right inside a circle
                if dx * dx + dy * dy < r * r {
                    let inside = dx > -r * 0.35 && dx < r * 0.5 && dy.abs() < (r * 0.5 - dx) * 0.6;
                    img.put_pixel(x, y, if inside { image::Rgba([255, 255, 255, 255]) } else { image::Rgba([90, 90, 98, 255]) });
                }
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        let _ = img.write_to(&mut out, image::ImageFormat::Png);
        out.into_inner()
    }

    /// Title, author and poster of a video page via its oEmbed description (YouTube / Vimeo).
    pub fn fetch(url: String) -> Fetched {
        let oembed = if url.contains("vimeo.com") {
            format!("https://vimeo.com/api/oembed.json?url={url}")
        } else {
            format!("https://www.youtube.com/oembed?format=json&url={url}")
        };
        let meta = run("curl", &["-fsL", "--max-time", "15", &oembed]).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
        let (title, author) = (json_str(&meta, "title"), json_str(&meta, "author_name"));
        // the largest YouTube still when there is one, else the oEmbed thumbnail
        let id = url.split("v=").nth(1).or_else(|| url.split("youtu.be/").nth(1)).map(|s| s.split(['&', '?', '#']).next().unwrap_or(s).to_string());
        let mut tries: Vec<String> = id.iter().map(|i| format!("https://img.youtube.com/vi/{i}/maxresdefault.jpg")).collect();
        let thumb = json_str(&meta, "thumbnail_url");
        if !thumb.is_empty() {
            tries.push(thumb);
        }
        let poster = tries.iter().find_map(|t| run("curl", &["-fsL", "--max-time", "20", t]).filter(|b| kn_format::objects::image_size(b).is_some())).unwrap_or_else(fallback_poster);
        Ok((url, title, author, poster))
    }

    /// A YouTube or Vimeo video's page (what Keynote accepts).
    pub fn video_link(u: &str) -> bool {
        let u = u.to_lowercase();
        if !(u.starts_with("http://") || u.starts_with("https://")) {
            return false;
        }
        (u.contains("youtube.com/watch?") && u.contains("v=")) || u.contains("youtu.be/") || u.contains("youtube.com/shorts/") || u.contains("youtube.com/embed/") || (u.contains("vimeo.com/") && u.rsplit('/').next().is_some_and(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_tool_prefers_env_dir() {
        let dir = std::env::temp_dir().join(format!("kn-ui-test-env-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let exe_name = if cfg!(target_os = "windows") { "ffmpeg.exe" } else { "ffmpeg" };
        let file = dir.join(exe_name);
        std::fs::write(&file, b"stub").unwrap();
        let got = resolve_tool_with("ffmpeg", Some(&dir), None);
        assert_eq!(got, file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_tool_falls_back_to_exe_bin() {
        let dir = std::env::temp_dir().join(format!("kn-ui-test-exe-{}", std::process::id()));
        let bin = dir.join("bin");
        let _ = std::fs::create_dir_all(&bin);
        let exe_name = if cfg!(target_os = "windows") { "ffprobe.exe" } else { "ffprobe" };
        let file = bin.join(exe_name);
        std::fs::write(&file, b"stub").unwrap();
        let got = resolve_tool_with("ffprobe", None, Some(&dir));
        assert_eq!(got, file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_tool_falls_back_to_path() {
        let got = resolve_tool_with("ffplay", None, None);
        assert_eq!(got, PathBuf::from("ffplay"));
    }

    #[test]
    fn parse_hw_caps_detects_nvidia_and_marks_unverified_vendors() {
        let hw = "Hardware acceleration methods:\ncuda\nd3d11va\n";
        let enc = "Encoders:\n V....D av1_nvenc            NVIDIA NVENC av1 encoder\n V....D h264_nvenc           NVIDIA NVENC H.264 encoder\n V....D av1_amf              AMD AMF AV1 encoder\n V....D h264_qsv             H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (Intel Quick Sync Video acceleration)\n V....D libx264              libx264 H.264\n";
        let caps = parse_hw_caps(Some(PathBuf::from("ffmpeg.exe")), hw, enc);
        assert!(caps.has_cuda);
        assert!(caps.has_d3d11va);
        assert!(caps.has_av1_nvenc);
        assert!(caps.has_h264_nvenc);
        assert!(caps.has_av1_amf);
        assert!(caps.has_h264_qsv);
        assert!(caps.has_libx264);
        assert_eq!(caps.summary(), "ffmpeg's graphics card encoders: NVIDIA (AV1, H.264), Intel (H.264), AMD (AV1)");
        assert_eq!(parse_hw_caps(None, "", "").summary(), "ffmpeg not found");
    }

    #[test]
    fn parse_hw_caps_handles_empty_output() {
        let caps = parse_hw_caps(None, "", "");
        assert!(!caps.has_cuda);
        assert!(!caps.has_av1_nvenc);
        assert!(caps.hwaccels.is_empty());
        assert!(caps.encoders.is_empty());
    }

    #[test]
    fn video_decode_args_and_fallback() {
        assert_eq!(VideoHwMode::from_key("auto"), VideoHwMode::Auto);
        assert_eq!(VideoHwMode::from_key("d3d11va"), VideoHwMode::D3d11va);
        assert_eq!(VideoHwMode::from_key("cuda"), VideoHwMode::Cuda);
        assert_eq!(VideoHwMode::from_key("software"), VideoHwMode::Software);
        assert_eq!(VideoHwMode::from_key("unknown"), VideoHwMode::Auto);

        let caps = HwMediaCaps { has_d3d11va: true, has_cuda: true, ..Default::default() };
        if cfg!(target_os = "windows") {
            assert_eq!(hwaccel_args_for_mode(VideoHwMode::Auto, Some(&caps), true), vec!["-hwaccel", "d3d11va"]);
            assert_eq!(hwaccel_args_for_mode(VideoHwMode::Cuda, Some(&caps), true), vec!["-hwaccel", "cuda"]);
            assert!(hwaccel_args_for_mode(VideoHwMode::Software, Some(&caps), true).is_empty());
            assert!(hwaccel_args_for_mode(VideoHwMode::Auto, Some(&caps), false).is_empty());
        } else {
            assert!(hwaccel_args_for_mode(VideoHwMode::Auto, Some(&caps), true).is_empty());
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_process_suspend_resume() {
        let mut cmd = Command::new("cmd");
        crate::no_console(&mut cmd);
        let mut child = cmd
            .args(["/C", "ping -n 4 127.0.0.1 >nul"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn dummy cmd");
        let pid = child.id();
        assert!(set_process_suspended(pid, true));
        assert!(set_process_suspended(pid, false));
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn parse_dshow_cameras_reads_physical_and_virtual_cameras() {
        let stderr = r#"
[dshow @ 000001] "Integrated Camera" (video)
[dshow @ 000001]   Alternative name "@device_pnp_\\?\usb#vid_04f2"
[dshow @ 000001] "Camera (NVIDIA Broadcast)" (video)
[dshow @ 000001] "OBS Virtual Camera" (video)
[dshow @ 000001] "Immersed Webcam" (video)
[dshow @ 000001] "Microphone (Realtek)" (audio)
"#;
        let cams = parse_dshow_cameras(stderr);
        assert_eq!(cams.len(), 4);
        assert_eq!(cams[0].0, "Integrated Camera");
        assert_eq!(cams[1].0, "Camera (NVIDIA Broadcast)");
        assert_eq!(cams[2].0, "OBS Virtual Camera");
        assert_eq!(cams[3].0, "Immersed Webcam");

        let legacy = "[dshow @ 01] DirectShow video devices\n[dshow @ 01]  \"OBS Virtual Camera\"\n[dshow @ 01] DirectShow audio devices\n[dshow @ 01]  \"Mic\"\n";
        assert_eq!(parse_dshow_cameras(legacy), vec![("OBS Virtual Camera".into(), "OBS Virtual Camera".into())]);
    }

    fn make_test_bmp(w: u32, h: i32, bpp: u16, rgb_pixels: &[[u8; 3]]) -> Vec<u8> {
        let bh = h.unsigned_abs();
        let bytes_per_px = (bpp / 8) as usize;
        let row_stride = (w as usize * bytes_per_px + 3) & !3;
        let payload_len = row_stride * bh as usize;
        let file_size = 54 + payload_len;
        let mut out = vec![0u8; file_size];
        out[0] = b'B';
        out[1] = b'M';
        out[2..6].copy_from_slice(&(file_size as u32).to_le_bytes());
        out[10..14].copy_from_slice(&54u32.to_le_bytes());
        out[14..18].copy_from_slice(&40u32.to_le_bytes());
        out[18..22].copy_from_slice(&(w as i32).to_le_bytes());
        out[22..26].copy_from_slice(&h.to_le_bytes());
        out[26..28].copy_from_slice(&1u16.to_le_bytes());
        out[28..30].copy_from_slice(&bpp.to_le_bytes());
        let top_down = h < 0;
        for y in 0..bh as usize {
            let dst_y = if top_down { y } else { bh as usize - 1 - y };
            for x in 0..w as usize {
                let [r, g, b] = rgb_pixels[y * w as usize + x];
                let off = 54 + dst_y * row_stride + x * bytes_per_px;
                out[off] = b;
                out[off + 1] = g;
                out[off + 2] = r;
                if bytes_per_px == 4 {
                    out[off + 3] = 0; // should be forced to 255 on decode
                }
            }
        }
        out
    }

    #[test]
    fn bmp_frame_decodes_bottom_up_bgr24_with_opaque_alpha() {
        // 3x2 (odd width tests 4-byte row padding)
        let pixels = [
            [10, 20, 30], [40, 50, 60], [70, 80, 90],
            [11, 22, 33], [44, 55, 66], [77, 88, 99],
        ];
        let bmp = make_test_bmp(3, 2, 24, &pixels);
        let mut cursor = std::io::Cursor::new(bmp);
        let (mut raw, mut rgba) = (Vec::new(), Vec::new());
        assert_eq!(read_bmp_frame(&mut cursor, 3, 2, &mut raw, &mut rgba), Some((3, 2)));
        assert_eq!(&rgba[0..4], &[10, 20, 30, 255]);
        assert_eq!(&rgba[12..16], &[11, 22, 33, 255]);
        assert_eq!(&rgba[20..24], &[77, 88, 99, 255]);
    }

    #[test]
    fn bmp_frame_decodes_top_down_and_bgra32() {
        let pixels = [[200, 100, 50], [1, 2, 3]];
        let bmp = make_test_bmp(2, -1, 32, &pixels);
        let mut cursor = std::io::Cursor::new(bmp);
        let (mut raw, mut rgba) = (Vec::new(), Vec::new());
        assert_eq!(read_bmp_frame(&mut cursor, 2, 1, &mut raw, &mut rgba), Some((2, 1)));
        assert_eq!(rgba, vec![200, 100, 50, 255, 1, 2, 3, 255]);
    }

    #[test]
    fn bmp_frame_resyncs_past_dshow_stdout_junk_and_fake_bm() {
        let pixels = [[12, 34, 56], [78, 90, 123]];
        let bmp = make_test_bmp(2, 1, 24, &pixels);
        let mut stream = b"junk\x00BM\x01\x02\x03\x04more_junk".to_vec();
        stream.extend_from_slice(&bmp);
        let mut cursor = std::io::Cursor::new(stream);
        let (mut raw, mut rgba) = (Vec::new(), Vec::new());
        assert_eq!(read_bmp_frame(&mut cursor, 2, 1, &mut raw, &mut rgba), Some((2, 1)));
        assert_eq!(rgba, vec![12, 34, 56, 255, 78, 90, 123, 255]);
    }

    #[test]
    fn bmp_frame_reads_multiple_consecutive_frames() {
        let f1 = make_test_bmp(1, 1, 24, &[[255, 0, 0]]);
        let f2 = make_test_bmp(1, 1, 24, &[[0, 255, 0]]);
        let mut stream = Vec::new();
        stream.extend_from_slice(&f1);
        stream.extend_from_slice(&f2);
        let mut cursor = std::io::Cursor::new(stream);
        let (mut raw, mut rgba) = (Vec::new(), Vec::new());
        assert_eq!(read_bmp_frame(&mut cursor, 1, 1, &mut raw, &mut rgba), Some((1, 1)));
        assert_eq!(rgba, vec![255, 0, 0, 255]);
        assert_eq!(read_bmp_frame(&mut cursor, 1, 1, &mut raw, &mut rgba), Some((1, 1)));
        assert_eq!(rgba, vec![0, 255, 0, 255]);
        assert_eq!(read_bmp_frame(&mut cursor, 1, 1, &mut raw, &mut rgba), None);
    }
}
