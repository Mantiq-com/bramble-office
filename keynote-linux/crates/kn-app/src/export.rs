//! File > Export To: PDF, Images (PNG / JPEG), Movie and Animated GIF, like Keynote's Export
//! dialog. Movies and GIFs (made with ffmpeg) either show each slide for a set time, or record
//! the show itself with its builds and transitions (play::Recording, with a progress bar). File > Print makes a PDF and opens it to print.
//!
//! Exports render one slide per frame (with a progress bar) so the UI never freezes.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

use egui::RichText;

use crate::app::App;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Pdf,
    Png,
    Jpeg,
    Movie,
    Gif,
    /// A web page that plays the slides (keys, clicks, full screen).
    Html,
    /// PowerPoint: editable shapes, text, pictures and tables (pptx.rs), or with
    /// `pptx_pictures` each slide as a full-slide picture with text boxes over it.
    Pptx,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    Good,
    Better,
    Best,
}

impl Quality {
    fn width(self) -> u32 {
        match self {
            Quality::Good => 1280,
            Quality::Better => 1920,
            Quality::Best => 3840,
        }
    }
}

pub struct ExportState {
    pub open: bool,
    pub format: Format,
    pub quality: Quality,
    pub include_skipped: bool,
    picking: Option<Receiver<Option<PathBuf>>>,
    job: Option<Job>,
    /// Movie / GIF: seconds each slide is shown.
    pub seconds: f32,
    /// Movie / GIF: play the show with its builds and transitions (else one still per slide).
    pub animated: bool,
    /// ffmpeg running in the background: (output, result).
    encoding: Option<(PathBuf, Receiver<Result<String, String>>)>,
    /// File > Print: export a PDF to a temporary file, then open it.
    print: bool,
    /// PowerPoint: slides as pictures (exactly as they look) instead of editable objects.
    pub pptx_pictures: bool,
}

impl Default for ExportState {
    fn default() -> Self {
        ExportState {
            open: false,
            format: Format::Pdf,
            quality: Quality::Better,
            include_skipped: false,
            picking: None,
            job: None,
            seconds: 5.0,
            animated: true,
            encoding: None,
            print: false,
            pptx_pictures: false,
        }
    }
}

struct Job {
    format: Format,
    path: PathBuf,
    indices: Vec<usize>,
    next: usize,
    width: u32,
    /// PDF pages: (pixel w, pixel h, JPEG bytes)
    pages: Vec<(u32, u32, Vec<u8>)>,
    page_size: (f32, f32),
    stem: String,
    /// Movie / GIF frames are written here before encoding.
    frames: Option<PathBuf>,
    seconds: f32,
    /// PowerPoint: each slide's text boxes as PowerPoint text (over its picture).
    texts: Vec<String>,
    /// WebAssembly image export: `(filename, encoded PNG/JPEG bytes)` bundled into a ZIP.
    #[cfg(target_arch = "wasm32")]
    web_images: Vec<(String, Vec<u8>)>,
}

impl ExportState {
    pub fn show(&mut self, format: Format) {
        self.open = true;
        self.format = format;
    }
}

pub fn ui(app: &mut App, ctx: &egui::Context) {
    dialog(app, ctx);
    poll_pick(app);
    tick(app, ctx);
    poll_encoding(app, ctx);
}

/// File > Print…: a PDF of the slides opened in the PDF viewer (print from there).
pub fn print(app: &mut App) {
    let stem = app.doc.as_ref().and_then(|d| d.path.as_ref()).and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".into());
    #[cfg(target_arch = "wasm32")]
    {
        app.export.format = Format::Pdf;
        app.export.print = true;
        start_job(app, PathBuf::from(format!("{stem}.pdf")));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // (no home folder: nothing changes, as before)
        let Some(dir) = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache/keydeck/print")) else { return };
        let _ = std::fs::create_dir_all(&dir);
        app.export.format = Format::Pdf;
        app.export.print = true;
        start_job(app, dir.join(format!("{stem}.pdf")));
    }
}

fn poll_encoding(app: &mut App, ctx: &egui::Context) {
    let Some((out, rx)) = &app.export.encoding else { return };
    match rx.try_recv() {
        Ok(r) => {
            let msg = match &r {
                Ok(how) if how.is_empty() => format!("Exported to {}", out.display()),
                Ok(how) => format!("Exported to {} ({how})", out.display()),
                Err(e) => format!("Export failed: {e}"),
            };
            app.export.encoding = None;
            app.notify(msg.clone());
            // KN_RECORD (automated checks): quit when done
            if std::env::var_os("KN_RECORD").is_some() {
                eprintln!("{msg}");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => {
            egui::Window::new("Exporting…").pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Encoding the video…");
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        Err(_) => app.export.encoding = None,
    }
}

fn dialog(app: &mut App, ctx: &egui::Context) {
    if !app.export.open {
        return;
    }
    let mut open = true;
    let mut go = false;
    egui::Window::new("Export Your Presentation").pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
        let e = &mut app.export;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut e.format, Format::Pdf, "PDF");
            if ui.selectable_label(matches!(e.format, Format::Png | Format::Jpeg), "Images").clicked() && !matches!(e.format, Format::Png | Format::Jpeg) {
                e.format = Format::Png;
            }
            ui.selectable_value(&mut e.format, Format::Movie, "Movie");
            ui.selectable_value(&mut e.format, Format::Gif, "Animated GIF");
            ui.selectable_value(&mut e.format, Format::Html, "HTML");
            ui.selectable_value(&mut e.format, Format::Pptx, "PowerPoint");
        });
        ui.separator();
        if matches!(e.format, Format::Movie | Format::Gif) {
            ui.horizontal(|ui| {
                ui.label("Go to next slide after:");
                crate::theme::stepper32(ui, &mut e.seconds, 0.5, 0.5..=60.0, " s", 1);
            });
            if e.format == Format::Movie {
                // Keynote's Video Codec (H.264, HEVC; AV1 too here), remembered in Settings
                ui.horizontal(|ui| {
                    ui.label("Video codec:");
                    let cur = Codec::from_key(&app.settings.export_codec);
                    crate::theme::combo("export-codec").selected_text(cur.name()).show_ui(ui, |ui| {
                        for (c, key, name) in Codec::ALL {
                            if ui.selectable_label(c == cur, name).clicked() && c != cur {
                                app.settings.export_codec = key.into();
                                app.settings.save();
                            }
                        }
                    });
                });
            }
            ui.checkbox(&mut e.animated, "Include builds and transitions");
            if e.animated {
                ui.label(RichText::new("The show plays in the window while it is recorded; clicks come by themselves.").small().color(crate::theme::TEXT_DIM()));
            }
        }
        if e.format == Format::Pptx {
            ui.checkbox(&mut e.pptx_pictures, "Slides as pictures");
            let note = if e.pptx_pictures {
                "Each slide as a picture (exactly as it looks here) with its text editable over it, and the presenter notes."
            } else {
                "Shapes, text, pictures, tables, backgrounds and presenter notes stay editable; charts and movies go as pictures. Builds and transitions are left out."
            };
            ui.label(RichText::new(note).small().color(crate::theme::TEXT_DIM()));
        }
        if matches!(e.format, Format::Png | Format::Jpeg) {
            ui.horizontal(|ui| {
                ui.label("Format:");
                ui.radio_value(&mut e.format, Format::Png, "PNG");
                ui.radio_value(&mut e.format, Format::Jpeg, "JPEG");
            });
        }
        ui.horizontal(|ui| {
            ui.label(match e.format {
                Format::Pdf => "Image Quality:",
                Format::Movie | Format::Gif => "Resolution:",
                _ => "Size:",
            });
            ui.radio_value(&mut e.quality, Quality::Good, "Good");
            ui.radio_value(&mut e.quality, Quality::Better, "Better");
            ui.radio_value(&mut e.quality, Quality::Best, "Best");
        });
        ui.checkbox(&mut e.include_skipped, "Include skipped slides");
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(RichText::new("Next…").strong()).clicked() {
                go = true;
            }
        });
    });
    // scripted runs press Next themselves
    if std::env::var_os("KN_EXPORT_TO").is_some() {
        go = true;
    }
    if go {
        open = false;
        start_pick(app);
    }
    app.export.open = open;
}

fn start_pick(app: &mut App) {
    // scripted runs: KN_EXPORT_TO names the file (no native dialog)
    if let Some(p) = std::env::var_os("KN_EXPORT_TO") {
        app.export.print = false;
        start_job(app, PathBuf::from(p));
        return;
    }
    let format = app.export.format;
    let name = app
        .doc
        .as_ref()
        .and_then(|d| d.path.as_ref())
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Untitled".into());
    #[cfg(target_arch = "wasm32")]
    {
        if matches!(format, Format::Movie | Format::Gif) {
            app.notify("Movie and animated GIF export is only available in the desktop app");
            return;
        }
        let target = match format {
            Format::Pdf => format!("{name}.pdf"),
            Format::Pptx => format!("{name}.pptx"),
            Format::Html => format!("{name}.html"),
            Format::Png | Format::Jpeg => format!("{name}-slides.zip"),
            Format::Movie | Format::Gif => unreachable!(),
        };
        app.export.print = false;
        start_job(app, PathBuf::from(target));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let r = match format {
                Format::Pdf => kn_ui::files::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(format!("{name}.pdf")).save_file(),
                Format::Movie => kn_ui::files::FileDialog::new().add_filter("MPEG-4 Movie", &["mp4"]).set_file_name(format!("{name}.mp4")).save_file(),
                Format::Gif => kn_ui::files::FileDialog::new().add_filter("Animated GIF", &["gif"]).set_file_name(format!("{name}.gif")).save_file(),
                Format::Pptx => kn_ui::files::FileDialog::new().add_filter("PowerPoint", &["pptx"]).set_file_name(format!("{name}.pptx")).save_file(),
                Format::Html => kn_ui::files::FileDialog::new().set_title("Name of the web page folder").set_file_name(name.clone()).save_file(),
                _ => kn_ui::files::FileDialog::new().set_title("Choose a folder for the images").pick_folder(),
            };
            let _ = tx.send(r);
        });
        app.export.picking = Some(rx);
    }
}

fn poll_pick(app: &mut App) {
    let Some(rx) = &app.export.picking else { return };
    let Ok(res) = rx.try_recv() else { return };
    app.export.picking = None;
    let Some(path) = res else { return };
    app.export.print = false;
    start_job(app, path);
}

/// Start an animated movie / GIF export to `path` with the current settings (tests).
pub fn record_to(app: &mut App, path: PathBuf) {
    app.export.animated = true;
    start_job(app, path);
}

/// The file name with the format's extension (a name typed without one would otherwise save as a
/// file nothing opens).
fn with_extension(path: PathBuf, format: Format) -> PathBuf {
    let ext = match format {
        Format::Pdf => "pdf",
        Format::Movie => "mp4",
        Format::Gif => "gif",
        Format::Pptx => "pptx",
        Format::Html => "html",
        Format::Png | Format::Jpeg => return path,
    };
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
        return path;
    }
    let mut s = path.into_os_string();
    s.push(".");
    s.push(ext);
    PathBuf::from(s)
}

fn start_job(app: &mut App, path: PathBuf) {
    let path = with_extension(path, app.export.format);
    // images go in a folder on desktop (a ZIP on WebAssembly)
    #[cfg(not(target_arch = "wasm32"))]
    if matches!(app.export.format, Format::Png | Format::Jpeg) {
        if let Err(e) = std::fs::create_dir_all(&path) {
            app.notify(format!("Export failed: {e}"));
            return;
        }
    }
    // PowerPoint with editable objects: written in one go
    if app.export.format == Format::Pptx && !app.export.pptx_pictures {
        let Some(doc) = app.doc.as_ref() else { return };
        let r = &mut app.renderer;
        #[cfg(target_arch = "wasm32")]
        {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled.pptx".into());
            let res = crate::textures::guarded("export", || crate::pptx::write_bytes(doc, r, None));
            match res {
                Some(Ok(bytes)) => match kn_ui::web::files::download_file(&name, &bytes) {
                    Ok(()) => app.notify(format!("Exported {name}")),
                    Err(e) => app.notify(format!("Export failed: {e}")),
                },
                Some(Err(e)) => app.notify(format!("Export failed: {e}")),
                None => app.notify("Export failed: internal error"),
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let res = crate::textures::guarded("export", || crate::pptx::write(doc, r, &path, None));
            match res {
                Some(Ok(())) => app.notify(format!("Exported to {}", path.display())),
                Some(Err(e)) => app.notify(format!("Export failed: {e}")),
                None => app.notify("Export failed: internal error"),
            }
            return;
        }
    }
    let Some(doc) = app.doc.as_ref() else { return };
    let size = doc.slide_size();
    let indices: Vec<usize> = (0..app.slides.len()).filter(|i| app.export.include_skipped || !app.slides[*i].skipped).collect();
    let stem = doc
        .path
        .as_ref()
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Slide".into());
    let format = app.export.format;
    #[cfg(target_arch = "wasm32")]
    let frames: Option<PathBuf> = None;
    #[cfg(not(target_arch = "wasm32"))]
    let frames = matches!(format, Format::Movie | Format::Gif).then(|| std::env::temp_dir().join(format!("kn-export-{}", std::process::id())));
    // (before the show is recorded: without ffmpeg it would only fail at the end)
    #[cfg(not(target_arch = "wasm32"))]
    if frames.is_some() && !ffmpeg_available() {
        app.notify("Movie and animated GIF export need ffmpeg: install it (ffmpeg.org) and try again");
        return;
    }
    // with builds and transitions: record the show itself
    if let (Some(dir), true) = (frames.clone(), app.export.animated) {
        let _ = std::fs::remove_dir_all(&dir);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            app.notify(format!("Export failed: {e}"));
            return;
        }
        let width = match format {
            Format::Gif => app.export.quality.width().min(960) / 2 * 2,
            _ => app.export.quality.width(),
        };
        let fps = if format == Format::Gif { 15.0 } else { 30.0 };
        let first = indices.first().copied().unwrap_or(0);
        app.renderer.set_async_images(false);
        let mut play = crate::play::Play::new(first, true, false, false);
        play.recording = Some(crate::play::Recording::new(dir, path, format, fps, app.export.seconds, width));
        app.play = Some(play);
        return;
    }
    if let Some(f) = &frames {
        let _ = std::fs::remove_dir_all(f);
        if let Err(e) = std::fs::create_dir_all(f) {
            app.notify(format!("Export failed: {e}"));
            return;
        }
    }
    let width = match format {
        // GIFs get big quickly; Keynote's GIF sizes are small too
        Format::Gif => app.export.quality.width().min(960) / 2 * 2,
        _ => app.export.quality.width(),
    };
    app.export.job = Some(Job {
        format,
        path,
        indices,
        next: 0,
        width,
        pages: Vec::new(),
        page_size: (size.w, size.h),
        stem,
        frames,
        seconds: app.export.seconds,
        texts: Vec::new(),
        #[cfg(target_arch = "wasm32")]
        web_images: Vec::new(),
    });
}

fn tick(app: &mut App, ctx: &egui::Context) {
    let Some(mut job) = app.export.job.take() else { return };
    // progress window
    let total = job.indices.len().max(1);
    let mut cancel = false;
    egui::Window::new("Exporting…").pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.add(egui::ProgressBar::new(job.next as f32 / total as f32).show_percentage().desired_width(280.0));
        ui.label(format!("Slide {} of {}", (job.next + 1).min(total), total));
        if ui.button("Cancel").clicked() {
            cancel = true;
        }
    });
    if cancel {
        app.notify("Export cancelled");
        return;
    }
    if job.next < job.indices.len() {
        let i = job.indices[job.next];
        let pptx = job.format == Format::Pptx;
        let mut text = String::new();
        let rendered = app.scene(i).and_then(|sc| {
            let doc = app.doc.as_ref()?;
            let r = &mut app.renderer;
            crate::textures::guarded("export", || {
                if pptx {
                    let (ids, xml) = crate::pptx_text::text_boxes(r, &sc);
                    text = xml;
                    crate::pptx_text::render_without(r, doc, &sc, job.width, &ids)
                } else {
                    r.render_scene(doc, &sc, job.width)
                }
            })
            .flatten()
        });
        if pptx {
            job.texts.push(text);
        }
        if let Some(pm) = rendered {
            if let Err(e) = write_slide(&mut job, &pm) {
                app.notify(format!("Export failed: {e}"));
                return;
            }
        }
        job.next += 1;
        ctx.request_repaint();
        app.export.job = Some(job);
        return;
    }
    // finished
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = job.frames.clone() {
        let (tx, rx) = channel();
        let (format, out, secs, movie) = (job.format, job.path.clone(), job.seconds, MovieOptions::of(&app.settings));
        std::thread::spawn(move || {
            let r = encode(format, &dir, &out, secs, movie);
            let _ = std::fs::remove_dir_all(&dir);
            let _ = tx.send(r);
        });
        app.export.encoding = Some((job.path, rx));
        return;
    }
    let notes: Vec<String> = job.indices.iter().map(|&i| app.slides.get(i).and_then(|s| app.doc.as_ref().map(|d| d.notes(s.slide))).unwrap_or_default()).collect();
    #[cfg(target_arch = "wasm32")]
    {
        let out_name = job.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "export".into());
        let bytes = match job.format {
            Format::Pdf => Ok(pdf_bytes(&job)),
            Format::Html => Ok(html_bytes(&job, &notes)),
            Format::Pptx => pptx_bytes(&job, &notes),
            Format::Png | Format::Jpeg => images_zip_bytes(&job.web_images),
            Format::Movie | Format::Gif => Err("Movie and animated GIF export is only available in the desktop app".into()),
        };
        let was_print = app.export.print;
        app.export.print = false;
        match bytes.and_then(|b| kn_ui::web::files::download_file(&out_name, &b)) {
            Ok(()) if was_print => app.notify(format!("Downloaded {out_name}: open it to print")),
            Ok(()) => app.notify(format!("Exported {out_name}")),
            Err(e) => app.notify(format!("Export failed: {e}")),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let result = match job.format {
            Format::Pdf => write_pdf(&job),
            Format::Html => write_html(&job, &notes),
            Format::Pptx => write_pptx(&job, &notes),
            _ => Ok(()),
        };
        match result {
            Ok(()) if app.export.print => {
                app.export.print = false;
                match kn_ui::open_command(&job.path).stdin(std::process::Stdio::null()).spawn() {
                    Ok(_) => app.notify("Opened the slides as a PDF: print from the viewer"),
                    Err(e) => app.notify(format!("Couldn't open the PDF ({e}); it is at {}", job.path.display())),
                }
            }
            Ok(()) => app.notify(format!("Exported to {}", job.path.display())),
            Err(e) => app.notify(format!("Export failed: {e}")),
        }
    }
}

/// A recorded show (play::Recording) is over: encode its frames in the background.
pub fn finish_recording(app: &mut App, dir: PathBuf, out: PathBuf, format: Format, fps: f32, frames: u32) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (dir, out, format, fps, frames);
        app.notify("Movie recording is only available in the desktop app");
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if frames == 0 {
            let _ = std::fs::remove_dir_all(&dir);
            app.notify("Export cancelled");
            return;
        }
        let (tx, rx) = channel();
        let (o, movie) = (out.clone(), MovieOptions::of(&app.settings));
        std::thread::spawn(move || {
            let r = encode_frames(format, &dir, &o, fps, movie);
            let _ = std::fs::remove_dir_all(&dir);
            let _ = tx.send(r);
        });
        app.export.encoding = Some((out, rx));
        app.notify("Encoding the movie…");
    }
}

/// Movie export's video codec (Keynote's Export > Movie > Video Codec), kept in Settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}

impl Codec {
    pub const ALL: [(Codec, &'static str, &'static str); 3] = [(Codec::H264, "h264", "H.264"), (Codec::Hevc, "h265", "HEVC (H.265)"), (Codec::Av1, "av1", "AV1")];

    pub fn from_key(k: &str) -> Codec {
        Codec::ALL.iter().find(|c| c.1 == k).map(|c| c.0).unwrap_or(Codec::H264)
    }
    pub fn key(self) -> &'static str {
        Codec::ALL.iter().find(|c| c.0 == self).map(|c| c.1).unwrap_or("h264")
    }
    pub fn name(self) -> &'static str {
        Codec::ALL.iter().find(|c| c.0 == self).map(|c| c.2).unwrap_or("H.264")
    }
}

/// Settings > Performance > Movie export: who encodes movies. The processor (the default, as
/// before), or the graphics card through ffmpeg's NVIDIA (NVENC), Intel (Quick Sync) or AMD
/// (AMF) encoders, falling back to the processor when the card can't.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Encoder {
    Processor,
    /// Whichever graphics card encoder ffmpeg has.
    Auto,
    Nvidia,
    Intel,
    Amd,
}

impl Encoder {
    pub const ALL: [(Encoder, &'static str, &'static str); 5] = [
        (Encoder::Processor, "software", "Processor"),
        (Encoder::Auto, "auto", "Graphics card when there is one"),
        (Encoder::Nvidia, "nvenc", "NVIDIA graphics card (NVENC)"),
        (Encoder::Intel, "qsv", "Intel graphics (Quick Sync)"),
        (Encoder::Amd, "amf", "AMD graphics card (AMF)"),
    ];

    pub fn from_key(k: &str) -> Encoder {
        Encoder::ALL.iter().find(|c| c.1 == k).map(|c| c.0).unwrap_or(Encoder::Processor)
    }
}

/// One way to encode the movie: ffmpeg's encoder and its options.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Attempt {
    pub encoder: String,
    pub args: Vec<&'static str>,
    /// For the message when done ("HEVC, NVIDIA graphics card").
    pub what: String,
}

/// The encoders to try in turn for `codec`: the graphics card's (as `pref` asks and ffmpeg has
/// them), then the processor's, and H.264 on the processor last (every ffmpeg has it). The
/// graphics card encoders get a constant-quality setting near x264's default (without one some
/// use a very low bit rate). NVIDIA's was tried by the author of #33; the Intel and AMD ones
/// follow ffmpeg's documentation and weren't tried on real cards. One that fails just hands over
/// to the next.
pub fn encoder_chain(codec: Codec, pref: Encoder, caps: Option<&kn_ui::media::HwMediaCaps>) -> Vec<Attempt> {
    let has = |name: &str| caps.is_some_and(|c| c.encoders.iter().any(|e| e == name));
    let (prefix, label) = match codec {
        Codec::H264 => ("h264", "H.264"),
        Codec::Hevc => ("hevc", "HEVC"),
        Codec::Av1 => ("av1", "AV1"),
    };
    let cards: [(Encoder, &str, &[&'static str], &str); 3] = [
        (Encoder::Nvidia, "nvenc", &["-pix_fmt", "yuv420p", "-preset", "p5", "-rc", "vbr", "-cq", "23", "-b:v", "0"], "NVIDIA graphics card"),
        (Encoder::Intel, "qsv", &["-pix_fmt", "nv12", "-global_quality", "23"], "Intel graphics"),
        (Encoder::Amd, "amf", &["-pix_fmt", "nv12", "-rc", "cqp", "-qp_i", "23", "-qp_p", "23"], "AMD graphics card"),
    ];
    let mut out = Vec::new();
    for (who, suffix, args, card) in cards {
        let name = format!("{prefix}_{suffix}");
        if (pref == who || pref == Encoder::Auto) && has(&name) {
            out.push(Attempt { encoder: name, args: args.to_vec(), what: format!("{label}, {card}") });
        }
    }
    match codec {
        Codec::Hevc if caps.is_none_or(|c| c.has_libx265) => out.push(Attempt { encoder: "libx265".into(), args: vec!["-pix_fmt", "yuv420p"], what: label.into() }),
        Codec::Av1 if caps.is_none_or(|c| c.has_libsvtav1) => out.push(Attempt { encoder: "libsvtav1".into(), args: vec!["-pix_fmt", "yuv420p"], what: label.into() }),
        _ => {}
    }
    out.push(Attempt { encoder: "libx264".into(), args: vec!["-pix_fmt", "yuv420p"], what: "H.264".into() });
    // HEVC in an MP4 that Apple's players open too: tagged hvc1
    for a in out.iter_mut().filter(|a| a.encoder.starts_with("hevc") || a.encoder == "libx265") {
        a.args.extend(["-tag:v", "hvc1"]);
    }
    out
}

/// A movie: each of `encoder_chain`'s encoders in turn until one works. `input` adds the frames
/// (and frame rate) to the command. The answer says what made it when that isn't the usual
/// H.264 on the processor (or why the codec asked for wasn't made).
fn encode_movie(input: &dyn Fn(&mut std::process::Command), out: &std::path::Path, codec: Codec, pref: Encoder, limit: std::time::Duration) -> Result<String, String> {
    // (asking ffmpeg what it has takes a moment: only when something else than the usual is asked)
    let caps = (codec != Codec::H264 || pref != Encoder::Processor).then(kn_ui::media::hw_caps_now);
    let chain = encoder_chain(codec, pref, caps.as_ref());
    let mut err = String::from("ffmpeg failed");
    for a in &chain {
        let mut cmd = std::process::Command::new(kn_ui::media::resolve_tool("ffmpeg"));
        input(&mut cmd);
        cmd.args(["-c:v", a.encoder.as_str()]).args(&a.args).args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2", "-movflags", "+faststart"]).arg(out);
        match run_ffmpeg(cmd, limit) {
            Ok(()) => {
                let usual = a.encoder == "libx264" && codec == Codec::H264;
                return Ok(if usual {
                    String::new()
                } else if a.encoder == "libx264" {
                    format!("H.264: this ffmpeg couldn't make {}", codec.name())
                } else {
                    a.what.to_string()
                });
            }
            Err(e) => err = e,
        }
    }
    Err(err)
}

/// What Movie export makes: the codec and who encodes it (Settings).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MovieOptions {
    pub codec: Codec,
    pub encoder: Encoder,
}

impl Default for MovieOptions {
    fn default() -> Self {
        MovieOptions { codec: Codec::H264, encoder: Encoder::Processor }
    }
}

impl MovieOptions {
    fn of(s: &crate::settings::Settings) -> MovieOptions {
        MovieOptions { codec: Codec::from_key(&s.export_codec), encoder: Encoder::from_key(&s.export_encoder) }
    }
}

const GIF_FILTER: [&str; 4] = ["-vf", "split[a][b];[a]palettegen[p];[b][p]paletteuse", "-loop", "0"];

/// Movie or GIF from the recorded frames f00000.png… at `fps`. Ok: a note on how it was made.
fn encode_frames(format: Format, frames: &std::path::Path, out: &std::path::Path, fps: f32, movie: MovieOptions) -> Result<String, String> {
    let input = frames.join("f%05d.png");
    let rate = format!("{fps}");
    let add_input = |cmd: &mut std::process::Command| {
        cmd.args(["-y", "-loglevel", "error", "-framerate", &rate, "-i"]).arg(&input);
    };
    let limit = std::time::Duration::from_secs(3600);
    if format == Format::Gif {
        let mut cmd = std::process::Command::new(kn_ui::media::resolve_tool("ffmpeg"));
        add_input(&mut cmd);
        cmd.args(GIF_FILTER).arg(out);
        return run_ffmpeg(cmd, limit).map(|()| String::new());
    }
    encode_movie(&add_input, out, movie.codec, movie.encoder, limit)
}

/// Movie or animated GIF from numbered PNG frames, one per slide, with ffmpeg. Ok: a note on
/// how it was made.
fn encode(format: Format, frames: &std::path::Path, out: &std::path::Path, secs: f32, movie: MovieOptions) -> Result<String, String> {
    let input = frames.join("f%04d.png");
    let rate = format!("1/{secs}");
    let add_input = |cmd: &mut std::process::Command| {
        cmd.args(["-y", "-loglevel", "error", "-framerate", &rate, "-i"]).arg(&input);
    };
    let limit = std::time::Duration::from_secs(1800);
    if format == Format::Gif {
        let mut cmd = std::process::Command::new(kn_ui::media::resolve_tool("ffmpeg"));
        add_input(&mut cmd);
        cmd.args(GIF_FILTER).arg(out);
        return run_ffmpeg(cmd, limit).map(|()| String::new());
    }
    // (the stills as a 30 fps movie)
    let add_input_30 = |cmd: &mut std::process::Command| {
        add_input(cmd);
        cmd.args(["-r", "30"]);
    };
    encode_movie(&add_input_30, out, movie.codec, movie.encoder, limit)
}


/// Whether ffmpeg can be run.
#[cfg(not(target_arch = "wasm32"))]
fn ffmpeg_available() -> bool {
    let mut cmd = std::process::Command::new(kn_ui::media::resolve_tool("ffmpeg"));
    cmd.arg("-version").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    kn_ui::no_console(&mut cmd).status().is_ok_and(|s| s.success())
}

/// Run ffmpeg, stopped after `limit` (GNU `timeout` isn't there on Windows or macOS); the
/// error is the last line it printed.
fn run_ffmpeg(mut cmd: std::process::Command, limit: std::time::Duration) -> Result<(), String> {
    use std::process::Stdio;
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = kn_ui::no_console(&mut cmd).spawn().map_err(|e| format!("ffmpeg is needed for this export ({e})"))?;
    // (read on a thread, so a chatty ffmpeg never blocks on a full pipe)
    let mut stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = stderr.as_mut() {
            let _ = std::io::Read::read_to_string(e, &mut s);
        }
        s
    });
    let t0 = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if t0.elapsed() < limit => std::thread::sleep(std::time::Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let err = reader.join().unwrap_or_default();
    match status {
        Some(st) if st.success() => Ok(()),
        Some(_) => Err(err.lines().last().unwrap_or("ffmpeg failed").to_string()),
        None => Err("ffmpeg took too long".into()),
    }
}

/// Un-premultiplied RGBA from a tiny-skia pixmap.
fn rgba(pm: &kn_render::tiny_skia::Pixmap) -> image::RgbaImage {
    let mut img = image::RgbaImage::new(pm.width(), pm.height());
    for (dst, px) in img.pixels_mut().zip(pm.pixels()) {
        let c = px.demultiply();
        *dst = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    img
}

fn jpeg(img: &image::RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    enc.encode_image(&rgb).map_err(|e| e.to_string())?;
    Ok(out)
}

fn write_slide(job: &mut Job, pm: &kn_render::tiny_skia::Pixmap) -> Result<(), String> {
    let img = rgba(pm);
    let n = job.next + 1;
    match job.format {
        Format::Pdf | Format::Html | Format::Pptx => {
            let bytes = jpeg(&img, 92)?;
            job.pages.push((img.width(), img.height(), bytes));
        }
        Format::Png => {
            let file_name = format!("{}.{:03}.png", job.stem, n);
            #[cfg(target_arch = "wasm32")]
            {
                let mut buf = Vec::new();
                image::DynamicImage::ImageRgba8(img)
                    .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                job.web_images.push((file_name, buf));
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let p = job.path.join(file_name);
                img.save(&p).map_err(|e| e.to_string())?;
            }
        }
        Format::Jpeg => {
            let file_name = format!("{}.{:03}.jpeg", job.stem, n);
            let bytes = jpeg(&img, 92)?;
            #[cfg(target_arch = "wasm32")]
            {
                job.web_images.push((file_name, bytes));
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let p = job.path.join(file_name);
                std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
            }
        }
        Format::Movie | Format::Gif => {
            let dir = job.frames.as_ref().ok_or("no frame folder")?;
            // movies have no transparency: flatten on black like the slideshow
            let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
            rgb.save(dir.join(format!("f{n:04}.png"))).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// File > Export To > HTML: one self-contained page with the slides; arrows / space / clicks
/// move through them, F goes full screen, N shows the presenter notes.
/// Bytes as base64 (the slides embedded in the HTML page).
fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn html_bytes(job: &Job, notes: &[String]) -> Vec<u8> {
    // one file, the slides inside it: it opens anywhere (moved, mailed, a sandboxed browser)
    let mut slides = String::new();
    for (i, (_, _, bytes)) in job.pages.iter().enumerate() {
        let note = notes.get(i).map(|n| esc(n).replace('\n', "<br>")).unwrap_or_default();
        slides.push_str(&format!("<figure class=\"s\"><img src=\"data:image/jpeg;base64,{}\" alt=\"Slide {}\"><figcaption>{note}</figcaption></figure>\n", base64(bytes), i + 1));
    }
    let (w, h) = job.page_size;
    format!(r#"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title}</title>
<style>
html,body{{margin:0;height:100%;background:#000;overflow:hidden;font-family:system-ui,sans-serif}}
.s{{position:absolute;inset:0;margin:0;display:flex;align-items:center;justify-content:center;opacity:0;transition:opacity .5s}}
.s.on{{opacity:1}}
.s img{{max-width:100vw;max-height:100vh;aspect-ratio:{w}/{h}}}
figcaption{{display:none;position:fixed;left:0;right:0;bottom:0;max-height:30vh;overflow:auto;background:rgba(0,0,0,.8);color:#eee;padding:12px 18px;font-size:16px}}
body.notes .s.on figcaption{{display:block}}
#n{{position:fixed;right:12px;bottom:10px;color:#888;font-size:13px}}
</style></head><body>
{slides}<div id="n"></div>
<script>
const s=[...document.querySelectorAll('.s')];let i=0;
function go(k){{i=Math.max(0,Math.min(s.length-1,k));s.forEach((e,j)=>e.classList.toggle('on',j==i));document.getElementById('n').textContent=(i+1)+' / '+s.length;location.hash=i+1}}
document.addEventListener('keydown',e=>{{if(['ArrowRight','ArrowDown',' ','PageDown','Enter'].includes(e.key))go(i+1);else if(['ArrowLeft','ArrowUp','PageUp','Backspace'].includes(e.key))go(i-1);else if(e.key=='Home')go(0);else if(e.key=='End')go(s.length-1);else if(e.key=='f')document.documentElement.requestFullscreen();else if(e.key=='n')document.body.classList.toggle('notes')}});
document.addEventListener('click',e=>go(e.clientX<innerWidth/4?i-1:i+1));
go((parseInt(location.hash.slice(1))||1)-1);
</script></body></html>"#, title = esc(&job.stem))
        .into_bytes()
}

fn write_html(job: &Job, notes: &[String]) -> Result<(), String> {
    std::fs::write(&job.path, html_bytes(job, notes)).map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
fn images_zip_bytes(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let mut cur = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut cur);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in files {
            z.start_file(name, opts).map_err(|e| e.to_string())?;
            z.write_all(bytes).map_err(|e| e.to_string())?;
        }
        z.finish().map_err(|e| e.to_string())?;
    }
    Ok(cur.into_inner())
}

/// File > Export To > PowerPoint: one picture per slide (Office Open XML), notes included.
#[cfg(target_arch = "wasm32")]
fn pptx_bytes(job: &Job, notes: &[String]) -> Result<Vec<u8>, String> {
    let mut cur = std::io::Cursor::new(Vec::new());
    write_pptx_to(job, notes, &mut cur)?;
    Ok(cur.into_inner())
}

fn write_pptx(job: &Job, notes: &[String]) -> Result<(), String> {
    let file = std::fs::File::create(&job.path).map_err(|e| e.to_string())?;
    write_pptx_to(job, notes, file)
}

fn write_pptx_to<W: std::io::Write + std::io::Seek>(job: &Job, notes: &[String], writer: W) -> Result<(), String> {
    use std::io::Write;
    let emu = |pt: f32| (pt * 12700.0).round() as i64;
    let (cx, cy) = (emu(job.page_size.0), emu(job.page_size.1));
    let n = job.pages.len();
    let mut z = zip::ZipWriter::new(writer);
    let o = zip::write::SimpleFileOptions::default();
    let mut put = |name: &str, body: &[u8]| -> Result<(), String> {
        z.start_file(name, o).map_err(|e| e.to_string())?;
        z.write_all(body).map_err(|e| e.to_string())
    };
    let ns = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
    let mut ct = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/ppt/notesMasters/notesMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"/><Override PartName="/ppt/theme/theme2.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>"#);
    for i in 1..=n {
        ct.push_str(&format!(r#"<Override PartName="/ppt/slides/slide{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/><Override PartName="/ppt/notesSlides/notesSlide{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"/>"#));
    }
    ct.push_str("</Types>");
    put("[Content_Types].xml", ct.as_bytes())?;
    put("_rels/.rels", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>"#)?;
    put("docProps/core.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>Keydeck</dc:creator></cp:coreProperties>"#, esc(&job.stem)).as_bytes())?;
    put("docProps/app.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Keydeck</Application><Slides>{n}</Slides></Properties>"#).as_bytes())?;
    let mut sld_ids = String::new();
    let mut pres_rels = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster" Target="notesMasters/notesMaster1.xml"/>"#);
    for i in 1..=n {
        sld_ids.push_str(&format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 255 + i, 10 + i));
        pres_rels.push_str(&format!(r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i}.xml"/>"#, 10 + i));
    }
    pres_rels.push_str("</Relationships>");
    put("ppt/presentation.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:presentation {ns}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id="rId3"/></p:notesMasterIdLst><p:sldIdLst>{sld_ids}</p:sldIdLst><p:sldSz cx="{cx}" cy="{cy}"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#).as_bytes())?;
    put("ppt/_rels/presentation.xml.rels", pres_rels.as_bytes())?;
    let theme = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Keydeck"><a:themeElements><a:clrScheme name="Keydeck"><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1F1F1F"/></a:dk2><a:lt2><a:srgbClr val="EEEEEE"/></a:lt2><a:accent1><a:srgbClr val="0A84FF"/></a:accent1><a:accent2><a:srgbClr val="30D158"/></a:accent2><a:accent3><a:srgbClr val="FFD60A"/></a:accent3><a:accent4><a:srgbClr val="FF9F0A"/></a:accent4><a:accent5><a:srgbClr val="FF453A"/></a:accent5><a:accent6><a:srgbClr val="BF5AF2"/></a:accent6><a:hlink><a:srgbClr val="0A84FF"/></a:hlink><a:folHlink><a:srgbClr val="BF5AF2"/></a:folHlink></a:clrScheme><a:fontScheme name="Keydeck"><a:majorFont><a:latin typeface="Helvetica Neue"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Helvetica Neue"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Keydeck"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
    put("ppt/theme/theme1.xml", theme.as_bytes())?;
    put("ppt/theme/theme2.xml", theme.as_bytes())?;
    let tree = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;
    put("ppt/slideMasters/slideMaster1.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldMaster {ns}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{tree}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#).as_bytes())?;
    put("ppt/slideMasters/_rels/slideMaster1.xml.rels", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/></Relationships>"#)?;
    put("ppt/slideLayouts/slideLayout1.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldLayout {ns} type="blank"><p:cSld name="Blank"><p:spTree>{tree}</p:spTree></p:cSld></p:sldLayout>"#).as_bytes())?;
    put("ppt/slideLayouts/_rels/slideLayout1.xml.rels", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#)?;
    put("ppt/notesMasters/notesMaster1.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:notesMaster {ns}><p:cSld><p:spTree>{tree}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:notesMaster>"#).as_bytes())?;
    put("ppt/notesMasters/_rels/notesMaster1.xml.rels", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme2.xml"/></Relationships>"#)?;
    for (i, (_, _, bytes)) in job.pages.iter().enumerate() {
        let k = i + 1;
        put(&format!("ppt/media/image{k}.jpeg"), bytes)?;
        put(&format!("ppt/slides/slide{k}.xml"), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld {ns}><p:cSld><p:spTree>{tree}<p:pic><p:nvPicPr><p:cNvPr id="2" name="Slide {k}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>{}</p:spTree></p:cSld></p:sld>"#, job.texts.get(i).map(String::as_str).unwrap_or("")).as_bytes())?;
        put(&format!("ppt/slides/_rels/slide{k}.xml.rels"), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image{k}.jpeg"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide{k}.xml"/></Relationships>"#).as_bytes())?;
        let paras: String = notes.get(i).map(|t| t.split('\n').map(|l| format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{}</a:t></a:r></a:p>", esc(l))).collect()).unwrap_or_default();
        let paras = if paras.is_empty() { "<a:p/>".to_string() } else { paras };
        put(&format!("ppt/notesSlides/notesSlide{k}.xml"), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:notes {ns}><p:cSld><p:spTree>{tree}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="4343400"/><a:ext cx="5486400" cy="4114800"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#).as_bytes())?;
        put(&format!("ppt/notesSlides/_rels/notesSlide{k}.xml.rels"), format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster" Target="../notesMasters/notesMaster1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="../slides/slide{k}.xml"/></Relationships>"#).as_bytes())?;
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Minimal PDF: one page per slide (page size in points = slide size), each a full-page JPEG.
fn pdf_bytes(job: &Job) -> Vec<u8> {
    let (pw, ph) = job.page_size;
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    let n = job.pages.len();
    // object numbering: 1 catalog, 2 pages, then per page: page, content, image
    let page_obj = |i: usize| 3 + i * 3;
    let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        let id = offsets.len();
        out.extend(format!("{id} 0 obj\n").as_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    };
    obj(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_obj(i))).collect();
    obj(&mut out, &mut offsets, format!("<< /Type /Pages /Count {n} /Kids [{}] >>", kids.join(" ")).as_bytes());
    for (i, (w, h, jpg)) in job.pages.iter().enumerate() {
        let content_id = page_obj(i) + 1;
        let image_id = page_obj(i) + 2;
        obj(
            &mut out,
            &mut offsets,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << /Im0 {image_id} 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .as_bytes(),
        );
        let content = format!("q {pw} 0 0 {ph} 0 0 cm /Im0 Do Q");
        obj(&mut out, &mut offsets, format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).as_bytes());
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpg.len()
        )
        .into_bytes();
        body.extend(jpg);
        body.extend(b"\nendstream");
        obj(&mut out, &mut offsets, &body);
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes());
    out
}

fn write_pdf(job: &Job) -> Result<(), String> {
    std::fs::write(&job.path, pdf_bytes(job)).map_err(|e| e.to_string())
}

/// Render every non-skipped slide of `doc` into an in-memory PDF (1920 px wide, matching headless
/// PDF export). Used by the `?host=parent` web bridge for `file.saveAs` PDF exports.
#[cfg(target_arch = "wasm32")]
pub fn pdf_bytes_for_doc(doc: &kn_model::Document, r: &mut kn_render::Renderer) -> Result<Vec<u8>, String> {
    let slides = doc.slides();
    let size = doc.slide_size();
    let mut job = Job {
        format: Format::Pdf,
        path: PathBuf::from("export.pdf"),
        indices: (0..slides.len()).filter(|i| !slides[*i].skipped).collect(),
        next: 0,
        width: 1920,
        pages: Vec::new(),
        page_size: (size.w, size.h),
        stem: String::new(),
        frames: None,
        seconds: 0.0,
        texts: Vec::new(),
        web_images: Vec::new(),
    };
    for k in 0..job.indices.len() {
        let i = job.indices[k];
        let sc = doc.scene(&slides, i).ok_or("scene")?;
        let pm = r.render_scene(doc, &sc, job.width).ok_or("render")?;
        job.next = k;
        write_slide(&mut job, &pm)?;
    }
    Ok(pdf_bytes(&job))
}

/// Headless export for tests and the command line: `kn-app --export-pdf in.key out.pdf`.
pub fn export_pdf_headless(input: &std::path::Path, output: &std::path::Path) -> Result<usize, String> {
    export_headless(input, output, Format::Pdf, 1920, 0.0)
}

/// `kn-app --export in.key out.{pdf,mp4,gif} [seconds per slide]`.
pub fn export_any_headless(input: &std::path::Path, output: &std::path::Path, secs: f32) -> Result<usize, String> {
    match output.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("pdf") => export_headless(input, output, Format::Pdf, 1920, 0.0),
        Some("mp4") => export_headless(input, output, Format::Movie, 1920, secs),
        Some("gif") => export_headless(input, output, Format::Gif, 960, secs),
        Some("pptx") => crate::pptx::convert(input, output, false).map(|_| kn_model::Document::open(input).map(|d| d.slides().len()).unwrap_or(0)),
        Some("html") => export_headless(input, output, Format::Html, 1920, 0.0),
        _ => Err("the output must end in .pdf, .mp4, .gif, .pptx or .html".into()),
    }
}

fn export_headless(input: &std::path::Path, output: &std::path::Path, format: Format, width: u32, secs: f32) -> Result<usize, String> {
    let doc = kn_model::Document::open(input).map_err(|e| e.to_string())?;
    let stem = input.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    export_with(&doc, &mut kn_render::Renderer::new(), output, format, width, secs, stem)
}

/// An open presentation exported to `output` by its extension (pdf, html), as the headless
/// export does it (other front ends' File > Export To, ffi.rs).
pub fn export_doc(doc: &kn_model::Document, r: &mut kn_render::Renderer, output: &std::path::Path) -> Result<usize, String> {
    let format = match output.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html") => Format::Html,
        _ => Format::Pdf,
    };
    let stem = output.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    export_with(doc, r, output, format, 1920, 0.0, stem)
}

fn export_with(doc: &kn_model::Document, r: &mut kn_render::Renderer, output: &std::path::Path, format: Format, width: u32, secs: f32, stem: String) -> Result<usize, String> {
    let slides = doc.slides();
    let size = doc.slide_size();
    #[cfg(target_arch = "wasm32")]
    let frames: Option<PathBuf> = None;
    #[cfg(not(target_arch = "wasm32"))]
    let frames = matches!(format, Format::Movie | Format::Gif).then(|| std::env::temp_dir().join(format!("kn-export-{}", std::process::id())));
    if let Some(f) = &frames {
        std::fs::create_dir_all(f).map_err(|e| e.to_string())?;
    }
    let mut job = Job {
        format,
        path: with_extension(output.to_path_buf(), format),
        indices: (0..slides.len()).filter(|i| !slides[*i].skipped).collect(),
        next: 0,
        width,
        pages: Vec::new(),
        page_size: (size.w, size.h),
        stem,
        frames: frames.clone(),
        seconds: secs,
        texts: Vec::new(),
        #[cfg(target_arch = "wasm32")]
        web_images: Vec::new(),
    };
    for k in 0..job.indices.len() {
        let i = job.indices[k];
        let sc = doc.scene(&slides, i).ok_or("scene")?;
        let pm = if job.format == Format::Pptx {
            let (ids, xml) = crate::pptx_text::text_boxes(r, &sc);
            job.texts.push(xml);
            crate::pptx_text::render_without(r, doc, &sc, job.width, &ids).ok_or("render")?
        } else {
            r.render_scene(doc, &sc, job.width).ok_or("render")?
        };
        job.next = k;
        write_slide(&mut job, &pm)?;
    }
    if let Some(f) = frames {
        let r = encode(format, &f, output, secs, MovieOptions::default());
        let _ = std::fs::remove_dir_all(&f);
        r?;
        return Ok(job.indices.len());
    }
    let notes: Vec<String> = job.indices.iter().map(|&i| doc.notes(slides[i].slide)).collect();
    match format {
        Format::Pptx => write_pptx(&job, &notes)?,
        Format::Html => write_html(&job, &notes)?,
        _ => write_pdf(&job)?,
    }
    Ok(job.pages.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kn_ui::media::parse_hw_caps;

    fn caps(encoders: &[&str]) -> kn_ui::media::HwMediaCaps {
        let list: String = encoders.iter().map(|e| format!(" V....D {e}  x\n")).collect();
        parse_hw_caps(Some("ffmpeg".into()), "", &format!("Encoders:\n ------\n{list}"))
    }

    fn names(chain: &[Attempt]) -> Vec<&str> {
        chain.iter().map(|a| a.encoder.as_str()).collect()
    }

    #[test]
    fn codec_and_encoder_keys_round_trip() {
        for (c, key, _) in Codec::ALL {
            assert_eq!(Codec::from_key(key), c);
            assert_eq!(c.key(), key);
        }
        assert_eq!(Codec::from_key("nonsense"), Codec::H264);
        for (e, key, _) in Encoder::ALL {
            assert_eq!(Encoder::from_key(key), e);
        }
        assert_eq!(Encoder::from_key(""), Encoder::Processor);
    }

    #[test]
    fn encoder_chains() {
        let all = caps(&["av1_nvenc", "hevc_nvenc", "h264_nvenc", "h264_qsv", "hevc_qsv", "av1_amf", "libsvtav1", "libx265", "libx264"]);
        // the default: as before, H.264 on the processor only
        assert_eq!(names(&encoder_chain(Codec::H264, Encoder::Processor, Some(&all))), ["libx264"]);
        assert_eq!(names(&encoder_chain(Codec::H264, Encoder::Processor, None)), ["libx264"]);
        // every graphics card encoder ffmpeg has, then the processor
        assert_eq!(names(&encoder_chain(Codec::Av1, Encoder::Auto, Some(&all))), ["av1_nvenc", "av1_amf", "libsvtav1", "libx264"]);
        assert_eq!(names(&encoder_chain(Codec::Hevc, Encoder::Intel, Some(&all))), ["hevc_qsv", "libx265", "libx264"]);
        // asked for a card ffmpeg can't drive: the processor
        assert_eq!(names(&encoder_chain(Codec::Hevc, Encoder::Amd, Some(&all))), ["libx265", "libx264"]);
        // no HEVC / AV1 encoder at all: H.264
        let bare = caps(&["libx264"]);
        assert_eq!(names(&encoder_chain(Codec::Av1, Encoder::Auto, Some(&bare))), ["libx264"]);
        // HEVC tagged hvc1 (Apple's players), the cards with a quality setting
        let hevc = encoder_chain(Codec::Hevc, Encoder::Nvidia, Some(&all));
        assert!(hevc.iter().all(|a| a.encoder == "libx264" || a.args.ends_with(&["-tag:v", "hvc1"])));
        assert!(hevc[0].args.contains(&"-cq"));
        assert_eq!(hevc[0].what, "HEVC, NVIDIA graphics card");
    }

    /// The real ffmpeg (when there is one): a few frames made into each codec, checked with
    /// ffprobe; graphics card encoders this computer can't run fall back to the processor.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn movies_in_each_codec() {
        if !ffmpeg_available() {
            eprintln!("no ffmpeg: skipped");
            return;
        }
        let dir = std::env::temp_dir().join(format!("kn-export-codecs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=3u8 {
            // (SVT-AV1 wants pictures at least 64 high)
            let img = image::RgbaImage::from_pixel(160, 90, image::Rgba([i * 60, 100, 200 - i * 40, 255]));
            img.save(dir.join(format!("f{i:04}.png"))).unwrap();
        }
        let probe = |p: &std::path::Path| {
            let o = std::process::Command::new(kn_ui::media::resolve_tool("ffprobe")).args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name,codec_tag_string", "-of", "csv=p=0"]).arg(p).output().unwrap();
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        let encoders = kn_ui::media::hw_caps_now();
        for (codec, enc, want) in [
            (Codec::H264, Encoder::Processor, "h264"),
            (Codec::Hevc, Encoder::Processor, "hevc"),
            (Codec::Av1, Encoder::Processor, "av1"),
            (Codec::Hevc, Encoder::Auto, "hevc"),
            (Codec::H264, Encoder::Nvidia, "h264"),
            (Codec::Av1, Encoder::Intel, "av1"),
        ] {
            let out = dir.join(format!("{}-{:?}.mp4", codec.key(), enc));
            let how = encode(Format::Movie, &dir, &out, 1.0, MovieOptions { codec, encoder: enc }).unwrap();
            let got = probe(&out);
            println!("[EXPORT] {codec:?} / {enc:?}: {got} ({how})");
            let fell_back = how.starts_with("H.264:");
            let can = match codec {
                Codec::H264 => true,
                Codec::Hevc => encoders.has_libx265,
                Codec::Av1 => encoders.has_libsvtav1,
            };
            assert!(got.starts_with(if fell_back { "h264" } else { want }), "{got}");
            assert_eq!(fell_back, !can, "{how}");
            if want == "hevc" && !fell_back {
                assert!(got.ends_with("hvc1"), "{got}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
