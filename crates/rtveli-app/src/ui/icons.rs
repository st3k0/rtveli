//! Rtveli's own line icons, for the rail and the settings page: drawn on a 24-point grid with
//! 1.7-point strokes, in the style of the kit's glyphs.

use rune::Icon;

macro_rules! line_icon {
    ($name:ident, $id:literal, $paths:literal) => {
        pub static $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                r#"<path d=""#,
                $paths,
                r#"" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#
            ),
        };
    };
}

// Conversations: a speech bubble.
line_icon!(
    CHATS,
    "rail-chats",
    "M4.5 6.5A2.5 2.5 0 0 1 7 4H17A2.5 2.5 0 0 1 19.5 6.5V13.5A2.5 2.5 0 0 1 17 16H11L7 19.5V16A2.5 2.5 0 0 1 4.5 13.5Z M8.5 9H15.5 M8.5 12H13"
);
// Agents: a little character with an antenna.
line_icon!(
    AGENTS,
    "rail-agents",
    "M6 9.5A2.5 2.5 0 0 1 8.5 7H15.5A2.5 2.5 0 0 1 18 9.5V16.5A2.5 2.5 0 0 1 15.5 19H8.5A2.5 2.5 0 0 1 6 16.5Z M12 7V4.5 M10 12V13.5 M14 12V13.5 M3.5 12V14 M20.5 12V14"
);
// Workflows: steps joined into a flow.
line_icon!(
    WORKFLOWS,
    "rail-workflows",
    "M5 4.5H9V8.5H5Z M15 15.5H19V19.5H15Z M7 8.5V11.5A2 2 0 0 0 9 13.5H15A2 2 0 0 1 17 15.5 M15 6.5H19 M17 4.5V8.5"
);
// Settings: a gear.
line_icon!(
    SETTINGS,
    "rail-settings",
    "M12 9.2A2.8 2.8 0 1 0 12 14.8A2.8 2.8 0 1 0 12 9.2Z M10.6 3.5H13.4L13.9 5.8L15.8 6.9L18 6.1L19.4 8.5L17.7 10.1V12.3L19.4 13.9L18 16.3L15.8 15.5L13.9 16.6L13.4 18.9H10.6L10.1 16.6L8.2 15.5L6 16.3L4.6 13.9L6.3 12.3V10.1L4.6 8.5L6 6.1L8.2 6.9L10.1 5.8Z"
);
// A new agent: a plus.
line_icon!(PLUS, "rail-plus", "M12 5V19 M5 12H19");
// A new channel: a hash.
line_icon!(HASH, "rail-hash", "M9.5 4L8 20 M16 4L14.5 20 M5 9H19.5 M4.5 15H19");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_drawn_with_the_current_colour() {
        for icon in [&CHATS, &AGENTS, &WORKFLOWS, &SETTINGS, &PLUS, &HASH] {
            assert!(icon.body.contains("currentColor") && icon.body.starts_with("<path"), "{}", icon.name);
        }
    }
}
// Attach: a paper clip.
line_icon!(
    PAPERCLIP,
    "attach",
    "M15.5 7.5L9.2 13.8A1.9 1.9 0 0 0 11.9 16.5L18.2 10.2A3.9 3.9 0 0 0 12.7 4.7L6.4 11A5.9 5.9 0 0 0 14.7 19.3L20 14"
);
// Tasks: a board's columns of cards.
line_icon!(
    TASKS,
    "rail-tasks",
    "M4.5 5H9.5A1 1 0 0 1 10.5 6V18A1 1 0 0 1 9.5 19H4.5A1 1 0 0 1 3.5 18V6A1 1 0 0 1 4.5 5Z M14.5 5H19.5A1 1 0 0 1 20.5 6V13A1 1 0 0 1 19.5 14H14.5A1 1 0 0 1 13.5 13V6A1 1 0 0 1 14.5 5Z"
);
