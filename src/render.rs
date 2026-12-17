use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, Ui};

use crate::colors::{self, BACKGROUND, CURSOR};
use crate::terminal::TerminalBackend;

#[derive(Clone)]
struct StyledCell {
    text: char,
    extra: Option<Box<[char]>>,
    foreground: Color32,
    background: Color32,
    flags: Flags,
    wide_spacer: bool,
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

pub struct TerminalView {
    pub columns: usize,
    pub rows: usize,
    pub cell_width: f32,
    pub row_height: f32,
    pub font_size: f32,
    pub origin: Pos2,
}

/// Draw the terminal grid into the current UI area.
pub fn draw_terminal(
    ui: &mut Ui,
    backend: &TerminalBackend,
    view: &TerminalView,
    scheme: colors::Scheme,
) {
    let bg = scheme.palette().0;
    let TerminalView {
        columns,
        rows,
        cell_width,
        row_height,
        font_size,
        origin,
    } = *view;
    let font_id = FontId::monospace(font_size);
    let painter = ui.painter().with_clip_rect(ui.max_rect());

    let (grid, cursor) = backend.with_term(|term| {
        let content = term.renderable_content();
        let mut grid = vec![Vec::<StyledCell>::new(); rows];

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
                background = Color32::from_rgb(63, 88, 130);
                foreground = Color32::WHITE;
            }
            if cell.flags.contains(Flags::HIDDEN) {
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
            });
        }

        let cursor = alacritty_terminal::term::point_to_viewport(
            content.display_offset,
            content.cursor.point,
        )
        .filter(|point| {
            point.line < rows
                && content
                    .mode
                    .contains(alacritty_terminal::term::TermMode::SHOW_CURSOR)
        })
        .map(|point| (point, content.cursor.shape));
        (grid, cursor)
    });

    let terminal_rect = Rect::from_min_size(
        origin,
        vec2(columns as f32 * cell_width, rows as f32 * row_height),
    );
    painter.rect_filled(terminal_rect, 0.0, bg);

    // Draw cell backgrounds first so text is never covered by a later cell.
    for (row_index, row) in grid.iter().enumerate() {
        for (column_index, cell) in row.iter().enumerate() {
            if cell.background == bg {
                continue;
            }

            let rect = cell_rect(origin, row_index, column_index, cell_width, row_height);
            painter.rect_filled(rect, 0.0, cell.background);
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
                    &painter,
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
                    &painter,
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
            &painter,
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
                painter.line_segment(
                    [pos2(rect.left(), y), pos2(rect.right(), y)],
                    Stroke::new(1.0, cell.foreground),
                );
            }
        }
    }

    if let Some((point, shape)) = cursor {
        draw_cursor(
            &painter,
            origin,
            shape,
            point.line,
            point.column.0,
            cell_width,
            row_height,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_run(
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
    painter.text(
        position,
        Align2::LEFT_CENTER,
        text,
        font_id.clone(),
        foreground,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_underline(
    painter: &Painter,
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
            painter.line_segment([pos2(x_start, y), pos2(x_end, y)], Stroke::new(1.0, CURSOR));
            painter.line_segment(
                [pos2(x_start, y + 2.0), pos2(x_end, y + 2.0)],
                Stroke::new(1.0, CURSOR),
            );
        }
        UnderlineKind::Curled => {
            painter.line_segment([pos2(x_start, y), pos2(x_end, y)], Stroke::new(1.0, CURSOR));
        }
        UnderlineKind::Dotted => {
            let mut x = x_start;
            while x < x_end {
                painter.line_segment(
                    [pos2(x, y), pos2((x + 1.0).min(x_end), y)],
                    Stroke::new(1.0, CURSOR),
                );
                x += 3.0;
            }
        }
        UnderlineKind::Dashed => {
            let mut x = x_start;
            while x < x_end {
                painter.line_segment(
                    [pos2(x, y), pos2((x + 4.0).min(x_end), y)],
                    Stroke::new(1.0, CURSOR),
                );
                x += 6.0;
            }
        }
        UnderlineKind::Solid => {
            painter.line_segment([pos2(x_start, y), pos2(x_end, y)], Stroke::new(1.0, CURSOR));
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
    painter: &Painter,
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
            painter.rect_filled(rect, 0.0, cursor_fill);
        }
        CursorShape::HollowBlock => {
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(1.5, CURSOR),
                egui::StrokeKind::Inside,
            );
        }
        CursorShape::Beam => {
            let beam = Rect::from_min_size(rect.min, vec2(2.0, rect.height()));
            painter.rect_filled(beam, 0.0, cursor_fill);
        }
        CursorShape::Underline => {
            let underline = Rect::from_min_size(
                pos2(rect.left(), rect.bottom() - 2.0),
                vec2(rect.width(), 2.0),
            );
            painter.rect_filled(underline, 0.0, cursor_fill);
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
