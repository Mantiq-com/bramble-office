//! Non-contiguous cell selections (Numbers: Cmd-click, Ctrl-click off the Mac): the selection is
//! the active range (`App::sel`, anchor + cursor) plus other ranges of the same table
//! (`App::sel_more`). Blocks are (row0, col0, row1, col1), inclusive, in shown rows.

pub type Block = (u32, u32, u32, u32);

pub fn contains(b: Block, r: u32, c: u32) -> bool {
    r >= b.0 && r <= b.2 && c >= b.1 && c <= b.3
}

/// The block without cell (r, c): up to four blocks (the rows above, the rows below, and the
/// cells left and right of it on its row).
pub fn subtract_cell(b: Block, r: u32, c: u32) -> Vec<Block> {
    if !contains(b, r, c) {
        return vec![b];
    }
    let mut out = Vec::new();
    if r > b.0 {
        out.push((b.0, b.1, r - 1, b.3));
    }
    if c > b.1 {
        out.push((r, b.1, r, c - 1));
    }
    if c < b.3 {
        out.push((r, c + 1, r, b.3));
    }
    if r < b.2 {
        out.push((r + 1, b.1, b.2, b.3));
    }
    out
}

/// Cmd / Ctrl-click on cell (r, c) with `more` and the active block selected: a cell outside the
/// selection is added (it becomes the active range); a selected cell is taken out, unless it is
/// all that's selected. Returns the other ranges and the new active block.
pub fn toggle(more: &[Block], active: Block, r: u32, c: u32) -> (Vec<Block>, Block) {
    let cell = (r, c, r, c);
    let selected = contains(active, r, c) || more.iter().any(|b| contains(*b, r, c));
    if !selected {
        let mut m = more.to_vec();
        m.push(active);
        return (m, cell);
    }
    if more.is_empty() && active == cell {
        return (Vec::new(), active);
    }
    let mut m: Vec<Block> = more.iter().flat_map(|b| subtract_cell(*b, r, c)).collect();
    let mut rest = subtract_cell(active, r, c);
    let new_active = match rest.pop() {
        Some(a) => a,
        None => m.pop().unwrap_or(cell),
    };
    m.extend(rest);
    (m, new_active)
}

/// Cmd / Ctrl-drag starts a new range at (r, c), keeping what was selected.
pub fn add_range(more: &[Block], active: Block, r: u32, c: u32) -> (Vec<Block>, Block) {
    let mut m = more.to_vec();
    m.push(active);
    (m, (r, c, r, c))
}

/// The rows and the columns the blocks cover, each sorted and once (Copy of several ranges:
/// the cells side by side, what's between them left out).
pub fn spans(blocks: &[Block]) -> (Vec<u32>, Vec<u32>) {
    let mut rows: Vec<u32> = blocks.iter().flat_map(|b| b.0..=b.2).collect();
    let mut cols: Vec<u32> = blocks.iter().flat_map(|b| b.1..=b.3).collect();
    rows.sort_unstable();
    rows.dedup();
    cols.sort_unstable();
    cols.dedup();
    (rows, cols)
}

/// Every cell of the blocks, once.
pub fn cells(blocks: &[Block]) -> Vec<(u32, u32)> {
    let mut v: Vec<(u32, u32)> = blocks.iter().flat_map(|b| (b.0..=b.2).flat_map(move |r| (b.1..=b.3).map(move |c| (r, c)))).collect();
    v.sort_unstable();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_click_adds_a_cell() {
        let (more, active) = toggle(&[], (1, 1, 2, 2), 5, 4);
        assert_eq!(more, vec![(1, 1, 2, 2)]);
        assert_eq!(active, (5, 4, 5, 4));
        let (more, active) = toggle(&more, active, 0, 0);
        assert_eq!(more, vec![(1, 1, 2, 2), (5, 4, 5, 4)]);
        assert_eq!(active, (0, 0, 0, 0));
    }

    #[test]
    fn ctrl_click_on_a_selected_cell_takes_it_out() {
        // an added single cell goes, the range before it is active again
        let (more, active) = toggle(&[(1, 1, 2, 2)], (5, 4, 5, 4), 5, 4);
        assert!(more.is_empty());
        assert_eq!(active, (1, 1, 2, 2));
        // a cell inside another range: that range is split round it
        let (more, active) = toggle(&[(1, 1, 2, 2)], (5, 4, 5, 4), 1, 1);
        assert_eq!(active, (5, 4, 5, 4));
        assert_eq!(cells(&more), vec![(1, 2), (2, 1), (2, 2)]);
        // the only selected cell stays selected
        assert_eq!(toggle(&[], (3, 3, 3, 3), 3, 3), (Vec::new(), (3, 3, 3, 3)));
    }

    #[test]
    fn subtracting_keeps_every_other_cell() {
        let b = (0, 0, 2, 2);
        let pieces = subtract_cell(b, 1, 1);
        let got = cells(&pieces);
        let want: Vec<(u32, u32)> = cells(&[b]).into_iter().filter(|&x| x != (1, 1)).collect();
        assert_eq!(got, want);
        // no piece overlaps another
        assert_eq!(pieces.iter().map(|p| (p.2 - p.0 + 1) * (p.3 - p.1 + 1)).sum::<u32>(), 8);
        assert_eq!(subtract_cell(b, 5, 5), vec![b]);
    }

    #[test]
    fn ctrl_drag_starts_a_range() {
        let (more, active) = add_range(&[(0, 0, 0, 0)], (2, 2, 3, 3), 2, 2);
        assert_eq!(more, vec![(0, 0, 0, 0), (2, 2, 3, 3)]);
        assert_eq!(active, (2, 2, 2, 2));
    }

    #[test]
    fn spans_of_ranges() {
        assert_eq!(spans(&[(1, 1, 2, 1), (5, 3, 5, 3)]), (vec![1, 2, 5], vec![1, 3]));
    }
}
