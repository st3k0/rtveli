//! What turns spent (the `usage` ledger) and what models cost (`prices`).

use rtveli_model::{AgentId, Budget, ChannelId, Limit, MessageId, ModelPrice, Spend, Timestamp, Tokens};
use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// One turn's spending, as recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageRecord {
    pub agent: AgentId,
    /// As it was named then: the ledger outlives agents.
    pub agent_name: String,
    pub channel: ChannelId,
    /// The turn's last message, which shows it.
    pub message: Option<MessageId>,
    /// The provider's id ("claude_code") and the model it ran ("default" when unknown).
    pub provider: String,
    pub model: String,
    pub spend: Spend,
    pub at: Timestamp,
}

fn db(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn count(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

impl Store {
    pub fn record_usage(&self, record: &UsageRecord) -> Result<()> {
        let tokens = record.spend.tokens;
        self.conn
            .prepare_cached(
                "INSERT INTO usage (agent_id, agent_name, channel_id, message_id, provider, model, input, output, cached,
                 cost_micros, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?
            .execute(params![
                record.agent.0,
                record.agent_name,
                record.channel.0,
                record.message.map(|m| m.0),
                record.provider,
                record.model,
                db(tokens.input),
                db(tokens.output),
                db(tokens.cached),
                record.spend.cost_micros.map(db),
                record.at.0
            ])?;
        Ok(())
    }

    /// The turns recorded since `since`, oldest first.
    pub fn usage_since(&self, since: Timestamp) -> Result<Vec<UsageRecord>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT agent_id, agent_name, channel_id, message_id, provider, model, input, output, cached, cost_micros, at
             FROM usage WHERE at >= ?1 ORDER BY at",
        )?;
        let rows = stmt.query_map(params![since.0], |row| {
            Ok(UsageRecord {
                agent: AgentId(row.get(0)?),
                agent_name: row.get(1)?,
                channel: ChannelId(row.get(2)?),
                message: row.get::<_, Option<i64>>(3)?.map(MessageId),
                provider: row.get(4)?,
                model: row.get(5)?,
                spend: Spend {
                    tokens: Tokens {
                        input: count(row.get(6)?),
                        output: count(row.get(7)?),
                        cached: count(row.get(8)?),
                    },
                    cost_micros: row.get::<_, Option<i64>>(9)?.map(count),
                },
                at: Timestamp(row.get(10)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn prices(&self) -> Result<Vec<ModelPrice>> {
        let mut stmt = self.conn.prepare_cached("SELECT model, input, output, cached FROM prices ORDER BY model")?;
        let rows = stmt.query_map([], |row| {
            Ok(ModelPrice { model: row.get(0)?, input: row.get(1)?, output: row.get(2)?, cached: row.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn price(&self, model: &str) -> Result<Option<ModelPrice>> {
        let price = self
            .conn
            .prepare_cached("SELECT model, input, output, cached FROM prices WHERE model = ?1")?
            .query_row(params![model], |row| {
                Ok(ModelPrice { model: row.get(0)?, input: row.get(1)?, output: row.get(2)?, cached: row.get(3)? })
            })
            .optional()?;
        Ok(price)
    }

    pub fn set_price(&self, price: &ModelPrice) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO prices (model, input, output, cached) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(model) DO UPDATE SET input = ?2, output = ?3, cached = ?4",
            )?
            .execute(params![price.model, price.input, price.output, price.cached])?;
        Ok(())
    }

    pub fn remove_price(&self, model: &str) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM prices WHERE model = ?1")?.execute(params![model])?;
        Ok(())
    }

    /// Give the turns of `price`'s model that have no cost one, at that price: the turns recorded
    /// before the model was priced. Turns that already cost something keep it. Answers how many
    /// it priced.
    pub fn price_unpriced(&mut self, price: &ModelPrice) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let unpriced: Vec<(i64, Tokens)> = {
            let mut stmt = tx.prepare_cached(
                "SELECT id, input, output, cached FROM usage WHERE model = ?1 AND cost_micros IS NULL",
            )?;
            let rows = stmt.query_map(params![price.model], |row| {
                let tokens =
                    Tokens { input: count(row.get(1)?), output: count(row.get(2)?), cached: count(row.get(3)?) };
                Ok((row.get(0)?, tokens))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        {
            let mut update = tx.prepare_cached("UPDATE usage SET cost_micros = ?2 WHERE id = ?1")?;
            for (id, tokens) in &unpriced {
                update.execute(params![id, db(price.cost_micros(*tokens))])?;
            }
        }
        tx.commit()?;
        Ok(unpriced.len())
    }

    /// What everyone spent from `from` up to, not including, `to`.
    pub fn spent_between(&self, from: Timestamp, to: Timestamp) -> Result<Spend> {
        let spent = self
            .conn
            .prepare_cached(
                "SELECT SUM(input), SUM(output), SUM(cached), SUM(cost_micros) FROM usage WHERE at >= ?1 AND at < ?2",
            )?
            .query_row(params![from.0, to.0], summed)?;
        Ok(spent)
    }

    /// What `agent` (or, `None`, everyone) spent since `since`.
    pub fn spent_since(&self, agent: Option<AgentId>, since: Timestamp) -> Result<Spend> {
        let spent = match agent {
            Some(agent) => self
                .conn
                .prepare_cached(
                    "SELECT SUM(input), SUM(output), SUM(cached), SUM(cost_micros) FROM usage WHERE agent_id = ?1 AND at >= ?2",
                )?
                .query_row(params![agent.0, since.0], summed)?,
            None => self
                .conn
                .prepare_cached("SELECT SUM(input), SUM(output), SUM(cached), SUM(cost_micros) FROM usage WHERE at >= ?1")?
                .query_row(params![since.0], summed)?,
        };
        Ok(spent)
    }

    /// Every budget: the workspace's, then agents' by id.
    pub fn budgets(&self) -> Result<Vec<Budget>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT agent_id, kind, amount FROM budgets ORDER BY agent_id IS NOT NULL, agent_id")?;
        let rows = stmt.query_map([], |r| {
            let amount = count(r.get(2)?);
            let limit =
                if r.get::<_, String>(1)? == "dollars" { Limit::Dollars(amount) } else { Limit::Tokens(amount) };
            Ok(Budget { agent: r.get::<_, Option<i64>>(0)?.map(AgentId), limit })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Set a budget, replacing the one for the same agent (or the workspace's).
    pub fn set_budget(&self, budget: &Budget) -> Result<()> {
        let (kind, amount) = match budget.limit {
            Limit::Tokens(n) => ("tokens", n),
            Limit::Dollars(n) => ("dollars", n),
        };
        self.conn
            .prepare_cached(
                "INSERT INTO budgets (scope, agent_id, kind, amount) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(scope) DO UPDATE SET kind = ?3, amount = ?4",
            )?
            .execute(params![scope(budget.agent), budget.agent.map(|a| a.0), kind, db(amount)])?;
        Ok(())
    }

    pub fn remove_budget(&self, agent: Option<AgentId>) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM budgets WHERE scope = ?1")?.execute(params![scope(agent)])?;
        Ok(())
    }
}

/// A `SUM(input), SUM(output), SUM(cached), SUM(cost_micros)` row as a spend: no rows are no
/// tokens, and no cost unless some row had one.
fn summed(r: &rusqlite::Row<'_>) -> rusqlite::Result<Spend> {
    Ok(Spend {
        tokens: Tokens {
            input: count(r.get::<_, Option<i64>>(0)?.unwrap_or(0)),
            output: count(r.get::<_, Option<i64>>(1)?.unwrap_or(0)),
            cached: count(r.get::<_, Option<i64>>(2)?.unwrap_or(0)),
        },
        cost_micros: r.get::<_, Option<i64>>(3)?.map(count),
    })
}

/// A budget's key: the workspace's, or an agent's.
fn scope(agent: Option<AgentId>) -> String {
    agent.map_or_else(|| "workspace".to_string(), |a| format!("agent:{}", a.0))
}
