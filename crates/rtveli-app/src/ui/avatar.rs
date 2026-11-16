//! Avatars. An agent is a little character: a shape in a colour with two eyes, as chosen when it
//! was made ([`Look`]), or as its id gives when it wasn't. A person is a round tile with their
//! initial.

use rtveli_core::Status;
use rtveli_core::model::{AgentId, Look, PersonId, Shape, Swatch};
use rune::{Color, El, Icon, el, icon, oklch, row, text};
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

macro_rules! shape {
    ($name:ident, $id:literal, $body:literal) => {
        static $name: Icon = Icon { name: $id, view: 24.0, body: $body };
    };
}

shape!(ROUND, "shape-round", r#"<circle cx="12" cy="12" r="11" fill="currentColor"/>"#);
shape!(SQUARE, "shape-square", r#"<rect x="1.5" y="1.5" width="21" height="21" rx="6.5" fill="currentColor"/>"#);
shape!(
    TRIANGLE,
    "shape-triangle",
    r#"<path d="M12 3.5L21.5 20H2.5Z" fill="currentColor" stroke="currentColor" stroke-width="4" stroke-linejoin="round"/>"#
);
shape!(
    FLOWER,
    "shape-flower",
    r#"<circle cx="7.5" cy="7.5" r="5.8" fill="currentColor"/><circle cx="16.5" cy="7.5" r="5.8" fill="currentColor"/><circle cx="7.5" cy="16.5" r="5.8" fill="currentColor"/><circle cx="16.5" cy="16.5" r="5.8" fill="currentColor"/><circle cx="12" cy="12" r="6" fill="currentColor"/>"#
);
shape!(
    HEXAGON,
    "shape-hexagon",
    r#"<path d="M12 2.5L20.5 7.25V16.75L12 21.5L3.5 16.75V7.25Z" fill="currentColor" stroke="currentColor" stroke-width="3" stroke-linejoin="round"/>"#
);
shape!(PEBBLE, "shape-pebble", r#"<ellipse cx="12" cy="13" rx="11" ry="9.5" fill="currentColor"/>"#);
shape!(
    GEM,
    "shape-gem",
    r#"<path d="M12 2.5L21.5 9.4L17.9 20.5H6.1L2.5 9.4Z" fill="currentColor" stroke="currentColor" stroke-width="3" stroke-linejoin="round"/>"#
);
shape!(PILL, "shape-pill", r#"<rect x="0.5" y="5.5" width="23" height="13" rx="6.5" fill="currentColor"/>"#);
shape!(
    DIAMOND,
    "shape-diamond",
    r#"<path d="M12 2.5L21.5 12L12 21.5L2.5 12Z" fill="currentColor" stroke="currentColor" stroke-width="3" stroke-linejoin="round"/>"#
);
shape!(
    CLOUD,
    "shape-cloud",
    r#"<circle cx="7" cy="14" r="6.5" fill="currentColor"/><circle cx="17" cy="14" r="6.5" fill="currentColor"/><circle cx="12" cy="9" r="7" fill="currentColor"/><rect x="7" y="13" width="10" height="7.5" fill="currentColor"/>"#
);
shape!(
    SHIELD,
    "shape-shield",
    r#"<path d="M12 2.5L20.5 5.5V12C20.5 16.6 16.9 20.2 12 21.5C7.1 20.2 3.5 16.6 3.5 12V5.5Z" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"#
);
shape!(
    DROP,
    "shape-drop",
    r#"<path d="M12 1.5C12 1.5 20.5 9.8 20.5 15A8.5 8.5 0 0 1 3.5 15C3.5 9.8 12 1.5 12 1.5Z" fill="currentColor"/>"#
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

/// An agent drawn from its look.
pub fn look(look: Look, size: f32) -> El {
    let (w, h) = ((size * 0.085).max(1.5), (size * 0.2).max(3.0));
    let gap = size * 0.14;
    let top = size * eye_line(look.shape) - h / 2.0;
    let left = size / 2.0 - gap / 2.0 - w;
    let eye = |x: f32| el().size(w, h).radius(w / 2.0).fill(eye_color(look.color)).absolute(x, top);
    el().size(size, size)
        .child(icon(outline(look.shape), size).color(swatch_color(look.color)).absolute(0.0, 0.0))
        .child(eye(left))
        .child(eye(left + w + gap))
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
            assert!(outline(shape).body.contains("currentColor"), "{shape:?}");
        }
        for swatch in Swatch::ALL {
            assert!(swatch_color(swatch).a > 0.0, "{swatch:?}");
        }
    }
}
