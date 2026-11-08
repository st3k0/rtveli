//! What turns spent (the `usage` ledger) and what models cost (`prices`).

use rtveli_model::{AgentId, ChannelId, MessageId, ModelPrice, Spend, Timestamp, Tokens};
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
}
