//! What turns spend: each turn's tokens, priced where its model has a price, recorded in the
//! ledger and shown on the turn's last message; and the report Usage, on the rail, shows.

use std::collections::HashMap;

use rtveli_model::{DaySpend, ModelPrice, ModelShare, Share, Spend, Timestamp, UsageReport};
use rtveli_store::UsageRecord;

use super::Core;
use super::turns::SessionKey;
use crate::command::CoreError;

/// How many days the report covers, today included.
pub const REPORT_DAYS: i64 = 30;

impl Core {
    /// The turn that just ended spent its tokens: price them, mark its last message and record
    /// them. A turn that reported nothing records nothing.
    pub(super) fn record_spend(&mut self, key: SessionKey) {
        let Some(live) = self.live.get_mut(&key) else { return };
        let tokens = std::mem::take(&mut live.tokens);
        if tokens.is_empty() {
            return;
        }
        let after = live.seen;
        // A model picked for this turn alone answered it, and is priced as itself.
        let picked = live.turn_model.clone();
        let Some(mut record) = self.priced(key.agent, key.channel, tokens, picked.clone()) else { return };
        record.message =
            self.conversations.get_mut(&key.channel).and_then(|c| c.mark_spent(key.agent, after, record.spend, picked));
        if let Err(e) = self.store.record_usage(&record) {
            tracing::error!("could not record a turn's spending: {e}");
        }
    }

    /// What `tokens` an agent's turn in `channel` spent cost, priced as the model that answered
    /// (`picked` for this turn alone, else the agent's), as a ledger entry for no message yet.
    pub(super) fn priced(
        &self,
        agent: rtveli_model::AgentId,
        channel: rtveli_model::ChannelId,
        tokens: rtveli_model::Tokens,
        picked: Option<String>,
    ) -> Option<UsageRecord> {
        let agent = self.agent(agent)?;
        let provider = self.provider_of(agent);
        // A provider left on its own choice of model: priced per provider, not all at once.
        let model = match picked.or_else(|| provider.model().filter(|m| !m.is_empty()).map(String::from)) {
            Some(model) => model,
            None => format!("{}/default", provider.kind().id()),
        };
        let price = self.store.price(&model).unwrap_or_else(|e| {
            tracing::warn!("could not read a price: {e}");
            None
        });
        let cost_micros = match (&price, provider.kind()) {
            (Some(price), _) => Some(price.cost_micros(tokens)),
            // Ollama runs on this computer: free.
            (None, rtveli_model::ProviderKind::Ollama) => Some(0),
            (None, _) => None,
        };
        Some(UsageRecord {
            agent: agent.id,
            agent_name: agent.name().to_string(),
            channel,
            message: None,
            provider: provider.kind().id().to_string(),
            model,
            spend: Spend { tokens, cost_micros },
            at: Timestamp::now(),
        })
    }

    /// Record a turn's spending as of `at`, priced as turns are, without a turn: for previews.
    pub fn record_spend_at(
        &mut self,
        agent: rtveli_model::AgentId,
        channel: rtveli_model::ChannelId,
        tokens: rtveli_model::Tokens,
        at: Timestamp,
    ) -> Result<(), CoreError> {
        let agent = self.agent(agent).cloned().ok_or(rtveli_store::StoreError::NoSuchAgent(agent))?;
        let provider = self.provider_of(&agent).clone();
        let model = match provider.model().filter(|m| !m.is_empty()) {
            Some(model) => model.to_string(),
            None => format!("{}/default", provider.kind().id()),
        };
        let cost_micros = self.store.price(&model)?.map(|p| p.cost_micros(tokens));
        let record = UsageRecord {
            agent: agent.id,
            agent_name: agent.name().to_string(),
            channel,
            message: None,
            provider: provider.kind().id().to_string(),
            model,
            spend: Spend { tokens, cost_micros },
            at,
        };
        Ok(self.store.record_usage(&record)?)
    }

    /// What was spent in the last [`REPORT_DAYS`] days, day by day (in the workspace's time
    /// zone), by agent, channel and model.
    pub fn usage_report(&self) -> Result<UsageReport, CoreError> {
        let today = Timestamp::now().0;
        let day_of = |at: i64| -> Option<jiff::civil::Date> {
            Some(jiff::Timestamp::from_millisecond(at).ok()?.to_zoned_datetime(self.tz.clone()).date())
        };
        let Some(last) = day_of(today) else { return Ok(UsageReport::default()) };
        let first = last.checked_sub(jiff::Span::new().days(REPORT_DAYS - 1)).unwrap_or(last);
        let since = first.to_zoned_datetime(self.tz.clone()).map(|z| z.timestamp().as_millisecond()).unwrap_or(0);
        let records = self.store.usage_since(Timestamp(since))?;

        let mut days: Vec<DaySpend> = (0..REPORT_DAYS)
            .filter_map(|i| first.checked_add(jiff::Span::new().days(i)).ok())
            .map(|d| DaySpend { day: d.strftime("%b %-d").to_string(), spend: Spend::default() })
            .collect();
        let mut agents: HashMap<i64, Share> = HashMap::new();
        let mut channels: HashMap<i64, Share> = HashMap::new();
        let mut models: HashMap<(String, String), Spend> = HashMap::new();
        let mut total = Spend::default();
        for record in &records {
            let spend = record.spend;
            total.add(spend);
            if let Some(day) = day_of(record.at.0)
                && let Ok(span) = first.until(day)
                && let Some(slot) = usize::try_from(span.get_days()).ok().and_then(|i| days.get_mut(i))
            {
                slot.spend.add(spend);
            }
            let agent = agents.entry(record.agent.0).or_insert_with(|| Share {
                id: self.agent(record.agent).map(|a| a.id.0),
                name: self.agent(record.agent).map_or(record.agent_name.clone(), |a| a.name().to_string()),
                spend: Spend::default(),
            });
            agent.spend.add(spend);
            let channel = channels.entry(record.channel.0).or_insert_with(|| Share {
                id: self.channel(record.channel).map(|c| c.id.0),
                name: self.channel(record.channel).map_or_else(|| "A deleted channel".into(), |c| c.name().to_string()),
                spend: Spend::default(),
            });
            channel.spend.add(spend);
            models.entry((record.provider.clone(), record.model.clone())).or_default().add(spend);
        }
        let prices = self.store.prices()?;
        let price_of = |model: &str| prices.iter().find(|p| p.model == model).cloned();
        let most = |a: &Spend, b: &Spend| b.tokens.total().cmp(&a.tokens.total());
        let mut agents: Vec<Share> = agents.into_values().collect();
        agents.sort_by(|a, b| most(&a.spend, &b.spend));
        let mut channels: Vec<Share> = channels.into_values().collect();
        channels.sort_by(|a, b| most(&a.spend, &b.spend));
        let mut models: Vec<ModelShare> = models
            .into_iter()
            .map(|((provider, model), spend)| ModelShare { price: price_of(&model), provider, model, spend })
            .collect();
        models.sort_by(|a, b| most(&a.spend, &b.spend));
        let budgets = self.budget_states()?;
        Ok(UsageReport { days, agents, channels, models, total, prices, budgets })
    }

    /// Price `model`'s tokens from now on (dollars per million); turns already recorded keep
    /// what they cost.
    pub(super) fn set_price(&mut self, price: &ModelPrice) -> Result<(), CoreError> {
        if !price.is_valid() {
            return Err(CoreError::BadPrice);
        }
        Ok(self.store.set_price(&ModelPrice { model: price.model.trim().to_string(), ..price.clone() })?)
    }

    pub(super) fn remove_price(&mut self, model: &str) -> Result<(), CoreError> {
        Ok(self.store.remove_price(model)?)
    }
}
