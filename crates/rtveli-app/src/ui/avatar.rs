//! Avatars: an agent is a coloured tile with its initial, a person a round one. The colour comes
//! from the id, so an agent looks the same everywhere and across restarts.

use rtveli_core::Status;
use rtveli_core::model::{AgentId, PersonId};
use rune::{Color, El, el, oklch, row, text};
use rune_kit::Kit;

use super::status_color;

/// Hues far enough apart to tell agents apart at a glance, in a lightness that carries white text.
const HUES: [f32; 8] = [265.0, 150.0, 45.0, 320.0, 200.0, 95.0, 15.0, 285.0];

pub fn agent_color(agent: AgentId) -> Color {
    tint(agent.0)
}

pub fn person_color(person: PersonId) -> Color {
    tint(person.0.wrapping_mul(7).wrapping_add(3))
}

fn tint(seed: i64) -> Color {
    let hue = HUES[usize::try_from(seed.rem_euclid(HUES.len() as i64)).unwrap_or(0)];
    oklch(0.64, 0.13, hue)
}

/// The first letter of a name, as a capital.
fn initial(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect())
}

/// An agent's tile.
pub fn agent(id: AgentId, name: &str, size: f32, k: &Kit) -> El {
    tile(agent_color(id), name, size, size * 0.3, k)
}

/// A person's round avatar.
pub fn person(id: PersonId, name: &str, size: f32, k: &Kit) -> El {
    tile(person_color(id), name, size, size / 2.0, k)
}

/// The person at this computer, who has no id.
pub fn you(size: f32, k: &Kit) -> El {
    tile(k.c.text_muted, "You", size, size / 2.0, k)
}

fn tile(color: Color, name: &str, size: f32, radius: f32, k: &Kit) -> El {
    let mut style = k.ty.ui_medium;
    style.size = (size * 0.46).round();
    style.weight = 650.0;
    row()
        .size(size, size)
        .radius(radius)
        .fill(color)
        .center()
        .child(text(initial(name)).font(style).color(Color::WHITE))
}

/// An agent's tile with its status in the corner, ringed in the background it sits on.
pub fn agent_with_status(id: AgentId, name: &str, status: Status, size: f32, ring: Color, k: &Kit) -> El {
    let badge = (size * 0.36).max(8.0);
    let color = if status == Status::Idle { k.c.text_faint } else { status_color(status, k) };
    el().size(size, size).child(agent(id, name, size, k)).child(
        el().size(badge, badge)
            .radius(badge / 2.0)
            .fill(color)
            .border(2.0, ring)
            .absolute(size - badge + 2.0, size - badge + 2.0),
    )
}

/// Avatars overlapping left to right, each ringed so the edges read, with "+N" past `most`.
pub fn stack(avatars: Vec<El>, total: usize, size: f32, ring: Color, k: &Kit) -> El {
    let mut out = row().center_y();
    let shown = avatars.len();
    for (i, avatar) in avatars.into_iter().enumerate() {
        let framed = row().radius(size * 0.36).border(2.0, ring).child(avatar);
        out = out.child(if i == 0 { framed } else { framed.ml(-size * 0.3) });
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
    fn an_agent_keeps_its_colour() {
        assert_eq!(agent_color(AgentId(3)), agent_color(AgentId(3)));
        assert_ne!(agent_color(AgentId(1)), agent_color(AgentId(2)));
    }
}
