//! Spending caps: the workspace's in a month, each agent's in a day, in the workspace's time
//! zone, against the usage ledger. An agent over one doesn't start its next turn: the work waits,
//! the channel says why once, and it goes on when the period turns over, the cap is raised or
//! removed, or someone lets one more turn through.

use std::time::{Duration, Instant};

use rtveli_model::{AgentId, Author, Budget, BudgetState, Limit, MessageBody, Spend, Timestamp};

use super::Core;
use super::turns::SessionKey;
use crate::command::CoreError;

/// How often held work looks again, for a day or month that turned over.
const RECHECK: Duration = Duration::from_secs(60);

impl Core {
    /// Why the agent can't start a turn now, if a budget is reached: its own daily one, or the
    /// workspace's monthly one.
    pub(super) fn budget_reached(&self, agent: AgentId) -> Option<String> {
        let budgets = match self.store.budgets() {
            Ok(budgets) => budgets,
            Err(e) => {
                tracing::warn!("could not read the budgets: {e}");
                return None;
            }
        };
        let name = self.agent_name(agent);
        for budget in budgets.iter().filter(|b| b.agent.is_none() || b.agent == Some(agent)) {
            let spent = self.spent_this_period(budget.agent);
            if budget.limit.reached(spent) {
                let whose = match budget.agent {
                    Some(_) => format!("{name} reached its daily budget"),
                    None => "The workspace reached its monthly budget".to_string(),
                };
                return Some(format!("{whose}: {} of {}.", budget.limit.spent_label(spent), budget.limit.label()));
            }
        }
        None
    }

    /// The agent's work waits on a budget: why, while it does.
    pub fn budget_hold(&self, agent: AgentId) -> Option<&str> {
        self.held.get(&agent).map(String::as_str)
    }

    /// Whether the agent may start a turn in `key`'s channel now. If not, it's held there, and the
    /// channel hears why the first time.
    pub(super) fn budget_allows(&mut self, key: SessionKey) -> bool {
        let Some(reason) = self.budget_reached(key.agent) else {
            self.held.remove(&key.agent);
            return true;
        };
        if self.continue_once.remove(&key.agent) {
            self.held.remove(&key.agent);
            return true;
        }
        self.hold_for_budget(key, reason);
        false
    }

    /// Hold the agent's work in `key`'s channel on a budget, for `reason`: the channel hears why
    /// the first time.
    pub(super) fn hold_for_budget(&mut self, key: SessionKey, reason: String) {
        if self.held.insert(key.agent, reason.clone()).is_none()
            && let Some(conversation) = self.conversations.get_mut(&key.at())
        {
            let text = format!(
                "{reason} What it was asked waits: raise the budget in Settings \u{2192} Usage, or let it continue once."
            );
            if let Err(e) = conversation.push(&self.store, Author::System, MessageBody::Notice { text }) {
                tracing::error!("could not store a notice: {e}");
            }
        }
    }

    /// Set a budget; work it held may go on now.
    pub(super) fn set_budget(&mut self, budget: Budget) -> Result<(), CoreError> {
        let amount = match budget.limit {
            Limit::Tokens(n) | Limit::Dollars(n) => n,
        };
        if amount == 0 {
            return Err(CoreError::BadBudget);
        }
        if let Some(agent) = budget.agent {
            self.agent(agent).ok_or(rtveli_store::StoreError::NoSuchAgent(agent))?;
        }
        self.store.set_budget(&budget)?;
        self.release_held();
        Ok(())
    }

    pub(super) fn remove_budget(&mut self, agent: Option<AgentId>) -> Result<(), CoreError> {
        self.store.remove_budget(agent)?;
        self.release_held();
        Ok(())
    }

    /// Let the agent start one more turn over its budget.
    pub(super) fn continue_once(&mut self, agent: AgentId) -> Result<(), CoreError> {
        self.agent(agent).ok_or(rtveli_store::StoreError::NoSuchAgent(agent))?;
        self.continue_once.insert(agent);
        if let Some(key) = self.waiting_keys(agent).into_iter().next() {
            self.start_next(key);
        }
        Ok(())
    }

    /// Every so often, and when budgets change: held work whose budget no longer holds it goes on.
    pub(super) fn recheck_budgets(&mut self) -> bool {
        if self.held.is_empty() || self.last_budget_check.is_some_and(|t| t.elapsed() < RECHECK) {
            return false;
        }
        self.release_held()
    }

    fn release_held(&mut self) -> bool {
        self.last_budget_check = Some(Instant::now());
        let held: Vec<AgentId> = self.held.keys().copied().collect();
        let mut any = false;
        for agent in held {
            if self.budget_reached(agent).is_some() {
                continue;
            }
            self.held.remove(&agent);
            for key in self.waiting_keys(agent) {
                self.start_next(key);
                any = true;
            }
        }
        any
    }

    /// The agent's channels with work waiting, or a compaction.
    fn waiting_keys(&self, agent: AgentId) -> Vec<SessionKey> {
        let mut keys: Vec<SessionKey> = self.queue.keys().filter(|k| k.agent == agent).copied().collect();
        for key in self.compactions_waiting(agent) {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        keys
    }

    /// Spent since the budget's period began: today for an agent's, this month for the
    /// workspace's.
    fn spent_this_period(&self, agent: Option<AgentId>) -> Spend {
        let now = jiff::Timestamp::now().to_zoned_datetime(self.tz.clone());
        let start = match agent {
            Some(_) => now.start_of_day(),
            None => now.first_of_month().and_then(|z| z.start_of_day()),
        };
        let since = start.map(|z| z.timestamp().as_millisecond()).unwrap_or(0);
        self.store.spent_since(agent, Timestamp(since)).unwrap_or_else(|e| {
            tracing::warn!("could not add up spending: {e}");
            Spend::default()
        })
    }

    /// Every budget with this period's spending, for the report.
    pub(super) fn budget_states(&self) -> Result<Vec<BudgetState>, CoreError> {
        Ok(self
            .store
            .budgets()?
            .into_iter()
            .map(|budget| BudgetState {
                name: budget.agent.map(|a| self.agent_name(a)),
                spent: self.spent_this_period(budget.agent),
                budget,
            })
            .collect())
    }
}
