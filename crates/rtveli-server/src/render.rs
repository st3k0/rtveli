//! Mermaid diagrams and LaTeX maths drawn on the server, for the web client and the iOS app,
//! which can't run the desktop's renderer (rune-kit draws them itself there).
//!
//! `POST /api/render` (in [`crate::api`]) hands a [`Request`] to a [`Renderer`]. Drawing needs
//! nothing from `Core`, so it doesn't go through the engine: it runs on tokio's blocking threads,
//! a few at a time, each given [`RENDER_WITHIN`] before the answer says to ask again shortly.
//! Finished drawings, and sources that don't draw, stay in a small cache, so a chat drawn again
//! doesn't redraw.
//!
//! The renderers copy some of a diagram's text into the SVG unescaped, so what they write is
//! never sent as it is: it's parsed into usvg's tree, which keeps only shapes, text and embedded
//! pictures (no scripts, links or outside files), and written out again from that.

use std::collections::{HashMap, VecDeque};
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use resvg::{tiny_skia, usvg};
use serde::Deserialize;
use tokio::sync::Semaphore;

/// The most source a request may carry.
pub const MAX_SOURCE_BYTES: usize = 16 * 1024;
/// The most nodes, edges, groups and notes a diagram may have: layout grows faster than its parts.
pub const MAX_DIAGRAM_PARTS: usize = 400;
/// Edges cost the layout most, and more the fewer nodes they're spread over: about 15 ms for each
/// unit of edges² ÷ nodes. A flowchart of 50 nodes and 100 edges at random took 3.5 s; eight nodes
/// each pointing at every other, one. Groups cost too.
const MAX_EDGES: usize = 150;
const MAX_CROSSING_COST: usize = 120;
const MAX_GROUPS: usize = 40;
/// How long a request waits for a free slot before it's told the server is busy.
pub const SLOT_WITHIN: Duration = Duration::from_secs(5);
/// How long one drawing may take before its answer says to ask again shortly. A thread can't be
/// stopped, so the drawing goes on, holding its slot, and caches its answer when it ends, for
/// the client's next ask; what
/// bounds it is the limits on the source above.
pub const RENDER_WITHIN: Duration = Duration::from_secs(5);
/// Drawings at once. One that runs long keeps its slot, so hostile input can't take every
/// thread; the others then wait, and are told the server is busy.
const AT_ONCE: usize = 2;
/// The biggest PNG drawn, in pixels: a phone's screen is about 1,200 wide. A bigger one is drawn
/// at a smaller scale, which the answer says.
const MAX_PIXELS: f32 = 4_000_000.0;
const MAX_SIDE: f32 = 4096.0;
/// What the cache keeps: so many answers, and so many bytes of them.
const CACHE_ENTRIES: usize = 256;
const CACHE_BYTES: usize = 32 * 1024 * 1024;

/// Maths' em, in CSS pixels at scale 1 (KaTeX's 1.21 × the web client's 13 px text, rounded).
pub const MATH_EM: f64 = 16.0;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Mermaid,
    Math,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Svg,
    Png,
}

/// What to draw: the body of `POST /api/render`.
#[derive(Clone, Debug, Deserialize)]
pub struct Request {
    pub kind: Kind,
    pub source: String,
    /// Maths on a line of its own (display style) rather than inside a sentence.
    #[serde(default)]
    pub display: bool,
    #[serde(default)]
    pub dark: bool,
    #[serde(default)]
    pub format: Format,
    /// Pixels per CSS pixel, for PNGs: 1 to 4.
    #[serde(default = "one")]
    pub scale: f32,
}

fn one() -> f32 {
    1.0
}

/// A drawing.
#[derive(Debug)]
pub struct Image {
    pub bytes: Vec<u8>,
    pub format: Format,
    /// For maths: where the baseline is, as a fraction of the height from the top.
    pub baseline: Option<f32>,
    /// For PNGs: the pixels per CSS pixel drawn at, which is less than asked when it would have
    /// been too big.
    pub scale: Option<f32>,
}

impl Image {
    pub fn content_type(&self) -> &'static str {
        match self.format {
            Format::Svg => "image/svg+xml",
            Format::Png => "image/png",
        }
    }
}

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum RenderError {
    #[error("This is too long to draw: at most 16 KB.")]
    TooLong,
    #[error("The scale must be between 1 and 4.")]
    BadScale,
    /// The source doesn't draw; clients show it as text.
    #[error("{0}")]
    Unrenderable(String),
    #[error("The server is busy drawing. Try again in a moment.")]
    Busy,
    /// Still drawing after [`RENDER_WITHIN`]: the answer will be in the cache soon, so this isn't
    /// a source that doesn't draw.
    #[error("This is taking a while to draw. Try again in a moment.")]
    StillDrawing,
}

/// The cache's key: the request, less what doesn't change the drawing.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    kind: Kind,
    source: String,
    display: bool,
    dark: bool,
    format: Format,
    scale_bits: u32,
}

impl Key {
    fn of(request: &Request) -> Key {
        Key {
            kind: request.kind,
            source: request.source.clone(),
            display: request.kind == Kind::Math && request.display,
            dark: request.dark,
            format: request.format,
            scale_bits: if request.format == Format::Png { request.scale.to_bits() } else { 1.0f32.to_bits() },
        }
    }
}

type Answer = Result<Arc<Image>, RenderError>;

#[derive(Default)]
struct Cache {
    answers: HashMap<Key, Answer>,
    /// Oldest first; the first to go when the cache is full.
    order: VecDeque<Key>,
    bytes: usize,
}

fn size_of(key: &Key, answer: &Answer) -> usize {
    key.source.len() + answer.as_ref().map_or(0, |image| image.bytes.len())
}

impl Cache {
    fn get(&self, key: &Key) -> Option<Answer> {
        self.answers.get(key).cloned()
    }

    fn put(&mut self, key: Key, answer: Answer) {
        let size = size_of(&key, &answer);
        if size > CACHE_BYTES || self.answers.contains_key(&key) {
            return;
        }
        while self.answers.len() >= CACHE_ENTRIES || self.bytes + size > CACHE_BYTES {
            let Some(old) = self.order.pop_front() else { break };
            if let Some(gone) = self.answers.remove(&old) {
                self.bytes -= size_of(&old, &gone);
            }
        }
        self.bytes += size;
        self.order.push_back(key.clone());
        self.answers.insert(key, answer);
    }
}

/// Draws requests, a few at a time, and remembers the answers.
#[derive(Clone)]
pub struct Renderer {
    cache: Arc<Mutex<Cache>>,
    slots: Arc<Semaphore>,
}

impl Default for Renderer {
    fn default() -> Renderer {
        Renderer { cache: Arc::default(), slots: Arc::new(Semaphore::new(AT_ONCE)) }
    }
}

impl Renderer {
    pub async fn render(&self, request: Request) -> Answer {
        if request.source.len() > MAX_SOURCE_BYTES {
            return Err(RenderError::TooLong);
        }
        if !(1.0..=4.0).contains(&request.scale) {
            return Err(RenderError::BadScale);
        }
        let key = Key::of(&request);
        if let Some(answer) = self.cache.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return answer;
        }
        let slot = match tokio::time::timeout(SLOT_WITHIN, self.slots.clone().acquire_owned()).await {
            Ok(Ok(slot)) => slot,
            // Not cached: the source may be fine, the server was only busy.
            _ => return Err(RenderError::Busy),
        };
        let cache = self.cache.clone();
        let job = tokio::task::spawn_blocking(move || {
            // Held until the drawing ends, even after its answer stopped being waited for.
            let _slot = slot;
            let started = std::time::Instant::now();
            let answer = match std::panic::catch_unwind(AssertUnwindSafe(|| draw(&request))) {
                Ok(drawn) => drawn.map(Arc::new),
                Err(_) => {
                    tracing::warn!("the renderer panicked drawing a {:?}", request.kind);
                    Err(RenderError::Unrenderable("This couldn't be drawn.".into()))
                }
            };
            let took = started.elapsed();
            if took > RENDER_WITHIN {
                tracing::warn!(?took, "a drawing ran past its time, holding its slot");
            }
            // Cached here rather than by the request, so one answered "too long" still keeps
            // its drawing for the next time it's asked for.
            cache.lock().unwrap_or_else(PoisonError::into_inner).put(key, answer.clone());
            answer
        });
        match tokio::time::timeout(RENDER_WITHIN, job).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(e)) => {
                tracing::warn!("a drawing's thread stopped: {e}");
                Err(RenderError::Unrenderable("This couldn't be drawn.".into()))
            }
            Err(_) => Err(RenderError::StillDrawing),
        }
    }
}

fn draw(request: &Request) -> Result<Image, RenderError> {
    let palette = if request.dark { &DARK } else { &LIGHT };
    let (svg, baseline) = match request.kind {
        Kind::Mermaid => (mermaid(&request.source, palette)?, None),
        Kind::Math => {
            let (svg, baseline) = math(&request.source, request.display, palette)?;
            (svg, Some(baseline))
        }
    };
    let tree = clean(&svg)?;
    let (bytes, scale) = match request.format {
        // Text stays text, so browsers draw labels in the page's own font.
        Format::Svg => (
            tree.to_string(&usvg::WriteOptions { preserve_text: true, ..usvg::WriteOptions::default() }).into_bytes(),
            None,
        ),
        Format::Png => {
            let (bytes, scale) = png(&tree, request.scale)?;
            (bytes, Some(scale))
        }
    };
    Ok(Image { bytes, format: request.format, baseline, scale })
}

/// The web client's colours (`web/style.css`), worked out to sRGB for each theme: SVG and the
/// rasteriser know neither `light-dark()` nor `color-mix()`.
struct Palette {
    /// `--bg`
    bg: &'static str,
    /// `--ink`
    ink: &'static str,
    /// `--muted`: lines and arrows.
    muted: &'static str,
    /// `--tone`: groups.
    tone: &'static str,
    /// `--selected`: nodes.
    selected: &'static str,
    /// `--border-bold`: groups' and lifelines' edges.
    border_bold: &'static str,
    /// The ink mixed 30% into the background: nodes' edges.
    edge: &'static str,
    /// `--warn-bg` and `--warn-border`: notes.
    note: &'static str,
    note_edge: &'static str,
    /// Pie slices: accent, info, ok, warn, bad and muted mixed 35% and 60% into the background.
    pie: [&'static str; 12],
    /// `--ink` as RGB, for maths.
    ink_rgb: [u8; 3],
}

const LIGHT: Palette = Palette {
    bg: "#ffffff",
    ink: "#1a1c1f",
    muted: "#606369",
    tone: "#f5f5f5",
    selected: "#e8e8e8",
    border_bold: "#cbcccd",
    edge: "#b3b3b5",
    note: "#ffebd1",
    note_edge: "#d7c5ad",
    pie: [
        "#cdbbf1", "#aecaf1", "#b2d2b7", "#d7c5ad", "#f5b6b0", "#c4c5c8", "#ab8ae4", "#75a4e4", "#7bb286", "#bb9d74",
        "#e7817a", "#9c9ea2",
    ],
    ink_rgb: [0x1a, 0x1c, 0x1f],
};

const DARK: Palette = Palette {
    bg: "#1c1b1f",
    ink: "#eff0f2",
    muted: "#a2a5aa",
    tone: "#232226",
    selected: "#2c2b2f",
    border_bold: "#403f43",
    edge: "#545357",
    note: "#3a2400",
    note_edge: "#5d462a",
    pie: [
        "#504465", "#3c4b65", "#2b5638", "#5d462a", "#644040", "#47474b", "#79649d", "#54719d", "#2d8449", "#91672a",
        "#9d5b59", "#68696e",
    ],
    ink_rgb: [0xef, 0xf0, 0xf2],
};

/// The web client's `--sans`, with fonts a server has (DejaVu in the Docker image) before the
/// generic name, so labels are measured with the font they're drawn in.
const DIAGRAM_FONTS: &str =
    "system-ui, -apple-system, \"Segoe UI\", \"Helvetica Neue\", Helvetica, Arial, \"DejaVu Sans\", sans-serif";

fn theme(p: &Palette) -> mermaid_rs_renderer::Theme {
    let mut theme = mermaid_rs_renderer::Theme::modern();
    theme.font_family = DIAGRAM_FONTS.into();
    theme.font_size = 14.0;
    // No background: the drawing sits on whatever the message does.
    theme.background = "none".into();
    theme.primary_color = p.selected.into();
    theme.primary_text_color = p.ink.into();
    theme.primary_border_color = p.edge.into();
    theme.line_color = p.muted.into();
    theme.secondary_color = p.tone.into();
    theme.tertiary_color = p.bg.into();
    theme.edge_label_background = p.bg.into();
    theme.cluster_background = p.tone.into();
    theme.cluster_border = p.border_bold.into();
    theme.sequence_actor_fill = p.selected.into();
    theme.sequence_actor_border = p.edge.into();
    theme.sequence_actor_line = p.border_bold.into();
    theme.sequence_note_fill = p.note.into();
    theme.sequence_note_border = p.note_edge.into();
    theme.sequence_activation_fill = p.tone.into();
    theme.sequence_activation_border = p.edge.into();
    theme.text_color = p.ink.into();
    theme.pie_colors = p.pie.map(String::from);
    theme.pie_title_text_color = p.ink.into();
    theme.pie_section_text_color = p.ink.into();
    theme.pie_legend_text_color = p.ink.into();
    theme.pie_stroke_color = p.bg.into();
    theme.pie_outer_stroke_color = p.edge.into();
    theme.pie_opacity = 1.0;
    theme
}

/// The statements whose values the renderer copies into the SVG's attributes as they are. (A
/// node's class names only look up a `classDef`; they never reach the SVG.)
const STYLING: [&str; 3] = ["style", "classDef", "linkStyle"];

/// The source without its `click` lines (links and callbacks have no place in a picture), or
/// why it's refused: styling that could close the attribute it's copied into.
fn tame(source: &str) -> Result<String, RenderError> {
    let unsafe_value = |text: &str| text.contains(['"', '<', '>', '&']);
    let mut kept = String::with_capacity(source.len());
    for line in source.lines() {
        let first = line.split_whitespace().next().unwrap_or_default();
        if first == "click" {
            continue;
        }
        if STYLING.contains(&first) && unsafe_value(line) {
            return Err(RenderError::Unrenderable(
                "This diagram's styles use quotes or angle brackets, which can't be drawn here.".into(),
            ));
        }
        kept.push_str(line);
        kept.push('\n');
    }
    Ok(kept)
}

fn mermaid(source: &str, palette: &Palette) -> Result<String, RenderError> {
    let source = tame(source)?;
    let parsed = mermaid_rs_renderer::parse_mermaid_strict(&source)
        .map_err(|e| RenderError::Unrenderable(format!("This diagram doesn't parse: {e}")))?;
    let graph = &parsed.graph;
    let parts = graph.nodes.len()
        + graph.edges.len()
        + graph.subgraphs.len()
        + graph.sequence_participants.len()
        + graph.sequence_notes.len()
        + graph.gantt_tasks.len()
        + graph.pie_slices.len();
    // Sequence diagrams lay their messages out in a row, however many go between two people.
    let laid_out = graph.kind != mermaid_rs_renderer::DiagramKind::Sequence;
    let edges = graph.edges.len();
    let dense = edges * edges / graph.nodes.len().max(1) > MAX_CROSSING_COST;
    if parts > MAX_DIAGRAM_PARTS || edges > MAX_EDGES || graph.subgraphs.len() > MAX_GROUPS || (laid_out && dense) {
        return Err(RenderError::Unrenderable("This diagram has too many parts or connections to draw here.".into()));
    }
    let theme = theme(palette);
    let config = mermaid_rs_renderer::LayoutConfig::default();
    let layout = mermaid_rs_renderer::compute_layout(graph, &theme, &config);
    Ok(mermaid_rs_renderer::render_svg(&layout, &theme, &config))
}

/// Maths as SVG with its glyphs as paths, in the theme's ink; and where its baseline is.
fn math(source: &str, display: bool, palette: &Palette) -> Result<(String, f32), RenderError> {
    let nodes =
        ratex_parser::parse(source).map_err(|e| RenderError::Unrenderable(format!("This maths doesn't parse: {e}")))?;
    let [r, g, b] = palette.ink_rgb;
    let options = ratex_layout::LayoutOptions {
        style: if display {
            ratex_types::math_style::MathStyle::Display
        } else {
            ratex_types::math_style::MathStyle::Text
        },
        color: ratex_types::color::Color {
            r: f32::from(r) / 255.0,
            g: f32::from(g) / 255.0,
            b: f32::from(b) / 255.0,
            a: 1.0,
        },
        ..ratex_layout::LayoutOptions::default()
    };
    let root = ratex_layout::layout(&nodes, &options);
    ratex_layout::validate_layout(&root)
        .map_err(|_| RenderError::Unrenderable("This maths is too big to draw.".into()))?;
    let list = ratex_layout::to_display_list(&root);
    // Room for glyphs that lean past their box, less inside a sentence.
    let padding = if display { 0.25 * MATH_EM } else { 0.1 * MATH_EM };
    let svg_options =
        ratex_svg::SvgOptions { font_size: MATH_EM, padding, embed_glyphs: true, ..ratex_svg::SvgOptions::default() };
    let svg = ratex_svg::render_to_svg(&list, &svg_options);
    let width = list.width * MATH_EM + 2.0 * padding;
    let height = (list.height + list.depth) * MATH_EM + 2.0 * padding;
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return Err(RenderError::Unrenderable("This maths is empty.".into()));
    }
    // ratex sizes the drawing in points; clients lay out in CSS pixels, one per user unit.
    let body = svg
        .find('>')
        .map(|end| &svg[end + 1..])
        .ok_or_else(|| RenderError::Unrenderable("This maths couldn't be drawn.".into()))?;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.3} {height:.3}" width="{width:.3}" height="{height:.3}">{body}"#
    );
    let baseline = (list.height * MATH_EM + padding) / height;
    Ok((svg, baseline as f32))
}

/// The system's fonts, loaded once, for diagrams' labels: usvg drops text it has no font for,
/// from SVGs as well as PNGs. (Maths' glyphs are paths.)
static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_system_fonts();
    if fonts.is_empty() {
        tracing::warn!("no fonts found: diagrams will be drawn without their labels");
    }
    Arc::new(fonts)
});

/// The drawing as usvg's tree: only shapes, text and embedded pictures survive, whatever the
/// renderer wrote. Pictures come only from inside the drawing, never from the server's files.
fn clean(svg: &str) -> Result<usvg::Tree, RenderError> {
    let mut options = usvg::Options { fontdb: FONTS.clone(), ..usvg::Options::default() };
    options.image_href_resolver = usvg::ImageHrefResolver {
        resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
        resolve_string: Box::new(|_, _| None),
    };
    usvg::Tree::from_str(svg, &options).map_err(|e| {
        tracing::warn!("a drawing's SVG didn't parse: {e}");
        RenderError::Unrenderable("This couldn't be drawn.".into())
    })
}

/// The tree as a PNG, and the scale it was drawn at: `scale`, or less to stay within
/// [`MAX_PIXELS`] and [`MAX_SIDE`].
fn png(tree: &usvg::Tree, scale: f32) -> Result<(Vec<u8>, f32), RenderError> {
    let failed = |what: &str| RenderError::Unrenderable(format!("This couldn't be drawn as a picture: {what}."));
    let size = tree.size();
    let fit = (MAX_PIXELS / (size.width() * size.height())).sqrt().min(MAX_SIDE / size.width().max(size.height()));
    let scale = scale.min(fit);
    let (width, height) = ((size.width() * scale).ceil(), (size.height() * scale).ceil());
    let mut pixmap = tiny_skia::Pixmap::new(width as u32, height as u32).ok_or_else(|| failed("it has no size"))?;
    resvg::render(tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let bytes = pixmap.encode_png().map_err(|e| failed(&e.to_string()))?;
    Ok((bytes, scale))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn request(kind: Kind, source: &str) -> Request {
        Request { kind, source: source.into(), display: false, dark: false, format: Format::Svg, scale: 1.0 }
    }

    #[test]
    fn inline_maths_sits_its_baseline_inside_the_drawing() {
        let image = draw(&request(Kind::Math, "x^2 + y_1")).unwrap();
        let baseline = image.baseline.unwrap();
        // A subscript hangs below the baseline, so it's above the bottom; the superscript above.
        assert!(baseline > 0.5 && baseline < 0.95, "{baseline}");
        let svg = String::from_utf8(image.bytes).unwrap();
        assert!(svg.starts_with("<svg") && !svg.contains("pt\""), "{svg}");
        assert!(svg.contains("<path"), "glyphs are paths: {svg}");
    }

    #[test]
    fn only_shapes_text_and_pictures_inside_the_drawing_survive() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="20" height="20">
            <script>alert(1)</script>
            <a href="javascript:alert(2)"><rect width="10" height="10" fill="red"/></a>
            <image href="file:///etc/passwd" width="5" height="5"/>
            <image xlink:href="https://example.com/x.png" width="5" height="5"/>
            <foreignObject width="5" height="5"><div xmlns="http://www.w3.org/1999/xhtml">hi</div></foreignObject>
        </svg>"#;
        let tree = clean(svg).unwrap();
        let out = tree.to_string(&usvg::WriteOptions { preserve_text: true, ..usvg::WriteOptions::default() });
        for needle in ["script", "javascript", "href", "passwd", "example.com", "foreignObject"] {
            assert!(!out.contains(needle), "{needle} in {out}");
        }
        assert!(out.contains("<path"), "the rectangle stays: {out}");
    }

    #[test]
    fn styles_that_could_close_their_attribute_are_refused_and_clicks_dropped() {
        assert!(tame("flowchart LR\n A --> B\n style A fill:red\"/><script>").is_err());
        assert!(tame("flowchart LR\n A --> B\n classDef x fill:<b>").is_err());
        let kept =
            tame("flowchart LR\n A[\"Quoted & fine\"] --> B\n click A href \"https://x\"\n style B fill:#fff").unwrap();
        assert!(!kept.contains("click") && kept.contains("Quoted & fine") && kept.contains("style B"), "{kept}");
    }

    #[test]
    fn the_cache_forgets_the_oldest_when_full() {
        let mut cache = Cache::default();
        let key = |n: usize| Key::of(&request(Kind::Math, &n.to_string()));
        for n in 0..=CACHE_ENTRIES {
            cache.put(key(n), Err(RenderError::Busy));
        }
        assert_eq!(cache.answers.len(), CACHE_ENTRIES);
        assert!(cache.get(&key(0)).is_none());
        assert!(cache.get(&key(CACHE_ENTRIES)).is_some());
    }

    /// The diagrams (Mermaid fences) and maths (`$…$`, `$$…$$`, and paragraphs that are one
    /// `$$` equation) in a message, as the clients find them: (kind, source, display).
    fn drawings(text: &str) -> Vec<(Kind, String, bool)> {
        fn paragraph(lines: &mut Vec<&str>, out: &mut Vec<(Kind, String, bool)>) {
            let joined = lines.join("\n");
            let whole = joined.trim();
            if whole.len() > 4
                && whole.starts_with("$$")
                && whole.ends_with("$$")
                && !whole[2..whole.len() - 2].contains("$$")
            {
                out.push((Kind::Math, whole[2..whole.len() - 2].trim().to_string(), true));
            } else {
                for line in lines.iter() {
                    // Code spans are never maths.
                    let prose: String = line.split('`').step_by(2).collect::<Vec<_>>().join(" ");
                    inline(&prose, out);
                }
            }
            lines.clear();
        }
        fn inline(line: &str, out: &mut Vec<(Kind, String, bool)>) {
            let s: Vec<char> = line.chars().collect();
            let mut i = 0;
            while i < s.len() {
                if s[i] != '$' {
                    i += 1;
                    continue;
                }
                let display = s.get(i + 1) == Some(&'$');
                let open = if display { i + 2 } else { i + 1 };
                let after_word = i > 0 && s[i - 1].is_alphanumeric();
                let starts = s.get(open).is_some_and(|c| !c.is_whitespace() && *c != '$');
                // Inline maths ends at the next `$`, closed after a non-space and not before a
                // word; display maths at the next `$$`.
                let close = if display {
                    (open..s.len()).find(|&j| s[j] == '$' && s.get(j + 1) == Some(&'$'))
                } else {
                    (open..s.len()).find(|&j| s[j] == '$').filter(|&j| {
                        !s[j - 1].is_whitespace() && !s.get(j + 1).is_some_and(|c| c.is_alphanumeric() || *c == '_')
                    })
                };
                match close {
                    Some(end) if starts && (display || !after_word) => {
                        out.push((Kind::Math, s[open..end].iter().collect(), display));
                        i = end + if display { 2 } else { 1 };
                    }
                    _ => i += 1,
                }
            }
        }
        let mut out = Vec::new();
        let mut para = Vec::new();
        let mut fence: Option<(bool, Vec<&str>)> = None;
        for line in text.lines() {
            if let Some((mermaid, body)) = &mut fence {
                if line.trim_start().starts_with("```") {
                    if *mermaid {
                        out.push((Kind::Mermaid, body.join("\n"), false));
                    }
                    fence = None;
                } else {
                    body.push(line);
                }
            } else if let Some(lang) = line.trim_start().strip_prefix("```") {
                paragraph(&mut para, &mut out);
                fence = Some((lang.trim() == "mermaid", Vec::new()));
            } else if line.trim().is_empty() {
                paragraph(&mut para, &mut out);
            } else {
                para.push(line);
            }
        }
        paragraph(&mut para, &mut out);
        out
    }

    #[test]
    fn maths_and_diagrams_are_found_as_the_clients_find_them() {
        let found = drawings("Costs $5 and $6, or $x_1$ here.\n\n$$\na + b\n$$\n\n`$code$`\n\n```mermaid\npie\n```");
        let kinds: Vec<(Kind, &str, bool)> = found.iter().map(|(k, s, d)| (*k, s.as_str(), *d)).collect();
        assert_eq!(kinds, [(Kind::Math, "x_1", false), (Kind::Math, "a + b", true), (Kind::Mermaid, "pie", false)]);
    }

    /// What the demo persona says to `prompt`, as one text.
    fn persona(prompt: &str) -> String {
        use rtveli_agents::scripted::{self, Compacts, Options, Persona};
        let input = [
            serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "session/new", "params": { "cwd": "/w", "mcpServers": [] } }),
            serde_json::json!({ "jsonrpc": "2.0", "id": 3, "method": "session/prompt",
                "params": { "sessionId": "s", "prompt": [{ "type": "text", "text": prompt }] } }),
        ]
        .map(|m| m.to_string())
        .join("\n");
        let options = Options {
            persona: Persona::Demo,
            delay: Duration::ZERO,
            limited: false,
            resumable: false,
            mcp_http: false,
            steerable: false,
            compacts: Compacts::No,
        };
        let mut output = Vec::new();
        scripted::run(input.as_bytes(), &mut output, &options).unwrap();
        String::from_utf8(output)
            .unwrap()
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter_map(|m| m.pointer("/params/update/content/text").and_then(|t| t.as_str()).map(String::from))
            .collect()
    }

    /// Every diagram and formula the demo workspace holds, or its agents answer with, draws here
    /// (the desktop draws the same kinds with rune-kit).
    #[test]
    fn every_diagram_and_formula_in_the_demo_draws() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = rtveli_core::Core::in_memory(Arc::new(|| {})).unwrap();
        rtveli_core::demo::seed(&mut core, std::path::Path::new("/demo/rtveli"), dir.path(), None).unwrap();
        let mut texts: Vec<String> = core
            .channels()
            .iter()
            .flat_map(|c| core.messages(c.id).to_vec())
            .chain(core.all_threads().flat_map(|t| core.thread_messages(t.id).to_vec()))
            .filter_map(|m| m.body.text().map(String::from))
            .collect();
        let seeded = texts.len();
        for prompt in [
            "Draw a diagram",
            "A sequence diagram",
            "A gantt chart",
            "A pie of bookings",
            "The booking states",
            "The architecture",
            "Forecast next week with a formula",
            "Put it in a table",
        ] {
            texts.push(persona(prompt));
        }
        let mut drawn = (0, 0, 0);
        for (i, text) in texts.iter().enumerate() {
            for (kind, source, display) in drawings(text) {
                let request = Request { display, ..request(kind, &source) };
                if let Err(e) = draw(&request) {
                    panic!("{kind:?} {source:?} doesn't draw: {e}");
                }
                match (kind, i < seeded) {
                    (Kind::Mermaid, true) => drawn.0 += 1,
                    (Kind::Math, true) => drawn.1 += 1,
                    (_, false) => drawn.2 += 1,
                }
            }
        }
        // The seed's six diagrams and its formulas; the persona's six diagrams and its maths.
        assert!(drawn.0 >= 6 && drawn.1 >= 14 && drawn.2 >= 10, "{drawn:?}");
    }
}
