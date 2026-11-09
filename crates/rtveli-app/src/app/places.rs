//! Where the window's workspace comes from: this computer's [`Core`], or a server through
//! [`Remote`]. The link to a server is remembered in the data folder, so the next start goes
//! back there.

use std::fs;
use std::io;
use std::path::PathBuf;

use rtveli_core::{Core, Wake, Workspace, demo, paths};
use rtveli_remote::{Link, Remote};

use rtveli_i18n::trf;

use super::prefs::Prefs;

/// The file that holds the server's link, token included: readable by its owner only.
const LINK_FILE: &str = "server-link";
/// Present when the person turned notifications off, before preferences had a file of their own.
const NOTIFICATIONS_OFF_FILE: &str = "notifications-off";
/// The window's preferences.
const PREFS_FILE: &str = "prefs.json";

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

    /// The server the window was connected to last, if any.
    pub fn saved_link(&self) -> Option<Link> {
        let text = fs::read_to_string(self.data.join(LINK_FILE)).ok()?;
        Link::parse(&text).ok()
    }

    pub fn save_link(&self, link: &Link) -> io::Result<()> {
        fs::create_dir_all(&self.data)?;
        let path = self.data.join(LINK_FILE);
        fs::write(&path, link.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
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
}
