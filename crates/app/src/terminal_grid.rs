//! Draws a terminal's grid.

use alacritty_terminal::{
    Term,
    grid::Dimensions,
    index::{Column, Line, Point as GridPoint, Side},
    term::cell::Flags,
    vte::ansi::{Color, CursorShape, Rgb},
};
use gpui::{
    App, BorderStyle, Bounds, FontStyle, FontWeight, Hsla, Pixels, Point, SharedString,
    StrikethroughStyle, TextAlign, TextRun, UnderlineStyle, Window, fill, outline, point, px, size,
};

use crate::{
    paper_view::MONO_FONT,
    session::{Palette, Replies},
    theme::Theme,
};

const FONT_SIZE: Pixels = px(13.);
const LINE_HEIGHT: Pixels = px(18.);

/// Cells next to each other that look the same.
#[derive(Debug, PartialEq)]
struct Run {
    line: usize,
    column: usize,
    cells: usize,
    text: String,
    style: Style,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Style {
    color: Rgb,
    background: Rgb,
    flags: Flags,
    selected: bool,
}

/// The grid, as far as it's scrolled into view. A wide character is always a run of its own, so
/// everything else can be drawn one character per cell.
fn runs(term: &Term<Replies>, palette: Palette) -> Vec<Run> {
    let content = term.renderable_content();
    let rgb = |color| match color {
        Color::Spec(rgb) => rgb,
        Color::Named(name) => content.colors[name].unwrap_or_else(|| palette.color(name as usize)),
        Color::Indexed(index) => {
            let index = usize::from(index);
            content.colors[index].unwrap_or_else(|| palette.color(index))
        }
    };
    let mut runs: Vec<Run> = Vec::new();
    for cell in content.display_iter {
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let (mut color, mut background) = (rgb(cell.fg), rgb(cell.bg));
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut color, &mut background);
        }
        let style = Style {
            color,
            background,
            flags: cell.flags - Flags::WRAPLINE,
            selected: (content.selection).is_some_and(|range| range.contains(cell.point)),
        };
        // Lines above the newest screenful are negative.
        let line = cell.point.line.0 + content.display_offset as i32;
        let line = usize::try_from(line).unwrap_or_default();
        // A tab is in the grid as it is.
        let hidden = cell.c.is_control() || cell.flags.contains(Flags::HIDDEN);
        let text = [if hidden { ' ' } else { cell.c }];
        let text = text.iter().chain(cell.zerowidth().unwrap_or_default());
        // Wide and block characters are runs of their own.
        let alone = cell.flags.contains(Flags::WIDE_CHAR) || block(cell.c).is_some();
        let wide = cell.flags.contains(Flags::WIDE_CHAR);
        match runs.last_mut() {
            Some(run)
                if !alone && !is_block(&run.text) && run.line == line && run.style == style =>
            {
                run.cells += 1;
                run.text.extend(text);
            }
            _ => runs.push(Run {
                line,
                column: cell.point.column.0,
                cells: if wide { 2 } else { 1 },
                text: text.collect(),
                style,
            }),
        }
    }
    runs
}

/// A block character (▀ ▄ █ ▌ ▐ ░ ▛ …) as rectangles in its cell, from 0 to 1 across and down,
/// and how strong its colour is. They're drawn rather than taken from the font, so they fill the
/// whole cell and join the cells around them, as in Claude Code's logo.
fn block(c: char) -> Option<(f32, Vec<[f32; 4]>)> {
    let eighths = |n: u32| n as f32 / 8.;
    let quadrants = |bits: u8| {
        let all = [
            [0., 0., 0.5, 0.5],
            [0.5, 0., 1., 0.5],
            [0., 0.5, 0.5, 1.],
            [0.5, 0.5, 1., 1.],
        ];
        let chosen = (0..4).filter(|i| bits & 1 << i != 0);
        chosen.map(|i| all[i]).collect()
    };
    // Upper left, upper right, lower left and lower right are 1, 2, 4 and 8.
    const QUADRANTS: [u8; 10] = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14];
    let rectangles = match u32::from(c) {
        0x2580 => vec![[0., 0., 1., 0.5]],
        n @ 0x2581..=0x2588 => vec![[0., 1. - eighths(n - 0x2580), 1., 1.]],
        n @ 0x2589..=0x258f => vec![[0., 0., eighths(0x2590 - n), 1.]],
        0x2590 => vec![[0.5, 0., 1., 1.]],
        n @ 0x2591..=0x2593 => return Some(((n - 0x2590) as f32 / 4., vec![[0., 0., 1., 1.]])),
        0x2594 => vec![[0., 0., 1., eighths(1)]],
        0x2595 => vec![[1. - eighths(1), 0., 1., 1.]],
        n @ 0x2596..=0x259f => quadrants(QUADRANTS[(n - 0x2596) as usize]),
        _ => return None,
    };
    Some((1., rectangles))
}

fn is_block(text: &str) -> bool {
    text.chars().next().is_some_and(|c| block(c).is_some())
}

/// How big one cell is.
pub fn cell(window: &Window) -> gpui::Size<Pixels> {
    let font = window.text_system().resolve_font(&gpui::font(MONO_FONT));
    let width = window.text_system().ch_advance(font, FONT_SIZE);
    // Only fails for a font without digits.
    size(width.unwrap_or(FONT_SIZE * 0.6), LINE_HEIGHT)
}

/// Where the cursor is. That's below the grid if the user has scrolled back far enough.
pub fn cursor(term: &Term<Replies>, origin: Point<Pixels>, window: &Window) -> Bounds<Pixels> {
    let (content, cell) = (term.renderable_content(), cell(window));
    let at = content.cursor.point;
    let line = at.line.0 as f32 + content.display_offset as f32;
    let at = point(cell.width * at.column.0 as f32, cell.height * line);
    Bounds::new(origin + at, cell)
}

/// The cell at this place in the grid, or else the closest one, and which half of it is there.
pub fn at(term: &Term<Replies>, place: Point<Pixels>, window: &Window) -> (GridPoint, Side) {
    let cell = cell(window);
    let column = (place.x / cell.width).max(0.);
    let line = (place.y / cell.height).max(0.) as usize;
    let line = line.min(term.screen_lines() - 1) as i32 - term.grid().display_offset() as i32;
    let side = match column.fract() {
        ..0.5 => Side::Left,
        _ => Side::Right,
    };
    let column = Column(column as usize).min(term.last_column());
    (GridPoint::new(Line(line), column), side)
}

/// `composing` is what an input method hasn't finished yet.
pub fn paint(
    term: &Term<Replies>,
    palette: Palette,
    composing: &str,
    focused: bool,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let (theme, cell) = (Theme::for_window(window), cell(window));
    for run in runs(term, palette) {
        let at = point(
            cell.width * run.column as f32,
            cell.height * run.line as f32,
        );
        let at = bounds.origin + at;
        let area = Bounds::new(at, size(cell.width * run.cells as f32, cell.height));
        if run.style.background != palette.background {
            window.paint_quad(fill(area, hsla(run.style.background)));
        }
        if run.style.selected {
            window.paint_quad(fill(area, theme.accent.opacity(0.25)));
        }
        if let Some((strength, rectangles)) = run.text.chars().next().and_then(block) {
            // On whole device pixels, so blocks next to each other leave no seam.
            let scale = window.scale_factor();
            let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
            let color = hsla(run.style.color).opacity(strength);
            for [left, top, right, bottom] in rectangles {
                let corner = |x: f32, y: f32| {
                    point(snap(at.x + cell.width * x), snap(at.y + cell.height * y))
                };
                let area = Bounds::from_corners(corner(left, top), corner(right, bottom));
                window.paint_quad(fill(area, color));
            }
            continue;
        }
        let wide = run.style.flags.contains(Flags::WIDE_CHAR);
        let width = (!wide).then_some(cell.width);
        paint_text(run.text, run.style, at, width, window, cx);
    }
    let cursor_area = cursor(term, bounds.origin, window);
    let shape = term.renderable_content().cursor.shape;
    if !composing.is_empty() {
        let style = Style {
            color: palette.text,
            background: palette.background,
            flags: Flags::UNDERLINE,
            selected: false,
        };
        window.paint_quad(fill(cursor_area, theme.surface));
        paint_text(
            composing.into(),
            style,
            cursor_area.origin,
            None,
            window,
            cx,
        );
    } else if shape != CursorShape::Hidden && bounds.intersects(&cursor_area) {
        window.paint_quad(if focused {
            fill(cursor_area, theme.accent.opacity(0.6))
        } else {
            outline(cursor_area, theme.muted, BorderStyle::Solid)
        });
    }
}

/// `width` is how wide each character has to be.
fn paint_text(
    text: String,
    style: Style,
    at: Point<Pixels>,
    width: Option<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let flags = style.flags;
    let lines = Flags::ALL_UNDERLINES | Flags::STRIKEOUT;
    if text.trim().is_empty() && !flags.intersects(lines) {
        return;
    }
    let mut font = gpui::font(MONO_FONT);
    if flags.contains(Flags::BOLD) {
        font.weight = FontWeight::BOLD;
    }
    if flags.contains(Flags::ITALIC) {
        font.style = FontStyle::Italic;
    }
    let dim = if flags.contains(Flags::DIM) { 0.6 } else { 1. };
    let thickness = px(1.);
    let run = TextRun {
        len: text.len(),
        font,
        color: hsla(style.color).opacity(dim),
        background_color: None,
        underline: (flags.intersects(Flags::ALL_UNDERLINES)).then(|| UnderlineStyle {
            thickness,
            ..Default::default()
        }),
        strikethrough: (flags.contains(Flags::STRIKEOUT)).then(|| StrikethroughStyle {
            thickness,
            ..Default::default()
        }),
    };
    let text = SharedString::from(text);
    let line = (window.text_system()).shape_line(text, FONT_SIZE, &[run], width);
    // What can't be drawn is left out, like anywhere else in the app.
    line.paint(at, LINE_HEIGHT, TextAlign::Left, None, window, cx)
        .ok();
}

fn hsla(Rgb { r, g, b }: Rgb) -> Hsla {
    gpui::rgb(u32::from_be_bytes([0, r, g, b])).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{PALETTE, after};

    #[test]
    fn colours_and_wide_characters_split_the_text() {
        let (term, _) = after(b"a\x1b[31mred\x1b[7m!\x1b[0m\xe4\xb8\xadb");
        let runs = runs(&term.lock(), PALETTE);
        let shown = |run: &Run| (run.text.clone(), run.column, run.cells);
        let red = PALETTE.color(1);
        assert_eq!(shown(&runs[0]), ("a".into(), 0, 1));
        assert_eq!(shown(&runs[1]), ("red".into(), 1, 3));
        assert_eq!(runs[1].style.color, red);
        assert_eq!(shown(&runs[2]), ("!".into(), 4, 1));
        assert_eq!(runs[2].style.background, red);
        assert_eq!(shown(&runs[3]), ("中".into(), 5, 2));
        assert!(runs[4].text.starts_with("b "));
        assert_eq!((runs[4].column, runs[4].cells), (7, 73));
    }

    #[test]
    fn block_characters_fill_their_cell_and_stand_alone() {
        let (term, _) = after("a▛▄b".as_bytes());
        let runs = runs(&term.lock(), PALETTE);
        let texts: Vec<&str> = runs.iter().take(4).map(|run| run.text.as_str()).collect();
        assert_eq!(texts[..3], ["a", "▛", "▄"]);
        assert!(texts[3].starts_with('b'));
        let upper_left = [0., 0., 0.5, 0.5];
        assert_eq!(
            block('▛'),
            Some((1., vec![upper_left, [0.5, 0., 1., 0.5], [0., 0.5, 0.5, 1.]]))
        );
        assert_eq!(block('▄'), Some((1., vec![[0., 0.5, 1., 1.]])));
        assert_eq!(block('▒'), Some((0.5, vec![[0., 0., 1., 1.]])));
        assert_eq!(block('a'), None);
    }
}
