//! Where the window's workspace comes from: this computer's [`Core`], or a server through
//! [`Remote`]. The link to a server is remembered in the data folder, so the next start goes
//! back there.

use std::fs;
use std::io;
use std::path::PathBuf;

use rtveli_core::{Core, Wake, Workspace, demo, paths};
use rtveli_remote::{Link, Remote};

/// The file that holds the server's link, token included: readable by its owner only.
const LINK_FILE: &str = "server-link";
/// Present when the person turned notifications off.
const NOTIFICATIONS_OFF_FILE: &str = "notifications-off";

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

    /// Whether the person wants notifications (on unless turned off).
    pub fn notifications(&self) -> bool {
        !self.data.join(NOTIFICATIONS_OFF_FILE).exists()
    }

    pub fn set_notifications(&self, on: bool) {
        let path = self.data.join(NOTIFICATIONS_OFF_FILE);
        let kept = if on {
            fs::remove_file(&path).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        } else {
            fs::create_dir_all(&self.data).and_then(|()| fs::write(&path, ""))
        };
        if let Err(e) = kept {
            tracing::warn!("could not keep the notifications choice: {e}");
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
            format!("Could not open your data at {}: {e}. Nothing you do now will be saved.", path.display())
        })?;
        let mut problem = enable_team_tools(&mut core).err();
        if self.demo {
            let seeded = std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| demo::seed(&mut core, &exe, &self.data.join("agents")).map_err(|e| e.to_string()));
            if let Err(e) = seeded {
                problem = Some(format!("Could not set up the demo: {e}"));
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
    let program = std::env::current_exe().map_err(|e| format!("Team tools are off: {e}"))?;
    core.enable_team_tools(program, vec![MCP_FLAG.into()])
        .map_err(|e| format!("Team tools are off, so agents can't hand off work: {e}"))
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
