//! Connecting the window to an Rtveli server.

use rtveli_i18n::{mark, tr};
use rune::{El, text};
use rune_kit::{Kit, TextInput};

use super::form;
use crate::app::App;

pub fn view(app: &App, k: &Kit) -> El {
    let form = &app.connect;
    let link = TextInput::new(&form.link)
        .placeholder("https://rtveli.example.com/#token=…")
        .label(tr("Invite link"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.connect.link)
        .on_submit(|s: &mut App, _| s.connect())
        .build(k)
        .key("connect-link");
    let about = tr("Work with your team's agents on their server. The agents there run on the server's plans; \
                    this computer's agents stop while you're connected. Disconnect in Settings to come back.");
    let mut fields = vec![
        text(about).font(k.ty.ui).color(k.c.text_muted).wrap().w_full(),
        form::field(
            mark("Invite link"),
            mark("The link the server's owner gave you. It signs you in, so keep it private."),
            link,
            k,
        ),
    ];
    if let Some(error) = &form.error {
        fields.push(form::error("connect-error", error, k));
    }
    fields.push(form::actions("connect", mark("Connect"), App::connect, app.selected.is_some(), None, k));
    form::page("connect", mark("Connect to a server"), fields, k)
}
