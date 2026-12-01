//! A press on a toolbar button under Liquid Glass (Echoes' control bar, measured frame by frame
//! on Logic's recordings): the capsule the button is in grows a touch at once, its icons with
//! it, and a light centred on the pointer eases in and follows it while the button is held; let
//! go, the capsule settles back and the light travels on outward as a wave and fades.
//!
//! Only with Settings > Liquid Glass on. Without it (the solid capsules, the classic strip, a
//! custom theme's buttons) a press looks as it always has: the button's own highlight.

use egui::{pos2, vec2, Color32, Pos2, Rect};

use crate::{capsule, glass};

/// The last press on a toolbar: where it began (which capsule), where its light is centred
/// (the pointer, followed while held), when it began and when it was let go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    pub at: Pos2,
    pub glow: Pos2,
    pub down: f64,
    pub up: Option<f64>,
}

static PRESS: std::sync::Mutex<Option<(egui::LayerId, Press)>> = std::sync::Mutex::new(None);

/// Whether presses animate: Liquid Glass capsules (not a custom theme's own buttons).
pub fn enabled() -> bool {
    glass::enabled() && !capsule::custom()
}

/// The press record after a frame: `at` the pointer over a capsule (None: not over one), held
/// (`down`), let go, or clicked so fast that the press and the release came in one frame (it
/// still plays through).
pub fn press_step(p: Option<Press>, at: Option<Pos2>, down: bool, clicked: bool, now: f64) -> Option<Press> {
    match (p, down, at) {
        // held: the same press goes on, wherever the pointer is dragged
        (Some(x), true, _) if x.up.is_none() => p,
        (_, true, Some(at)) => Some(Press { at, glow: at, down: now, up: None }),
        (Some(x), false, _) if x.up.is_none() => Some(Press { up: Some(now), ..x }),
        // (a click whose press was never seen held: down and up now)
        (x, false, Some(at)) if clicked && !x.is_some_and(|x| x.up.is_some_and(|u| now - u < 0.02)) => Some(Press { at, glow: at, down: now, up: Some(now) }),
        _ => p,
    }
}

fn smoothstep(e0: f64, e1: f64, t: f64) -> f64 {
    let x = ((t - e0) / (e1 - e0)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A press's look at `now`, all from elapsed time (smooth at any frame rate):
/// - `grow`: how far the capsule has grown, 1 = settled: an ease-out over ~55 ms; let go, it is
///   back in ~20 ms, a little under its size for ~80 ms, then at rest.
/// - `light`: the glow's strength, with the growth; let go, it fades out over 200 ms.
/// - `front`: let go, how far the wave has travelled from the light's centre (pt), 800 pt/s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressLook {
    pub grow: f32,
    pub light: f32,
    pub front: Option<f32>,
}

pub fn press_look(down: f64, up: Option<f64>, now: f64) -> PressLook {
    // (the capsule's edge out 0.56, 1.50, 1.91, 2.22 px at 0, 17, 33, 50 ms at 2x: an ease-out
    // over ~55 ms, no overshoot)
    let rise = |t: f64| {
        let x = ((t.max(0.0) + 0.005) / 0.055).min(1.0);
        1.0 - (1.0 - x) * (1.0 - x)
    };
    match up {
        None => {
            let t = now - down;
            PressLook { grow: rise(t) as f32, light: rise(t) as f32, front: None }
        }
        Some(u) => {
            // (a quick click still shows ~150 ms)
            let end = u.max(down + 0.15);
            let held = rise(end.min(now) - down);
            let tr = (now - end).max(0.0);
            // (back in ~20 ms, then 8 % under its size for ~80 ms)
            let under = 0.08 * (std::f64::consts::PI * ((tr - 0.012) / 0.09).clamp(0.0, 1.0)).sin();
            PressLook {
                grow: (held * (1.0 - smoothstep(0.0, 0.015, tr)) - under) as f32,
                light: (held * (1.0 - smoothstep(0.0, 0.2, tr))) as f32,
                front: if now > end { Some((800.0 * tr) as f32) } else { None },
            }
        }
    }
}

/// The glow's strength (0..1 of its peak) `d` pt from its centre; `front`: the release wave's
/// radius. Held: brightest at the pointer, half by ~25 pt, nearly none 75 pt away. Let go: the
/// bright part moves outward as a front, leaving the middle to darken behind it.
pub fn glow_at(d: f32, front: Option<f32>) -> f32 {
    let f = |d: f32| (-(d.max(0.0) / 34.0).powf(1.5)).exp();
    match front {
        None => f(d),
        Some(r) => {
            let behind = if d < r { (-((r - d) / 60.0).powi(2)).exp() } else { 1.0 };
            f(d - r) * behind
        }
    }
}

/// How much a press grows its capsule on each side (pt), across and down, for `grow` (1 =
/// settled): +1 pt each end, +0.3 pt top and bottom, whatever the capsule's width. Never under
/// one device pixel (`px`) while it shows, or a 1× screen would show nothing; the release's
/// slight undershoot is negative.
pub fn press_grow(grow: f32, px: f32) -> egui::Vec2 {
    let floor = if px >= 0.99 { px * grow.clamp(0.0, 1.0) } else { 0.0 };
    if grow < 0.0 {
        return vec2(1.0 * grow, 0.3 * grow);
    }
    vec2((1.0 * grow).max(floor), (0.3 * grow).max(floor))
}

/// A capsule's outline, `inset` pt inside its edge: the right end from the top round to the
/// bottom, then the left end from the bottom round to the top.
fn outline(c: Rect, inset: f32) -> Vec<Pos2> {
    let r = c.height() / 2.0;
    let (lc, rc) = (pos2(c.min.x + r, c.center().y), pos2(c.max.x - r, c.center().y));
    let n = 24;
    let mut out = Vec::new();
    for (centre, from) in [(rc, -std::f32::consts::FRAC_PI_2), (lc, std::f32::consts::FRAC_PI_2)] {
        for k in 0..=n {
            let a = from + std::f32::consts::PI * k as f32 / n as f32;
            out.push(centre + vec2(a.cos(), a.sin()) * (r - inset));
        }
    }
    out
}

/// The pressed capsule's light: white over the glass, strongest at `at`, shaped by glow_at; a
/// fan of rings from the centre to the outline. `amp`: its peak (0..1).
pub fn light_mesh(c: Rect, at: Pos2, light: f32, front: Option<f32>, amp: f32) -> egui::Shape {
    use egui::{epaint::Vertex, Mesh, Shape};
    if light <= 0.0 {
        return Shape::Noop;
    }
    let r = c.height() / 2.0;
    let at = pos2(at.x.clamp(c.min.x + r * 0.5, c.max.x - r * 0.5), c.center().y);
    let edge = outline(c, 0.75);
    let col = |p: Pos2| Color32::from_white_alpha((amp * light * glow_at(p.distance(at), front) * 255.0).round() as u8);
    let rings = 14;
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: at, uv: egui::epaint::WHITE_UV, color: col(at) });
    for k in 1..=rings {
        let t = k as f32 / rings as f32;
        for e in &edge {
            let p = at + (*e - at) * t;
            mesh.vertices.push(Vertex { pos: p, uv: egui::epaint::WHITE_UV, color: col(p) });
        }
    }
    let n = edge.len() as u32;
    for j in 0..n {
        mesh.add_triangle(0, 1 + j, 1 + (j + 1) % n);
    }
    for k in 1..rings as u32 {
        let (a0, a1) = (1 + (k - 1) * n, 1 + k * n);
        for j in 0..n {
            let jn = (j + 1) % n;
            mesh.add_triangle(a0 + j, a1 + j, a0 + jn);
            mesh.add_triangle(a0 + jn, a1 + j, a1 + jn);
        }
    }
    Shape::mesh(mesh)
}

/// The light's peak over a capsule `w` wide, as Echoes' control bar: strong in a narrow capsule
/// (16 %), barely there over a wide one (2 % from 230 pt). In light mode there is none (Logic
/// shows none on its light capsules): only the growth.
pub fn light_amp(w: f32, light_mode: bool) -> f32 {
    if light_mode {
        return 0.0;
    }
    0.16 + (0.02 - 0.16) * ((w - 120.0) / 110.0).clamp(0.0, 1.0)
}

/// The pressed capsule this frame: which of the capsules, the capsule grown, where its light
/// is and how the press looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressed {
    pub index: usize,
    /// How much it has grown on each side (pt): `rect` is the capsule expanded by this.
    pub grow: egui::Vec2,
    pub rect: Rect,
    pub glow: Pos2,
    pub look: PressLook,
}

/// The capsule (of `caps`) a press is on at `now`, grown; None once it has played out.
pub fn pressed(p: Option<Press>, caps: &[Rect], now: f64, px: f32) -> Option<Pressed> {
    let x = p?;
    let look = press_look(x.down, x.up, now);
    if look.light <= 0.002 && look.grow.abs() <= 1e-4 {
        return None;
    }
    let index = caps.iter().position(|c| c.contains(x.at))?;
    let grow = press_grow(look.grow, px);
    Some(Pressed { index, grow, rect: caps[index].expand2(grow), glow: x.glow, look })
}

/// Paints a toolbar's capsules into the placeholder shape `idx` (added before its buttons were
/// painted), as capsule::shapes. Under Liquid Glass it also plays a press: this follows the
/// pointer over the capsules, grows the pressed capsule, scales what was painted in it since
/// `idx` (the buttons' highlights and icons) with it, and lays the light over the glass.
pub fn paint_capsules(ui: &egui::Ui, idx: egui::layers::ShapeIdx, caps: &[Rect], dark: &dyn Fn(Rect) -> Vec<egui::Shape>) {
    let ctx = ui.ctx();
    let layer = ui.layer_id();
    let hit = if enabled() { step(ui, caps) } else { None };
    if let Some(h) = hit {
        ctx.request_repaint();
        // the capsule's content grows about its centre with it
        let c = caps[h.index];
        let s = h.rect.width() / c.width();
        let t = egui::emath::TSTransform::new(c.center().to_vec2() * (1.0 - s), s);
        // (scaled as finished pictures, after tessellation, as Echoes' capsule layer: the icons'
        // thin strokes grow as one picture instead of each line snapping to the pixel grid anew)
        ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            let inside: Vec<usize> = list.all_entries().enumerate().skip(idx.0 + 1).filter(|(_, s)| c.contains(s.shape.visual_bounding_rect().center())).map(|(i, _)| i).collect();
            for i in inside {
                list.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                    s.clip_rect = t.mul_rect(s.clip_rect);
                    s.transform_after_tessellation = t * s.transform_after_tessellation;
                });
            }
        });
    }
    ui.painter().set(idx, egui::Shape::Vec(capsule::shapes_pressed(ctx, caps, dark, hit)));
}

/// A frame of the press on this toolbar: the pointer pressed on one of its capsules (on a
/// button that takes the press), held, dragged, let go.
fn step(ui: &egui::Ui, caps: &[Rect]) -> Option<Pressed> {
    let ctx = ui.ctx();
    let layer = ui.layer_id();
    let now = ctx.input(|i| i.time);
    let px = 1.0 / ctx.pixels_per_point();
    let (down, clicked, origin, pointer) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.primary_clicked(), i.pointer.press_origin(), i.pointer.latest_pos()));
    // (on this toolbar and not on a menu or sheet over it; on a button that takes the press,
    // not a greyed one or the gap between two)
    let on_bar = |p: Pos2| caps.iter().any(|c| c.contains(p)) && ctx.layer_id_at(p).is_none_or(|l| l == layer);
    let begun = if down { origin } else { pointer }.filter(|p| on_bar(*p) && (ctx.egui_is_using_pointer() || clicked));
    let mut g = PRESS.lock().unwrap_or_else(|e| e.into_inner());
    let mine = g.filter(|(l, _)| *l == layer).map(|(_, p)| p);
    // (another toolbar's press is left to it)
    if mine.is_none() && g.is_some_and(|(_, p)| p.up.is_none()) {
        return None;
    }
    // (checks: BRAMBLE_PRESS="x,y,ms since the press[,ms since the release]" freezes a press there)
    let frozen = std::env::var("BRAMBLE_PRESS").ok().and_then(|v| {
        let t: Vec<f64> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let at = pos2(*t.first()? as f32, *t.get(1)? as f32);
        Some(Press { at, glow: at, down: now - t.get(2)? / 1000.0, up: t.get(3).map(|u| now - u / 1000.0) })
    });
    let mut next = frozen.or_else(|| press_step(mine, begun, down && (mine.is_some_and(|p| p.up.is_none()) || begun.is_some()), clicked, now));
    // (held: the light follows the pointer along the capsule)
    if let (Some(x), Some(ptr), None) = (next.as_mut(), pointer, frozen) {
        if down && x.up.is_none() {
            x.glow = ptr;
        }
    }
    let hit = pressed(next, caps, now, px);
    if hit.is_none() && next.is_some_and(|p| p.up.is_some()) {
        next = None;
    }
    if next.is_some() || mine.is_some() {
        *g = next.map(|p| (layer, p));
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_eases_out_in_55_ms_and_a_click_shows_150_ms() {
        let l = |up: Option<f64>, now: f64| press_look(1.0, up, now);
        for (t, want) in [(0.0, 0.25), (0.017, 0.67), (0.033, 0.85), (0.05, 0.99)] {
            let g = l(None, 1.0 + t).grow;
            assert!((g - want).abs() < 0.1, "{t} {g}");
        }
        // smooth at 120 Hz: no step over 0.25 after the first frame
        let mut prev = l(None, 1.0083).grow;
        for k in 2..20 {
            let g = l(None, 1.0 + k as f64 * 0.0083).grow;
            assert!((g - prev).abs() < 0.25 && g >= prev);
            prev = g;
        }
        // a 70 ms click: still grown at 140 ms, a little under its size after, at rest by 300 ms;
        // the light fades over 200 ms and its wave is 40 pt out 50 ms after
        assert!(l(Some(1.07), 1.149).grow > 0.99);
        let g = l(Some(1.07), 1.215).grow;
        assert!(g < 0.0 && g > -0.09, "{g}");
        assert!(l(Some(1.07), 1.3).grow.abs() < 1e-6);
        assert!(l(Some(1.07), 1.265).light > 0.3 && l(Some(1.07), 1.37).light == 0.0);
        assert!((l(Some(1.07), 1.2).front.unwrap() - 40.0).abs() < 0.01);
    }

    #[test]
    fn the_glow_falls_off_from_its_centre_and_the_wave_moves_out() {
        assert_eq!(glow_at(0.0, None), 1.0);
        let half = glow_at(25.0, None);
        assert!(half > 0.4 && half < 0.6, "{half}");
        assert!(glow_at(75.0, None) < 0.05);
        // the front 40 pt out: brighter there than at the centre
        assert!(glow_at(40.0, Some(40.0)) > glow_at(0.0, Some(40.0)) * 1.3);
        assert_eq!(glow_at(40.0, Some(40.0)), 1.0);
    }

    #[test]
    fn a_press_is_held_dragged_and_let_go_and_a_quick_click_still_plays() {
        let at = pos2(10.0, 10.0);
        // press and release in one frame: a press that starts and ends now
        let p = press_step(None, Some(at), false, true, 2.0).unwrap();
        assert_eq!((p.down, p.up), (2.0, Some(2.0)));
        // held over frames: the start kept (the pointer dragged off the capsules too), then let go
        let h = press_step(None, Some(at), true, false, 1.0);
        assert_eq!(press_step(h, None, true, false, 1.1), h);
        let u = press_step(h, None, false, false, 1.2).unwrap();
        assert_eq!((u.at, u.down, u.up), (at, 1.0, Some(1.2)));
        // the same click's frame again does not restart it; idle frames leave it
        assert_eq!(press_step(Some(u), Some(at), false, true, 1.21), Some(u));
        assert_eq!(press_step(Some(u), Some(pos2(50.0, 10.0)), false, false, 1.5), Some(u));
        // a press off the capsules starts nothing
        assert_eq!(press_step(None, None, true, false, 3.0), None);
    }

    #[test]
    fn the_pressed_capsule_grows_a_point_each_end_and_plays_out() {
        // settled at 2x: 1 pt across, 0.3 pt down; at 1x at least a pixel; nothing at rest
        assert_eq!(press_grow(1.0, 0.5), vec2(1.0, 0.3));
        assert_eq!(press_grow(1.0, 1.0), vec2(1.0, 1.0));
        assert_eq!(press_grow(0.0, 0.5), vec2(0.0, 0.0));
        let caps = [Rect::from_min_size(pos2(0.0, 0.0), vec2(80.0, 36.0)), Rect::from_min_size(pos2(100.0, 0.0), vec2(36.0, 36.0))];
        let p = Press { at: pos2(110.0, 18.0), glow: pos2(112.0, 18.0), down: 1.0, up: None };
        // held 100 ms: the second capsule, grown a point each end, the other untouched
        let h = pressed(Some(p), &caps, 1.1, 0.5).unwrap();
        assert_eq!(h.index, 1);
        assert!((h.rect.width() - 38.0).abs() < 1e-4 && (h.rect.height() - 36.6).abs() < 1e-4);
        assert_eq!(h.rect.center(), caps[1].center());
        assert_eq!(h.glow, pos2(112.0, 18.0));
        // let go: the wave is on its way 100 ms later, all over by half a second
        let up = Press { up: Some(1.2), ..p };
        assert!(pressed(Some(up), &caps, 1.3, 0.5).unwrap().look.front.is_some());
        assert_eq!(pressed(Some(up), &caps, 1.7, 0.5), None);
        // a press that began off every capsule shows nothing
        assert_eq!(pressed(Some(Press { at: pos2(90.0, 18.0), ..p }), &caps, 1.1, 0.5), None);
    }

    #[test]
    fn the_light_is_brightest_at_the_pointer_and_stays_inside_the_capsule() {
        let c = Rect::from_min_size(pos2(0.0, 0.0), vec2(120.0, 36.0));
        let egui::Shape::Mesh(m) = light_mesh(c, pos2(40.0, 30.0), 1.0, None, light_amp(120.0, false)) else { panic!("a mesh") };
        // (centred on the capsule's middle line under the pointer)
        assert_eq!(m.vertices[0].pos, pos2(40.0, 18.0));
        let peak = m.vertices.iter().map(|v| v.color.a()).max().unwrap();
        assert_eq!(m.vertices[0].color.a(), peak);
        assert_eq!(peak, 41);
        assert!(m.vertices.iter().all(|v| c.expand(0.01).contains(v.pos)));
        // nothing drawn once the light is out; fainter over a wide capsule, thicker on light glass
        assert_eq!(light_mesh(c, pos2(40.0, 18.0), 0.0, None, 0.16), egui::Shape::Noop);
        assert!((light_amp(400.0, false) - 0.02).abs() < 1e-6 && light_amp(400.0, false) < light_amp(120.0, false));
        assert_eq!(light_amp(120.0, true), 0.0);
    }
}
