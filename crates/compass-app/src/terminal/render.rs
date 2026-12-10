//! Paints the visible part of a `Term`: cell backgrounds, text runs, selection and cursor.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::index::{Column, Line, Point as GridPoint};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use gpui_kit::{
    App, BorderStyle, Bounds, Font, FontStyle, FontWeight, Hsla, Pixels, Point, SharedString, Size,
    TextAlign, TextRun, UnderlineStyle, Window, fill, outline, point, px, size,
};

use super::{HighContrast, theme};

/// Where the grid sits on screen, kept from the last paint for mouse hit tests.
#[derive(Clone, Copy, Debug)]
pub(super) struct Layout {
    pub(super) origin: Point<Pixels>,
    pub(super) cell: Size<Pixels>,
    pub(super) columns: usize,
    pub(super) rows: usize,
    /// The grid column drawn at the left edge, past 0 once scrolled sideways.
    pub(super) first_column: usize,
}

impl Layout {
    /// The cell under `position`, in grid coordinates with the scrollback offset applied.
    pub(super) fn cell_at(&self, position: Point<Pixels>, display_offset: usize) -> GridPoint {
        let column = whole((position.x - self.origin.x) / self.cell.width).min(self.columns - 1);
        let row = whole((position.y - self.origin.y) / self.cell.height).min(self.rows - 1);

        GridPoint::new(
            Line(signed(row) - signed(display_offset)),
            Column(self.first_column + column),
        )
    }
}

/// The size of one cell in `font`, from the advance of `M` and the face's line metrics.
pub(super) fn measure(font: &Font, font_size: Pixels, window: &Window) -> Size<Pixels> {
    let run = TextRun {
        len: 1,
        font: font.clone(),
        color: theme::foreground(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };

    let shaped = window
        .text_system()
        .shape_line("M".into(), font_size, &[run], None);

    size(
        shaped.width.max(px(1.)),
        (shaped.ascent + shaped.descent).max(px(1.)),
    )
}

/// A whole number of cells from a ratio of pixels, never negative.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "floored and clamped at 0 first, and a screen holds far fewer cells than usize::MAX"
)]
pub(super) fn whole(cells: f32) -> usize {
    cells.floor().max(0.) as usize
}

/// Whole steps of `step` in `delta`, toward zero.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a wheel event moves a handful of cells"
)]
pub(super) fn steps(delta: Pixels, step: Pixels) -> i32 {
    (delta / step).trunc() as i32
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a wheel event moves a handful of cells"
)]
pub(super) fn cells_signed(count: i32) -> f32 {
    count as f32
}

fn signed(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "cell counts stay far below 2^24"
)]
fn cells(count: usize) -> f32 {
    count as f32
}

/// A block cursor while the terminal has focus, an outline while it doesn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CursorStyle {
    Block,
    Outline,
}

struct TextRunAt {
    row: usize,
    column: usize,
    text: String,
    color: Hsla,
    flags: Flags,
}

struct Rect {
    row: usize,
    column: usize,
    width: usize,
    color: Hsla,
}

const STYLE_FLAGS: Flags = Flags::BOLD.union(Flags::ITALIC).union(Flags::UNDERLINE);

/// What one paint draws, copied out of the `Term` so its lock isn't held while text shapes.
pub(super) struct Frame {
    backgrounds: Vec<Rect>,
    selected: Vec<Rect>,
    runs: Vec<TextRunAt>,
    outline_cursor: Option<Rect>,
}

/// Copies the visible cells of `term` into a `Frame`.
pub(super) fn frame<T: EventListener>(
    term: &Term<T>,
    layout: &Layout,
    cursor_style: CursorStyle,
    contrast: HighContrast,
) -> Frame {
    let content = term.renderable_content();
    let display_offset = signed(content.display_offset);
    let visible = layout.first_column..layout.first_column + layout.columns;
    let cursor = content.cursor;
    let show_cursor = cursor.shape != CursorShape::Hidden;

    let mut backgrounds: Vec<Rect> = Vec::new();
    let mut selected: Vec<Rect> = Vec::new();
    let mut runs: Vec<TextRunAt> = Vec::new();

    for indexed in content.display_iter {
        let cell = indexed.cell;
        let column = indexed.point.column.0;
        if !visible.contains(&column) || cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }

        let Ok(row) = usize::try_from(indexed.point.line.0 + display_offset) else {
            continue;
        };
        let column = column - layout.first_column;
        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };

        let (mut fg, mut bg) = (cell.fg, cell.bg);
        if cell.flags.contains(Flags::INVERSE) {
            (fg, bg) = (bg, fg);
        }
        let mut color =
            if cell.flags.contains(Flags::DIM) && fg == Color::Named(NamedColor::Foreground) {
                theme::dim(contrast)
            } else {
                theme::resolve(fg, content.colors, contrast)
            };

        let mut background = theme::resolve(bg, content.colors, contrast);

        // A block cursor is drawn as the cell's background, with the glyph in the ground.
        if cursor_style == CursorStyle::Block && show_cursor && indexed.point == cursor.point {
            (color, background) = (background, color);
        }

        if background != theme::ground() {
            push_rect(
                &mut backgrounds,
                Rect { row, column, width, color: background },
            );
        }

        if content
            .selection
            .is_some_and(|range| range.contains(indexed.point))
        {
            push_rect(
                &mut selected,
                Rect { row, column, width, color: theme::selection() },
            );
        }

        let hidden = cell.flags.contains(Flags::HIDDEN);
        let character = if hidden || cell.c == '\0' {
            ' '
        } else {
            cell.c
        };

        let flags = cell.flags & STYLE_FLAGS;
        push_glyph(
            &mut runs,
            TextRunAt {
                row,
                column,
                text: character.to_string(),
                color,
                flags,
            },
            width,
        );
    }

    let cursor_row = usize::try_from(cursor.point.line.0 + display_offset).ok();
    let outline_cursor = cursor_row
        .filter(|row| cursor_style == CursorStyle::Outline && show_cursor && *row < layout.rows)
        .filter(|_| visible.contains(&cursor.point.column.0))
        .map(|row| Rect {
            row,
            column: cursor.point.column.0 - layout.first_column,
            width: 1,
            color: theme::foreground(),
        });

    Frame { backgrounds, selected, runs, outline_cursor }
}

pub(super) fn paint(
    frame: Frame,
    layout: &Layout,
    font: &Font,
    font_size: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    let at = |row: usize, column: usize| {
        point(
            layout.origin.x + layout.cell.width * cells(column),
            layout.origin.y + layout.cell.height * cells(row),
        )
    };
    let rect_bounds = |rect: &Rect| {
        Bounds::new(
            at(rect.row, rect.column),
            size(layout.cell.width * cells(rect.width), layout.cell.height),
        )
    };

    for rect in frame.backgrounds.iter().chain(&frame.selected) {
        window.paint_quad(fill(rect_bounds(rect), rect.color));
    }

    paint_runs(
        frame.runs,
        &at,
        font,
        font_size,
        layout.cell.height,
        window,
        cx,
    );

    if let Some(rect) = frame.outline_cursor {
        window.paint_quad(outline(rect_bounds(&rect), rect.color, BorderStyle::Solid));
    }
}

fn paint_runs(
    runs: Vec<TextRunAt>,
    at: &impl Fn(usize, usize) -> Point<Pixels>,
    font: &Font,
    font_size: Pixels,
    line_height: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    for run in runs {
        if run.text.trim().is_empty() {
            continue;
        }

        let font = Font {
            weight: if run.flags.contains(Flags::BOLD) {
                FontWeight::BOLD
            } else {
                font.weight
            },
            style: if run.flags.contains(Flags::ITALIC) {
                FontStyle::Italic
            } else {
                font.style
            },
            ..font.clone()
        };
        let underline = run
            .flags
            .contains(Flags::UNDERLINE)
            .then_some(UnderlineStyle {
                thickness: px(1.),
                color: Some(run.color),
                wavy: false,
            });
        let text_run = TextRun {
            len: run.text.len(),
            font,
            color: run.color,
            background_color: None,
            underline,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(
            SharedString::from(run.text),
            font_size,
            &[text_run],
            None,
        );
        // A run that fails to paint loses its glyphs for one frame, nothing worse.
        let _ = shaped.paint(
            at(run.row, run.column),
            line_height,
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

/// Extends the last run with a narrow glyph that continues it, or starts a new run.
fn push_glyph(runs: &mut Vec<TextRunAt>, glyph: TextRunAt, width: usize) {
    let continues = runs.last().is_some_and(|run| {
        run.row == glyph.row
            && run.column + run.text.chars().count() == glyph.column
            && run.color == glyph.color
            && run.flags == glyph.flags
    });

    let (row, column, color, flags) = (glyph.row, glyph.column, glyph.color, glyph.flags);
    match runs.last_mut() {
        Some(run) if continues && width == 1 => run.text.push_str(&glyph.text),
        _ => runs.push(glyph),
    }

    // Ends the run, so the next cell starts at its own column after a wide glyph.
    if width == 2 {
        runs.push(TextRunAt {
            row,
            column: column + 2,
            text: String::new(),
            color,
            flags,
        });
    }
}

/// Widens the last rect when `rect` continues it on the same row in the same colour.
fn push_rect(rects: &mut Vec<Rect>, rect: Rect) {
    if let Some(last) = rects.last_mut()
        && last.row == rect.row
        && last.column + last.width == rect.column
        && last.color == rect.color
    {
        last.width += rect.width;
        return;
    }

    rects.push(rect);
}
