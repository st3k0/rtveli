//! A server's people, in Settings → Workspace: who's on it, and for its owners, inviting someone
//! (a link shown once, to copy and send) and removing someone (pressed twice).

use rtveli_core::Place;
use rtveli_core::model::{Person, PersonId};
use rune::{TextEdit, Tx};

use super::App;

/// The people list and the invite form. Fetched when the Workspace part opens, and after each
/// change; another owner's changes show the next time it opens.
#[derive(Default)]
pub struct People {
    pub people: Vec<Person>,
    pub name: TextEdit,
    /// The latest invite: their name and link. It's shown only until the part closes.
    pub invited: Option<(String, String)>,
    /// The person whose Remove was pressed once, waiting for the second press.
    pub confirm_remove: Option<PersonId>,
    pub error: Option<String>,
}

/// What `copied` holds once an invite link is copied.
pub const INVITE_COPIED: &str = "invite-link";

impl App {
    /// Fetch the server's people afresh, forgetting a shown invite. Nothing on this computer.
    pub fn load_people(&mut self) {
        self.people = People::default();
        if !matches!(self.core.place(), Place::Server { .. }) {
            return;
        }
        match self.core.team() {
            Ok(people) => self.people.people = people,
            Err(e) => self.people.error = Some(e.to_string()),
        }
    }

    /// Invite the person named in the form; their link shows until the part closes.
    pub fn invite(&mut self) {
        let name = self.people.name.text.trim().to_string();
        match self.core.invite_member(&name) {
            Ok((person, link)) => {
                self.people.name = TextEdit::default();
                self.people.invited = Some((person.name, link));
                self.people.error = None;
                self.copied = None;
                self.refresh_people();
            }
            Err(e) => self.people.error = Some(e.to_string()),
        }
    }

    pub fn copy_invite(&mut self, tx: &mut Tx) {
        if let Some((_, link)) = self.people.invited.clone() {
            self.copy(INVITE_COPIED.into(), &link, tx);
        }
    }

    /// The first press asks; the second removes them, and their link stops working.
    pub fn remove_person(&mut self, person: PersonId) {
        if self.people.confirm_remove != Some(person) {
            self.people.confirm_remove = Some(person);
            return;
        }
        self.people.confirm_remove = None;
        match self.core.remove_member(person) {
            Ok(()) => {
                self.people.error = None;
                self.refresh_people();
            }
            Err(e) => self.people.error = Some(e.to_string()),
        }
    }

    /// The list again, keeping the form and a shown invite.
    fn refresh_people(&mut self) {
        match self.core.team() {
            Ok(people) => self.people.people = people,
            Err(e) => self.people.error = Some(e.to_string()),
        }
    }
}
