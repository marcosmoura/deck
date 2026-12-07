use super::golden::{GOLDEN, SHAPES};
use super::*;

const AREA: Rect = Rect::new(0, 0, 100, 40);
/// The gaps of the default config.
const G: Gaps = Gaps::ON;
/// A panel area whose grid of terminals is laid out in [`GRID`]: `AREA` with the two gap
/// columns beside the sidebar on its left.
const PANEL: Rect = Rect::new(0, 0, 102, 40);
const GRID: Rect = Rect::new(2, 0, 100, 40);

/// The panel area around `grid`.
fn padded(grid: Rect) -> Rect {
    Rect::new(grid.x, grid.y, grid.width + 2, grid.height)
}

/// The grid inside the panel area `padded(area)`.
fn moved(area: Rect) -> Rect {
    Rect::new(area.x + 2, area.y, area.width, area.height)
}

fn rects(area: Rect, n: usize) -> Vec<Rect> {
    layout(area, n, &Ratios::default_for(n))
}

fn ratios(main: Option<u16>, cols: &[u16], rows: &[u16]) -> Ratios {
    Ratios {
        main,
        cols: cols.to_vec(),
        rows: rows.to_vec(),
    }
}

/// A small deterministic generator, so no crate is needed.
fn next(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *seed >> 33
}

fn random_shares(len: usize, seed: &mut u64) -> Vec<u16> {
    // Distinct cut points in 1..1000 give shares of at least 1.
    let mut cuts = Vec::new();
    while cuts.len() + 1 < len {
        // Squared, so small cuts (shares of 1) are common.
        let cut = 1 + (next(seed) % 1000 * (next(seed) % 1000) / 1000).min(998) as u16;
        if !cuts.contains(&cut) {
            cuts.push(cut);
        }
    }
    cuts.sort_unstable();
    let mut shares = Vec::new();
    let mut previous = 0;
    for cut in cuts {
        shares.push(cut - previous);
        previous = cut;
    }
    shares.push(1000 - previous);
    shares
}

fn random_ratios(n: usize, seed: &mut u64) -> Ratios {
    let shape = shape(n);
    Ratios {
        main: shape.main.then(|| 1 + (next(seed) % 999) as u16),
        cols: random_shares(shape.cols, seed),
        rows: random_shares(shape.rows, seed),
    }
}

// --- panel area (DECK-08) ---

#[test]
fn the_panel_area_leaves_the_sidebar_and_keeps_every_row() {
    assert_eq!(panel_area((100, 24), 28, true), (71, 24));
    assert_eq!(panel_area((100, 24), 28, false), (100, 24));
    assert_eq!(panel_area((100, 0), 28, false), (100, 0));
}

#[test]
fn a_narrow_window_hides_the_sidebar() {
    // 28 + separator + 20 columns is the narrowest that keeps it.
    assert_eq!(panel_area((49, 24), 28, true), (20, 24));
    assert_eq!(panel_area((48, 24), 28, true), (48, 24));
    assert_eq!(panel_area((100, 24), 40, true), (59, 24));
}

#[test]
fn the_collapsed_width_fits_where_the_full_sidebar_does_not() {
    assert_eq!(COLLAPSED_SIDEBAR_WIDTH, 9);
    assert_eq!(sidebar_cols(29, COLLAPSED_SIDEBAR_WIDTH, true), 0);
    assert_eq!(sidebar_cols(30, COLLAPSED_SIDEBAR_WIDTH, true), 10);
    assert_eq!(sidebar_cols(80, COLLAPSED_SIDEBAR_WIDTH, true), 10);
    assert_eq!(
        panel_area((29, 24), COLLAPSED_SIDEBAR_WIDTH, true),
        (29, 24)
    );
    assert_eq!(
        panel_area((30, 24), COLLAPSED_SIDEBAR_WIDTH, true),
        (20, 24)
    );
    assert_eq!(
        panel_area((80, 24), COLLAPSED_SIDEBAR_WIDTH, true),
        (70, 24)
    );
    assert_eq!(sidebar_cols(40, 20, true), 0, "20 + 1 + 20 = 41");
}

#[test]
fn sidebar_cols_takes_the_width() {
    assert_eq!(sidebar_cols(100, 40, true), 41);
    assert_eq!(sidebar_cols(100, 40, false), 0);
    assert_eq!(sidebar_cols(60, 40, true), 0);
}

#[test]
fn the_sidebar_width_is_clamped_to_the_limits_and_the_panel_area() {
    // (cols, wanted, expected)
    let table = [
        (100, 28, 28),
        (100, 19, 20),
        (100, 0, 20),
        (100, 20, 20),
        (100, 60, 60),
        (100, 61, 60),
        (100, 500, 60),
        // The panel area keeps its 20 columns: cols - 21 at most.
        (60, 60, 39),
        (60, 39, 39),
        (60, 30, 30),
        (41, 60, 20),
        (41, 28, 20),
        // Under 41 columns the lower bound wins.
        (40, 60, 20),
        (40, 28, 20),
        (20, 28, 20),
        (0, 28, 20),
    ];
    for (cols, wanted, expected) in table {
        assert_eq!(
            clamp_sidebar_width(cols, wanted),
            expected,
            "{cols}, {wanted}"
        );
    }
}

// --- shape, layout, golden ---

#[test]
fn shape_matches_the_table() {
    for &(n, expected) in SHAPES {
        assert_eq!(shape(n), expected, "n = {n}");
    }
}

#[test]
fn golden_layouts_match() {
    for case in GOLDEN {
        assert_eq!(
            rects(case.area, case.n),
            case.rects,
            "{:?} with {}",
            case.area,
            case.n
        );
    }
}

#[test]
fn rects_tile_the_area_exactly() {
    let mut widths: Vec<u16> = (1..=40).collect();
    widths.extend((41..=300).step_by(13));
    widths.push(300);
    let mut heights: Vec<u16> = (1..=20).collect();
    heights.extend((21..=100).step_by(7));
    heights.push(100);
    for n in 1..=16 {
        for &w in &widths {
            for &h in &heights {
                for origin in [(0, 0), (3, 2)] {
                    let area = Rect::new(origin.0, origin.1, w, h);
                    let mut seen = vec![0u8; usize::from(w) * usize::from(h)];
                    for rect in rects(area, n) {
                        assert!(rect.x >= area.x && rect.right() <= area.right());
                        assert!(rect.y >= area.y && rect.bottom() <= area.bottom());
                        for y in rect.y..rect.y + rect.height {
                            for x in rect.x..rect.x + rect.width {
                                let i = usize::from(y - area.y) * usize::from(w)
                                    + usize::from(x - area.x);
                                seen[i] += 1;
                            }
                        }
                    }
                    assert!(seen.iter().all(|&c| c == 1), "n={n} area={area:?}");
                }
            }
        }
    }
}

#[test]
fn large_areas_do_not_overflow() {
    let area = Rect::new(0, 0, u16::MAX, u16::MAX);
    let rects = rects(area, 5);
    assert_eq!(rects[0].width, 32768);
    assert_eq!(u32::from(rects[1].width) + u32::from(rects[2].width), 32767);
}

#[test]
fn inset_leaves_the_gap_beside_the_sidebar_only() {
    let area = Rect::new(29, 3, 80, 24);
    assert_eq!(inset(area, 0, G), area);
    for n in 1..=6 {
        assert_eq!(inset(area, n, G), Rect::new(31, 3, 78, 24), "n = {n}");
        assert_eq!(inset(area, n, Gaps::OFF), area, "n = {n}");
    }
    // An area not wider than the gap is not inset.
    for n in 1..=3 {
        for side in [1, 2] {
            let small = Rect::new(0, 0, side, side);
            assert_eq!(inset(small, n, G), small, "n = {n}, {small:?}");
        }
    }
    for n in 1..=3 {
        assert_eq!(inset(Rect::new(0, 0, 3, 3), n, G), Rect::new(2, 0, 1, 3));
        assert_eq!(inset(Rect::new(0, 0, 3, 1), n, G), Rect::new(2, 0, 1, 1));
    }
}

#[test]
fn blocks_and_inner_rects() {
    for (w, h) in [(80, 24), (200, 60)] {
        // An origin off zero too: the gaps depend on the grid's edges, not on x and y.
        for origin in [(0, 0), (29, 3)] {
            let area = Rect::new(origin.0, origin.1, w, h);
            let one = panel_rects(area, 1, &Ratios::default_for(1), G);
            let side = Rect::new(area.x + 2, area.y, w - 2, h);
            assert_eq!(
                one,
                [side],
                "one terminal: the area without the gap beside the sidebar"
            );
            assert_eq!(block(side, 1, area, G), side);
            assert_eq!(inner(side, 1, area, G), side);
            for n in 2..=6 {
                let grid = inset(area, n, G);
                let rects = panel_rects(area, n, &Ratios::default_for(n), G);
                assert_eq!(rects, layout(grid, n, &Ratios::default_for(n)));
                for &rect in &rects {
                    let gap_col = if rect.right() < grid.right() { 2 } else { 0 };
                    let gap_row = u16::from(rect.bottom() < grid.bottom());
                    let want =
                        Rect::new(rect.x, rect.y, rect.width - gap_col, rect.height - gap_row);
                    assert_eq!(
                        block(rect, n, area, G),
                        want,
                        "n = {n}, {rect:?} in {area:?}"
                    );
                    assert_eq!(
                        inner(rect, n, area, G),
                        Rect::new(want.x, want.y + 1, want.width, want.height - 1),
                        "n = {n}, {rect:?} in {area:?}"
                    );
                    // The gap beside the sidebar; the right, top and bottom edges are the
                    // blocks'.
                    assert!(want.x >= area.x + 2 && want.right() <= area.right());
                    assert!(want.y >= area.y && want.bottom() <= area.bottom());
                }
                // Every row of the grid has exactly one terminal without a gap column.
                let no_gap = rects
                    .iter()
                    .filter(|r| block(**r, n, area, G).width == r.width)
                    .count();
                assert_eq!(no_gap, shape(n).rows, "n = {n}");
            }
        }
    }
}

#[test]
fn the_pty_sizes_in_a_100_by_30_panel_area() {
    let area = Rect::new(0, 0, 100, 30);
    let sizes = |n: usize| -> Vec<(u16, u16)> {
        panel_rects(area, n, &Ratios::default_for(n), G)
            .into_iter()
            .map(|r| {
                let inner = inner(r, n, area, G);
                (inner.width, inner.height)
            })
            .collect()
    };
    // One terminal: the area without the two gap columns beside the sidebar, full height.
    assert_eq!(sizes(1), [(98, 30)]);
    // Two side by side: the 98×30 inset area in tracks of 49, the left one without its two
    // gap columns, both without their title row.
    assert_eq!(sizes(2), [(47, 29), (49, 29)]);
    // Three: the main split at 49; the right half in rows of 15, the top one without its
    // gap row.
    assert_eq!(sizes(3), [(47, 29), (49, 13), (49, 14)]);
    assert_eq!(sizes(4), [(47, 13), (49, 13), (47, 14), (49, 14)]);
    // Without gaps: the whole area, tracks of 50, only the title rows.
    let off = |n: usize| -> Vec<(u16, u16)> {
        panel_rects(area, n, &Ratios::default_for(n), Gaps::OFF)
            .into_iter()
            .map(|r| {
                let inner = inner(r, n, area, Gaps::OFF);
                (inner.width, inner.height)
            })
            .collect()
    };
    assert_eq!(off(1), [(100, 30)]);
    assert_eq!(off(2), [(50, 29), (50, 29)]);
}

#[test]
fn blocks_and_inner_rects_are_at_least_one_cell() {
    for side in 1..=3 {
        let area = Rect::new(0, 0, side, side);
        for n in 1..=3 {
            for rect in panel_rects(area, n, &Ratios::default_for(n), G) {
                let block = block(rect, n, area, G);
                let inner = inner(rect, n, area, G);
                assert!(block.width >= 1 && block.height >= 1, "{area:?} n = {n}");
                assert!(inner.width >= 1 && inner.height >= 1, "{area:?} n = {n}");
                assert!(inner.x == block.x && inner.bottom() == block.bottom());
            }
        }
    }
    // Two terminals in 3×3: a 1×3 grid, a title row and two rows of screen each.
    let area = Rect::new(0, 0, 3, 3);
    for rect in panel_rects(area, 2, &Ratios::default_for(2), G) {
        assert_eq!(inner(rect, 2, area, G), Rect::new(2, 1, 1, 2));
    }
    // An empty rect still gives a 1×1 size, as the PTY needs one.
    let empty = Rect::new(0, 0, 0, 0);
    let got = inner(empty, 3, Rect::new(0, 0, 10, 10), G);
    assert_eq!((got.width, got.height), (1, 1));
    assert_eq!(inner(empty, 1, empty, G), empty);
}

#[test]
fn validity_and_fallback() {
    assert!(Ratios::default_for(5).is_valid_for(5));
    assert!(!Ratios::default_for(5).is_valid_for(4));
    assert!(!ratios(None, &[500, 500], &[1000]).is_valid_for(3));
    assert!(!ratios(None, &[0, 1000], &[1000]).is_valid_for(2));
    assert!(!ratios(None, &[500, 400], &[1000]).is_valid_for(2));
    assert!(!ratios(Some(0), &[1000], &[500, 500]).is_valid_for(3));
    assert!(!ratios(Some(1000), &[1000], &[500, 500]).is_valid_for(3));
    assert!(!ratios(Some(500), &[500, 500], &[1000]).is_valid_for(2));
    let bad = ratios(None, &[0, 1000], &[1000]);
    assert_eq!(layout(AREA, 2, &bad), rects(AREA, 2));
    assert_eq!(Ratios::default_for(7).cols, vec![500, 500]);
    assert_eq!(Ratios::default_for(9).rows, vec![250; 4]);
    assert_eq!(Ratios::default_for(3).cols, vec![1000]);
    assert_eq!(Ratios::default_for(6).cols, vec![333, 333, 334]);
}

#[test]
fn fits_checks_every_track_against_the_minimum_plus_its_gap_or_title_row() {
    let defaults = Ratios::default_for(4);
    assert!(fits(PANEL, 4, &defaults, 10, 3, G));
    // In the inset area, two columns of 12 (10 and the two gap columns) and two rows of 5
    // (3, the title row and the gap row); the gap beside the sidebar adds 2 columns.
    assert!(fits(Rect::new(0, 0, 26, 10), 4, &defaults, 10, 3, G));
    assert!(!fits(Rect::new(0, 0, 25, 10), 4, &defaults, 10, 3, G));
    assert!(!fits(Rect::new(0, 0, 26, 9), 4, &defaults, 10, 3, G));
    // Without gaps, columns of 10 and rows of 4 (3 and the title row).
    assert!(fits(Rect::new(0, 0, 20, 8), 4, &defaults, 10, 3, Gaps::OFF));
    assert!(!fits(
        Rect::new(0, 0, 19, 8),
        4,
        &defaults,
        10,
        3,
        Gaps::OFF
    ));
    assert!(!fits(
        Rect::new(0, 0, 20, 7),
        4,
        &defaults,
        10,
        3,
        Gaps::OFF
    ));
    // The right-most track is held to the same minimum although it has no gap: three
    // terminals in an inset area 23 columns wide are tracks of 12 and 11, whose inner
    // widths are 10 and 11.
    let area = Rect::new(0, 0, 25, 10);
    let three = Ratios::default_for(3);
    let l = layout(inset(area, 3, G), 3, &three);
    assert_eq!((l[0].width, l[1].width), (12, 11));
    assert_eq!(inner(l[0], 3, area, G).width, 10);
    assert_eq!(inner(l[1], 3, area, G).width, 11);
    assert!(!fits(area, 3, &three, 10, 3, G));
    assert!(fits(Rect::new(0, 0, 26, 10), 3, &three, 10, 3, G));
    // The bottom-most track too: rows of 5 and 5 give inner heights of 3 and 4.
    assert_eq!(
        (
            inner(l[1], 3, area, G).height,
            inner(l[2], 3, area, G).height
        ),
        (3, 4)
    );
    // One terminal has no title row and no gap between terminals, but the gap beside the
    // sidebar: it needs 12.
    let one = Ratios::default_for(1);
    assert!(fits(Rect::new(0, 0, 12, 3), 1, &one, 10, 3, G));
    assert!(!fits(Rect::new(0, 0, 11, 3), 1, &one, 10, 3, G));
    assert!(!fits(Rect::new(0, 0, 12, 2), 1, &one, 10, 3, G));
}

#[test]
fn there_is_room_for_one_more_down_to_the_new_minimum() {
    // Two terminals: two columns of 12 and one row of 5 in the inset area.
    assert!(has_room_for(Rect::new(0, 0, 26, 5), 2, G));
    assert!(!has_room_for(Rect::new(0, 0, 25, 5), 2, G));
    assert!(!has_room_for(Rect::new(0, 0, 26, 4), 2, G));
    // Three: the main column and one more, two rows of 5.
    assert!(has_room_for(Rect::new(0, 0, 26, 10), 3, G));
    assert!(!has_room_for(Rect::new(0, 0, 25, 10), 3, G));
    assert!(!has_room_for(Rect::new(0, 0, 26, 9), 3, G));
    // Six: three columns of at least 12, two rows of 5. The default shares (333, 333, 334)
    // give 11, 12 and 13 columns in 36, so an inset area of 37 is the narrowest.
    assert!(has_room_for(Rect::new(0, 0, 39, 10), 6, G));
    assert!(!has_room_for(Rect::new(0, 0, 38, 10), 6, G));
    // The first terminal needs its own 10×3 and the two gap columns beside the sidebar.
    assert!(has_room_for(Rect::new(0, 0, 12, 3), 1, G));
    assert!(!has_room_for(Rect::new(0, 0, 11, 3), 1, G));
}

// --- neighbor ---

#[test]
fn neighbor_in_five_terminals() {
    let r = rects(AREA, 5);
    assert_eq!(neighbor(&r, 0, Direction::Right), Some(1));
    assert_eq!(neighbor(&r, 3, Direction::Left), Some(0));
    assert_eq!(neighbor(&r, 1, Direction::Down), Some(3));
    assert_eq!(neighbor(&r, 2, Direction::Up), None);
    assert_eq!(neighbor(&r, 0, Direction::Up), None);
    assert_eq!(neighbor(&r, 2, Direction::Right), None);
    assert_eq!(neighbor(&r, 4, Direction::Up), Some(2));
    assert_eq!(neighbor(&r, 9, Direction::Up), None);
}

// --- boundary_for ---

#[test]
fn boundary_for_three_terminals() {
    use Boundary::*;
    use Direction::*;
    let cases = [
        (0, Right, Some((Main, 1))),
        (0, Left, Some((Main, -1))),
        (0, Up, None),
        (0, Down, None),
        (1, Left, Some((Main, -1))),
        (1, Right, Some((Main, 1))),
        (1, Down, Some((Row(0), 1))),
        (1, Up, Some((Row(0), -1))),
        (2, Up, Some((Row(0), -1))),
        (2, Down, Some((Row(0), 1))),
    ];
    for (from, dir, expected) in cases {
        assert_eq!(boundary_for(3, from, dir), expected, "{from} {dir:?}");
    }
}

#[test]
fn boundary_for_other_counts() {
    use Boundary::*;
    use Direction::*;
    assert_eq!(boundary_for(5, 1, Left), Some((Main, -1)));
    assert_eq!(boundary_for(5, 2, Right), Some((Col(0), 1)));
    assert_eq!(boundary_for(5, 2, Left), Some((Col(0), -1)));
    assert_eq!(boundary_for(1, 0, Right), None);
    assert_eq!(boundary_for(2, 0, Right), Some((Col(0), 1)));
    assert_eq!(boundary_for(2, 0, Left), Some((Col(0), -1)));
    assert_eq!(boundary_for(2, 1, Right), Some((Col(0), 1)));
    assert_eq!(boundary_for(2, 1, Left), Some((Col(0), -1)));
    assert_eq!(boundary_for(2, 0, Up), None);
    assert_eq!(boundary_for(2, 1, Down), None);
    assert_eq!(boundary_for(4, 0, Right), Some((Col(0), 1)));
    assert_eq!(boundary_for(4, 0, Down), Some((Row(0), 1)));
    assert_eq!(boundary_for(4, 3, Right), Some((Col(0), 1)));
    assert_eq!(boundary_for(4, 3, Down), Some((Row(0), 1)));
    assert_eq!(boundary_for(4, 3, Left), Some((Col(0), -1)));
    assert_eq!(boundary_for(4, 3, Up), Some((Row(0), -1)));
}

// --- resize ---

#[test]
fn resize_main_by_a_step() {
    let r = Ratios::default_for(3);
    let out = resize(3, &r, Boundary::Main, 50, PANEL, (1, 1), G);
    assert_eq!(layout(GRID, 3, &out)[0].width, 55);
    let out = resize(3, &r, Boundary::Main, -50, PANEL, (1, 1), G);
    assert_eq!(layout(GRID, 3, &out)[0].width, 45);
}

#[test]
fn a_step_under_one_cell_moves_one_cell() {
    let grid = Rect::new(1, 1, 15, 40);
    let area = padded(Rect::new(0, 0, 15, 40));
    let r = Ratios::default_for(3);
    let before = layout(grid, 3, &r)[0].width;
    let out = resize(3, &r, Boundary::Main, 50, area, (1, 1), G);
    assert_eq!(layout(grid, 3, &out)[0].width, before + 1);
    let out = resize(3, &r, Boundary::Main, -50, area, (1, 1), G);
    assert_eq!(layout(grid, 3, &out)[0].width, before - 1);
}

#[test]
fn resize_stops_at_the_minimum() {
    let mut r = Ratios::default_for(3);
    for _ in 0..40 {
        r = resize(3, &r, Boundary::Main, 50, PANEL, (10, 3), G);
    }
    // Columns stop at 12 (10 and the two gap columns), the right-most one too.
    let l = layout(GRID, 3, &r);
    assert_eq!((l[0].width, l[1].width), (88, 12));
    assert_eq!(resize(3, &r, Boundary::Main, 50, PANEL, (10, 3), G), r);
    let mut r = Ratios::default_for(3);
    for _ in 0..40 {
        r = resize(3, &r, Boundary::Main, -50, PANEL, (10, 3), G);
    }
    let l = layout(GRID, 3, &r);
    assert_eq!((l[0].width, l[1].width), (12, 88));
    assert_eq!(inner(l[0], 3, PANEL, G).width, 10);
    // Rows stop at 5 rows (3, the title row and the gap row), the bottom-most one too.
    let mut r = Ratios::default_for(3);
    for _ in 0..40 {
        r = resize(3, &r, Boundary::Row(0), 50, PANEL, (10, 3), G);
    }
    let l = layout(GRID, 3, &r);
    assert_eq!((l[1].height, l[2].height), (35, 5));
    assert_eq!(inner(l[2], 3, PANEL, G).height, 4);
    assert_eq!(resize(3, &r, Boundary::Row(0), 50, PANEL, (10, 3), G), r);
    let mut r = Ratios::default_for(3);
    for _ in 0..40 {
        r = resize(3, &r, Boundary::Row(0), -50, PANEL, (10, 3), G);
    }
    let l = layout(GRID, 3, &r);
    assert_eq!((l[1].height, l[2].height), (5, 35));
    assert_eq!(inner(l[1], 3, PANEL, G).height, 3);
    // Resizing only touches the two tracks around the boundary.
    let mut r = Ratios::default_for(6);
    r = resize(6, &r, Boundary::Col(0), 50, PANEL, (10, 3), G);
    assert_eq!(r.cols[2], 334);
    assert_eq!(r.rows, vec![500, 500]);
}

#[test]
fn a_cramped_terminal_may_grow_but_never_shrink() {
    let grid = Rect::new(1, 1, 20, 40);
    let area = padded(Rect::new(0, 0, 20, 40));
    let r = ratios(None, &[800, 200], &[1000]);
    // Left 16, right 4 (below 11): growing the right one is allowed, shrinking it is not.
    assert_eq!(layout(grid, 2, &r)[1].width, 4);
    let grown = resize(2, &r, Boundary::Col(0), -50, area, (10, 3), G);
    assert_eq!(layout(grid, 2, &grown)[1].width, 5);
    assert_eq!(resize(2, &r, Boundary::Col(0), 50, area, (10, 3), G), r);
    // Both below the minimum: nothing moves.
    let tiny = padded(Rect::new(0, 0, 18, 40));
    let even = Ratios::default_for(2);
    assert_eq!(
        resize(2, &even, Boundary::Col(0), 50, tiny, (10, 3), G),
        even
    );
    assert_eq!(
        resize(2, &even, Boundary::Col(0), -50, tiny, (10, 3), G),
        even
    );
}

#[test]
fn resize_without_a_boundary_changes_nothing() {
    let r = Ratios::default_for(4);
    assert_eq!(resize(4, &r, Boundary::Main, 50, PANEL, (10, 3), G), r);
    assert_eq!(resize(4, &r, Boundary::Col(1), 50, PANEL, (10, 3), G), r);
    assert_eq!(
        resize(
            1,
            &Ratios::default_for(1),
            Boundary::Col(0),
            50,
            PANEL,
            (1, 1),
            G
        )
        .cols,
        vec![1000]
    );
}

// --- ratio_at / hit_boundary ---

#[test]
fn ratio_at_lands_on_the_cell() {
    // `pos` counts from the span's start, the inset area's first column.
    for width in [100u16, 997] {
        let area = padded(Rect::new(0, 0, width, 40));
        let grid = moved(Rect::new(0, 0, width, 40));
        let r = Ratios::default_for(3);
        for pos in 3..=width - 3 {
            let out = ratio_at(area, 3, &r, Boundary::Main, pos, (1, 1), G);
            assert_eq!(layout(grid, 3, &out)[0].width, pos, "width {width}");
        }
    }
    let area = padded(Rect::new(0, 0, 997, 40));
    let grid = moved(Rect::new(0, 0, 997, 40));
    let r = Ratios::default_for(6);
    let l = layout(grid, 6, &r);
    let (lo, hi) = (l[1].x + 3 - grid.x, l[2].x + l[2].width - 3 - grid.x);
    for pos in lo..=hi {
        let out = ratio_at(area, 6, &r, Boundary::Col(1), pos, (1, 1), G);
        let l = layout(grid, 6, &out);
        assert_eq!(l[1].x + l[1].width - grid.x, pos);
        assert_eq!(l[0], layout(grid, 6, &r)[0]);
        assert!(out.is_valid_for(6));
    }
    // Past the clamp the boundary stops at it: a track of 3, one cell and its two gap
    // columns.
    let out = ratio_at(area, 6, &r, Boundary::Col(1), 996, (1, 1), G);
    assert_eq!(
        layout(grid, 6, &out)[1].x + layout(grid, 6, &out)[1].width,
        l[2].x + l[2].width - 3
    );
    // The gap column lands on the pointer's cell: a drag that grabbed the gap column (the
    // boundary's position minus one) and moved to column `c` of the panel area puts it on
    // `c`.
    let r = Ratios::default_for(2);
    for c in [20u16, 50, 80] {
        let pos = c + 1 - GRID.x;
        let out = ratio_at(PANEL, 2, &r, Boundary::Col(0), pos, (10, 3), G);
        let l = layout(GRID, 2, &out);
        assert_eq!(l[0].x + l[0].width - 1, c, "gap column at {c}");
        assert_eq!(
            hit_boundary(PANEL, 2, &out, G, (c, 10)),
            Some(Boundary::Col(0))
        );
    }
    // A gap row the same way.
    let r = Ratios::default_for(4);
    for c in [10u16, 20, 30] {
        let pos = c + 1 - GRID.y;
        let out = ratio_at(PANEL, 4, &r, Boundary::Row(0), pos, (10, 3), G);
        let l = layout(GRID, 4, &out);
        assert_eq!(l[0].y + l[0].height - 1, c, "gap row at {c}");
        assert_eq!(
            hit_boundary(PANEL, 4, &out, G, (10, c)),
            Some(Boundary::Row(0))
        );
    }
}

#[test]
fn a_drag_stops_at_the_minimum_tracks() {
    // Three terminals in a 100×40 grid: the main boundary stops 12 columns from either side.
    let r = Ratios::default_for(3);
    for (pos, want) in [(0, 12), (11, 12), (12, 12), (13, 13), (88, 88), (89, 88)] {
        let out = ratio_at(PANEL, 3, &r, Boundary::Main, pos, (10, 3), G);
        assert_eq!(layout(GRID, 3, &out)[0].width, want, "pos {pos}");
    }
    // The row boundary stops 5 rows from the top and from the bottom.
    for (pos, want) in [(0, 5), (4, 5), (5, 5), (6, 6), (35, 35), (36, 35), (40, 35)] {
        let out = ratio_at(PANEL, 3, &r, Boundary::Row(0), pos, (10, 3), G);
        assert_eq!(layout(GRID, 3, &out)[1].height, want, "pos {pos}");
    }
    // At the minimum in both directions nothing can move: a 24×10 grid.
    let tight = padded(Rect::new(0, 0, 24, 10));
    for pos in [0, 5, 12, 15, 24] {
        assert_eq!(ratio_at(tight, 3, &r, Boundary::Main, pos, (10, 3), G), r);
    }
    for pos in [0, 5, 10] {
        assert_eq!(ratio_at(tight, 3, &r, Boundary::Row(0), pos, (10, 3), G), r);
    }
    assert_eq!(resize(3, &r, Boundary::Main, 50, tight, (10, 3), G), r);
    assert_eq!(resize(3, &r, Boundary::Row(0), -50, tight, (10, 3), G), r);
    // One column more and a key moves the boundary by that column.
    let wider = padded(Rect::new(0, 0, 25, 10));
    let l = layout(inset(wider, 3, G), 3, &r);
    assert_eq!((l[0].width, l[1].width), (13, 12));
    assert_eq!(resize(3, &r, Boundary::Main, 50, wider, (10, 3), G), r);
    let out = resize(3, &r, Boundary::Main, -50, wider, (10, 3), G);
    let l = layout(inset(wider, 3, G), 3, &out);
    assert_eq!((l[0].width, l[1].width), (12, 13));
}

#[test]
fn hit_boundary_cases() {
    // Three terminals in the 102×40 panel area, laid out in the grid at (2, 0), 100×40:
    // terminal 1 is columns 2 to 51 and its gap columns are 50 and 51; terminal 2 is rows 0
    // to 19 of the right half and its gap row is 19; terminal 3's title row is row 20.
    let r3 = Ratios::default_for(3);
    for y in [0, 17, 19, 20, 39] {
        for x in [50, 51] {
            assert_eq!(hit_boundary(PANEL, 3, &r3, G, (x, y)), Some(Boundary::Main));
        }
        // One cell off the gap on either side.
        assert_eq!(hit_boundary(PANEL, 3, &r3, G, (49, y)), None);
    }
    for y in [0, 17, 39] {
        assert_eq!(hit_boundary(PANEL, 3, &r3, G, (52, y)), None);
    }
    // The gap row spans the right half only.
    for x in [52, 70, 101] {
        assert_eq!(
            hit_boundary(PANEL, 3, &r3, G, (x, 19)),
            Some(Boundary::Row(0))
        );
        // One row off it: terminal 2's last screen row, and terminal 3's title row, which
        // no longer resizes.
        assert_eq!(hit_boundary(PANEL, 3, &r3, G, (x, 18)), None);
        assert_eq!(
            hit_boundary(PANEL, 3, &r3, G, (x, 20)),
            None,
            "title row at x = {x}"
        );
    }
    assert_eq!(hit_boundary(PANEL, 3, &r3, G, (10, 19)), None);
    // The top title rows, the last row and the gap beside the sidebar are no boundary (the
    // gap columns run from the area's first row to its last).
    for x in [0, 1, 2, 10, 49, 52, 70, 101] {
        assert_eq!(hit_boundary(PANEL, 3, &r3, G, (x, 0)), None, "x = {x}");
        assert_eq!(hit_boundary(PANEL, 3, &r3, G, (x, 39)), None, "x = {x}");
    }
    // Under the area nothing is hit.
    assert_eq!(hit_boundary(PANEL, 3, &r3, G, (50, 40)), None);
    for y in [0, 10, 19, 39] {
        assert_eq!(hit_boundary(PANEL, 3, &r3, G, (0, y)), None);
        assert_eq!(hit_boundary(PANEL, 3, &r3, G, (1, y)), None);
    }
    for y in [0, 10, 39] {
        assert_eq!(hit_boundary(PANEL, 3, &r3, G, (101, y)), None);
    }
    assert_eq!(hit_boundary(PANEL, 3, &r3, G, (70, 10)), None);
    let r4 = Ratios::default_for(4);
    // Where the gap columns cross the gap row, the column wins.
    assert_eq!(
        hit_boundary(PANEL, 4, &r4, G, (50, 19)),
        Some(Boundary::Col(0))
    );
    assert_eq!(
        hit_boundary(PANEL, 4, &r4, G, (51, 19)),
        Some(Boundary::Col(0))
    );
    assert_eq!(
        hit_boundary(PANEL, 4, &r4, G, (51, 0)),
        Some(Boundary::Col(0))
    );
    assert_eq!(
        hit_boundary(PANEL, 4, &r4, G, (52, 19)),
        Some(Boundary::Row(0))
    );
    assert_eq!(
        hit_boundary(PANEL, 4, &r4, G, (10, 19)),
        Some(Boundary::Row(0))
    );
    assert_eq!(hit_boundary(PANEL, 4, &r4, G, (10, 18)), None);
    assert_eq!(hit_boundary(PANEL, 4, &r4, G, (10, 20)), None);
    assert_eq!(hit_boundary(PANEL, 4, &r4, G, (10, 10)), None);
    assert_eq!(hit_boundary(PANEL, 4, &r4, G, (10, 0)), None);
    // The right-most terminals have no gap: the grid's last column is no boundary.
    assert_eq!(hit_boundary(PANEL, 4, &r4, G, (101, 10)), None);
    // Without gaps nothing is a boundary: resizing is by key.
    for (x, y) in [(50, 10), (51, 10), (52, 19), (10, 19), (10, 20)] {
        assert_eq!(hit_boundary(PANEL, 4, &r4, Gaps::OFF, (x, y)), None);
    }
    // Six terminals: two pairs of gap columns.
    let r6 = Ratios::default_for(6);
    let l = layout(GRID, 6, &r6);
    let (first, second) = (l[0].right(), l[1].right());
    for x in [first - 2, first - 1] {
        let x = u16::try_from(x).unwrap();
        assert_eq!(
            hit_boundary(PANEL, 6, &r6, G, (x, 5)),
            Some(Boundary::Col(0))
        );
    }
    for x in [second - 2, second - 1] {
        let x = u16::try_from(x).unwrap();
        assert_eq!(
            hit_boundary(PANEL, 6, &r6, G, (x, 5)),
            Some(Boundary::Col(1))
        );
    }
    let x = u16::try_from(first).unwrap();
    assert_eq!(hit_boundary(PANEL, 6, &r6, G, (x, 5)), None);
    assert_eq!(
        hit_boundary(PANEL, 1, &Ratios::default_for(1), G, (50, 20)),
        None
    );
    // An area that does not start at the origin: the grid is at (32, 2).
    let off = Rect::new(30, 2, 102, 42);
    assert_eq!(hit_boundary(off, 3, &r3, G, (80, 5)), Some(Boundary::Main));
    assert_eq!(hit_boundary(off, 3, &r3, G, (81, 5)), Some(Boundary::Main));
    assert_eq!(
        hit_boundary(off, 3, &r3, G, (91, 22)),
        Some(Boundary::Row(0))
    );
    assert_eq!(hit_boundary(off, 3, &r3, G, (91, 23)), None);
    assert_eq!(hit_boundary(off, 3, &r3, G, (91, 2)), None);
}

// --- adapt ---

#[test]
fn adapt_keeps_the_defaults() {
    for a in 1..=16 {
        for b in 1..=16 {
            assert_eq!(
                Ratios::adapt(&Ratios::default_for(a), a, b),
                Ratios::default_for(b),
                "{a} -> {b}"
            );
        }
    }
}

#[test]
fn adapt_examples() {
    let out = Ratios::adapt(&ratios(None, &[600, 400], &[1000]), 2, 3);
    assert_eq!(out, ratios(Some(600), &[1000], &[500, 500]));

    let out = Ratios::adapt(&ratios(Some(600), &[1000], &[300, 700]), 3, 4);
    assert_eq!(out, ratios(None, &[600, 400], &[300, 700]));

    let out = Ratios::adapt(&ratios(None, &[600, 400], &[500, 500]), 4, 5);
    assert_eq!(out, ratios(Some(571), &[442, 558], &[500, 500]));
    assert_eq!(full_columns(&out, 5), vec![571, 189, 240]);
    let back = Ratios::adapt(&out, 5, 4);
    assert_eq!(back, ratios(None, &[601, 399], &[500, 500]));

    assert_eq!(
        Ratios::adapt(&Ratios::default_for(1), 1, 2),
        Ratios::default_for(2)
    );
    assert_eq!(
        Ratios::adapt(&Ratios::default_for(2), 2, 1).cols,
        vec![1000]
    );
}

#[test]
fn adapt_always_gives_valid_ratios() {
    let mut seed = 7;
    for a in 1..=16usize {
        for b in [a.saturating_sub(1).max(1), a + 1] {
            for _ in 0..200 {
                let old = random_ratios(a, &mut seed);
                assert!(old.is_valid_for(a));
                let out = Ratios::adapt(&old, a, b);
                assert!(out.is_valid_for(b), "{a} -> {b}: {old:?} gave {out:?}");
            }
        }
    }
    // Extreme shares.
    let extreme = ratios(Some(999), &[1, 999], &[1, 999]);
    assert!(Ratios::adapt(&extreme, 5, 6).is_valid_for(6));
    assert!(Ratios::adapt(&extreme, 5, 3).is_valid_for(3));
}

// --- fit ---

#[test]
fn fit_keeps_ratios_that_fit() {
    let r = ratios(None, &[600, 400], &[500, 500]);
    assert_eq!(fit(PANEL, 4, &r, 10, 3, G), r);
    let one = Ratios::default_for(1);
    assert_eq!(fit(PANEL, 1, &one, 10, 3, G), one);
}

#[test]
fn fit_moves_boundaries_the_fewest_cells() {
    // A 40×11 grid.
    let area = padded(Rect::new(0, 0, 40, 11));
    let grid = moved(Rect::new(0, 0, 40, 11));
    let stored = ratios(None, &[900, 100], &[500, 500]);
    let out = fit(area, 4, &stored, 10, 3, G);
    // The right column grows from 4 to 12: 10 columns and, as for every track, the two gap
    // columns.
    assert_eq!(out, ratios(None, &[700, 300], &[500, 500]));
    assert_eq!(layout(grid, 4, &out)[1].width, 12);
    assert!(fits(area, 4, &out, 10, 3, G));
    // Rows too: a bottom row of 1 grows to 5 (3 rows, the title row and, as for every
    // track, the gap row).
    let stored = ratios(None, &[500, 500], &[950, 50]);
    let out = fit(area, 4, &stored, 10, 3, G);
    let l = layout(grid, 4, &out);
    assert_eq!((l[0].height, l[2].height), (6, 5));
    assert_eq!(inner(l[0], 4, area, G).height, 4);
    assert_eq!(inner(l[2], 4, area, G).height, 4);
    assert!(fits(area, 4, &out, 10, 3, G));
    let stored = ratios(None, &[900, 100], &[500, 500]);
    // The stored ratios are a separate value and apply again when the window grows.
    assert_eq!(stored.cols, vec![900, 100]);
    assert_eq!(fit(Rect::new(0, 0, 202, 42), 4, &stored, 10, 3, G), stored);
}

#[test]
fn fit_with_a_main_split() {
    let area = Rect::new(0, 0, 40, 40);
    let stored = ratios(Some(900), &[500, 500], &[500, 500]);
    let out = fit(area, 5, &stored, 10, 3, G);
    assert!(out.is_valid_for(5));
    assert!(fits(area, 5, &out, 10, 3, G), "{out:?}");
    let narrow = ratios(Some(100), &[500, 500], &[500, 500]);
    assert!(fits(area, 5, &fit(area, 5, &narrow, 10, 3, G), 10, 3, G));
}

#[test]
fn an_axis_too_short_uses_its_defaults() {
    let area = Rect::new(0, 0, 40, 7);
    let stored = ratios(None, &[500, 500], &[900, 100]);
    let out = fit(area, 4, &stored, 10, 3, G);
    assert_eq!(out.rows, vec![500, 500]);
    assert_eq!(out.cols, vec![500, 500]);
    let narrow = Rect::new(0, 0, 20, 40);
    let out = fit(narrow, 4, &ratios(None, &[900, 100], &[800, 200]), 10, 3, G);
    assert_eq!(out.cols, vec![500, 500]);
    assert_eq!(out.rows, vec![800, 200]);
}

#[test]
fn fit_is_always_valid() {
    let mut seed = 11;
    for n in 2..=12 {
        for (w, h) in [(30, 12), (60, 20), (120, 50), (200, 30)] {
            let area = Rect::new(0, 0, w, h);
            for _ in 0..30 {
                let stored = random_ratios(n, &mut seed);
                let out = fit(area, n, &stored, 10, 3, G);
                assert!(out.is_valid_for(n), "{n} {area:?} {stored:?}");
            }
        }
    }
}

#[test]
fn project_moves_the_fewest_cells() {
    let m = 3u32;
    for tracks in 3..=4u32 {
        for width in tracks * m..=tracks * m + 5 {
            // Every non-decreasing start, and the brute-force minimum over valid layouts.
            let inner = tracks as usize - 1;
            let mut starts = vec![vec![]];
            for _ in 0..inner {
                starts = starts
                    .into_iter()
                    .flat_map(|v| {
                        let low = v.last().copied().unwrap_or(0);
                        (low..=width).map(move |p| [v.clone(), vec![p]].concat())
                    })
                    .collect();
            }
            let valid: Vec<&Vec<u32>> = starts
                .iter()
                .filter(|v| {
                    let mut previous = 0;
                    v.iter().chain([&width]).all(|&p| {
                        let ok = p >= previous + m;
                        previous = p;
                        ok
                    })
                })
                .collect();
            assert!(!valid.is_empty());
            for start in &starts {
                let cost = |other: &[u32]| -> u32 {
                    start.iter().zip(other).map(|(a, b)| a.abs_diff(*b)).sum()
                };
                let best = valid.iter().map(|v| cost(v)).min().unwrap();
                let mut positions = [vec![0], start.clone(), vec![width]].concat();
                project(&mut positions, m);
                let result = &positions[1..positions.len() - 1];
                assert!(
                    positions.windows(2).all(|w| w[1] >= w[0] + m),
                    "{start:?} in {width}: {positions:?}"
                );
                assert_eq!(cost(result), best, "{start:?} in {width}: {positions:?}");
            }
        }
    }
}

#[test]
fn fit_with_three_and_four_columns() {
    // n = 6 (3 columns) and n = 8 (4 columns), 60 wide, 12 cells per column minimum.
    let area = padded(Rect::new(0, 0, 60, 40));
    let stored = ratios(None, &[408, 1, 541], &[500, 500]);
    let out = fit(area, 6, &stored, 10, 3, G);
    assert!(fits(area, 6, &out, 10, 3, G), "{out:?}");
    let stored = ratios(None, &[408, 1, 50, 541], &[500, 500]);
    let out = fit(area, 8, &stored, 10, 3, G);
    assert!(fits(area, 8, &out, 10, 3, G), "{out:?}");
    // Boundaries 24, 24, 27 move to 12, 24, 36.
    let l = layout(inset(area, 8, G), 8, &out);
    assert_eq!(
        (l[0].width, l[1].width, l[2].width, l[3].width),
        (12, 12, 12, 24)
    );
}

#[test]
fn panel_rects_apply_fit_and_room_is_checked_on_the_default_ratios() {
    // Defaults that fit: the plain layout of the inset area.
    let area = Rect::new(0, 0, 100, 23);
    let five = Ratios::default_for(5);
    assert_eq!(
        panel_rects(area, 5, &five, G),
        layout(Rect::new(2, 0, 98, 23), 5, &five)
    );
    // Stored ratios that do not fit are clamped for the call, never changed.
    let stored = ratios(None, &[950, 50], &[1000]);
    let drawn = panel_rects(area, 2, &stored, G);
    assert!(fits(area, 2, &fit(area, 2, &stored, 10, 3, G), 10, 3, G));
    assert_eq!(drawn[0].width + drawn[1].width, 98);
    assert_eq!(drawn[1].width, 12);
    assert_eq!(stored, ratios(None, &[950, 50], &[1000]));
    // A 40x10 panel area: four terminals fit (rows of 5 in its 10 rows), five do not; one
    // row less and four do not either.
    let small = Rect::new(0, 0, 40, 10);
    assert!(has_room_for(small, 4, G));
    assert!(!has_room_for(small, 5, G));
    assert!(!has_room_for(Rect::new(0, 0, 40, 9), 4, G));
}

#[test]
fn padding_takes_two_columns_and_a_row_on_each_side_of_the_screen() {
    let area = Rect::new(0, 0, 100, 30);
    let both = Gaps::new(true, true);
    assert_eq!((both.pad_x, both.pad_y), (2, 1));
    assert_eq!(Gaps::new(true, false), Gaps::ON);
    assert_eq!(Gaps::new(false, false), Gaps::OFF);
    let sizes = |n: usize, gaps: Gaps| -> Vec<Rect> {
        panel_rects(area, n, &Ratios::default_for(n), gaps)
            .into_iter()
            .map(|r| inner(r, n, area, gaps))
            .collect()
    };
    // One terminal: 98×30 without two columns on either side and a row above and below.
    assert_eq!(sizes(1, both), [Rect::new(4, 1, 94, 28)]);
    // Two side by side: blocks of 47 and 49 columns, their screens under the title row.
    assert_eq!(
        sizes(2, both),
        [Rect::new(4, 2, 43, 27), Rect::new(53, 2, 45, 27)]
    );
    // Padding without gaps.
    assert_eq!(sizes(1, Gaps::new(false, true)), [Rect::new(2, 1, 96, 28)]);
    // A block too small for its padding keeps one cell.
    let tiny = Rect::new(0, 0, 5, 2);
    assert_eq!(
        inner(Rect::new(2, 0, 3, 2), 1, tiny, both),
        Rect::new(3, 0, 1, 1)
    );
    // The minimums count the padding: one terminal needs 10 + 4 columns and the gap.
    let one = Ratios::default_for(1);
    assert!(fits(Rect::new(0, 0, 16, 5), 1, &one, 10, 3, both));
    assert!(!fits(Rect::new(0, 0, 15, 5), 1, &one, 10, 3, both));
    assert!(!fits(Rect::new(0, 0, 16, 4), 1, &one, 10, 3, both));
    // Two: column tracks of 10 + 4 + 2, rows of 3 + 2 + 1 + 1 (every track counts a gap).
    assert!(has_room_for(Rect::new(0, 0, 34, 7), 2, both));
    assert!(!has_room_for(Rect::new(0, 0, 33, 7), 2, both));
    assert!(!has_room_for(Rect::new(0, 0, 34, 6), 2, both));
}

#[test]
fn a_terminal_running_an_agent_keeps_its_block_without_its_padding() {
    let area = Rect::new(0, 0, 100, 30);
    let gaps = Gaps::new(true, true);
    let agent = gaps.for_terminal(true);
    assert_eq!((agent.pad_x, agent.pad_y), (0, 0));
    assert_eq!(
        (agent.left, agent.col, agent.row),
        (gaps.left, gaps.col, gaps.row)
    );
    assert_eq!(gaps.for_terminal(false), gaps);
    // Two side by side, the second running an agent: the same blocks, and its screen the
    // whole block under its title row.
    let rects = panel_rects(area, 2, &Ratios::default_for(2), gaps);
    assert_eq!(
        block(rects[1], 2, area, agent),
        block(rects[1], 2, area, gaps)
    );
    assert_eq!(inner(rects[0], 2, area, gaps), Rect::new(4, 2, 43, 27));
    assert_eq!(inner(rects[1], 2, area, agent), Rect::new(51, 1, 49, 29));
    // One terminal: the whole area right of the gap.
    let one = panel_rects(area, 1, &Ratios::default_for(1), gaps);
    assert_eq!(inner(one[0], 1, area, agent), Rect::new(2, 0, 98, 30));
}

/// `agent_split` of every terminal of the default layout of `n` in `area`.
fn splits(area: Rect, n: usize, gaps: Gaps, width: u16) -> Vec<Split> {
    panel_rects(area, n, &Ratios::default_for(n), gaps)
        .into_iter()
        .map(|r| agent_split(r, n, area, gaps, width))
        .collect()
}

fn column(term: (u16, u16, u16, u16), column: (u16, u16, u16, u16)) -> Split {
    Split::Column {
        term: Rect::new(term.0, term.1, term.2, term.3),
        column: Rect::new(column.0, column.1, column.2, column.3),
    }
}

#[test]
fn one_terminal_gives_its_rightmost_columns_to_the_agent_column() {
    let area = Rect::new(0, 0, 200, 50);
    // Gaps and padding on: the gap beside the sidebar stays, the padding goes, and a single
    // terminal has no title row.
    for padding in [false, true] {
        let gaps = Gaps::new(true, padding);
        assert_eq!(
            splits(area, 1, gaps, 40),
            [column((2, 0, 158, 50), (160, 0, 40, 50))],
            "padding {padding}"
        );
    }
    // Without gaps it starts at the panel's left edge.
    assert_eq!(
        splits(area, 1, Gaps::OFF, 40),
        [column((0, 0, 160, 50), (160, 0, 40, 50))]
    );
    let split = splits(area, 1, Gaps::ON, 40)[0];
    assert_eq!(split.term(), Rect::new(2, 0, 158, 50));
    assert_eq!(split.column(), Some(Rect::new(160, 0, 40, 50)));
}

#[test]
fn in_a_grid_each_column_is_under_its_title_row_and_left_of_its_gap() {
    // A 2×2 grid: tracks of 150×25 in the inset area (2, 0, 300, 50).
    let area = Rect::new(0, 0, 302, 50);
    let got = splits(area, 4, Gaps::new(true, true), 40);
    assert_eq!(
        got,
        [
            // Top left: a block of 148×24 (gap column and gap row), its title row on top.
            column((2, 1, 108, 23), (110, 1, 40, 23)),
            column((152, 1, 110, 23), (262, 1, 40, 23)),
            column((2, 26, 108, 24), (110, 26, 40, 24)),
            // Bottom right: the block reaches the grid's edges, and so does the column.
            column((152, 26, 110, 24), (262, 26, 40, 24)),
        ]
    );
    // Each column ends at its block's right edge, under its title row.
    let rects = panel_rects(area, 4, &Ratios::default_for(4), Gaps::ON);
    for (rect, split) in rects.iter().zip(&got) {
        let b = block(*rect, 4, area, Gaps::ON);
        let c = split.column().unwrap();
        assert_eq!(c.x + c.width, b.x + b.width);
        assert_eq!(c.y, b.y + 1);
    }
    // Without gaps: two side by side touch, each with its title row.
    assert_eq!(
        splits(Rect::new(0, 0, 240, 30), 2, Gaps::OFF, 40),
        [
            column((0, 1, 80, 29), (80, 1, 40, 29)),
            column((120, 1, 80, 29), (200, 1, 40, 29)),
        ]
    );
}

#[test]
fn the_column_needs_80_columns_and_8_rows_left_for_the_terminal() {
    let one = |w: u16, h: u16, width: u16| splits(Rect::new(0, 0, w, h), 1, Gaps::OFF, width)[0];
    assert_eq!(one(120, 30, 40), column((0, 0, 80, 30), (80, 0, 40, 30)));
    assert_eq!(one(119, 30, 40), Split::Whole(Rect::new(0, 0, 119, 30)));
    assert_eq!(one(120, 8, 40), column((0, 0, 80, 8), (80, 0, 40, 8)));
    assert_eq!(one(120, 7, 40), Split::Whole(Rect::new(0, 0, 120, 7)));
    assert_eq!(one(119, 7, 40).column(), None);
    // The narrowest and the widest columns.
    assert_eq!(one(104, 30, 24), column((0, 0, 80, 30), (80, 0, 24, 30)));
    assert_eq!(one(103, 30, 24), Split::Whole(Rect::new(0, 0, 103, 30)));
    assert_eq!(one(160, 30, 80), column((0, 0, 80, 30), (80, 0, 80, 30)));
    assert_eq!(one(159, 30, 80), Split::Whole(Rect::new(0, 0, 159, 30)));
    // In a grid the title row and the gap column count: two side by side in 246 columns
    // have blocks of 120 (the first without its gap column), and a block 9 rows high leaves 8.
    let first = |w, h| splits(Rect::new(0, 0, w, h), 2, Gaps::ON, 40)[0];
    assert_eq!(first(246, 9), column((2, 1, 80, 8), (82, 1, 40, 8)));
    assert_eq!(first(246, 8).column(), None);
    assert_eq!(first(245, 9).column(), None);
    // A whole split is the inner rect of a terminal with an agent: no padding.
    let padded = Gaps::new(true, true);
    let rect = panel_rects(Rect::new(0, 0, 100, 30), 1, &Ratios::default_for(1), padded)[0];
    assert_eq!(
        agent_split(rect, 1, Rect::new(0, 0, 100, 30), padded, 40),
        Split::Whole(inner(
            rect,
            1,
            Rect::new(0, 0, 100, 30),
            padded.for_terminal(true)
        ))
    );
}

#[test]
fn terminal_split_is_the_padded_inner_rect_without_a_column() {
    let area = Rect::new(0, 0, 200, 50);
    let gaps = Gaps::new(true, true);
    let rect = panel_rects(area, 1, &Ratios::default_for(1), gaps)[0];
    assert_eq!(
        terminal_split(rect, 1, area, gaps, false, None),
        Split::Whole(inner(rect, 1, area, gaps))
    );
    assert_eq!(
        terminal_split(rect, 1, area, gaps, true, None),
        Split::Whole(inner(rect, 1, area, gaps.for_terminal(true)))
    );
    assert_eq!(
        terminal_split(rect, 1, area, gaps, true, Some(40)),
        agent_split(rect, 1, area, gaps, 40)
    );
}

#[test]
fn agent_width_bounds_leave_the_terminal_its_80_columns() {
    let gaps = Gaps::new(false, false);
    let bounds = |cols: u16| {
        let area = Rect::new(0, 0, cols, 30);
        agent_width_bounds(area, 1, area, gaps)
    };
    // Room for more than 80: capped at 80.
    assert_eq!(bounds(300), Some((24, 80)));
    // It fits: what leaves 80 columns.
    assert_eq!(bounds(130), Some((24, 50)));
    // Only 24 fits.
    assert_eq!(bounds(104), Some((24, 24)));
    // Nothing fits: too narrow, or too low.
    assert_eq!(bounds(103), None);
    let low = Rect::new(0, 0, 200, 7);
    assert_eq!(agent_width_bounds(low, 1, low, gaps), None);
    // The same rule as the split: every width in the bounds carves a column of that width.
    let area = Rect::new(0, 0, 130, 30);
    for width in [24, 37, 50] {
        let split = terminal_split(area, 1, area, gaps, true, Some(width));
        assert_eq!(split.column().map(|c| c.width), Some(width), "{width}");
    }
    // A dragged width that no longer fits (the window shrank): no column.
    assert_eq!(
        terminal_split(area, 1, area, gaps, true, Some(51)),
        Split::Whole(inner(area, 1, area, gaps.for_terminal(true)))
    );
}
