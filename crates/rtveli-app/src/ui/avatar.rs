//! Avatars. An agent is a little character: a shape in a colour with two eyes, as chosen when it
//! was made ([`Look`]), or as its id gives when it wasn't. The shape is shaded (darker towards the
//! bottom, a highlight near the top) and the eyes blink when the pointer arrives, unless Reduce
//! Motion is on. A person is a round tile with their initial.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rtveli_core::Status;
use rtveli_core::model::{AgentId, Look, PersonId, Shape, Swatch};
use rune::{Color, Curve, Easing, El, Icon, Live, el, icon, oklch, row, text};
use rune_kit::Kit;

use super::status_color;
use crate::app::App;

/// How a swatch looks on screen.
pub fn swatch_color(swatch: Swatch) -> Color {
    let (l, c, h) = match swatch {
        Swatch::Violet => (0.62, 0.22, 290.0),
        Swatch::Red => (0.63, 0.24, 28.0),
        Swatch::Orange => (0.72, 0.17, 55.0),
        Swatch::Amber => (0.81, 0.16, 85.0),
        Swatch::Lime => (0.79, 0.2, 128.0),
        Swatch::Green => (0.73, 0.18, 155.0),
        Swatch::Teal => (0.69, 0.12, 182.0),
        Swatch::Sky => (0.77, 0.14, 230.0),
        Swatch::Blue => (0.64, 0.19, 255.0),
        Swatch::Navy => (0.45, 0.15, 265.0),
        Swatch::Indigo => (0.58, 0.23, 275.0),
        Swatch::Purple => (0.6, 0.25, 300.0),
        Swatch::Magenta => (0.65, 0.26, 340.0),
        Swatch::Pink => (0.77, 0.15, 355.0),
        Swatch::Wine => (0.48, 0.17, 12.0),
        Swatch::Brown => (0.52, 0.1, 55.0),
        Swatch::Sand => (0.85, 0.08, 80.0),
        Swatch::Gray => (0.7, 0.0, 0.0),
    };
    oklch(l, c, h)
}

/// Light swatches get dark eyes, so the eyes still show.
fn eye_color(swatch: Swatch) -> Color {
    match swatch {
        Swatch::Amber | Swatch::Lime | Swatch::Sand => oklch(0.3, 0.02, 80.0),
        _ => Color::WHITE,
    }
}

/// The shading every avatar's body gets, the same in every client (`app.js`, the website's
/// `looks.ts`, the iOS app's `Avatar.swift`), so copy these numbers when they change. Over the
/// swatch, clipped to the shape by a mask of it (so overlapping parts, as in the flower and the
/// cloud, aren't shaded twice):
/// - a shade from the top down: `#000` at opacity 0 at the top to 0.18 at the bottom;
/// - a glow up and to the left: `#fff` at opacity 0.38 in the middle to 0 at the edge, centred
///   at (0.35, 0.22) of the 24-unit box, with a radius of 0.45 of it.
///
/// The `#000` and `#fff` colours are also what make Rune draw the icon as a full SVG (through
/// resvg, with masks and gradients) while still painting `currentColor` in the swatch. The ids
/// are only seen inside one icon's own document, so every shape can use the same ones.
macro_rules! shaded {
    ($parts:literal) => {
        concat!(
            r##"<defs><mask id="m">"##,
            $parts,
            r##"</mask>"##,
            r##"<linearGradient id="shade" x1="0" y1="0" x2="0" y2="1">"##,
            r##"<stop offset="0" stop-color="#000" stop-opacity="0"/>"##,
            r##"<stop offset="1" stop-color="#000" stop-opacity="0.18"/></linearGradient>"##,
            r##"<radialGradient id="glow" cx="0.35" cy="0.22" r="0.45">"##,
            r##"<stop offset="0" stop-color="#fff" stop-opacity="0.38"/>"##,
            r##"<stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient></defs>"##,
            r##"<g mask="url(#m)"><rect width="24" height="24" fill="currentColor"/>"##,
            r##"<rect width="24" height="24" fill="url(#shade)"/>"##,
            r##"<rect width="24" height="24" fill="url(#glow)"/></g>"##,
        )
    };
}

/// A shape, from its parts drawn in white: they make the mask the shading shows through.
macro_rules! shape {
    ($name:ident, $id:literal, $parts:literal) => {
        static $name: Icon = Icon { name: $id, view: 24.0, body: shaded!($parts) };
    };
}

// The shapes with corners are drawn smaller than they show and stroked with a round join, which
// rounds each corner by half the stroke (3 units, 2.5 for the shield, 1 for the drop's tip) while
// the sides stay where they'd be.
shape!(ROUND, "shape-round", r##"<circle cx="12" cy="12" r="11" fill="#fff"/>"##);
shape!(SQUARE, "shape-square", r##"<rect x="1.5" y="1.5" width="21" height="21" rx="6.5" fill="#fff"/>"##);
shape!(
    TRIANGLE,
    "shape-triangle",
    r##"<path d="M12 5.5L19.75 19H4.25Z" fill="#fff" stroke="#fff" stroke-width="6" stroke-linejoin="round"/>"##
);
shape!(
    FLOWER,
    "shape-flower",
    r##"<circle cx="7.5" cy="7.5" r="5.8" fill="#fff"/><circle cx="16.5" cy="7.5" r="5.8" fill="#fff"/><circle cx="7.5" cy="16.5" r="5.8" fill="#fff"/><circle cx="16.5" cy="16.5" r="5.8" fill="#fff"/><circle cx="12" cy="12" r="6" fill="#fff"/>"##
);
shape!(
    HEXAGON,
    "shape-hexagon",
    r##"<path d="M12 4.2L19 8.15V15.85L12 19.8L5 15.85V8.15Z" fill="#fff" stroke="#fff" stroke-width="6" stroke-linejoin="round"/>"##
);
shape!(PEBBLE, "shape-pebble", r##"<ellipse cx="12" cy="13" rx="11" ry="9.5" fill="#fff"/>"##);
shape!(
    GEM,
    "shape-gem",
    r##"<path d="M12 4.35L19.75 9.95L16.8 19H7.2L4.25 9.95Z" fill="#fff" stroke="#fff" stroke-width="6" stroke-linejoin="round"/>"##
);
shape!(PILL, "shape-pill", r##"<rect x="0.5" y="5.5" width="23" height="13" rx="6.5" fill="#fff"/>"##);
shape!(
    DIAMOND,
    "shape-diamond",
    r##"<path d="M12 4.6L19.4 12L12 19.4L4.6 12Z" fill="#fff" stroke="#fff" stroke-width="6" stroke-linejoin="round"/>"##
);
shape!(
    CLOUD,
    "shape-cloud",
    r##"<circle cx="7" cy="14" r="6.5" fill="#fff"/><circle cx="17" cy="14" r="6.5" fill="#fff"/><circle cx="12" cy="9" r="7" fill="#fff"/><rect x="7" y="13" width="10" height="7.5" fill="#fff"/>"##
);
shape!(
    SHIELD,
    "shape-shield",
    r##"<path d="M12 4.1L19 6.55V12C19 15.9 16 18.8 12 19.95C8 18.8 5 15.9 5 12V6.55Z" fill="#fff" stroke="#fff" stroke-width="5" stroke-linejoin="round"/>"##
);
shape!(
    DROP,
    "shape-drop",
    r##"<path d="M12 2.9C12 2.9 19.5 10.2 19.5 15A7.5 7.5 0 0 1 4.5 15C4.5 10.2 12 2.9 12 2.9Z" fill="#fff" stroke="#fff" stroke-width="2" stroke-linejoin="round"/>"##
);

fn outline(shape: Shape) -> &'static Icon {
    match shape {
        Shape::Round => &ROUND,
        Shape::Square => &SQUARE,
        Shape::Triangle => &TRIANGLE,
        Shape::Flower => &FLOWER,
        Shape::Hexagon => &HEXAGON,
        Shape::Pebble => &PEBBLE,
        Shape::Gem => &GEM,
        Shape::Pill => &PILL,
        Shape::Diamond => &DIAMOND,
        Shape::Cloud => &CLOUD,
        Shape::Shield => &SHIELD,
        Shape::Drop => &DROP,
    }
}

/// Where the eyes sit, as a fraction of the height: lower in shapes that are wider below.
fn eye_line(shape: Shape) -> f32 {
    match shape {
        Shape::Triangle | Shape::Drop => 0.62,
        Shape::Cloud | Shape::Pebble => 0.56,
        Shape::Gem => 0.55,
        Shape::Shield => 0.45,
        _ => 0.5,
    }
}

// A blink when the pointer arrives on an avatar, the same in every client: each eye closes to a
// dot as tall as it is wide, about its middle, then opens again, 140 ms in all. Closing takes
// `CLOSE`; opening starts `OPENS_AT` after the start and takes `OPEN`.
const CLOSE: f32 = 0.06;
const OPENS_AT: Duration = Duration::from_millis(70);
const OPEN: f32 = 0.07;

/// One avatar's eyelids: the top halves' offset and the bottom halves'.
type Lids = [Live<[f32; 2]>; 2];

/// Each avatar on screen has lids of its own, so only the one under the pointer blinks. They're
/// kept from one build of the view to the next (a rebuild during a blink would otherwise bind new
/// ones and cut it short), told apart by look, size and the order they're built in.
#[derive(Default)]
struct Faces {
    still: bool,
    lids: HashMap<(Look, u32, u32), Lids>,
    /// How many avatars of each look and size this build has drawn so far.
    drawn: HashMap<(Look, u32), u32>,
    used: HashSet<(Look, u32, u32)>,
}

thread_local! {
    // Paint state, not app state: only the hover handlers below move the lids.
    static FACES: RefCell<Faces> = RefCell::new(Faces::default());
}

/// Called as the view starts building: whether to keep avatars from blinking (the window's Reduce
/// Motion; Rune would only turn a blink into a jump shut and back, so it's left out), and a fresh
/// count of the avatars drawn, letting go of lids no avatar used last time.
pub fn begin_view(reduce_motion: bool) {
    FACES.with(|faces| {
        let mut faces = faces.borrow_mut();
        let Faces { still, lids, drawn, used } = &mut *faces;
        *still = reduce_motion;
        lids.retain(|key, _| used.contains(key));
        used.clear();
        drawn.clear();
    });
}

/// The lids for the next avatar of this look and size, and whether it may blink.
fn lids(look: Look, size: f32) -> (Lids, bool) {
    FACES.with(|faces| {
        let mut faces = faces.borrow_mut();
        let n = faces.drawn.entry((look, size.to_bits())).or_insert(0);
        let key = (look, size.to_bits(), *n);
        *n += 1;
        faces.used.insert(key);
        let lids = faces.lids.entry(key).or_insert_with(|| [Live::new([0.0, 0.0]), Live::new([0.0, 0.0])]).clone();
        (lids, !faces.still)
    })
}

/// An agent drawn from its look.
pub fn look(look: Look, size: f32) -> El {
    let (w, h) = ((size * 0.085).max(1.5), (size * 0.2).max(3.0));
    let gap = size * 0.14;
    let top = size * eye_line(look.shape) - h / 2.0;
    let left = size / 2.0 - gap / 2.0 - w;
    // An eye is drawn as two halves, each clipped to its own half, that slide towards the middle
    // to close it, so a blink keeps the eye's round ends: Rune can pulse an offset, not a height.
    // The halves meet on a whole point, so no seam shows between them at rest.
    let mid = (top + h / 2.0).round();
    let (upper, lower) = (mid - top, top + h - mid);
    let shut = [(upper - w / 2.0).max(0.0), (lower - w / 2.0).max(0.0)];
    let ([lid_top, lid_bottom], blinks) = lids(look, size);
    let lid = |live: &Live<[f32; 2]>| {
        live.smooth_with(Curve::tween(CLOSE, Easing::EASE_IN)).rest_with(Curve::tween(OPEN, Easing::EASE_OUT))
    };
    let color = eye_color(look.color);
    let pill = || el().size(w, h).radius(w / 2.0).fill(color);
    let eye = |x: f32| {
        [
            el().size(w, upper)
                .clip_rounded(0.0)
                .absolute(x, top)
                .child(pill().absolute(0.0, 0.0).live_offset(lid(&lid_top))),
            el().size(w, lower)
                .clip_rounded(0.0)
                .absolute(x, mid)
                .child(pill().absolute(0.0, -upper).live_offset(lid(&lid_bottom))),
        ]
    };
    let mut out = el()
        .size(size, size)
        .child(icon(outline(look.shape), size).color(swatch_color(look.color)).absolute(0.0, 0.0))
        .children(eye(left))
        .children(eye(left + w + gap));
    if blinks {
        // Hover-change handlers never take the hit, so a row the avatar sits in keeps its own
        // hover and presses; the blink changes only live values, so the view isn't rebuilt.
        out = out.on_hover_change_any(move |inside, tx| {
            if inside {
                lid_top.pulse([0.0, shut[0]], [0.0, 0.0], OPENS_AT);
                lid_bottom.pulse([0.0, -shut[1]], [0.0, 0.0], OPENS_AT);
            }
            tx.live_only();
        });
    }
    out
}

/// The look of the agent with this id: its own, or the one its id gives (a deleted agent's).
pub fn look_of(app: &App, agent: AgentId) -> Look {
    app.core.agent(agent).map_or_else(|| Look::for_id(agent.0), |a| a.look())
}

/// An agent's avatar, by id.
pub fn agent(app: &App, id: AgentId, size: f32) -> El {
    look(look_of(app, id), size)
}

pub fn person_color(person: PersonId) -> Color {
    const HUES: [f32; 8] = [255.0, 150.0, 45.0, 320.0, 285.0, 130.0, 15.0, 350.0];
    let seed = person.0.wrapping_mul(7).wrapping_add(3);
    let hue = HUES[usize::try_from(seed.rem_euclid(HUES.len() as i64)).unwrap_or(0)];
    oklch(0.64, 0.17, hue)
}

/// The first letter of a name, as a capital.
fn initial(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect())
}

/// A person's round avatar.
pub fn person(id: PersonId, name: &str, size: f32, k: &Kit) -> El {
    round(person_color(id), name, size, k)
}

/// The person at this computer, who has no id.
pub fn you(size: f32, k: &Kit) -> El {
    round(k.c.text_muted, &rtveli_i18n::tr("You"), size, k)
}

fn round(color: Color, name: &str, size: f32, k: &Kit) -> El {
    let mut style = k.ty.ui_medium;
    style.size = (size * 0.46).round();
    style.weight = 650.0;
    row()
        .size(size, size)
        .radius(size / 2.0)
        .fill(color)
        .center()
        .child(text(initial(name)).font(style).color(Color::WHITE))
}

/// An agent with its status in the corner, ringed in the background it sits on.
pub fn agent_with_status(app: &App, id: AgentId, status: Status, size: f32, ring: Color, k: &Kit) -> El {
    let badge = (size * 0.36).max(8.0);
    let color = if status == Status::Idle { k.c.text_faint } else { status_color(status, k) };
    el().size(size, size).child(agent(app, id, size)).child(
        el().size(badge, badge)
            .radius(badge / 2.0)
            .fill(color)
            .border(2.0, ring)
            .absolute(size - badge + 2.0, size - badge + 2.0),
    )
}

/// Avatars overlapping left to right, with "+N" past those shown.
pub fn stack(avatars: Vec<El>, total: usize, size: f32, k: &Kit) -> El {
    let mut out = row().center_y();
    let shown = avatars.len();
    for (i, avatar) in avatars.into_iter().enumerate() {
        out = out.child(if i == 0 { avatar } else { avatar.ml(-size * 0.25) });
    }
    if total > shown {
        out = out.child(text(format!("+{}", total - shown)).font(k.ty.small).color(k.c.text_muted).ml(4.0));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_are_the_first_letter_or_digit() {
        assert_eq!(initial("ada"), "A");
        assert_eq!(initial("  @linus"), "L");
        assert_eq!(initial("3po"), "3");
        assert_eq!(initial(""), "?");
    }

    #[test]
    fn every_shape_and_swatch_draws() {
        for shape in Shape::ALL {
            let body = outline(shape).body;
            assert!(body.contains("currentColor"), "{shape:?} is drawn in its swatch");
            assert!(body.contains("<linearGradient") && body.contains("<radialGradient"), "{shape:?} is shaded");
            assert!(body.contains(r#"mask="url(#m)""#), "{shape:?} is shaded only inside itself");
        }
        for swatch in Swatch::ALL {
            assert!(swatch_color(swatch).a > 0.0, "{swatch:?}");
        }
    }
}
