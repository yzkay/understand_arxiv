//! LaTeX math → SVG.
//!
//! mitex converts the LaTeX to Typst math, Typst lays it out with its TeX-quality math engine and
//! the STIX Two Math font (bundled; text inside formulas uses it too), and typst-svg
//! writes the picture. Pure Rust; no gpui, no I/O.

use std::sync::LazyLock;

use typst_layout::PagedDocument;

use typst::{
    Library, LibraryExt, World,
    diag::{FileError, FileResult},
    foundations::{Bytes, Datetime, Duration},
    introspection::Tag,
    layout::{Abs, Frame, FrameItem},
    math::EquationElem,
    syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot},
    text::{Font, FontBook},
    utils::LazyHash,
};

/// How a formula should look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Display (block) math, or inline in a line of text.
    pub display: bool,
    /// Font size of the surrounding text, in points.
    pub size: f32,
    /// Text colour as 0xRRGGBB.
    pub color: u32,
}

/// A laid-out formula. Sizes are in points.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub svg: String,
    pub width: f32,
    pub height: f32,
    /// Distance from the top to the baseline, for lining inline math up with the text.
    pub baseline: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MathError {
    #[error("this LaTeX isn't supported: {0}")]
    Convert(String),
    #[error("the formula couldn't be laid out: {0}")]
    Layout(String),
}

pub fn render(latex: &str, style: &Style) -> Result<Rendered, MathError> {
    // mitex and Typst see arbitrary LaTeX from arXiv: a panic in either must become a formula
    // shown as LaTeX, not a crashed app. (In the browser panics abort and can't be caught.)
    std::panic::catch_unwind(|| render_unguarded(latex, style)).unwrap_or_else(|panic| {
        let reason = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("unknown");
        Err(MathError::Layout(format!(
            "the renderer crashed ({reason})"
        )))
    })
}

fn render_unguarded(latex: &str, style: &Style) -> Result<Rendered, MathError> {
    let typst_math =
        mitex::convert_math(&drop_array_position(latex), None).map_err(MathError::Convert)?;
    let world = Formula::new(modernize(&typst_math), style);
    let document: PagedDocument = typst::compile(&world).output.map_err(|errors| {
        let message = errors
            .iter()
            .map(|e| e.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        MathError::Layout(message)
    })?;
    let page = document
        .pages()
        .first()
        .ok_or_else(|| MathError::Layout("no output".into()))?;
    let frame = &page.frame;
    Ok(Rendered {
        svg: typst_svg::svg(page, &Default::default()),
        width: frame.width().to_pt() as f32,
        height: frame.height().to_pt() as f32,
        baseline: if style.display {
            declared_baseline(frame)
        } else {
            first_baseline(frame)
        }
        .unwrap_or(frame.height())
        .to_pt() as f32,
    })
}

/// LaTeXML writes every array as `\begin{array}[]{lcl}`; mitex reads the optional position `[…]`
/// as the column spec and the layout fails. It means nothing in a lone formula, so it's dropped.
fn drop_array_position(latex: &str) -> String {
    const BEGIN: &str = r"\begin{array}[";
    let mut out = String::with_capacity(latex.len());
    let mut rest = latex;
    while let Some(at) = rest.find(BEGIN) {
        let after = &rest[at + BEGIN.len()..];
        let Some(close) = after.find(']') else { break };
        out.push_str(&rest[..at + BEGIN.len() - 1]);
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Typst 0.13 symbol names that mitex 0.2 emits but Typst 0.14 renamed or never had, and what
/// to write instead. A name matches whole, or as the start of a longer one (`sect` → `sect.big`).
const RENAMED: &[(&str, &str)] = &[
    ("diff", "partial"),
    ("sect", "inter"),
    ("plus.circle", "plus.o"),
    ("minus.circle", "minus.o"),
    ("times.circle", "times.o"),
    ("dot.circle", "dot.o"),
    ("ast.circle", "ast.op.o"),
    ("dash.circle", "dash.o"),
    ("circle.nested", "compose.o"),
    ("angle.l", "chevron.l"),
    ("angle.r", "chevron.r"),
    ("bracket.l.double", "bracket.l.stroked"),
    ("bracket.r.double", "bracket.r.stroked"),
    ("arrow.l.dash", "arrow.l.dashed"),
    ("arrow.r.dash", "arrow.r.dashed"),
    ("planck.reduce", "planck"),
    ("ohm.inv", "Omega.inv"),
    ("argmax", "op(\"arg max\", limits: #true)"),
    ("argmin", "op(\"arg min\", limits: #true)"),
];

/// Rewrites the old symbol names in mitex's Typst math. Text in `[…]` (from `\text{…}`) is left
/// alone; elsewhere mitex spaces out letters, so a whole name is always a symbol.
fn modernize(typst_math: &str) -> String {
    let mut out = String::with_capacity(typst_math.len());
    let mut depth = 0usize;
    let mut rest = typst_math;
    while let Some(c) = rest.chars().next() {
        let name_len = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
            .unwrap_or(rest.len());
        if depth == 0 && c.is_ascii_alphabetic() {
            let name = &rest[..name_len];
            let renamed = RENAMED.iter().find_map(|(old, new)| {
                let tail = name.strip_prefix(old)?;
                (tail.is_empty() || tail.starts_with('.')).then(|| format!("{new}{tail}"))
            });
            out.push_str(renamed.as_deref().unwrap_or(name));
            rest = &rest[name_len..];
            continue;
        }
        match c {
            // An escaped character (`\[` is a literal bracket in the formula) is copied as is.
            '\\' => {
                let len = rest[1..].chars().next().map_or(0, char::len_utf8);
                out.push_str(&rest[..1 + len]);
                rest = &rest[1 + len..];
                continue;
            }
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// A display equation's baseline: the first frame that declares one. (Block equations start at
/// their top, so their start tag doesn't mark the baseline.)
fn declared_baseline(frame: &Frame) -> Option<Abs> {
    frame.items().find_map(|(pos, item)| match item {
        FrameItem::Group(group) if group.frame.has_baseline() => {
            Some(pos.y + group.frame.baseline())
        }
        FrameItem::Group(group) => declared_baseline(&group.frame).map(|y| pos.y + y),
        _ => None,
    })
}

/// An inline formula's baseline. Typst places an element's start tag where the element sits on its
/// line, i.e. on the baseline, so the equation's start tag gives it exactly (a frame's own
/// baseline isn't always set: simple formulas are flattened into the page).
fn first_baseline(frame: &Frame) -> Option<Abs> {
    frame.items().find_map(|(pos, item)| match item {
        FrameItem::Tag(Tag::Start(element, _)) if element.is::<EquationElem>() => Some(pos.y),
        FrameItem::Group(group) => first_baseline(&group.frame).map(|y| pos.y + y),
        _ => None,
    })
}

/// The vendored mitex scope: the Typst definitions mitex's output calls.
const MITEX: &[(&str, &str)] = &[
    ("/mitex/mod.typ", include_str!("../typst/mitex/mod.typ")),
    (
        "/mitex/prelude.typ",
        include_str!("../typst/mitex/prelude.typ"),
    ),
    (
        "/mitex/latex/standard.typ",
        include_str!("../typst/mitex/latex/standard.typ"),
    ),
    (
        "/mitex/xarrow.typ",
        include_str!("../typst/mitex/xarrow.typ"),
    ),
];

struct Fonts {
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

/// The one font formulas use (see `fonts/README.md`).
const MATH_FONT: &[u8] = include_bytes!("../fonts/STIXTwoMath-Regular.otf");

/// How tall the math font's small letters are, and the app's text fonts' (SF Pro on the Mac
/// 0.508, IBM Plex Sans on the web 0.516), as a share of the font size. Formulas are set this
/// much larger than the text, so `x` in a formula is as tall as `x` in the words around it.
const MATH_X_HEIGHT: f32 = 0.473;
const TEXT_X_HEIGHT: f32 = 0.51;

/// STIX's regular strokes look thin beside the text on screen; by request they're drawn 1.5×
/// as heavy. An outline this wide (half on each side of the edge) adds half of STIX's
/// ~0.09 em stem (measured: 19 px → 28 px at 215 px).
const STROKE: f32 = 0.045;

/// Fonts and the standard library are loaded once and shared by every formula.
static FONTS: LazyLock<Fonts> = LazyLock::new(|| {
    let fonts: Vec<Font> = Font::iter(Bytes::new(MATH_FONT)).collect();
    Fonts {
        book: LazyHash::new(FontBook::from_fonts(&fonts)),
        fonts,
    }
});

static LIBRARY: LazyLock<LazyHash<Library>> = LazyLock::new(|| LazyHash::new(Library::default()));

/// A one-formula Typst project: a page that fits the formula, and the formula's Typst math.
struct Formula {
    main: Source,
    math: Bytes,
}

impl Formula {
    fn new(typst_math: String, style: &Style) -> Self {
        let (r, g, b) = (
            style.color >> 16 & 0xff,
            style.color >> 8 & 0xff,
            style.color & 0xff,
        );
        let main = format!(
            "#import \"/mitex/mod.typ\": mitex-scope\n\
             #set page(width: auto, height: auto, margin: 0pt, fill: none)\n\
             #set text(font: \"STIX Two Math\", size: {size}pt, fill: rgb({r}, {g}, {b}), stroke: {STROKE}em + rgb({r}, {g}, {b}), top-edge: \"bounds\", bottom-edge: \"bounds\")\n\
             #show math.equation: set text(font: \"STIX Two Math\")\n\
             #math.equation(block: {display}, eval(read(\"/formula.txt\"), mode: \"math\", scope: mitex-scope))\n",
            size = style.size * TEXT_X_HEIGHT / MATH_X_HEIGHT,
            display = style.display,
        );
        Self {
            main: Source::new(main_id(), main),
            math: Bytes::new(typst_math.into_bytes()),
        }
    }
}

fn main_id() -> FileId {
    project_file("/main.typ")
}

fn project_file(path: &str) -> FileId {
    let vpath = VirtualPath::new(path).expect("static path is valid");
    FileId::new(RootedPath::new(VirtualRoot::Project, vpath))
}

/// The path of a project file, without the leading slash.
fn path_of(id: FileId) -> &'static str {
    id.get().vpath().get_without_slash()
}

impl World for Formula {
    fn library(&self) -> &LazyHash<Library> {
        &LIBRARY
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &FONTS.book
    }

    fn main(&self) -> FileId {
        main_id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == main_id() {
            return Ok(self.main.clone());
        }
        MITEX
            .iter()
            .find(|(name, _)| name.trim_start_matches('/') == path_of(id))
            .map(|(_, text)| Source::new(id, text.to_string()))
            .ok_or_else(|| FileError::NotFound(path_of(id).into()))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        match path_of(id) {
            "formula.txt" => Ok(self.math.clone()),
            other => Err(FileError::NotFound(other.into())),
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        FONTS.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INLINE: Style = Style {
        display: false,
        size: 15.,
        color: 0x1d1d1f,
    };
    const DISPLAY: Style = Style {
        display: true,
        size: 15.,
        color: 0x1d1d1f,
    };

    #[test]
    fn renders_formulas_from_the_fixtures() {
        for (latex, style) in [
            (r"(x_{1},...,x_{n})", INLINE),
            (
                r"\mathrm{Attention}(Q,K,V)=\mathrm{softmax}(\frac{QK^{T}}{\sqrt{d_{k}}})V",
                DISPLAY,
            ),
            (
                r"\displaystyle p_{\theta}(\mathbf{x}_{0:T})\coloneqq p(\mathbf{x}_{T})\prod_{t=1}^{T}p_{\theta}(\mathbf{x}_{t-1}|\mathbf{x}_{t})",
                DISPLAY,
            ),
            (
                r"\boldsymbol{\mu}_\theta \sim \mathcal{N}(0, \mathbf{I})",
                INLINE,
            ),
        ] {
            let out = render(latex, &style).unwrap_or_else(|e| panic!("{latex}: {e}"));
            assert!(out.svg.starts_with("<svg"), "{latex}");
            assert!(out.width > 0. && out.height > 0., "{latex}: {out:?}");
            assert!(
                out.baseline > 0. && out.baseline <= out.height,
                "{latex}: {out:?}"
            );
        }
    }

    #[test]
    fn text_inside_formulas_is_drawn_with_the_math_font() {
        // A missing text font would leave `\text{…}` empty or as boxes; a real word is wide.
        let word = render(r"\text{otherwise}", &INLINE).unwrap();
        let letter = render(r"\text{o}", &INLINE).unwrap();
        assert!(
            word.width > 6. * letter.width,
            "{} vs {}",
            word.width,
            letter.width
        );
    }

    #[test]
    fn inline_baselines_leave_room_for_what_hangs_below() {
        // Checked by eye on rasterized output (red baseline under the letters, nothing clipped).
        let depth = |latex: &str| {
            let r = render(latex, &INLINE).unwrap();
            (r.height - r.baseline, r)
        };
        assert!(depth("x").0 < 0.5, "x sits on the baseline");
        assert!(depth("y").0 > 2., "y's descender hangs below");
        assert!(depth("x_t").0 > 2., "the subscript hangs below");
        // A fraction's baseline is below its bar: the denominator straddles it.
        let (below, frac) = depth(r"\frac{a}{b}");
        assert!(below > 3. && frac.baseline > frac.height / 2., "{frac:?}");
    }

    #[test]
    fn formulas_use_stix_and_match_the_text_s_small_letters() {
        let names: Vec<&str> = FONTS
            .fonts
            .iter()
            .map(|f| f.info().family.as_str())
            .collect();
        assert_eq!(names, ["STIX Two Math"]);
        // An `x` at 15 is as tall as the text's.
        let x = render("x", &INLINE).unwrap();
        assert!((x.baseline - 15. * TEXT_X_HEIGHT).abs() < 0.8, "{x:?}");
        // Letters get an outline in their own colour, so strokes are as heavy as the text's.
        assert!(x.svg.contains("stroke-width"), "{}", x.svg);
    }

    #[test]
    fn symbols_renamed_in_typst_0_14_render() {
        // mitex emits Typst 0.13 names (`diff`, `times.circle`, `angle.l`, …).
        for latex in [
            r"\frac{\partial}{\partial x}3x^{2}y",
            r"a \otimes b \oplus c \odot d \cap e",
            r"\langle x \rangle \llbracket y \rrbracket \hbar \mho",
            r"\argmax_{x} f(x) + \argmin_y g",
            r"\text{the diff}",
        ] {
            render(latex, &INLINE).unwrap_or_else(|e| panic!("{latex}: {e}"));
        }
        assert_eq!(
            modernize("diff  times.circle.big  #textmath[diff];"),
            "partial  times.o.big  #textmath[diff];"
        );
        // Literal brackets are escaped, not text: what's between them is still renamed.
        assert_eq!(modernize(r"\[diff  x \]"), r"\[partial  x \]");
        assert_eq!(
            drop_array_position(r"\begin{array}[]{lcl}a\end{array}"),
            r"\begin{array}{lcl}a\end{array}"
        );
    }

    #[test]
    fn display_math_is_taller_than_inline() {
        let frac = r"\frac{a}{b}";
        assert!(render(frac, &DISPLAY).unwrap().height > render(frac, &INLINE).unwrap().height);
    }

    #[test]
    fn broken_latex_is_an_error_not_a_panic() {
        // mitex is lenient (an unfinished `\frac{a}{` still renders); unknown commands and
        // unclosed delimiters are what fail, and the app shows those as raw LaTeX.
        assert!(matches!(
            render(r"\notacommand{x}", &INLINE),
            Err(MathError::Convert(_))
        ));
        assert!(matches!(
            render(r"\left( x", &INLINE),
            Err(MathError::Layout(_))
        ));
    }
}
