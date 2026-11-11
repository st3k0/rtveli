//! The first start on this computer: which agent programs are installed and signed in, the one
//! to start with, and a demo agent to try Rtveli with before choosing.

use rtveli_core::model::{AgentSpec, Look, Provider, ProviderKind, Shape, Swatch};
use rtveli_core::{Command, Outcome, Place, demo, paths};
use rtveli_i18n::trf;
use rune::TextEdit;

use super::App;

/// The demo agent's name.
const DEMO_AGENT: &str = "Demo";

impl App {
    /// No agents yet, on this computer: the agent page shows the checklist.
    pub fn first_run(&self) -> bool {
        self.core.agents().is_empty() && matches!(self.core.place(), Place::Here)
    }

    /// Check each agent program in the background, once: the window starts this on a first run.
    pub fn check_programs(&mut self) {
        for provider in ProviderKind::ALL.into_iter().filter(|k| k.is_program()) {
            if self.core.provider_check(provider).is_none()
                && !self.core.checking_provider(provider)
                && let Err(e) = self.core.execute(Command::CheckProvider { provider })
            {
                tracing::warn!("could not check {}: {e}", provider.label());
            }
        }
    }

    /// Check every agent program again, as Check again asks.
    pub fn recheck_programs(&mut self) {
        for provider in ProviderKind::ALL.into_iter().filter(|k| k.is_program()) {
            if !self.core.checking_provider(provider)
                && let Err(e) = self.core.execute(Command::CheckProvider { provider })
            {
                tracing::warn!("could not check {}: {e}", provider.label());
            }
        }
    }

    /// Start the new agent on this program.
    pub fn use_provider(&mut self, kind: ProviderKind) {
        let fields = &mut self.agent_editor.provider;
        fields.kind = kind;
        fields.model = TextEdit::default();
        self.agent_editor.picker = None;
    }

    /// A scripted teammate that answers like an agent, spending no plan: this program run as
    /// the demo agent. Its chat opens.
    pub fn make_demo_agent(&mut self) {
        let program = match std::env::current_exe() {
            Ok(program) => program,
            Err(e) => {
                self.agent_editor.error =
                    Some(trf("Could not find Rtveli's own program: {error}", &[("error", &e.to_string())]));
                return;
            }
        };
        let spec = AgentSpec {
            name: DEMO_AGENT.into(),
            instructions: "You show how Rtveli works. You're scripted, so you only pretend to change files.".into(),
            provider: Provider::Custom { command: format!("\"{}\" {}", program.display(), demo::AGENT_FLAG) },
            folder: paths::agents_folder().join(DEMO_AGENT),
            look: Some(Look { shape: Shape::Flower, color: Swatch::Violet }),
            ..AgentSpec::default()
        };
        match self.core.execute(Command::CreateAgent { spec }) {
            Ok(Outcome::AgentCreated(agent)) => {
                // The demo agent stands in for the form's: what was typed there isn't asked about.
                self.form_done();
                self.open_agent(agent);
            }
            Ok(_) => {}
            Err(e) => self.agent_editor.error = Some(e.to_string()),
        }
    }
}
