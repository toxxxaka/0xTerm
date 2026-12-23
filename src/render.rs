use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Ui};

use crate::colors::{self, BACKGROUND, CURSOR};
use crate::terminal::TerminalBackend;

pub fn terminal_font(ctx: &egui::Context, size: f32) -> FontId {
    let family = ctx
        .data(|d| d.get_temp::<egui::FontFamily>(egui::Id::unique("terminal-family")))
        .unwrap_or(egui::FontFamily::Monospace);
    FontId::new(size, family)
}
#[derive(Clone)]
struct StyledCell {
    text: char,
    extra: Option<Box<[char]>>,
    foreground: Color32,
    background: Color32,
    flags: Flags,
    wide_spacer: bool,
    /// True only for cells using the terminal's default foreground and not
    /// covered by search/selection/inverse. Semantic hints may tint these,
    /// never explicit ANSI/truecolor output.
    semantic_default: bool,
}

impl Default for StyledCell {
    fn default() -> Self {
        Self {
            text: ' ',
            extra: None,
            foreground: colors::FOREGROUND,
            background: BACKGROUND,
            flags: Flags::empty(),
            wide_spacer: false,
            semantic_default: false,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum UnderlineKind {
    Solid,
    Double,
    Curled,
    Dotted,
    Dashed,
}

#[derive(Clone, PartialEq)]
struct FrameKey {
    content_revision: u64,
    view_revision: u64,
    columns: usize,
    rows: usize,
    cell_width: u32,
    row_height: u32,
    font_size: u32,
    origin: (u32, u32),
    scheme: colors::Scheme,
    pixels_per_point: u32,
    family: egui::FontFamily,
    search_open: bool,
    semantic_hints: bool,
}

/// Retained rendering buffers for one terminal view.
///
/// The styled-cell rows and the emitted egui shapes are reused across frames.
/// When only the chrome (mouse hover, focus, dialogs) changes, the cached
/// frame is replayed without locking the terminal or re-laying out text.
#[derive(Default)]
pub struct RenderCache {
    rows: Vec<Vec<StyledCell>>,
    shapes: Vec<Shape>,
    key: Option<FrameKey>,
}

impl RenderCache {
    pub fn new() -> Self {
        Self::default()
    }
}

pub struct TerminalView {
    pub columns: usize,
    pub rows: usize,
    pub cell_width: f32,
    pub row_height: f32,
    pub font_size: f32,
    pub origin: Pos2,
}

/// Classification used by the optional semantic hints. It only tints tokens
/// rendered with the terminal's default foreground; explicit ANSI/truecolor
/// cells are never touched and no terminal bytes are modified.
fn classify_semantic(token: &str) -> Option<Color32> {
    let t = token.trim_matches(|c: char| {
        matches!(
            c,
            '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '\'' | '"'
        )
    });
    if t.len() < 2 {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("ssh://")
    {
        return Some(Color32::from_rgb(120, 185, 245));
    }
    // IPv4 address with optional :port
    let host = t.split(':').next().unwrap_or(t);
    let octets: Vec<&str> = host.split('.').collect();
    if octets.len() == 4
        && octets.iter().all(|o| {
            !o.is_empty()
                && o.len() <= 3
                && o.chars().all(|c| c.is_ascii_digit())
                && o.parse::<u16>().is_ok_and(|v| v <= 255)
        })
        && (t.len() == host.len()
            || t[host.len()..]
                .strip_prefix(':')
                .is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())))
    {
        return Some(Color32::from_rgb(120, 205, 225));
    }
    let looks_windows_path =
        t.len() >= 3 && t.as_bytes()[1] == b':' && matches!(t.as_bytes()[2], b'\\' | b'/');
    if t.starts_with('/') || t.starts_with("~/") || looks_windows_path {
        return Some(Color32::from_rgb(110, 196, 180));
    }
    None
}

fn apply_semantic_hints(grid: &mut [Vec<StyledCell>]) {
    for row in grid.iter_mut() {
        let mut col = 0usize;
        while col < row.len() {
            if !row[col].semantic_default || row[col].wide_spacer || row[col].text.is_whitespace() {
                col += 1;
                continue;
            }
            let start = col;
            let mut token = String::new();
            while col < row.len()
                && row[col].semantic_default
                && !row[col].wide_spacer
                && !row[col].text.is_whitespace()
            {
                token.push(row[col].text);
                col += 1;
            }
            if let Some(color) = classify_semantic(&token) {
                for cell in &mut row[start..col] {
                    cell.foreground = color;
                }
            }
        }
    }
}

/// Draw the terminal grid, reusing buffers and a retained frame when the
/// terminal content, geometry and palette have not changed.
pub fn draw_terminal_cached(
    ui: &mut Ui,
    backend: &TerminalBackend,
    view: &TerminalView,
    scheme: colors::Scheme,
    cache: &mut RenderCache,
) {
    let TerminalView {
        columns,
        rows,
        cell_width,
        row_height,
        font_size,
        origin,
    } = *view;
    let painter = ui.painter().with_clip_rect(ui.max_rect());
    let pixels_per_point = ui.ctx().pixels_per_point();
    let font_id = terminal_font(ui.ctx(), font_size);
    let semantic_hints = ui.ctx().data(|d| {
        d.get_temp::<bool>(egui::Id::unique("semantic-hints"))
            .unwrap_or(false)
    });
    let key = FrameKey {
        family: font_id.family.clone(),
        content_revision: backend.revision.load(std::sync::atomic::Ordering::Acquire),
        view_revision: backend.view_revision(),
        columns,
        rows,
        cell_width: cell_width.to_bits(),
        row_height: row_height.to_bits(),
        font_size: font_size.to_bits(),
        origin: (origin.x.to_bits(), origin.y.to_bits()),
        scheme,
        pixels_per_point: pixels_per_point.to_bits(),
        search_open: backend.search.open,
        semantic_hints,
    };
    if cache.key.as_ref() == Some(&key) {
        painter.extend(cache.shapes.iter().cloned());
        return;
    }

    let mut grid = std::mem::take(&mut cache.rows);
    let mut shapes = std::mem::take(&mut cache.shapes);
    shapes.clear();
    if grid.len() < rows {
        grid.resize_with(rows, Vec::new);
    }
    for row in &mut grid {
        row.clear();
    }

    let bg = scheme.palette().0;

    let cursor = backend.with_term(|term| {
        let content = term.renderable_content();

        for indexed in content.display_iter {
            let row = indexed.point.line.0 + content.display_offset as i32;
            let column = indexed.point.column.0;

            if row < 0 || row as usize >= rows || column >= columns {
                continue;
            }

            let cell = indexed.cell;
            // Empty trailing cells need no geometry or font layout. Keep
            // spaces with background, decorations, selection or search hits.
            if cell.c == ' '
                && cell.flags.is_empty()
                && cell.bg == Color::Named(NamedColor::Background)
                && content.colors[NamedColor::Background].is_none()
                && cell.zerowidth().is_none()
                && content.selection.is_none()
                && !backend.search.open
            {
                continue;
            }
            let default_fg = matches!(
                cell.fg,
                Color::Named(NamedColor::Foreground) | Color::Named(NamedColor::BrightForeground)
            );
            let mut semantic_default = default_fg && !cell.flags.contains(Flags::INVERSE);
            let mut foreground = scheme.resolve(cell.fg, content.colors);
            let mut background = scheme.resolve(cell.bg, content.colors);

            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut foreground, &mut background);
            }

            if cell.flags.contains(Flags::BOLD) && cell.fg == Color::Named(NamedColor::Foreground) {
                foreground =
                    scheme.resolve(Color::Named(NamedColor::BrightForeground), content.colors);
            }

            if cell.flags.contains(Flags::DIM) {
                foreground = colors::blend_towards(foreground, background, 0.35);
            }

            if let Some(active) = backend.search.hit(indexed.point) {
                semantic_default = false;
                background = if active {
                    colors::CURSOR
                } else {
                    Color32::from_rgb(79, 106, 154)
                };
                foreground = if active {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                };
            }
            if content
                .selection
                .is_some_and(|range| range.contains(indexed.point))
            {
                semantic_default = false;
                background = Color32::from_rgb(63, 88, 130);
                foreground = Color32::WHITE;
            }
            if cell.flags.contains(Flags::HIDDEN) {
                semantic_default = false;
                foreground = background;
            }

            let line = &mut grid[row as usize];
            if line.is_empty() {
                line.reserve_exact(columns);
            }
            if line.len() < column {
                line.resize_with(column, || StyledCell {
                    background: bg,
                    ..Default::default()
                });
            }
            line.push(StyledCell {
                text: cell.c,
                extra: cell.zerowidth().map(Into::into),
                foreground,
                background,
                flags: cell.flags,
                wide_spacer: cell.flags.contains(Flags::WIDE_CHAR_SPACER),
                semantic_default,
            });
        }

        alacritty_terminal::term::point_to_viewport(content.display_offset, content.cursor.point)
            .filter(|point| {
                point.line < rows
                    && content
                        .mode
                        .contains(alacritty_terminal::term::TermMode::SHOW_CURSOR)
            })
            .map(|point| (point, content.cursor.shape))
    });

    if semantic_hints {
        apply_semantic_hints(&mut grid);
    }

    let terminal_rect = Rect::from_min_size(
        origin,
        vec2(columns as f32 * cell_width, rows as f32 * row_height),
    );
    shapes.push(Shape::rect_filled(terminal_rect, 0.0, bg));

    // Draw cell backgrounds first so text is never covered by a later cell.
    for (row_index, row) in grid.iter().enumerate() {
        for (column_index, cell) in row.iter().enumerate() {
            if cell.background == bg {
                continue;
            }

            let rect = cell_rect(origin, row_index, column_index, cell_width, row_height);
            shapes.push(Shape::rect_filled(rect, 0.0, cell.background));
        }
    }

    // Draw text in runs with the same foreground and underline style.
    let mut run = String::with_capacity(columns);
    for (row_index, row) in grid.iter().enumerate() {
        if row.is_empty() {
            continue;
        }
        run.clear();
        let mut run_start = 0;
        let mut run_foreground = row.first().map(|cell| cell.foreground).unwrap_or_default();
        let mut run_underline = row.first().and_then(|cell| underline_kind(cell.flags));

        for (column_index, cell) in row.iter().enumerate() {
            if cell.wide_spacer {
                draw_run(
                    &mut shapes,
                    &painter,
                    origin,
                    &run,
                    run_start,
                    row_index,
                    cell_width,
                    row_height,
                    &font_id,
                    run_foreground,
                );
                draw_underline(
                    &mut shapes,
                    origin,
                    run_underline,
                    run_start,
                    column_index,
                    row_index,
                    cell_width,
                    row_height,
                );
                run.clear();
                run_foreground = cell.foreground;
                run_underline = underline_kind(cell.flags);
                run_start = column_index + 1;
                continue;
            }

            let foreground = cell.foreground;
            let underline = underline_kind(cell.flags);
            if foreground != run_foreground || underline != run_underline {
                draw_run(
                    &mut shapes,
                    &painter,
                    origin,
                    &run,
                    run_start,
                    row_index,
                    cell_width,
                    row_height,
                    &font_id,
                    run_foreground,
                );
                draw_underline(
                    &mut shapes,
                    origin,
                    run_underline,
                    run_start,
                    column_index,
                    row_index,
                    cell_width,
                    row_height,
                );
                run.clear();
                run_start = column_index;
                run_foreground = foreground;
                run_underline = underline;
            }

            run.push(cell.text);
            if let Some(extra) = &cell.extra {
                run.extend(extra.iter());
            }
        }

        draw_run(
            &mut shapes,
            &painter,
            origin,
            &run,
            run_start,
            row_index,
            cell_width,
            row_height,
            &font_id,
            run_foreground,
        );
        draw_underline(
            &mut shapes,
            origin,
            run_underline,
            run_start,
            row.len(),
            row_index,
            cell_width,
            row_height,
        );
    }

    // Draw decorations that are not part of the text color.
    for (row_index, row) in grid.iter().enumerate() {
        for (column_index, cell) in row.iter().enumerate() {
            if cell.flags.contains(Flags::STRIKEOUT) {
                let rect = cell_rect(origin, row_index, column_index, cell_width, row_height);
                let y = rect.center().y;
                shapes.push(Shape::line_segment(
                    [pos2(rect.left(), y), pos2(rect.right(), y)],
                    Stroke::new(1.0, cell.foreground),
                ));
            }
        }
    }

    if let Some((point, shape)) = cursor {
        draw_cursor(
            &mut shapes,
            origin,
            shape,
            point.line,
            point.column.0,
            cell_width,
            row_height,
        );
    }

    cache.rows = grid;
    cache.shapes = shapes;
    cache.key = Some(key);
    painter.extend(cache.shapes.iter().cloned());
}

#[allow(clippy::too_many_arguments)]
fn draw_run(
    shapes: &mut Vec<Shape>,
    painter: &Painter,
    origin: Pos2,
    text: &str,
    column: usize,
    row: usize,
    cell_width: f32,
    row_height: f32,
    font_id: &FontId,
    foreground: Color32,
) {
    if text.is_empty() {
        return;
    }

    let position = pos2(
        origin.x + column as f32 * cell_width,
        origin.y + row as f32 * row_height + row_height * 0.5,
    );
    let galley = painter
        .fonts_mut(|fonts| fonts.layout_no_wrap(text.to_string(), font_id.clone(), foreground));
    let rect = Align2::LEFT_CENTER.anchor_size(position, galley.size());
    shapes.push(Shape::galley(rect.min, galley, foreground));
}

#[allow(clippy::too_many_arguments)]
fn draw_underline(
    shapes: &mut Vec<Shape>,
    origin: Pos2,
    kind: Option<UnderlineKind>,
    start_column: usize,
    end_column: usize,
    row: usize,
    cell_width: f32,
    row_height: f32,
) {
    let Some(kind) = kind else {
        return;
    };

    let x_start = origin.x + start_column as f32 * cell_width;
    let x_end = origin.x + end_column as f32 * cell_width;
    let y = origin.y + row as f32 * row_height + row_height - 2.0;

    match kind {
        UnderlineKind::Double => {
            shapes.push(Shape::line_segment(
                [pos2(x_start, y), pos2(x_end, y)],
                Stroke::new(1.0, CURSOR),
            ));
            shapes.push(Shape::line_segment(
                [pos2(x_start, y + 2.0), pos2(x_end, y + 2.0)],
                Stroke::new(1.0, CURSOR),
            ));
        }
        UnderlineKind::Curled => {
            shapes.push(Shape::line_segment(
                [pos2(x_start, y), pos2(x_end, y)],
                Stroke::new(1.0, CURSOR),
            ));
        }
        UnderlineKind::Dotted => {
            let mut x = x_start;
            while x < x_end {
                shapes.push(Shape::line_segment(
                    [pos2(x, y), pos2((x + 1.0).min(x_end), y)],
                    Stroke::new(1.0, CURSOR),
                ));
                x += 3.0;
            }
        }
        UnderlineKind::Dashed => {
            let mut x = x_start;
            while x < x_end {
                shapes.push(Shape::line_segment(
                    [pos2(x, y), pos2((x + 4.0).min(x_end), y)],
                    Stroke::new(1.0, CURSOR),
                ));
                x += 6.0;
            }
        }
        UnderlineKind::Solid => {
            shapes.push(Shape::line_segment(
                [pos2(x_start, y), pos2(x_end, y)],
                Stroke::new(1.0, CURSOR),
            ));
        }
    }
}

fn underline_kind(flags: Flags) -> Option<UnderlineKind> {
    if flags.contains(Flags::DOUBLE_UNDERLINE) {
        Some(UnderlineKind::Double)
    } else if flags.contains(Flags::UNDERCURL) {
        Some(UnderlineKind::Curled)
    } else if flags.contains(Flags::DOTTED_UNDERLINE) {
        Some(UnderlineKind::Dotted)
    } else if flags.contains(Flags::DASHED_UNDERLINE) {
        Some(UnderlineKind::Dashed)
    } else if flags.contains(Flags::UNDERLINE) {
        Some(UnderlineKind::Solid)
    } else {
        None
    }
}

fn draw_cursor(
    shapes: &mut Vec<Shape>,
    origin: Pos2,
    shape: CursorShape,
    row: usize,
    column: usize,
    cell_width: f32,
    row_height: f32,
) {
    if shape == CursorShape::Hidden {
        return;
    }

    let rect = cell_rect(origin, row, column, cell_width, row_height);
    let cursor_fill = Color32::from_rgba_unmultiplied(CURSOR.r(), CURSOR.g(), CURSOR.b(), 190);

    match shape {
        CursorShape::Block => {
            shapes.push(Shape::rect_filled(rect, 0.0, cursor_fill));
        }
        CursorShape::HollowBlock => {
            shapes.push(Shape::rect_stroke(
                rect,
                0.0,
                Stroke::new(1.5, CURSOR),
                egui::StrokeKind::Inside,
            ));
        }
        CursorShape::Beam => {
            let beam = Rect::from_min_size(rect.min, vec2(2.0, rect.height()));
            shapes.push(Shape::rect_filled(beam, 0.0, cursor_fill));
        }
        CursorShape::Underline => {
            let underline = Rect::from_min_size(
                pos2(rect.left(), rect.bottom() - 2.0),
                vec2(rect.width(), 2.0),
            );
            shapes.push(Shape::rect_filled(underline, 0.0, cursor_fill));
        }
        CursorShape::Hidden => {}
    }
}

fn cell_rect(origin: Pos2, row: usize, column: usize, cell_width: f32, row_height: f32) -> Rect {
    Rect::from_min_size(
        pos2(
            origin.x + column as f32 * cell_width,
            origin.y + row as f32 * row_height,
        ),
        vec2(cell_width, row_height),
    )
}

#[cfg(test)]
mod semantic_tests {
    use super::*;

    fn cell(ch: char, semantic_default: bool) -> StyledCell {
        StyledCell {
            text: ch,
            semantic_default,
            foreground: Color32::WHITE,
            ..Default::default()
        }
    }

    #[test]
    fn semantic_patterns_are_classified_without_touching_plain_text() {
        assert!(classify_semantic("192.168.1.20").is_some());
        assert!(classify_semantic("192.168.1.20:22").is_some());
        assert!(classify_semantic("https://example.test/path").is_some());
        assert!(classify_semantic("/var/log/syslog").is_some());
        assert!(classify_semantic("~/projects").is_some());
        assert!(classify_semantic(r"C:\Users\dev").is_some());
        assert!(classify_semantic("999.1.1.1").is_none());
        assert!(classify_semantic("cargo").is_none());
        assert!(classify_semantic("file.txt").is_none());
    }

    #[test]
    fn semantic_hints_only_tint_default_foreground_cells() {
        let row: Vec<StyledCell> = "/tmp/log 10.0.0.1".chars().map(|c| cell(c, true)).collect();
        let mut grid = vec![row];
        apply_semantic_hints(&mut grid);
        let path_color = grid[0][0].foreground;
        let ip_index = grid[0].iter().position(|c| c.text == '1').unwrap();
        assert_ne!(grid[0][0].foreground, Color32::WHITE);
        assert_ne!(grid[0][ip_index].foreground, Color32::WHITE);
        // Explicit-colour cells keep their original foreground.
        let explicit: Vec<StyledCell> = "/tmp/log".chars().map(|c| cell(c, false)).collect();
        let mut grid = vec![explicit];
        apply_semantic_hints(&mut grid);
        assert!(grid[0].iter().all(|c| c.foreground == Color32::WHITE));
        let _ = path_color;
    }
}
