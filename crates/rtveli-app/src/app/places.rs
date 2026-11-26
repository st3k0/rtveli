//! Where the window's workspace comes from: this computer's [`Core`], or a server through
//! [`Remote`]. The link to a server is remembered in the data folder, so the next start goes
//! back there.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::PathBuf;

use rtveli_core::model::ChannelId;
use rtveli_core::{Core, Wake, Workspace, demo, paths};
use rtveli_remote::{Link, Remote};

use rtveli_i18n::trf;

use super::drafts::Draft;
use super::prefs::Prefs;

/// The file that holds the server's link, token included: readable by its owner only.
const LINK_FILE: &str = "server-link";
/// Present when the person turned notifications off, before preferences had a file of their own.
const NOTIFICATIONS_OFF_FILE: &str = "notifications-off";
/// The window's preferences.
const PREFS_FILE: &str = "prefs.json";
/// What was being written in each chat, by workspace: never synced, readable by its owner only.
const DRAFTS_FILE: &str = "drafts.json";

/// Every workspace's drafts, by workspace (see `App::drafts_key`), then by chat.
type AllDrafts = BTreeMap<String, BTreeMap<ChannelId, Draft>>;

/// The argument that makes `rtveli` the team tools' MCP server.
pub const MCP_FLAG: &str = "--mcp";

/// The data folder, and how to open what's in it.
#[derive(Clone, Debug)]
pub struct Places {
    data: PathBuf,
    demo: bool,
}

impl Places {
    pub fn new(data: PathBuf, demo: bool) -> Places {
        Places { data, demo }
    }

    /// The data folder.
    pub fn data(&self) -> &std::path::Path {
        &self.data
    }

    /// The window's preferences: the defaults when there are none yet or the file can't be read.
    /// Notifications turned off before preferences had a file stay off.
    pub fn prefs(&self) -> Prefs {
        let mut prefs = match fs::read_to_string(self.data.join(PREFS_FILE)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!("could not read the preferences, so they start over: {e}");
                Prefs::default()
            }),
            Err(_) => Prefs::default(),
        };
        if self.data.join(NOTIFICATIONS_OFF_FILE).exists() {
            prefs.notifications = false;
        }
        prefs
    }

    pub fn save_prefs(&self, prefs: &Prefs) {
        let kept = serde_json::to_string_pretty(prefs)
            .map_err(io::Error::other)
            .and_then(|text| fs::create_dir_all(&self.data).and_then(|()| fs::write(self.data.join(PREFS_FILE), text)));
        match kept {
            // The old marker has done its job once the file says the same.
            Ok(()) => {
                let _ = fs::remove_file(self.data.join(NOTIFICATIONS_OFF_FILE));
            }
            Err(e) => tracing::warn!("could not keep the preferences: {e}"),
        }
    }

    /// What was being written in `workspace`'s chats when they were last kept. None when there's
    /// no file yet; a file that can't be read is passed over, so the window starts without them.
    pub fn drafts(&self, workspace: &str) -> HashMap<ChannelId, Draft> {
        self.all_drafts().remove(workspace).map(|drafts| drafts.into_iter().collect()).unwrap_or_default()
    }

    fn all_drafts(&self) -> AllDrafts {
        match fs::read_to_string(self.data.join(DRAFTS_FILE)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!("could not read the drafts, so they start over: {e}");
                AllDrafts::new()
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => AllDrafts::new(),
            Err(e) => {
                tracing::warn!("could not read the drafts, so they start over: {e}");
                AllDrafts::new()
            }
        }
    }

    /// Keep `workspace`'s drafts in place of those kept before; other workspaces' stay.
    pub fn save_drafts(&self, workspace: &str, drafts: &HashMap<ChannelId, Draft>) {
        let mut all = self.all_drafts();
        if drafts.is_empty() {
            all.remove(workspace);
        } else {
            all.insert(workspace.to_string(), drafts.iter().map(|(c, d)| (*c, d.clone())).collect());
        }
        let kept = serde_json::to_string_pretty(&all)
            .map_err(io::Error::other)
            .and_then(|text| self.write_private(DRAFTS_FILE, &text));
        if let Err(e) = kept {
            tracing::warn!("could not keep the drafts: {e}");
        }
    }

    /// Write `name` in the data folder, readable by its owner only.
    fn write_private(&self, name: &str, text: &str) -> io::Result<()> {
        fs::create_dir_all(&self.data)?;
        let path = self.data.join(name);
        fs::write(&path, text)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    /// The server the window was connected to last, if any.
    pub fn saved_link(&self) -> Option<Link> {
        let text = fs::read_to_string(self.data.join(LINK_FILE)).ok()?;
        Link::parse(&text).ok()
    }

    pub fn save_link(&self, link: &Link) -> io::Result<()> {
        self.write_private(LINK_FILE, &link.to_string())
    }

    pub fn forget_link(&self) {
        let _ = fs::remove_file(self.data.join(LINK_FILE));
    }

    /// This computer's workspace, with the team tools (and the demo team, in the demo). A
    /// problem that leaves it usable comes back as the second value; one that doesn't, as `Err`.
    pub fn open_here(&self, wake: Wake) -> Result<(Core, Option<String>), String> {
        let path = self.data.join(paths::DATABASE_FILE);
        let mut core = Core::open(&path, wake).map_err(|e| {
            tracing::error!(path = %path.display(), "could not open the database: {e}");
            trf(
                "Could not open your data at {path}: {error}. Nothing you do now will be saved.",
                &[("path", &path.display().to_string()), ("error", &e.to_string())],
            )
        })?;
        let mut problem = enable_team_tools(&mut core).err();
        if self.demo {
            let seeded = std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| demo::seed(&mut core, &exe, &self.data.join("agents")).map_err(|e| e.to_string()));
            if let Err(e) = seeded {
                problem = Some(trf("Could not set up the demo: {error}", &[("error", &e)]));
            }
        }
        Ok((core, problem))
    }

    /// A server's workspace.
    pub fn open_server(&self, link: Link, wake: Wake) -> Result<Box<dyn Workspace>, String> {
        Remote::connect(link, wake).map(|r| Box::new(r) as Box<dyn Workspace>).map_err(|e| e.to_string())
    }
}

/// Agents get the team tools by starting this same program with `--mcp`.
fn enable_team_tools(core: &mut Core) -> Result<(), String> {
    let program =
        std::env::current_exe().map_err(|e| trf("Team tools are off: {error}", &[("error", &e.to_string())]))?;
    core.enable_team_tools(program, vec![MCP_FLAG.into()])
        .map_err(|e| trf("Team tools are off, so agents can't hand off work: {error}", &[("error", &e.to_string())]))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_link_is_remembered_privately_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let places = Places::new(dir.path().join("data"), false);
        assert!(places.saved_link().is_none());
        let link = Link::parse("https://rtveli.example.com/#token=ab12").unwrap();
        places.save_link(&link).unwrap();
        assert_eq!(places.saved_link(), Some(link));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join("data").join(LINK_FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        places.forget_link();
        assert!(places.saved_link().is_none());
    }

    #[test]
    fn drafts_are_kept_by_workspace_and_a_broken_file_starts_over() {
        let dir = tempfile::tempdir().unwrap();
        let places = Places::new(dir.path().join("data"), false);
        assert!(places.drafts("local").is_empty(), "no file yet");
        let draft = Draft { text: "Ship it on Friday".into(), ..Draft::default() };
        places.save_drafts("local", &HashMap::from([(ChannelId(3), draft.clone())]));
        let other = Draft { text: "Review it first".into(), ..Draft::default() };
        places.save_drafts("https://rtveli.example.com#2", &HashMap::from([(ChannelId(3), other.clone())]));
        assert_eq!(places.drafts("local"), HashMap::from([(ChannelId(3), draft)]));
        assert_eq!(places.drafts("https://rtveli.example.com#2"), HashMap::from([(ChannelId(3), other)]));
        let text = fs::read_to_string(dir.path().join("data").join(DRAFTS_FILE)).unwrap();
        let shape: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(shape["local"]["3"], serde_json::json!({ "text": "Ship it on Friday" }));

        places.save_drafts("local", &HashMap::new());
        assert!(places.drafts("local").is_empty(), "nothing left to keep");
        assert!(!places.drafts("https://rtveli.example.com#2").is_empty(), "another workspace's stay");

        fs::write(dir.path().join("data").join(DRAFTS_FILE), "{ not json").unwrap();
        assert!(places.drafts("local").is_empty());
    }
}
