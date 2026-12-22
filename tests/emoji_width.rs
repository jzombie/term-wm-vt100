// Regression tests for emoji-presentation width: a base char + U+FE0F
// (VS16) is two columns, but vt100 used to store it as one narrow cell,
// shifting everything after it and leaving on-screen residue.

fn cell(
    parser: &term_wm_vt100::Parser,
    row: u16,
    col: u16,
) -> (String, bool, bool) {
    let screen = parser.screen();
    let c = screen.cell(row, col).unwrap();
    (
        c.contents().to_string(),
        c.is_wide(),
        c.is_wide_continuation(),
    )
}

#[test]
fn vs16_emoji_occupies_two_columns() {
    let mut parser = term_wm_vt100::Parser::new(1, 20, 0);
    parser.process("A\u{2764}\u{FE0F}B".as_bytes());

    assert_eq!(cell(&parser, 0, 0), ("A".into(), false, false), "col0 = A");
    assert_eq!(
        cell(&parser, 0, 1),
        ("\u{2764}\u{FE0F}".into(), true, false),
        "col1 = ❤️ and must be WIDE"
    );
    assert_eq!(
        cell(&parser, 0, 2),
        (String::new(), false, true),
        "col2 must be a wide continuation"
    );
    assert_eq!(
        cell(&parser, 0, 3),
        ("B".into(), false, false),
        "col3 = B (not shifted)"
    );
    assert_eq!(parser.screen().cursor_position(), (0, 4));
}

#[test]
fn vs16_promotion_over_existing_wide_char_does_not_orphan_continuation() {
    let mut parser = term_wm_vt100::Parser::new(1, 6, 0);
    parser.process("a\u{4E2D}".as_bytes());
    // Move the cursor back to col0 and write a text-presentation base + VS16.
    // The base lands on col0; its continuation lands on col1, which is the
    // first half of 中 — so promotion must also clear 中's now-stranded
    // continuation at col2 instead of leaving it orphaned.
    parser.process(b"\x1b[1;1H");
    parser.process("\u{2764}\u{FE0F}".as_bytes());

    assert_eq!(
        cell(&parser, 0, 0),
        ("\u{2764}\u{FE0F}".into(), true, false),
        "col0 = ❤️ wide"
    );
    assert_eq!(
        cell(&parser, 0, 1),
        ("".into(), false, true),
        "col1 = ❤️ continuation"
    );
    assert_eq!(
        cell(&parser, 0, 2), ("".into(), false, false),
        "col2 (clobbered 中's old continuation) must be cleared, not orphaned"
    );
}

#[test]
fn vs16_emoji_wrapping() {
    let mut parser = term_wm_vt100::Parser::default();
    parser.process(b"\x1b[2H");
    parser.process("b".repeat(79).as_bytes());
    parser.process(b"\x1b[H");
    parser.process("a".repeat(79).as_bytes());
    assert_eq!(cell(&parser, 0, 0), ("a".into(), false, false));
    assert_eq!(cell(&parser, 0, 78), ("a".into(), false, false));
    assert_eq!(cell(&parser, 0, 79), ("".into(), false, false));
    assert_eq!(cell(&parser, 1, 0), ("b".into(), false, false));
    assert_eq!(cell(&parser, 1, 1), ("b".into(), false, false));
    assert_eq!(cell(&parser, 1, 2), ("b".into(), false, false));
    assert_eq!(parser.screen().cursor_position(), (0, 79));

    parser.process("\u{2764}".as_bytes());
    assert_eq!(cell(&parser, 0, 78), ("a".into(), false, false));
    assert_eq!(cell(&parser, 0, 79), ("\u{2764}".into(), false, false));
    assert_eq!(cell(&parser, 1, 0), ("b".into(), false, false));
    assert_eq!(cell(&parser, 1, 1), ("b".into(), false, false));
    assert_eq!(cell(&parser, 1, 2), ("b".into(), false, false));
    assert_eq!(parser.screen().cursor_position(), (0, 80));

    parser.process("\u{FE0F}".as_bytes());
    assert_eq!(cell(&parser, 0, 78), ("a".into(), false, false));
    assert_eq!(cell(&parser, 0, 79), ("".into(), false, false));
    assert_eq!(
        cell(&parser, 1, 0),
        ("\u{2764}\u{FE0F}".into(), true, false)
    );
    assert_eq!(cell(&parser, 1, 1), ("".into(), false, true));
    assert_eq!(cell(&parser, 1, 2), ("b".into(), false, false));
    assert_eq!(parser.screen().cursor_position(), (1, 2));
}

/// Regression (SEV-1): VS16 promotion at the bottom-right cell wraps and
/// scrolls the grid up. The promoted cell must be captured *before* the
/// scroll; afterwards `base_pos` points at a fresh empty cell, which used
/// to strand an orphaned wide cell at (rows-2, cols-1) and lose the glyph.
#[test]
fn vs16_promotion_at_bottom_right_that_scrolls() {
    let mut parser = term_wm_vt100::Parser::new(2, 4, 0);
    parser.process(b"ab\r\n");
    parser.process(b"\x1b[2;4H");
    // Red base at (1, 3); change pen to green before the VS16 so the moved
    // cell's attributes prove they were captured with the cell, not the pen.
    parser.process(b"\x1b[31m");
    parser.process("\u{2764}".as_bytes());
    parser.process(b"\x1b[32m");
    parser.process("\u{FE0F}".as_bytes());

    // Scroll moved old row 1 to row 0 and the glyph to the fresh row 1.
    assert_eq!(
        cell(&parser, 1, 0),
        ("\u{2764}\u{FE0F}".into(), true, false),
        "promoted cell must land at (1, 0)"
    );
    assert_eq!(cell(&parser, 1, 1), (String::new(), false, true));
    assert_eq!(
        cell(&parser, 0, 3),
        (String::new(), false, false),
        "the vacated/shifted cell must not be an orphaned wide cell"
    );
    assert_eq!(
        parser.screen().cell(1, 0).unwrap().fgcolor(),
        term_wm_vt100::Color::Idx(1)
    );
    assert_eq!(parser.screen().cursor_position(), (1, 2));
}

/// Regression (SEV-1): VS16 on a 1-column screen can never materialize a
/// wide glyph (no continuation cell exists). It must be refused, not
/// panic on `drawing_cell_mut(col + 1)`.
#[test]
fn vs16_on_one_column_screens_does_not_panic() {
    let mut parser = term_wm_vt100::Parser::new(1, 1, 0);
    parser.process("\u{2764}\u{FE0F}".as_bytes());
    assert_eq!(cell(&parser, 0, 0), ("\u{2764}".into(), false, false));
    assert_eq!(parser.screen().cursor_position(), (0, 1));

    let mut parser = term_wm_vt100::Parser::new(2, 1, 0);
    parser.process("\u{2764}\u{FE0F}".as_bytes());
    assert_eq!(cell(&parser, 0, 0), ("\u{2764}".into(), false, false));
    assert_eq!(parser.screen().cursor_position(), (0, 1));
}

/// Regression (SEV-1): VS16 promotion at the last column of a 1-row
/// screen wraps by scrolling the single row. The glyph must survive at
/// (0, 0) (captured before the scroll) with its continuation at (0, 1).
#[test]
fn vs16_promotion_on_one_row_screen() {
    let mut parser = term_wm_vt100::Parser::new(1, 10, 10);
    parser.process(b"aaaaaaaaa");
    parser.process("\u{2764}\u{FE0F}".as_bytes());

    assert_eq!(
        cell(&parser, 0, 0),
        ("\u{2764}\u{FE0F}".into(), true, false)
    );
    assert_eq!(cell(&parser, 0, 1), (String::new(), false, true));
    assert_eq!(cell(&parser, 0, 9), (String::new(), false, false));
    assert_eq!(parser.screen().cursor_position(), (0, 2));

    // The row scrolled into scrollback must not retain a duplicate of the
    // glyph: the promoted cell is cleared *before* the wrap scrolls, so
    // the scrolled-off row's last cell is empty and not wide.
    parser.screen_mut().set_scrollback(1);
    assert_eq!(
        cell(&parser, 0, 9),
        (String::new(), false, false),
        "scrolled-off row must not contain an orphaned wide duplicate"
    );
    assert_eq!(cell(&parser, 0, 0), ("a".into(), false, false));
}

/// Regression (SEV-1): with DECAWM off, the cursor clamps *on* the margin
/// cell after writing there, so a following combining mark must attach
/// to the margin char, not corrupt the penultimate cell.
#[test]
fn decawm_off_combining_at_margin_attaches_to_margin() {
    let mut parser = term_wm_vt100::Parser::new(1, 5, 0);
    parser.process(b"\x1b[?7l");
    parser.process(b"abcde");
    assert_eq!(parser.screen().cursor_position(), (0, 4));

    parser.process("\u{0301}".as_bytes());
    assert_eq!(cell(&parser, 0, 3), ("d".into(), false, false));
    assert_eq!(
        cell(&parser, 0, 4),
        ("e\u{0301}".into(), false, false),
        "combining mark must attach to the margin cell"
    );

    // Mid-row (not clamped) combining still attaches to the previous cell.
    let mut parser = term_wm_vt100::Parser::new(1, 5, 0);
    parser.process(b"\x1b[?7l");
    parser.process(b"ab");
    parser.process("\u{0301}".as_bytes());
    assert_eq!(cell(&parser, 0, 1), ("b\u{0301}".into(), false, false));
    assert_eq!(cell(&parser, 0, 2), (String::new(), false, false));
}

/// Regression (SEV-1): with DECAWM off and no room to widen at the
/// margin, a VS16 is dropped (promotion reverted) instead of corrupting
/// the penultimate cell; at cols-2 it promotes in place and supplies a
/// continuation in the last column.
#[test]
fn decawm_off_vs16_at_margin() {
    let mut parser = term_wm_vt100::Parser::new(2, 5, 0);
    parser.process(b"\x1b[?7l");
    parser.process(b"abcd");
    parser.process("\u{2764}\u{FE0F}".as_bytes());
    assert_eq!(cell(&parser, 0, 3), ("d".into(), false, false));
    assert_eq!(
        cell(&parser, 0, 4),
        ("\u{2764}".into(), false, false),
        "VS16 at the margin must be reverted, leaving a narrow heart"
    );
    assert_eq!(parser.screen().cursor_position(), (0, 4));

    let mut parser = term_wm_vt100::Parser::new(1, 5, 0);
    parser.process(b"\x1b[?7l\x1b[1;4H");
    parser.process("\u{2764}\u{FE0F}".as_bytes());
    assert_eq!(
        cell(&parser, 0, 3),
        ("\u{2764}\u{FE0F}".into(), true, false)
    );
    assert_eq!(cell(&parser, 0, 4), (String::new(), false, true));
    assert_eq!(parser.screen().cursor_position(), (0, 4));
}

/// Regression (SEV-1): DECAWM-off on a 1-column screen clamps the cursor
/// onto column 0; a combining mark must still attach there.
#[test]
fn decawm_off_combining_on_one_column_screen() {
    let mut parser = term_wm_vt100::Parser::new(1, 1, 0);
    parser.process(b"\x1b[?7l");
    parser.process("e\u{0301}".as_bytes());
    assert_eq!(cell(&parser, 0, 0), ("e\u{0301}".into(), false, false));
}

/// Regression (SEV-1): IRM inserts by the character's full width, so a
/// wide inserted char does not clobber the shifted cell with its
/// continuation.
#[test]
fn insert_mode_wide_char_shifts_by_width() {
    let mut parser = term_wm_vt100::Parser::new(1, 10, 0);
    parser.process(b"hello");
    parser.process(b"\x1b[1;2H\x1b[4h");
    parser.process("\u{3042}".as_bytes()); // あ, width 2
    parser.process(b"\x1b[4l");

    assert_eq!(cell(&parser, 0, 0), ("h".into(), false, false));
    assert_eq!(cell(&parser, 0, 1), ("\u{3042}".into(), true, false));
    assert_eq!(cell(&parser, 0, 2), (String::new(), false, true));
    assert_eq!(
        cell(&parser, 0, 3),
        ("e".into(), false, false),
        "shifted 'e' must survive the wide continuation"
    );
    assert_eq!(cell(&parser, 0, 4), ("l".into(), false, false));
    assert_eq!(cell(&parser, 0, 5), ("l".into(), false, false));
    assert_eq!(cell(&parser, 0, 6), ("o".into(), false, false));
    assert_eq!(parser.screen().cursor_position(), (0, 3));
}

/// Regression (SEV-1): promoting a cell to wide via VS16 under IRM must
/// shift the following cells right by one, not clobber them with the
/// new continuation cell.
#[test]
fn insert_mode_vs16_promotion_shifts_by_one() {
    let mut parser = term_wm_vt100::Parser::new(1, 10, 0);
    parser.process(b"AB");
    parser.process(b"\x1b[1;1H\x1b[4h");
    parser.process("\u{2764}\u{FE0F}".as_bytes());
    parser.process(b"\x1b[4l");

    assert_eq!(
        cell(&parser, 0, 0),
        ("\u{2764}\u{FE0F}".into(), true, false)
    );
    assert_eq!(cell(&parser, 0, 1), (String::new(), false, true));
    assert_eq!(cell(&parser, 0, 2), ("A".into(), false, false));
    assert_eq!(cell(&parser, 0, 3), ("B".into(), false, false));
    assert_eq!(parser.screen().cursor_position(), (0, 2));
}

/// Regression: VS16 promotion that wraps to the next row under IRM must
/// insert (shift the target row right by 2) instead of clobbering the
/// target row's first two cells.
#[test]
fn insert_mode_vs16_wrap_shifts_target_row() {
    let mut parser = term_wm_vt100::Parser::new(3, 5, 0);
    parser.process(b"\x1b[2;1HWXYZ");
    parser.process(b"\x1b[1;5H");
    parser.process("\u{2764}".as_bytes());
    parser.process(b"\x1b[4h");
    parser.process("\u{FE0F}".as_bytes());
    parser.process(b"\x1b[4l");

    assert_eq!(
        cell(&parser, 1, 0),
        ("\u{2764}\u{FE0F}".into(), true, false)
    );
    assert_eq!(cell(&parser, 1, 1), (String::new(), false, true));
    assert_eq!(cell(&parser, 1, 2), ("W".into(), false, false));
    assert_eq!(cell(&parser, 1, 3), ("X".into(), false, false));
    assert_eq!(cell(&parser, 1, 4), ("Y".into(), false, false));
    assert_eq!(parser.screen().cursor_position(), (1, 2));
}

/// Regression: the DECAWM-off clamped-at-margin marker must not go stale
/// across cursor movement. After writing at the margin on row 0, an
/// explicit CUP (or LF) to the last column of row 1 means a combining
/// mark attaches to the cell *before* the cursor, not the margin cell.
#[test]
fn decawm_off_clamped_marker_reset_by_cup_and_lf() {
    // CUP variant.
    let mut parser = term_wm_vt100::Parser::new(2, 5, 0);
    parser.process(b"\x1b[2;4H4");
    parser.process(b"\x1b[?7l\x1b[1;5He");
    assert_eq!(cell(&parser, 0, 4), ("e".into(), false, false));

    parser.process(b"\x1b[2;5H");
    parser.process("\u{0301}".as_bytes());
    assert_eq!(
        cell(&parser, 1, 3),
        ("4\u{0301}".into(), false, false),
        "combining mark must attach to the cell before the cursor"
    );
    assert_eq!(
        cell(&parser, 1, 4),
        (String::new(), false, false),
        "margin cell must not be corrupted by a stale clamped marker"
    );

    // LF variant: cursor stays in the last column while moving down.
    let mut parser = term_wm_vt100::Parser::new(2, 5, 0);
    parser.process(b"\x1b[2;4H4");
    parser.process(b"\x1b[?7l\x1b[1;5He");
    parser.process(b"\n");
    assert_eq!(parser.screen().cursor_position(), (1, 4));
    parser.process("\u{0301}".as_bytes());
    assert_eq!(cell(&parser, 1, 3), ("4\u{0301}".into(), false, false));
    assert_eq!(cell(&parser, 1, 4), (String::new(), false, false));
}

/// Regression: the clamped-at-margin marker is per-grid state. Writing
/// at the main screen's margin and then switching to the alternate
/// screen (`CSI ? 1049 h`) must not make a combining mark in the
/// alternate buffer attach to its margin cell.
#[test]
fn decawm_off_clamped_marker_not_leaked_to_alternate_screen() {
    let mut parser = term_wm_vt100::Parser::new(2, 5, 0);
    parser.process(b"\x1b[?7l");
    parser.process(b"abcde");
    assert_eq!(cell(&parser, 0, 4), ("e".into(), false, false));

    parser.process(b"\x1b[?1049h\x1b[1;5H");
    parser.process("\u{0301}".as_bytes());

    // In the alternate buffer the marker starts clear, so the mark
    // attaches to the (empty) cell before the cursor at (0, 3) — an
    // empty base gains a leading space — leaving (0, 4) untouched.
    assert_eq!(
        cell(&parser, 0, 4),
        (String::new(), false, false),
        "alternate-screen margin cell must not be corrupted"
    );
    assert_eq!(cell(&parser, 0, 3), (" \u{0301}".into(), false, false));
}

/// Regression: content-erasing operations (`CSI K`, `CSI 2 J`) clear the
/// clamped-at-margin marker along with the cells they erase. A combining
/// mark afterwards must attach to the cell before the cursor, not corrupt
/// the erased margin cell.
#[test]
fn decawm_off_clamped_marker_reset_by_erase() {
    // EL 0 variant.
    let mut parser = term_wm_vt100::Parser::new(2, 5, 0);
    parser.process(b"\x1b[?7l");
    parser.process(b"abcde");
    assert_eq!(cell(&parser, 0, 4), ("e".into(), false, false));

    parser.process(b"\x1b[K");
    assert_eq!(cell(&parser, 0, 4), (String::new(), false, false));

    parser.process("\u{0301}".as_bytes());
    assert_eq!(
        cell(&parser, 0, 3),
        ("d\u{0301}".into(), false, false),
        "combining mark must attach to the cell before the cursor"
    );
    assert_eq!(
        cell(&parser, 0, 4),
        (String::new(), false, false),
        "erased margin cell must not be corrupted"
    );

    // ED 2 variant.
    let mut parser = term_wm_vt100::Parser::new(2, 5, 0);
    parser.process(b"\x1b[?7l");
    parser.process(b"abcde");
    parser.process(b"\x1b[2J");
    parser.process("\u{0301}".as_bytes());
    assert_eq!(
        cell(&parser, 0, 4),
        (String::new(), false, false),
        "erased margin cell must not be corrupted after ED 2"
    );
    assert_eq!(
        cell(&parser, 0, 3),
        (" \u{0301}".into(), false, false),
        "combining mark must attach to the cell before the cursor"
    );
}
