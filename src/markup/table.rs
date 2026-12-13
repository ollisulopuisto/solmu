//! Plain-text pipe tables: `a | b | c` lines drawn as a grid in the body.
//!
//! WhatsApp markup has no tables, but bot replies often send them as plain
//! text, usually without a Markdown `|---|` row. Only tables are recognised,
//! never the rest of Markdown. The source lines stay in the body's galley,
//! character for character, so copy, selection and the accessible label keep
//! the pipe text. Hidden line breaks (the body's `inserted` characters) put
//! each cell, and each run of pipes between cells, on a galley row of its
//! own; `place` then moves those rows into the grid. The pipes collapse to
//! nothing, and an empty row before each line gives the line one selection
//! target, so a drag over a table selects whole lines.

use super::*;

/// The line role of a Markdown `|---|` row: it has no grid row of its own.
pub(super) const SEPARATOR: usize = usize::MAX;
/// The piece of a row that is the empty line-start target (see module docs).
pub(super) const ANCHOR: usize = usize::MAX;
/// A piece holding pipes and the spaces around them, or a whole separator row.
pub(super) const PIPES: usize = usize::MAX - 1;

/// Space between a table and the text above or below it.
const MARGIN: f32 = 6.0;
/// Space between two columns.
const GAP: f32 = 14.0;
/// Space above and below the text in a cell.
const CELL_PAD: f32 = 4.0;
/// Space between the panel's top or bottom edge and the first or last rule.
const OUTER: f32 = 2.0;
/// Room under a table that scrolls, for its position bar.
const BAR_SPACE: f32 = 8.0;
/// A column never wraps narrower than this many body sizes, or its widest
/// word; columns that cannot fit at that width make the table scroll.
const MIN_COLUMN_EMS: f32 = 5.0;
/// In a table that scrolls, a long cell still wraps at this share of the
/// body's width.
const SCROLL_COLUMN_SHARE: f32 = 0.4;
/// Where the empty line-start rows sit: far outside the body, so their
/// selection mark never shows. Only their height is used.
const ANCHOR_X: f32 = -1.0e5;

/// A run of source lines that forms a table.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spec {
    /// The first source line (index into the quote-tidied text's lines).
    pub(super) first: usize,
    /// Per source line from `first`: its grid row, or [`SEPARATOR`].
    pub(super) lines: Vec<usize>,
    /// The trimmed cells of each grid row; the first row is the header.
    pub(super) rows: Vec<Vec<String>>,
    /// Per column: right-aligned by a `---:` separator cell.
    right: Vec<bool>,
}

/// The most grid rows (header included) and columns a table may have.
/// A bigger run of pipe lines stays prose: laying out and placing that
/// many cells on every frame would cost more than the grid gives.
const MAX_ROWS: usize = 200;
const MAX_COLUMNS: usize = 20;

/// Commands that read standard input: a row whose every later cell starts
/// with one is a shell pipeline (`ps aux | grep x | head`), not a table row.
const FILTERS: &[&str] = &[
    "ag",
    "awk",
    "base64",
    "bash",
    "cat",
    "column",
    "cut",
    "egrep",
    "fgrep",
    "fold",
    "fzf",
    "grep",
    "gzip",
    "head",
    "jq",
    "less",
    "more",
    "nl",
    "paste",
    "pbcopy",
    "perl",
    "python",
    "python3",
    "rev",
    "rg",
    "sed",
    "sh",
    "sort",
    "sudo",
    "tac",
    "tail",
    "tee",
    "tr",
    "uniq",
    "wc",
    "xargs",
    "xclip",
    "yq",
    "zsh",
    "Select-Object",
    "Select-String",
    "Sort-Object",
    "Where-Object",
    "ForEach-Object",
    "Format-Table",
    "Measure-Object",
    "Out-File",
];

/// Byte positions of the pipes that separate cells. A `|` inside a matched
/// pair of backtick runs (inline code) or escaped as `\|` does not; a lone
/// or escaped backtick is an ordinary character.
fn separating_pipes(line: &str) -> Vec<usize> {
    // Only ASCII bytes are compared, and those never occur inside a
    // multi-byte character, so stepping by bytes is safe.
    let bytes = line.as_bytes();
    let run_at = |at: usize| bytes[at..].iter().take_while(|b| **b == b'`').count();
    let mut pipes = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'`' => {
                let run = run_at(at);
                let mut close = None;
                let mut k = at + run;
                while k < bytes.len() {
                    if bytes[k] == b'`' {
                        let other = run_at(k);
                        if other == run {
                            close = Some(k + other);
                            break;
                        }
                        k += other;
                    } else {
                        k += 1;
                    }
                }
                at = close.unwrap_or(at + run);
            }
            b'|' => {
                pipes.push(at);
                at += 1;
            }
            _ => at += 1,
        }
    }
    pipes
}

/// Byte ranges of the cell segments of a line: between its separating
/// pipes, without an empty segment before a leading pipe or after a
/// trailing one. None for a line with no separating pipe, and for a quoted
/// line.
fn segments(line: &str) -> Option<Vec<Range<usize>>> {
    if line.trim_start().starts_with('>') {
        return None;
    }
    let pipes = separating_pipes(line);
    if pipes.is_empty() {
        return None;
    }
    let mut segments = Vec::with_capacity(pipes.len() + 1);
    let mut start = 0;
    for at in pipes {
        segments.push(start..at);
        start = at + 1;
    }
    segments.push(start..line.len());
    if line[segments[0].clone()].trim().is_empty() {
        segments.remove(0);
    }
    if segments
        .last()
        .is_some_and(|last| line[last.clone()].trim().is_empty())
    {
        segments.pop();
    }
    (!segments.is_empty()).then_some(segments)
}

/// Whether a line opens or closes with a pipe, as Markdown rows may.
fn edge_pipe(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('|') || (line.ends_with('|') && !line.ends_with("\\|"))
}

/// Whether a row reads as a shell pipeline: a `$ ` prompt, or every cell
/// after the first starting with a command that filters its input.
fn pipeline(cells: &[String]) -> bool {
    cells.first().is_some_and(|first| first.starts_with("$ "))
        || (cells.len() >= 2
            && cells[1..].iter().all(|cell| {
                cell.split_whitespace()
                    .next()
                    .is_some_and(|word| FILTERS.contains(&word))
            }))
}

fn cells(line: &str) -> Option<Vec<String>> {
    let segments = segments(line)?;
    let cells: Vec<String> = segments
        .into_iter()
        .map(|range| line[range].trim().to_owned())
        .collect();
    cells.iter().any(|cell| !cell.is_empty()).then_some(cells)
}

/// Whether every cell is a Markdown separator such as `---` or `:--:`.
fn is_separator(cells: &[String]) -> bool {
    cells
        .iter()
        .all(|cell| cell.contains('-') && cell.chars().all(|c| matches!(c, '-' | ':' | ' ')))
}

/// Finds the tables among `lines`. A table is consecutive lines outside
/// fenced code: a header of two cells or more, then rows of no more cells
/// than the header (shorter rows get empty cells). With a separator row
/// right after the header it needs two rows; without one, three rows of
/// three cells and no row that reads as a shell pipeline, so pipelines,
/// signatures and short lists of alternatives stay prose. A run bigger
/// than [`MAX_ROWS`] by [`MAX_COLUMNS`] stays prose too.
pub(super) fn detect(lines: &[&str]) -> Vec<Spec> {
    let mut found = Vec::new();
    let mut in_block = false;
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim_end();
        if trimmed.trim() == "```" || (!in_block && opens_fence(trimmed)) {
            in_block = !in_block;
            i += 1;
            continue;
        }
        if in_block {
            i += 1;
            continue;
        }
        let Some(head) = cells(lines[i]).filter(|head| head.len() >= 2 && !is_separator(head))
        else {
            i += 1;
            continue;
        };
        let columns = head.len();
        let mut shell = pipeline(&head);
        let mut rows = vec![head];
        let mut roles = vec![0];
        let mut right = vec![false; columns];
        let mut separated = false;
        let mut j = i + 1;
        if let Some(cells) = lines.get(j).and_then(|line| cells(line))
            && cells.len() == columns
            && is_separator(&cells)
        {
            for (column, cell) in cells.iter().enumerate() {
                right[column] = cell.ends_with(':') && !cell.starts_with(':');
            }
            separated = true;
            roles.push(SEPARATOR);
            j += 1;
        }
        while let Some(mut cells) = lines.get(j).and_then(|line| cells(line)) {
            let short = cells.len() < 2 && !(separated && edge_pipe(lines[j]));
            if short || cells.len() > columns || is_separator(&cells) {
                break;
            }
            shell |= pipeline(&cells);
            cells.resize(columns, String::new());
            roles.push(rows.len());
            rows.push(cells);
            j += 1;
        }
        let enough = if separated {
            rows.len() >= 2
        } else {
            rows.len() >= 3 && columns >= 3 && !shell
        };
        if enough && rows.len() <= MAX_ROWS && columns <= MAX_COLUMNS {
            found.push(Spec {
                first: i,
                lines: roles,
                rows,
                right,
            });
            i = j;
            continue;
        }
        // No line inside the run can start a table of its own, except its
        // last as the header of a separator row that ended it: start there,
        // so a long run is scanned once.
        i = (j - 1).max(i + 1);
    }
    found
}

/// Whether `text` holds a pipe table, which lays out as a grid: its width
/// is the grid's, not the width of its lines as prose.
pub fn has_table(text: &str) -> bool {
    if !text.contains('|') {
        return false;
    }
    let tidied = tidy_quotes(text);
    let lines: Vec<&str> = tidied.split('\n').collect();
    !detect(&lines).is_empty()
}

/// Maps each line of `lines` to its (table, line role), for [`parse`].
pub(super) fn line_roles(lines: &[&str]) -> Vec<Option<(usize, usize)>> {
    let mut roles = vec![None; lines.len()];
    for (index, spec) in detect(lines).iter().enumerate() {
        for (offset, role) in spec.lines.iter().enumerate() {
            roles[spec.first + offset] = Some((index, *role));
        }
    }
    roles
}

/// The spans of one table line: each cell's inline markup (bold in the
/// header row), and the pipes between cells as [`PIPES`] pieces, together
/// spelling the line exactly as written once markup markers are dropped.
pub(super) fn line_spans(line: &str, table: usize, role: usize, mentions: &[Mention]) -> Vec<Span> {
    let pipes = |text: &str| Span {
        text: text.to_owned(),
        table: Some((table, role, PIPES)),
        ..Default::default()
    };
    if role == SEPARATOR {
        return vec![pipes(line)];
    }
    let mut spans = Vec::new();
    let mut at = 0;
    for (column, range) in segments(line).unwrap_or_default().into_iter().enumerate() {
        let segment = &line[range.clone()];
        let start = range.start + (segment.len() - segment.trim_start().len());
        let end = range.start + segment.trim_end().len();
        if end <= start {
            continue;
        }
        if start > at {
            spans.push(pipes(&line[at..start]));
        }
        for span in inline(&line[start..end]) {
            let pieces = if span.mono {
                vec![span]
            } else {
                link_and_mention(span, mentions)
            };
            for mut piece in pieces {
                piece.bold |= role == 0;
                piece.table = Some((table, role, column));
                spans.push(piece);
            }
        }
        at = end;
    }
    if at < line.len() {
        spans.push(pipes(&line[at..]));
    }
    spans
}

/// The format of a [`PIPES`] piece: laid out, never seen.
pub(super) fn hidden(size: f32) -> TextFormat {
    TextFormat::simple(theme::regular(size), Color32::TRANSPARENT)
}

/// Whether a cell reads as a plain amount: digits with currency, grouping,
/// sign and percent marks, or a lone dash for "none".
fn amount(cell: &str) -> bool {
    let cell = cell.trim();
    matches!(cell, "-" | "—" | "–")
        || (cell.chars().any(|c| c.is_ascii_digit())
            && cell.chars().all(|c| {
                c.is_ascii_digit()
                    || matches!(
                        c,
                        '.' | ',' | '%' | '€' | '$' | '£' | '¥' | '~' | '+' | '-' | '−' | ' '
                    )
            }))
}

/// How a table lays out: column widths and alignment.
#[derive(Clone, Debug)]
pub struct Layout {
    columns: Vec<f32>,
    right: Vec<bool>,
    /// The body's width: the most the table shows before it scrolls.
    view: f32,
}

impl Layout {
    /// The table's full width, scrolled or not.
    fn natural(&self) -> f32 {
        2.0 * PANEL_INSET
            + self.columns.iter().sum::<f32>()
            + GAP * self.columns.len().saturating_sub(1) as f32
    }

    /// The width the table takes in the body.
    pub(super) fn shown(&self) -> f32 {
        self.natural().min(self.view)
    }

    fn scrolls(&self) -> bool {
        self.natural() > self.view + 0.5
    }

    fn column_x(&self, column: usize) -> f32 {
        PANEL_INSET
            + self.columns[..column.min(self.columns.len())]
                .iter()
                .map(|width| width + GAP)
                .sum::<f32>()
    }
}

/// One cell being measured: its job and where it starts in the body.
struct Cell {
    job: LayoutJob,
    start: usize,
}

/// Collects the table pieces of a body while [`build`] lays its spans out,
/// then measures the tables and decides their hidden line breaks.
#[derive(Default)]
pub(super) struct Collector {
    /// Character ranges of each piece, with its (table, role, column).
    pub(super) pieces: Vec<((usize, usize, usize), Range<usize>)>,
    /// Character range of each table line, with its (table, role).
    pub(super) lines: Vec<((usize, usize), Range<usize>)>,
    cells: Vec<((usize, usize, usize), Cell)>,
    /// Where each cell's entry is in `cells`.
    index: std::collections::HashMap<(usize, usize, usize), usize>,
}

impl Collector {
    /// Records one laid-out table span.
    pub(super) fn add(
        &mut self,
        ui: &egui::Ui,
        key: (usize, usize, usize),
        range: Range<usize>,
        text: &str,
        format: &TextFormat,
    ) {
        let (table, role, piece) = key;
        match self.lines.last_mut() {
            Some((line, span)) if *line == (table, role) => span.end = range.end,
            _ => self.lines.push(((table, role), range.clone())),
        }
        if piece != PIPES {
            let cells = &mut self.cells;
            let index = *self.index.entry(key).or_insert_with(|| {
                cells.push((
                    key,
                    Cell {
                        job: LayoutJob::default(),
                        start: range.start,
                    },
                ));
                cells.len() - 1
            });
            let mut placements = Vec::new();
            emoji::append(
                ui,
                &mut self.cells[index].1.job,
                &mut placements,
                text,
                format,
            );
        }
        self.pieces.push((key, range));
    }

    /// Measures each table at body width `max_width` and returns the
    /// layouts with the hidden line breaks (character positions) that put
    /// every cell line and pipe run on a row of its own.
    pub(super) fn finish(
        &self,
        ui: &egui::Ui,
        text: &str,
        size: f32,
        max_width: f32,
    ) -> (Vec<Layout>, Vec<usize>) {
        if self.pieces.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let tidied = tidy_quotes(text);
        let lines: Vec<&str> = tidied.split('\n').collect();
        let specs = detect(&lines);
        let mut breaks = Vec::new();
        let measure = |job: &LayoutJob, wrap: f32| {
            let mut job = job.clone();
            job.wrap.max_width = wrap;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        // Natural and widest-word widths per table and column, in one pass.
        let columns_of: Vec<usize> = specs.iter().map(|spec| spec.rows[0].len()).collect();
        let mut natural: Vec<Vec<f32>> = columns_of.iter().map(|n| vec![0.0; *n]).collect();
        let mut widest_word = natural.clone();
        for ((table, _, column), cell) in &self.cells {
            if columns_of
                .get(*table)
                .is_none_or(|columns| column >= columns)
            {
                continue;
            }
            let (t, c) = (*table, *column);
            natural[t][c] = natural[t][c].max(measure(&cell.job, f32::INFINITY).size().x);
            widest_word[t][c] = widest_word[t][c].max(widest_word_of(ui, &cell.job));
        }
        let layouts: Vec<Layout> = specs
            .iter()
            .enumerate()
            .map(|(table, spec)| {
                let columns = columns_of[table];
                let natural = &natural[table];
                let floor: Vec<f32> = (0..columns)
                    .map(|c| natural[c].min(widest_word[table][c].max(MIN_COLUMN_EMS * size)))
                    .collect();
                let available = max_width - 2.0 * PANEL_INSET - GAP * (columns - 1) as f32;
                let widths = fit(natural, &floor, available, SCROLL_COLUMN_SHARE * max_width);
                let right = (0..columns)
                    .map(|c| {
                        let body = || spec.rows[1..].iter().map(|row| row[c].as_str());
                        spec.right[c]
                            || (body().all(|cell| cell.is_empty() || amount(cell))
                                && body().any(amount))
                    })
                    .collect();
                Layout {
                    columns: widths,
                    right,
                    view: max_width,
                }
            })
            .collect();
        // Wrap points of cells wider than their column.
        for ((table, _, column), cell) in &self.cells {
            let Some(layout) = layouts.get(*table) else {
                continue;
            };
            let Some(width) = layout.columns.get(*column) else {
                continue;
            };
            if natural[*table][*column] <= width + 0.5 {
                continue;
            }
            let galley = measure(&cell.job, width.max(1.0));
            let mut at = cell.start;
            for row in &galley.rows[..galley.rows.len().saturating_sub(1)] {
                at += row.char_count_including_newline().0;
                breaks.push(at);
            }
        }
        // An empty row before each line, and a row of its own for every
        // pipe run that is not at a line's end. Pieces and lines are both
        // in text order, so one walk pairs them.
        for ((_, _), range) in &self.lines {
            breaks.push(range.start);
        }
        let mut next = 0;
        for ((_, _, piece), range) in &self.pieces {
            if *piece != PIPES {
                continue;
            }
            while next < self.lines.len() && self.lines[next].1.end < range.end {
                next += 1;
            }
            let line = self
                .lines
                .get(next)
                .map(|(_, line)| line.clone())
                .filter(|line| line.start <= range.start && range.end <= line.end)
                .unwrap_or_else(|| range.clone());
            if range.start > line.start {
                breaks.push(range.start);
            }
            if range.end < line.end {
                breaks.push(range.end);
            }
        }
        breaks.sort_unstable();
        breaks.dedup();
        (layouts, breaks)
    }
}

/// The widest unbreakable word of a cell, in its own fonts.
fn widest_word_of(ui: &egui::Ui, job: &LayoutJob) -> f32 {
    let text = job.text.as_str();
    let font_at = |byte: usize| {
        job.sections
            .iter()
            .find(|section| {
                usize::from(section.byte_range.start) <= byte
                    && byte < usize::from(section.byte_range.end)
            })
            .map(|section| section.format.font_id.clone())
    };
    let mut widest = 0.0f32;
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(at),
            (true, Some(from)) => {
                if let Some(font) = font_at(from) {
                    let word = text[from..at].to_owned();
                    widest = widest.max(ui.fonts_mut(|fonts| {
                        fonts.layout_no_wrap(word, font, Color32::WHITE).size().x
                    }));
                }
                start = None;
            }
            _ => {}
        }
    }
    widest.ceil()
}

/// Column widths for `natural` widths in `available` room. A table that
/// fits keeps its natural widths. Otherwise the widest columns wrap, down
/// to their `floor`; if even the floors do not fit, the table scrolls and
/// only cells wider than `scroll_cap` wrap.
fn fit(natural: &[f32], floor: &[f32], available: f32, scroll_cap: f32) -> Vec<f32> {
    let at = |level: f32| -> Vec<f32> {
        natural
            .iter()
            .zip(floor)
            .map(|(natural, floor)| natural.min(level).max(*floor))
            .collect()
    };
    if natural.iter().sum::<f32>() <= available {
        return natural.to_vec();
    }
    if floor.iter().sum::<f32>() > available {
        return at(scroll_cap);
    }
    // The highest common cap that fits.
    let (mut low, mut high) = (0.0f32, natural.iter().copied().fold(0.0, f32::max));
    for _ in 0..32 {
        let mid = (low + high) / 2.0;
        if at(mid).iter().sum::<f32>() <= available {
            low = mid;
        } else {
            high = mid;
        }
    }
    at(low)
}

/// Moves the rows of each table into its grid and the rows below down by
/// the grid's height. Runs after the code and quote spacing.
pub(super) fn place(galley: &mut Galley, kinds: &[RowKind], tables: &[Layout]) {
    if tables.is_empty() {
        return;
    }
    let mut shift = 0.0;
    let mut width = galley.rect.width();
    let mut index = 0;
    while index < galley.rows.len() {
        let RowKind::Table(table, _, _) = kinds[index] else {
            galley.rows[index].pos.y += shift;
            index += 1;
            continue;
        };
        let start = index;
        while index < galley.rows.len()
            && matches!(kinds[index], RowKind::Table(t, _, _) if t == table)
        {
            index += 1;
        }
        let Some(layout) = tables.get(table) else {
            continue;
        };
        let rows = &mut galley.rows[start..index];
        let kinds = &kinds[start..index];
        let source_top = rows[0].pos.y;
        let source_bottom = rows
            .iter()
            .map(|row| row.pos.y + row.row.size.y)
            .fold(source_top, f32::max);
        let top = source_top + shift + MARGIN;
        let grid_rows = kinds
            .iter()
            .filter_map(|kind| match kind {
                RowKind::Table(_, role, _) if *role != SEPARATOR => Some(*role + 1),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        // Each grid row is as tall as its tallest cell. Cells are indexed
        // by grid row and column: linear, as this runs on every draw.
        let columns = layout.columns.len();
        let cell = |role: usize, piece: usize| (piece < columns).then(|| role * columns + piece);
        let mut heights = vec![0.0f32; grid_rows];
        let mut cell_heights = vec![0.0f32; grid_rows * columns];
        for (row, kind) in rows.iter().zip(kinds) {
            if let RowKind::Table(_, role, piece) = *kind
                && role != SEPARATOR
            {
                if piece == ANCHOR {
                    heights[role] = heights[role].max(row.row.size.y);
                } else if let Some(at) = cell(role, piece) {
                    cell_heights[at] += row.row.size.y;
                    heights[role] = heights[role].max(cell_heights[at]);
                }
            }
        }
        let mut tops = Vec::with_capacity(grid_rows + 1);
        let mut y = top + OUTER;
        for height in &heights {
            tops.push(y);
            y += height + 2.0 * CELL_PAD;
        }
        tops.push(y);
        let bottom = y + OUTER + if layout.scrolls() { BAR_SPACE } else { 0.0 };
        let mut below = vec![0.0f32; grid_rows * columns];
        for (row, kind) in rows.iter_mut().zip(kinds) {
            let RowKind::Table(_, role, piece) = *kind else {
                continue;
            };
            let grid = if role == SEPARATOR { 1 } else { role };
            let grid_top = tops[grid.min(tops.len() - 1)];
            if piece == ANCHOR && role != SEPARATOR {
                row.pos = Pos2::new(ANCHOR_X, grid_top);
                Arc::make_mut(&mut row.row).size = egui::vec2(0.0, tops[role + 1] - grid_top);
            } else if role != SEPARATOR
                && let Some(at) = cell(role, piece)
            {
                let offset = &mut below[at];
                let x = layout.column_x(piece);
                let x = if layout.right.get(piece).copied().unwrap_or(false) {
                    x + layout.columns[piece] - ink_width(row)
                } else {
                    x
                };
                row.pos = Pos2::new(x, grid_top + CELL_PAD + *offset);
                *offset += row.row.size.y;
            } else {
                // Pipes, and the separator row's line start.
                row.pos = Pos2::new(0.0, grid_top);
                collapse(row);
            }
        }
        width = width.max(layout.shown());
        shift = bottom + MARGIN - source_bottom;
    }
    galley.rect.max.y += shift;
    galley.rect.max.x = galley.rect.min.x + width;
}

/// The width of a row's text without its trailing spaces.
fn ink_width(row: &egui::epaint::text::PlacedRow) -> f32 {
    row.row
        .glyphs
        .iter()
        .rev()
        .find(|glyph| !glyph.chr.is_whitespace())
        .map_or(0.0, |glyph| glyph.pos.x + glyph.advance_width)
}

/// Makes a row of pipes take no room and paint nothing, selected or not.
fn collapse(row: &mut egui::epaint::text::PlacedRow) {
    let row = Arc::make_mut(&mut row.row);
    row.size = egui::Vec2::ZERO;
    for glyph in &mut row.glyphs {
        glyph.pos.x = 0.0;
        glyph.advance_width = 0.0;
    }
    for vertex in &mut row.visuals.mesh.vertices {
        vertex.pos = Pos2::ZERO;
    }
    row.visuals.mesh_bounds = Rect::NOTHING;
}

/// A table's place in a laid-out body, in galley coordinates.
struct Frame {
    table: usize,
    /// The grid's outline: top and bottom of the panel, x from the body's
    /// start to the table's shown width.
    rect: Rect,
    /// The top of each grid row after the first, where a rule runs.
    rules: Vec<f32>,
    /// How far the table reaches past `rect` when scrolled to its end.
    overflow: f32,
}

fn frames(laid: &Text) -> Vec<Frame> {
    let mut frames: Vec<Frame> = Vec::new();
    for (row, kind) in laid.galley.rows.iter().zip(laid.row_kinds()) {
        let RowKind::Table(table, role, ANCHOR) = *kind else {
            continue;
        };
        if role == SEPARATOR {
            continue;
        }
        let Some(layout) = laid.tables().get(table) else {
            continue;
        };
        let top = row.pos.y;
        let bottom = row.pos.y + row.row.size.y;
        match frames.last_mut() {
            Some(frame) if frame.table == table => {
                frame.rules.push(top);
                frame.rect.max.y = bottom + OUTER;
            }
            _ => frames.push(Frame {
                table,
                rect: Rect::from_min_max(
                    Pos2::new(0.0, top - OUTER),
                    Pos2::new(layout.shown(), bottom + OUTER),
                ),
                rules: Vec::new(),
                overflow: layout.natural() - layout.shown(),
            }),
        }
    }
    for frame in &mut frames {
        if frame.overflow > 0.5 {
            frame.rect.max.y += BAR_SPACE;
        }
    }
    frames
}

impl Text {
    /// How many lines the body shows: a table counts one per grid row, not
    /// one per galley row of its cells and hidden pipes.
    pub fn line_count(&self) -> usize {
        self.row_kinds()
            .iter()
            .filter(|kind| match kind {
                RowKind::Table(_, role, piece) => *piece == ANCHOR && *role != SEPARATOR,
                _ => true,
            })
            .count()
    }

    /// The height of the body's first `lines` lines, counted like
    /// [`Text::line_count`]: a cut never falls inside a table row.
    pub fn lines_height(&self, lines: usize) -> f32 {
        let mut seen = 0;
        let mut bottom = 0.0f32;
        for (row, kind) in self.galley.rows.iter().zip(self.row_kinds()) {
            match kind {
                RowKind::Table(_, role, piece) if *piece != ANCHOR || *role == SEPARATOR => {
                    continue;
                }
                _ => bottom = bottom.max(row.pos.y + row.row.size.y),
            }
            seen += 1;
            if seen >= lines {
                break;
            }
        }
        bottom
    }

    /// The width of the last line, for placing the time beside it. A body
    /// that ends in a table reports its full width: the time goes below.
    pub fn last_line_width(&self) -> f32 {
        match self.row_kinds().last() {
            Some(RowKind::Table(..)) => f32::INFINITY,
            _ => self.galley.rows.last().map_or(0.0, |row| row.row.size.x),
        }
    }

    /// The character under `pos` (galley coordinates) for links: the cell
    /// text under the pointer in a table, as egui would find it elsewhere.
    pub fn char_at_pos(&self, pos: egui::Vec2) -> Option<usize> {
        if self.tables().is_empty() {
            return Some(self.galley.cursor_from_pos(pos).index.0);
        }
        let frames = frames(self);
        let mut shown_x = vec![None; self.tables().len()];
        for frame in &frames {
            if let Some(slot) = shown_x.get_mut(frame.table) {
                *slot = Some(frame.rect.x_range());
            }
        }
        let mut index = 0;
        for (row, kind) in self.galley.rows.iter().zip(self.row_kinds()) {
            let count = row.char_count_including_newline().0;
            if let RowKind::Table(table, _, piece) = *kind {
                let shown = shown_x
                    .get(table)
                    .copied()
                    .flatten()
                    .is_some_and(|range| range.contains(pos.x));
                if piece != ANCHOR && piece != PIPES && shown && row.rect().contains(pos.to_pos2())
                {
                    return Some(index + row.row.char_at(pos.x - row.pos.x).0);
                }
            } else if row.rect().contains(pos.to_pos2()) {
                return Some(index + row.row.char_at(pos.x - row.pos.x).0);
            }
            index += count;
        }
        let in_table = frames
            .iter()
            .any(|frame| frame.rect.contains(pos.to_pos2()));
        (!in_table).then(|| self.galley.cursor_from_pos(pos).index.0)
    }

    /// The body with each table scrolled sideways by its `offsets` entry.
    pub fn scrolled(self: &Arc<Self>, offsets: &[f32]) -> Arc<Self> {
        if offsets.iter().all(|offset| *offset == 0.0) {
            return self.clone();
        }
        let mut galley = (*self.galley).clone();
        for (row, kind) in galley.rows.iter_mut().zip(self.row_kinds()) {
            if let RowKind::Table(table, _, piece) = *kind
                && piece != ANCHOR
            {
                row.pos.x -= offsets.get(table).copied().unwrap_or(0.0);
            }
        }
        galley.mesh_bounds = galley.rows.iter().fold(Rect::NOTHING, |bounds, row| {
            bounds.union(row.row.visuals.mesh_bounds.translate(row.pos.to_vec2()))
        });
        Arc::new(Text {
            galley: Arc::new(galley),
            links: self.links.clone(),
            big: self.big,
            shared: self.shared.clone(),
        })
    }

    /// Whether a table in the body is wider than the body and scrolls.
    pub fn has_scrolling_table(&self) -> bool {
        self.tables().iter().any(Layout::scrolls)
    }
}

/// Reads and updates how far each table of `laid` is scrolled: a sideways
/// wheel or trackpad swipe over the table (Shift and the wheel with a
/// mouse), or a drag on its position bar. `origin` is where the body is
/// painted. Returns one offset per table. A body that is not `visible`
/// keeps its offsets and takes no input.
pub fn scroll(ui: &egui::Ui, id: egui::Id, origin: Pos2, laid: &Text, visible: bool) -> Vec<f32> {
    let mut offsets = vec![0.0; laid.tables().len()];
    if !laid.has_scrolling_table() {
        return offsets;
    }
    for frame in frames(laid) {
        if frame.overflow <= 0.5 {
            continue;
        }
        let key = id.with(("table-scroll", frame.table));
        let mut offset: f32 = ui.ctx().data(|data| data.get_temp(key)).unwrap_or(0.0);
        if !visible {
            if let Some(slot) = offsets.get_mut(frame.table) {
                *slot = offset.clamp(0.0, frame.overflow);
            }
            continue;
        }
        let rect = frame.rect.translate(origin.to_vec2());
        if ui.rect_contains_pointer(rect) {
            let delta = ui.input(|input| input.smooth_scroll_delta.x);
            if delta != 0.0 {
                offset -= delta;
                ui.ctx()
                    .input_mut(|input| input.smooth_scroll_delta.x = 0.0);
            }
        }
        let track = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - BAR_SPACE), rect.max);
        let bar = ui
            .interact(track, key.with("bar"), egui::Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if bar.dragged() {
            offset += bar.drag_delta().x * (frame.overflow + rect.width()) / rect.width();
        }
        offset = offset.clamp(0.0, frame.overflow);
        ui.ctx().data_mut(|data| data.insert_temp(key, offset));
        if let Some(slot) = offsets.get_mut(frame.table) {
            *slot = offset;
        }
    }
    offsets
}

/// Colours for [`paint`].
pub struct Colors {
    /// The panel, as behind code blocks.
    pub fill: Color32,
    /// The thin rules between rows.
    pub rule: Color32,
    /// The scroll position bar.
    pub bar: Color32,
}

/// Paints each table's panel, the rules between its rows and, when it
/// scrolls, its position bar. The cells are body text, painted with it.
/// `clip_height` limits painting to the shown part of a collapsed body.
pub fn paint(
    painter: &egui::Painter,
    origin: Pos2,
    laid: &Text,
    offsets: &[f32],
    clip_height: Option<f32>,
    colors: &Colors,
) {
    let hairline = 1.0 / painter.pixels_per_point();
    for frame in frames(laid) {
        let mut clip = painter
            .clip_rect()
            .intersect(frame.rect.translate(origin.to_vec2()));
        if let Some(height) = clip_height {
            clip.max.y = clip.max.y.min(origin.y + height);
        }
        if !clip.is_positive() {
            continue;
        }
        let painter = painter.with_clip_rect(clip);
        let rect = frame.rect.translate(origin.to_vec2());
        painter.rect_filled(rect, theme::RADIUS_SMALL as f32, colors.fill);
        for rule in &frame.rules {
            painter.hline(
                rect.x_range(),
                origin.y + rule,
                Stroke::new(hairline, colors.rule),
            );
        }
        if frame.overflow > 0.5 {
            let offset = offsets.get(frame.table).copied().unwrap_or(0.0);
            let track = rect.shrink2(egui::vec2(PANEL_INSET, 0.0));
            let thumb = (track.width() * rect.width() / (rect.width() + frame.overflow)).max(24.0);
            let x = track.left() + (track.width() - thumb) * offset / frame.overflow;
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(x, rect.bottom() - BAR_SPACE / 2.0 - 1.5),
                    egui::vec2(thumb, 3.0),
                ),
                1.5,
                colors.bar,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(usize, usize, usize)> {
        let lines: Vec<&str> = text.split('\n').collect();
        detect(&lines)
            .iter()
            .map(|spec| (spec.first, spec.lines.len(), spec.rows[0].len()))
            .collect()
    }

    #[test]
    fn the_guard_needs_a_separator_or_three_by_three() {
        assert_eq!(found("a | b\n---|---\nc | d"), vec![(0, 3, 2)]);
        assert_eq!(found("a | b | c\nd | e | f\ng | h | i"), vec![(0, 3, 3)]);
        assert!(found("a | b | c\nd | e | f").is_empty());
        assert!(found("a | b\nc | d\ne | f").is_empty());
        assert!(found("a | b\n---|---").is_empty());
    }

    #[test]
    fn edge_pipes_and_empty_cells_count_like_markdown() {
        assert_eq!(found("| a | b |\n|---|---|\n| | d |"), vec![(0, 3, 2)]);
        assert_eq!(
            found("| a | b | c |\n| d | e | f |\n| g | h | i |"),
            vec![(0, 3, 3)]
        );
    }

    #[test]
    fn escapes_code_and_lone_backticks_decide_which_pipes_separate() {
        let cells_of = |line: &str| cells(line).unwrap_or_default();
        assert_eq!(cells_of("a \\| b | c"), ["a \\| b", "c"]);
        assert_eq!(cells_of("`a | b` | c"), ["`a | b`", "c"]);
        assert_eq!(cells_of("``a ` | b`` | c"), ["``a ` | b``", "c"]);
        assert_eq!(cells_of("it`s | here"), ["it`s", "here"]);
        assert_eq!(cells_of("a \\`b | c"), ["a \\`b", "c"]);
        assert_eq!(cells_of("a \\\\| b"), ["a \\\\", "b"]);
    }

    #[test]
    fn short_rows_pad_and_long_rows_end_the_table() {
        let lines = [
            "| a | b | c |",
            "|---|---|---|",
            "| d |",
            "e | f |",
            "g | h | i | j",
        ];
        let specs = detect(&lines);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].lines.len(), 4, "the four-cell row is not in it");
        assert_eq!(specs[0].rows[1], ["d", "", ""]);
        assert_eq!(specs[0].rows[2], ["e", "f", ""]);
        // Without a separator, a lone cell is no row.
        assert!(found("a | b | c\nd | e | f\ng").is_empty());
    }

    #[test]
    fn a_shell_pipeline_is_no_row_without_a_separator() {
        assert!(
            found("ps aux | grep x | head\nls | sort | uniq\ndu . | sort -h | tail").is_empty()
        );
        assert!(found("$ cat a | b | c\nd | e | f\ng | h | i").is_empty());
        // A Markdown table may hold one.
        assert_eq!(
            found("Task | Command | Then\n---|---|---\nlist | ps aux | grep x"),
            vec![(0, 3, 3)]
        );
    }

    #[test]
    fn a_long_run_is_scanned_once_and_stays_prose() {
        let run = vec!["a | b | c"; 5000].join("\n");
        assert!(found(&run).is_empty());
        // A separator row right after the run makes its last line a header.
        let run = format!("{run}\n---|---|---\nd | e | f");
        assert_eq!(found(&run), vec![(4999, 3, 3)]);
    }

    #[test]
    fn pieces_spell_the_line() {
        for line in ["| a | *b* |", "a | b |", "  a |  b  ", "| `x | y` | z |"] {
            let spelled: String = line_spans(line, 0, 1, &[])
                .into_iter()
                .map(|span| span.text)
                .collect();
            assert_eq!(spelled, line.replace(['*', '`'], ""), "{line:?}");
        }
    }

    #[test]
    fn a_table_that_fits_keeps_its_widths_and_one_that_cannot_scrolls() {
        assert_eq!(
            fit(&[50.0, 60.0], &[50.0, 60.0], 200.0, 80.0),
            vec![50.0, 60.0]
        );
        let shrunk = fit(&[50.0, 300.0], &[50.0, 80.0], 200.0, 80.0);
        assert!(shrunk.iter().sum::<f32>() <= 200.0, "{shrunk:?}");
        assert_eq!(shrunk[0], 50.0);
        let scrolled = fit(&[120.0, 120.0, 120.0], &[100.0, 100.0, 100.0], 200.0, 80.0);
        assert_eq!(scrolled, vec![100.0, 100.0, 100.0]);
    }
}
