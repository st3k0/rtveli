//! Asking a provider which models it offers before any agent has run on it: a session opened in
//! a scratch folder, closed as soon as it has said. No prompt is sent, so nothing is spent.

use rtveli_agents::{Launch, SessionEvent};
use rtveli_model::{Provider, ProviderKind};

use super::Core;
use crate::command::{CoreError, Outcome};

impl Core {
    /// Whether the provider's models are being asked for.
    pub fn loading_models(&self, kind: ProviderKind) -> bool {
        self.probes.contains_key(&kind)
    }

    /// Ask `kind` for its models, unless it has said already or is being asked. Chat-only and
    /// custom providers can't be asked without a model or command to start.
    pub(super) fn load_models(&mut self, kind: ProviderKind) -> Result<Outcome, CoreError> {
        if !self.models(kind).is_empty() || self.probes.contains_key(&kind) {
            return Ok(Outcome::Done);
        }
        let provider = match kind {
            ProviderKind::ClaudeCode => Provider::ClaudeCode { model: None },
            ProviderKind::Codex => Provider::Codex { model: None },
            ProviderKind::Gemini => Provider::Gemini { model: None },
            ProviderKind::Ollama | ProviderKind::OpenAi | ProviderKind::Custom => return Ok(Outcome::Done),
        };
        let folder = std::env::temp_dir().join("rtveli-models");
        std::fs::create_dir_all(&folder).map_err(|e| CoreError::Io(format!("{}: {e}", folder.display())))?;
        let launch = Launch::for_provider(&provider, &folder)?;
        let session = rtveli_agents::spawn(&launch, self.waker())
            .map_err(|e| CoreError::Io(format!("Could not start {}: {e}", kind.label())))?;
        tracing::info!(provider = kind.label(), "asking for models");
        self.probes.insert(kind, session);
        Ok(Outcome::Done)
    }

    /// Take in what the probes said; a probe ends once it has listed its models, opened its
    /// session without any, or failed. `true` when something changed.
    pub(super) fn poll_probes(&mut self) -> bool {
        let kinds: Vec<ProviderKind> = self.probes.keys().copied().collect();
        let mut changed = false;
        for kind in kinds {
            while let Some(event) = self.probes.get(&kind).and_then(|s| s.try_event()) {
                let done = match event {
                    SessionEvent::Models(models) => {
                        self.models.insert(kind, models);
                        true
                    }
                    SessionEvent::Ready { .. } | SessionEvent::Exited(_) => true,
                    SessionEvent::Error(e) => {
                        tracing::warn!(provider = kind.label(), "could not list models: {e}");
                        true
                    }
                    _ => false,
                };
                if done {
                    // Dropping the session stops the program.
                    self.probes.remove(&kind);
                    changed = true;
                    break;
                }
            }
        }
        changed
    }
}
