//! The ready-made workflows the start chooser offers, in the person's language. The core keeps
//! them (`rtveli_core::workflow_file::workflow_templates`) with English titles; their words here
//! are keyed by the same English, so they reach the locale template. Step texts are instructions
//! for agents and stay as written.

use rtveli_core::workflow_file::{Template, workflow_templates};
use rtveli_i18n::{mark, tr};

/// A template as the chooser shows it.
pub struct Offered {
    pub template: Template,
    pub title: String,
    pub description: String,
}

/// Every template, in the core's order, with its words translated.
pub fn templates() -> Vec<Offered> {
    workflow_templates()
        .into_iter()
        .map(|template| {
            let (title, description) = match words(&template.id) {
                Some((title, description)) => (tr(title), tr(description)),
                // One the app doesn't know yet says what the core says.
                None => (template.title.clone(), template.description.clone()),
            };
            Offered { template, title, description }
        })
        .collect()
}

/// The template with `id`.
pub fn template(id: &str) -> Option<Offered> {
    templates().into_iter().find(|t| t.template.id == id)
}

/// A template's title and line, by its id, as the core writes them.
fn words(id: &str) -> Option<(&'static str, &'static str)> {
    Some(match id {
        "weekly-notes" => {
            (mark("Weekly notes"), mark("An agent writes the week's notes, you approve them, it posts them."))
        }
        "answer-issues" => {
            (mark("Answer new issues"), mark("An agent drafts a reply to each new issue for you to approve."))
        }
        "review-prs" => (
            mark("Review each pull request"),
            mark("A reviewer looks at each new pull request and says what it finds."),
        ),
        "release" => (mark("Release"), mark("Fix, review, approve, deploy. You start it when you're ready.")),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words here are keyed by the core's English: a template whose title changed there would
    /// show untranslated.
    #[test]
    fn every_templates_words_match_the_cores() {
        for template in workflow_templates() {
            let Some((title, description)) = words(&template.id) else { panic!("no words for {}", template.id) };
            assert_eq!((title, description), (template.title.as_str(), template.description.as_str()));
        }
    }
}
