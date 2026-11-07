//! How an agent looks and how hard it thinks: chosen when it's made, shown wherever it appears.
//!
//! These are names, not colours or drawings; each client draws them its own way.

use serde::{Deserialize, Serialize};

/// An agent's avatar: a shape in a colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Look {
    pub shape: Shape,
    pub color: Swatch,
}

impl Look {
    /// A look for an agent that wasn't given one, the same every time for the same id.
    pub fn for_id(id: i64) -> Look {
        let n = usize::try_from(id.rem_euclid(1 << 16)).unwrap_or(0);
        // Colours step through the palette's brighter half first; shapes go round at their own pace.
        Look { shape: Shape::ALL[n % Shape::ALL.len()], color: Swatch::ALL[(n * 5) % Swatch::ALL.len()] }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Round,
    Square,
    Triangle,
    Flower,
    Hexagon,
    Pebble,
    Gem,
    Pill,
    Diamond,
    Cloud,
    Shield,
    Drop,
}

impl Shape {
    pub const ALL: [Shape; 12] = [
        Shape::Round,
        Shape::Square,
        Shape::Triangle,
        Shape::Flower,
        Shape::Hexagon,
        Shape::Pebble,
        Shape::Gem,
        Shape::Pill,
        Shape::Diamond,
        Shape::Cloud,
        Shape::Shield,
        Shape::Drop,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Shape::Round => "Round",
            Shape::Square => "Square",
            Shape::Triangle => "Triangle",
            Shape::Flower => "Flower",
            Shape::Hexagon => "Hexagon",
            Shape::Pebble => "Pebble",
            Shape::Gem => "Gem",
            Shape::Pill => "Pill",
            Shape::Diamond => "Diamond",
            Shape::Cloud => "Cloud",
            Shape::Shield => "Shield",
            Shape::Drop => "Drop",
        }
    }
}

/// The colours an agent can be: a bright row, then a deeper one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Swatch {
    #[default]
    Violet,
    Red,
    Orange,
    Amber,
    Lime,
    Green,
    Teal,
    Sky,
    Blue,
    Navy,
    Indigo,
    Purple,
    Magenta,
    Pink,
    Wine,
    Brown,
    Sand,
    Gray,
}

impl Swatch {
    pub const ALL: [Swatch; 18] = [
        Swatch::Violet,
        Swatch::Red,
        Swatch::Orange,
        Swatch::Amber,
        Swatch::Lime,
        Swatch::Green,
        Swatch::Teal,
        Swatch::Sky,
        Swatch::Blue,
        Swatch::Navy,
        Swatch::Indigo,
        Swatch::Purple,
        Swatch::Magenta,
        Swatch::Pink,
        Swatch::Wine,
        Swatch::Brown,
        Swatch::Sand,
        Swatch::Gray,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Swatch::Violet => "Violet",
            Swatch::Red => "Red",
            Swatch::Orange => "Orange",
            Swatch::Amber => "Amber",
            Swatch::Lime => "Lime",
            Swatch::Green => "Green",
            Swatch::Teal => "Teal",
            Swatch::Sky => "Sky",
            Swatch::Blue => "Blue",
            Swatch::Navy => "Navy",
            Swatch::Indigo => "Indigo",
            Swatch::Purple => "Purple",
            Swatch::Magenta => "Magenta",
            Swatch::Pink => "Pink",
            Swatch::Wine => "Wine",
            Swatch::Brown => "Brown",
            Swatch::Sand => "Sand",
            Swatch::Gray => "Gray",
        }
    }
}

/// How hard the agent thinks before answering, where its provider lets you choose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    Low,
    Medium,
    #[default]
    High,
    Max,
}

impl Effort {
    pub const ALL: [Effort; 4] = [Effort::Low, Effort::Medium, Effort::High, Effort::Max];

    pub fn label(self) -> &'static str {
        match self {
            Effort::Low => "Low",
            Effort::Medium => "Medium",
            Effort::High => "High",
            Effort::Max => "Max",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_without_a_look_get_a_steady_one() {
        assert_eq!(Look::for_id(7), Look::for_id(7));
        assert_ne!(Look::for_id(1), Look::for_id(2));
        assert_eq!(Look::for_id(-3), Look::for_id(-3));
    }

    #[test]
    fn looks_and_effort_read_as_words() {
        let look = Look { shape: Shape::Gem, color: Swatch::Teal };
        assert_eq!(serde_json::to_string(&look).unwrap(), r#"{"shape":"gem","color":"teal"}"#);
        assert_eq!(serde_json::to_string(&Effort::Max).unwrap(), r#""max""#);
    }
}
