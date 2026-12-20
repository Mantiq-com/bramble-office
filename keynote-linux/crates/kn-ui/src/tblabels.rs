//! Customize Toolbar's "Icon and Text": the titles under the toolbar's icons, as on the Mac.
//! The items keep their Icon Only widths and places (labels never widen a cell or a capsule);
//! each title is centred under its icon and may run past its cell. When neighbouring titles
//! would touch, the whole row first drops to a smaller size, then each title gives up only the
//! room its neighbour needs, ending in "…".
//!
//! Use: [`push`] each title while laying out the toolbar, then [`paint`] once after it.

use egui::{pos2, Color32, FontId, Painter};

/// The least room between two titles.
const GAP: f32 = 4.0;
/// How far the size may drop before titles are shortened.
const SHRINK: f32 = 1.5;

thread_local! {
    static LABELS: std::cell::RefCell<Vec<(f32, f32, String, Color32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A title centred on `cx`, its middle at `y`.
pub fn push(cx: f32, y: f32, text: &str, color: Color32) {
    LABELS.with(|l| l.borrow_mut().push((cx, y, text.to_string(), color)));
}

/// Forgets the titles pushed (a frame that pushed some but didn't paint them).
pub fn clear() {
    LABELS.with(|l| l.borrow_mut().clear());
}

/// Draws the titles pushed since the last paint in `font` (the toolbar's label font).
pub fn paint(p: &Painter, font: FontId) {
    let mut list = LABELS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    if list.is_empty() {
        return;
    }
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    let widths = |size: f32| -> Vec<f32> { list.iter().map(|(_, _, t, _)| p.layout_no_wrap(t.clone(), FontId::new(size, font.family.clone()), Color32::WHITE).size().x).collect() };
    let row = |a: usize, b: usize| (list[a].1 - list[b].1).abs() < 1.0;
    let collides = |w: &[f32]| (1..list.len()).any(|i| row(i - 1, i) && list[i - 1].0 + w[i - 1] / 2.0 + GAP > list[i].0 - w[i] / 2.0);
    let mut size = font.size;
    let mut w = widths(size);
    if collides(&w) {
        size = font.size - SHRINK;
        w = widths(size);
    }
    let f = FontId::new(size, font.family.clone());
    for i in 0..list.len() {
        // (each side: half the space to the neighbour, or what the neighbour leaves over)
        let mut half = w[i] / 2.0;
        for j in [i.wrapping_sub(1), i + 1] {
            if j < list.len() && row(i, j) {
                let d = (list[i].0 - list[j].0).abs();
                half = half.min(((d - GAP) / 2.0).max(d - GAP - w[j] / 2.0));
            }
        }
        let (cx, y, text, col) = &list[i];
        let mut job = egui::text::LayoutJob::simple_singleline(text.clone(), f.clone(), *col);
        job.wrap = egui::text::TextWrapping { max_width: (2.0 * half).max(8.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        let g = p.layout_job(job);
        p.galley(pos2(cx - g.size().x / 2.0, y - g.size().y / 2.0), g, *col);
    }
}
