//! Plain-text pipe tables in message bodies: which lines become a table, and
//! how the grid lays out. Bot replies often send `a | b | c` lines without a
//! Markdown separator row; WhatsApp markup has no tables of its own.

use super::*;

/// The owner's example shape: a bot reply with a six-column table, no
/// separator row and no edge pipes.
const BOT: &str = "Here are the storage plans side by side:\n\nPlan | Monthly | Storage | Transfer | Restore time | Change\nKeep current | €0 | 2 TB | 400 GB/s | 4 h | —\nOption two | ~€1,424 | 8 TB | 400 GB/s | 1 h | 0%\nOption three | ~€2,180 | 16 TB | 1.2 TB/s | 15 min | +180%\n\nOption two only buys space.";

fn style() -> Style {
    Style {
        size: 16.0,
        color: Color32::WHITE,
        secondary: Color32::GRAY,
        link: Color32::LIGHT_BLUE,
        mention: Color32::WHITE,
    }
}

/// Lays `text` out the way a bubble does (balanced) at `width` and hands
/// the result to `check`.
fn laid_out(text: &str, width: f32, check: impl FnOnce(&egui::Ui, &Text)) {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut check = Some(check);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let laid = layout_balanced(ui, text, &[], &style(), width, true);
        if let Some(check) = check.take() {
            check(ui, &laid);
        }
    });
    output.textures_delta.clear();
}

/// Character range of the `nth` occurrence of `needle` in the galley text.
fn find(laid: &Text, needle: &str, nth: usize) -> std::ops::Range<usize> {
    let text = laid.galley.text();
    let (byte, _) = text
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("{needle:?} #{nth} not in {text:?}"));
    let start = text[..byte].chars().count();
    start..start + needle.chars().count()
}

/// The painted bounds of the `nth` `needle`, across every row it spans.
fn bounds(laid: &Text, needle: &str, nth: usize) -> Rect {
    let range = find(laid, needle, nth);
    crate::bidi::char_bounds_by_row(&laid.galley, range.start, range.end)
        .into_iter()
        .map(|(_, rect)| rect)
        .reduce(Rect::union)
        .unwrap_or_else(|| panic!("{needle:?} has no painted glyphs"))
}

/// The text format a galley character was laid out with.
fn format_at(laid: &Text, index: usize) -> &TextFormat {
    let job = &laid.galley.job;
    let byte = job
        .text
        .char_indices()
        .nth(index)
        .map_or(job.text.len(), |(byte, _)| byte);
    &job.sections
        .iter()
        .find(|section| {
            usize::from(section.byte_range.start) <= byte
                && byte < usize::from(section.byte_range.end)
        })
        .expect("every character has a section")
        .format
}

/// Whether any `|` in the body is painted. A table shows its cells, not
/// the pipes between them; prose keeps every character visible.
fn pipes_painted(laid: &Text) -> bool {
    laid.galley.text().chars().enumerate().any(|(index, c)| {
        c == '|'
            && format_at(laid, index).color != Color32::TRANSPARENT
            && !crate::bidi::char_bounds_by_row(&laid.galley, index, index + 1).is_empty()
    })
}

fn assert_same(values: &[f32], what: &str) {
    for value in values {
        assert!(
            (value - values[0]).abs() < 0.5,
            "{what} should line up: {values:?}"
        );
    }
}

#[test]
fn a_bot_table_without_a_separator_row_lines_up_its_columns() {
    laid_out(BOT, 900.0, |_, laid| {
        assert!(!pipes_painted(laid), "the pipes give way to columns");
        let storage: Vec<f32> = [("Storage", 0), ("2 TB", 0), ("8 TB", 0), ("16 TB", 0)]
            .into_iter()
            .map(|(needle, nth)| bounds(laid, needle, nth).left())
            .collect();
        assert_same(&storage, "a text column's left edges");
        // Amounts align on their right edge, header included.
        let monthly: Vec<f32> = ["Monthly", "€0", "~€1,424", "~€2,180"]
            .into_iter()
            .map(|needle| bounds(laid, needle, 0).right())
            .collect();
        assert_same(&monthly, "an amount column's right edges");
        // Each row's cells share one line.
        let row: Vec<f32> = ["Keep current", "€0", "2 TB", "4 h"]
            .into_iter()
            .map(|needle| bounds(laid, needle, 0).top())
            .collect();
        assert_same(&row, "a row's cells");
        // The prose around the table stays prose.
        assert!(bounds(laid, "Option two only", 0).top() > bounds(laid, "~€2,180", 0).bottom());
    });
}

#[test]
fn the_first_row_is_a_bold_header() {
    laid_out(BOT, 900.0, |_, laid| {
        let font_at = |needle: &str| format_at(laid, find(laid, needle, 0).start).font_id.clone();
        assert_eq!(font_at("Plan"), theme::bold(16.0));
        assert_eq!(font_at("Restore time"), theme::bold(16.0));
        assert_eq!(font_at("Keep current"), theme::regular(16.0));
    });
}

#[test]
fn a_markdown_table_hides_its_separator_row() {
    let text = "| Step | Owner | Due |\n|---|---|--:|\n| Order disks | Ada | 3 |\n| Migrate data | Grace | 10 |";
    laid_out(text, 600.0, |_, laid| {
        assert!(!pipes_painted(laid));
        let range = find(laid, "---", 0);
        assert!(
            crate::bidi::char_bounds_by_row(&laid.galley, range.start, range.end).is_empty(),
            "the separator row paints nothing"
        );
        let owner: Vec<f32> = ["Owner", "Ada", "Grace"]
            .into_iter()
            .map(|needle| bounds(laid, needle, 0).left())
            .collect();
        assert_same(&owner, "the Owner column");
        // `--:` right-aligns its column.
        let due: Vec<f32> = ["Due", "3", "10"]
            .into_iter()
            .map(|needle| bounds(laid, needle, 0).right())
            .collect();
        assert_same(&due, "the Due column");
    });
}

#[test]
fn a_separator_row_makes_two_rows_of_two_cells_a_table() {
    laid_out("Name | Role\n---|---\nAda | Analyst", 600.0, |_, laid| {
        assert!(!pipes_painted(laid));
        assert_same(
            &[
                bounds(laid, "Role", 0).left(),
                bounds(laid, "Analyst", 0).left(),
            ],
            "the second column",
        );
    });
}

#[test]
fn three_rows_of_three_cells_without_a_separator_are_a_table() {
    laid_out("a | b | c\nd | e | f\ng | h | i", 600.0, |_, laid| {
        assert!(!pipes_painted(laid));
        assert_same(
            &[
                bounds(laid, "c", 0).left(),
                bounds(laid, "f", 0).left(),
                bounds(laid, "i", 0).left(),
            ],
            "the third column",
        );
    });
}

/// Pipe-separated prose that is not a table: without a separator row a
/// table needs three rows and three columns, and pipes in inline code,
/// fences and quotes never count.
#[test]
fn pipes_in_ordinary_messages_stay_prose() {
    for text in [
        "Pick one: tea | coffee",
        "cat log | grep error\nps aux | less",
        "cat log | grep error\nps aux | less\ndmesg | tail",
        "Ada Lovelace | Analyst\nExample Ltd | Helsinki",
        "Mon | Wed | Fri\nTue | Thu | Sat",
        "a | b\nc | d\ne | f",
        "run `a | b | c` first\nthen `d | e | f`\nand `g | h | i`",
        "```\na | b | c\nd | e | f\ng | h | i\n```",
        "> a | b | c\n> d | e | f\n> g | h | i",
        "a | b | c\n\nd | e | f\n\ng | h | i",
        // Shell pipelines of three stages are code, not rows.
        "ps aux | grep x | head\nps aux | grep x | head\nps aux | grep x | head",
        "ps aux | grep ssh | head -5\ncat app.log | sort | uniq -c\ndu -sh . | sort -h | tail -3",
    ] {
        laid_out(text, 600.0, |_, laid| {
            assert!(pipes_painted(laid), "{text:?} stays prose");
        });
    }
}

/// A long cell wraps inside its own column: no row of it reaches into the
/// next column.
#[test]
fn a_long_cell_wraps_inside_its_column() {
    let text = "Step | Notes | Owner\nOrder disks | ask for four drives and keep the receipt for the warranty claim later | Ada\nMigrate data | overnight | Grace";
    laid_out(text, 420.0, |_, laid| {
        assert!(!pipes_painted(laid));
        let notes = bounds(laid, "ask", 0).union(bounds(laid, "later", 0));
        let owner = bounds(laid, "Ada", 0);
        assert!(
            notes.right() < owner.left(),
            "the Notes cell {notes:?} ends before the Owner column {owner:?}"
        );
        assert!(
            notes.height() > bounds(laid, "Ada", 0).height(),
            "the cell wraps"
        );
        assert_same(
            &[
                bounds(laid, "Owner", 0).left(),
                owner.left(),
                bounds(laid, "Grace", 0).left(),
            ],
            "the Owner column",
        );
    });
}

/// A table a little wider than the bubble wraps its widest text column
/// instead of scrolling.
#[test]
fn a_table_slightly_too_wide_wraps_instead_of_scrolling() {
    let text = "Item | Detail | Cost\nDisks | four drives for the new array from the usual shop | €480\nCables | spare power and data cables | €35";
    laid_out(text, 400.0, |_, laid| {
        assert!(!pipes_painted(laid));
        assert_same(
            &[
                bounds(laid, "Cost", 0).right(),
                bounds(laid, "€480", 0).right(),
            ],
            "the Cost column",
        );
        let right = laid
            .galley
            .rows
            .iter()
            .map(|row| row.pos.x + row.row.size.x)
            .fold(0.0, f32::max);
        assert!(right <= 400.5, "every cell fits the bubble: {right}");
        assert!(laid.galley.rect.width() <= 400.5);
    });
}

/// Columns that cannot shrink to a sane width scroll: the cells keep their
/// columns past the bubble's edge, and the body itself stays bubble-wide.
#[test]
fn a_table_that_cannot_shrink_scrolls_sideways() {
    let text = "Throughput | Bandwidth | Durability | Redundancy | Availability | Encryption\nexcellent | considerable | eleven nines | triple | guaranteed | everywhere\nreasonable | moderate | nine nines | double | contractual | at rest";
    laid_out(text, 300.0, |_, laid| {
        assert!(!pipes_painted(laid));
        assert_same(
            &[
                bounds(laid, "Encryption", 0).left(),
                bounds(laid, "everywhere", 0).left(),
                bounds(laid, "at rest", 0).left(),
            ],
            "the last column",
        );
        assert!(
            bounds(laid, "Encryption", 0).right() > 300.0,
            "the last column lies past the edge, to scroll to"
        );
        assert!(
            laid.galley.rect.width() <= 300.5,
            "the body stays bubble-wide"
        );
        // Words never break inside a scrolling table.
        assert!(bounds(laid, "considerable", 0).height() < 30.0);
    });
}

#[test]
fn a_link_in_a_cell_is_a_link_in_its_column() {
    let text = "Step | Owner | Notes\nOrder disks | Ada | see example.org/disks\nMigrate data | Grace | overnight";
    laid_out(text, 600.0, |_, laid| {
        assert!(!pipes_painted(laid));
        let (range, url) = laid
            .links
            .iter()
            .find(|(_, url)| url.contains("example.org/disks"))
            .expect("the cell's address is a link");
        assert!(url.starts_with("https://"));
        let link = crate::bidi::char_bounds_by_row(&laid.galley, range.start, range.end)
            .into_iter()
            .map(|(_, rect)| rect)
            .reduce(Rect::union)
            .expect("the link is painted");
        assert!(link.left() > bounds(laid, "see", 0).right());
        assert_same(
            &[
                bounds(laid, "Notes", 0).left(),
                bounds(laid, "see", 0).left(),
            ],
            "the Notes column",
        );
    });
}

#[test]
fn an_emoji_in_a_cell_is_drawn_once_in_its_column() {
    let text = "Plan | Mood | Cost\nKeep | \u{1F600} fine | €0\nMove | calm | €9";
    laid_out(text, 600.0, |_, laid| {
        assert!(!pipes_painted(laid));
        assert_eq!(laid.placements().len(), 1, "one emoji, painted once");
        let emoji = bounds(laid, &emoji::PLACEHOLDER.to_string(), 0);
        assert_same(
            &[
                bounds(laid, "Mood", 0).left(),
                emoji.left(),
                bounds(laid, "calm", 0).left(),
            ],
            "the Mood column",
        );
    });
}

/// Copy and the accessible label read the original pipe text.
#[test]
fn copy_and_accessible_text_keep_the_pipe_text() {
    let text = "| Step | Owner |\n|---|---|\n| Order disks | Ada |\n| Migrate data | Grace |";
    assert_eq!(plain(text, &[]), text);
    laid_out(text, 600.0, |_, laid| {
        assert_eq!(laid.unbroken_text(), text);
        assert_eq!(laid.shared.accessible_text, text);
    });
    laid_out(BOT, 300.0, |_, laid| {
        assert_eq!(laid.unbroken_text(), plain(BOT, &[]));
    });
}

/// Right-to-left cells lay out without panicking and keep their text.
#[test]
fn a_right_to_left_table_lays_out() {
    let text = "שם | תפקיד | עיר\nעדה | אנליסטית | חיפה\nגרייס | מתכנתת | תל אביב";
    laid_out(text, 400.0, |_, laid| {
        assert_eq!(laid.unbroken_text(), text);
    });
}

/// The greedy layout (`layout`) lays tables out like the balanced one.
#[test]
fn the_greedy_layout_lines_up_columns_too() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let laid = layout(ui, BOT, &[], &style(), 900.0, false);
        assert!(!pipes_painted(&laid));
        assert_same(
            &[
                bounds(&laid, "Storage", 0).left(),
                bounds(&laid, "16 TB", 0).left(),
            ],
            "the Storage column",
        );
    });
    output.textures_delta.clear();
}

/// A table counts one line per grid row, and a cut after any number of
/// lines (a folded long message) ends between rows, never inside one.
#[test]
fn a_table_counts_one_line_per_row_and_a_cut_never_splits_one() {
    laid_out(BOT, 300.0, |_, laid| {
        // Intro, blank, four table rows, blank, closing line.
        assert_eq!(laid.line_count(), 8);
        let rows: Vec<(f32, f32)> = laid
            .galley
            .rows
            .iter()
            .zip(laid.row_kinds())
            .filter_map(|(row, kind)| match kind {
                RowKind::Table(_, role, table::ANCHOR) if *role != table::SEPARATOR => {
                    Some((row.pos.y, row.pos.y + row.row.size.y))
                }
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 4);
        let mut previous = 0.0;
        for lines in 1..=laid.line_count() {
            let cut = laid.lines_height(lines);
            assert!(cut >= previous, "cuts move down");
            previous = cut;
            for (top, bottom) in &rows {
                assert!(
                    !(*top + 0.5 < cut && cut < *bottom - 0.5),
                    "a cut after {lines} lines at {cut} splits a row {top}..{bottom}"
                );
            }
        }
        assert!(laid.last_line_width() < f32::INFINITY);
    });
    laid_out("a | b | c\nd | e | f\ng | h | i", 300.0, |_, laid| {
        assert_eq!(
            laid.last_line_width(),
            f32::INFINITY,
            "the time goes below a table that ends the body"
        );
    });
}

/// The pointer finds the cell under it, so a link in a cell opens; the
/// gap between columns is no link.
#[test]
fn the_pointer_finds_a_link_in_its_cell() {
    let text = "Step | Owner | Notes\nOrder disks | Ada | see example.org/disks\nMigrate data | Grace | overnight";
    laid_out(text, 600.0, |_, laid| {
        let (range, url) = laid.links[0].clone();
        let link = crate::bidi::char_bounds_by_row(&laid.galley, range.start, range.end)[0].1;
        let at = laid.char_at_pos(link.center().to_vec2());
        assert_eq!(at.and_then(|at| laid.link_at(at)), Some(url.as_str()));
        let gap = egui::vec2(
            bounds(laid, "Ada", 0).right() + 4.0,
            bounds(laid, "Ada", 0).center().y,
        );
        assert_eq!(laid.char_at_pos(gap).and_then(|at| laid.link_at(at)), None);
    });
}

/// A drag lands on whole table lines: anywhere in a row, the selection
/// point is the start of that row's source line, so a copy gets complete
/// pipe lines.
#[test]
fn a_drag_over_a_table_lands_on_whole_lines() {
    laid_out(BOT, 900.0, |_, laid| {
        let text = laid.galley.text();
        for (needle, line) in [("400 GB/s", "Option two"), ("+180%", "Option three")] {
            let nth = usize::from(needle == "400 GB/s");
            let cell = bounds(laid, needle, nth);
            let cursor = laid.galley.cursor_from_pos(cell.center().to_vec2()).index.0;
            let after: String = text.chars().skip(cursor).collect();
            assert!(
                after.trim_start_matches('\n').starts_with(line),
                "a pointer on {needle:?} selects from the start of {line:?}: {after:?}"
            );
        }
    });
}

/// Lines of `rows` rows with `columns` cells each, pipe-separated.
fn grid_text(rows: usize, columns: usize) -> String {
    (0..rows)
        .map(|row| {
            (0..columns)
                .map(|column| format!("Cell {row}.{column}"))
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn tables_in(text: &str) -> usize {
    let lines: Vec<&str> = text.split('\n').collect();
    table::detect(&lines).len()
}

/// A run of pipe lines too big for a grid stays prose: laying out and
/// placing thousands of cells every frame costs more than it gives.
#[test]
fn a_table_over_the_size_cap_stays_prose() {
    assert_eq!(tables_in(&grid_text(200, 3)), 1, "200 rows are a table");
    assert_eq!(tables_in(&grid_text(201, 3)), 0, "201 rows stay prose");
    assert_eq!(tables_in(&grid_text(2000, 3)), 0, "2,000 rows stay prose");
    assert_eq!(tables_in(&grid_text(10, 20)), 1, "20 columns are a table");
    assert_eq!(tables_in(&grid_text(10, 21)), 0, "21 columns stay prose");
    let many = vec!["a|b|c"; 2000].join("\n");
    laid_out(&many, 600.0, |_, laid| {
        assert!(pipes_painted(laid), "2,000 lines of a|b|c stay prose");
        assert!(laid.tables().is_empty());
    });
}

/// A `Title (url)` at the end of a cell links its title only: the other
/// cells of the row are no link.
#[test]
fn a_named_link_in_a_cell_links_only_its_cell() {
    let text = "Name | Link\n---|---\nfoo | Docs (https://example.org)";
    laid_out(text, 600.0, |_, laid| {
        assert!(!pipes_painted(laid));
        let foo = find(laid, "foo", 0);
        assert_eq!(laid.link_at(foo.start), None, "the foo cell is no link");
        let docs = find(laid, "Docs", 0);
        assert_eq!(laid.link_at(docs.start), Some("https://example.org"));
        assert!(
            laid.links
                .iter()
                .all(|(range, _)| !range.contains(&foo.start))
        );
    });
}

/// An unbreakable cell wider than the bubble makes the table scroll; the
/// body itself stays bubble-wide.
#[test]
fn an_unbreakable_cell_wider_than_the_bubble_keeps_the_body_bubble_wide() {
    let address = format!("https://example.org/{}", "a".repeat(80));
    let text = format!("Name | Link\n---|---\nAda | {address}\nGrace | short");
    laid_out(&text, 300.0, |_, laid| {
        assert!(!pipes_painted(laid));
        assert!(laid.has_scrolling_table());
        assert!(
            laid.galley.rect.width() <= 300.5,
            "the body stays bubble-wide: {}",
            laid.galley.rect.width()
        );
        assert!(laid.galley.size().x <= 300.5);
    });
}

/// Rows with fewer cells than the header get empty cells, with or without
/// a trailing pipe, and stay in the table.
#[test]
fn a_short_row_pads_its_missing_cells() {
    let text =
        "| Item | Qty | Note |\n|---|---|---|\n| Disks | 4 |\n| Cables | 2 | spare |\nFans | 3 |";
    laid_out(text, 600.0, |_, laid| {
        assert!(!pipes_painted(laid), "every row is in the table");
        let lefts: Vec<f32> = ["Item", "Disks", "Cables", "Fans"]
            .into_iter()
            .map(|needle| bounds(laid, needle, 0).left())
            .collect();
        assert_same(&lefts, "the Item column");
        assert_same(
            &[
                bounds(laid, "Note", 0).left(),
                bounds(laid, "spare", 0).left(),
            ],
            "the Note column",
        );
        assert_same(
            &[bounds(laid, "Disks", 0).top(), bounds(laid, "4", 0).top()],
            "a short row's cells",
        );
        assert!(bounds(laid, "Cables", 0).top() > bounds(laid, "Disks", 0).bottom());
        assert!(bounds(laid, "Fans", 0).top() > bounds(laid, "Cables", 0).bottom());
    });
}

/// `\|` is a pipe inside a cell, not a cell boundary.
#[test]
fn an_escaped_pipe_stays_in_its_cell() {
    let text = "Expr | Meaning\n---|---\na \\| b | either\nc | other";
    laid_out(text, 600.0, |_, laid| {
        assert_same(
            &[
                bounds(laid, "Expr", 0).left(),
                bounds(laid, "a \\| b", 0).left(),
                bounds(laid, "c", 0).left(),
            ],
            "the Expr column",
        );
        assert_same(
            &[
                bounds(laid, "Meaning", 0).left(),
                bounds(laid, "either", 0).left(),
                bounds(laid, "other", 0).left(),
            ],
            "the Meaning column",
        );
    });
}

/// Only a matched pair of backticks hides pipes as code: a lone or escaped
/// backtick is a character like any other.
#[test]
fn a_lone_or_escaped_backtick_keeps_the_pipes_after_it() {
    for text in [
        "it`s | here | now\nand | then | some\nmore | of | it",
        "a \\`b | c | d\ne | f | g\nh | i | j",
    ] {
        laid_out(text, 600.0, |_, laid| {
            assert!(!pipes_painted(laid), "{text:?} is a table");
        });
    }
    // A matched pair still keeps its pipe as text.
    laid_out(
        "run `x | y` | c | d\ne | f | g\nh | i | j",
        600.0,
        |_, laid| {
            assert_same(
                &[bounds(laid, "c", 0).left(), bounds(laid, "f", 0).left()],
                "the second column",
            );
        },
    );
}
