use std::collections::HashMap;

use rtveli_model::{AgentId, Channel, ChannelId, ChannelKind, ChannelSpec, Timestamp};
use rusqlite::{OptionalExtension, Transaction, params};

use crate::{Result, Store, StoreError, unique_or};

impl Store {
    /// Every channel with its members: group channels first (by name), then direct ones (in
    /// agent order).
    pub fn channels(&self) -> Result<Vec<Channel>> {
        let mut members: HashMap<i64, Vec<AgentId>> = HashMap::new();
        let mut stmt = self
            .conn
            .prepare_cached("SELECT channel_id, agent_id FROM channel_members ORDER BY channel_id, position")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (channel, agent) = row?;
            members.entry(channel).or_default().push(AgentId(agent));
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, kind, name, topic, lead_id FROM channels
             ORDER BY kind = 'direct', CASE WHEN kind = 'group' THEN name END, agent_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })?;
        rows.map(|row| {
            let (id, kind, name, topic, lead) = row?;
            let members = members.remove(&id).unwrap_or_default();
            // A lead who left the channel no longer leads it.
            let lead = lead.map(AgentId).filter(|l| members.contains(l));
            Ok(Channel {
                id: ChannelId(id),
                kind: if kind == "direct" { ChannelKind::Direct } else { ChannelKind::Group },
                spec: ChannelSpec { name, topic, members, lead },
            })
        })
        .collect()
    }

    pub fn channel(&self, id: ChannelId) -> Result<Channel> {
        self.channels()?.into_iter().find(|c| c.id == id).ok_or(StoreError::NoSuchChannel(id))
    }

    /// The agent's direct channel.
    pub fn direct_channel(&self, agent: AgentId) -> Result<ChannelId> {
        self.conn
            .prepare_cached("SELECT id FROM channels WHERE agent_id = ?1")?
            .query_row([agent.0], |r| r.get(0))
            .optional()?
            .map(ChannelId)
            .ok_or(StoreError::NoSuchAgent(agent))
    }

    pub fn create_channel(&mut self, spec: &ChannelSpec) -> Result<Channel> {
        let now = Timestamp::now().0;
        let tx = self.conn.transaction()?;
        tx.prepare_cached(
            "INSERT INTO channels (kind, name, topic, lead_id, created_at, updated_at) VALUES ('group', ?1, ?2, ?3, ?4, ?4)",
        )?
        .execute(params![spec.name, spec.topic, spec.lead.map(|l| l.0), now])
        .map_err(|e| unique_or(e, || StoreError::ChannelNameTaken(spec.name.clone())))?;
        let id = ChannelId(tx.last_insert_rowid());
        set_members(&tx, id, &spec.members)?;
        tx.commit()?;
        Ok(Channel { id, kind: ChannelKind::Group, spec: spec.clone() })
    }

    /// Rename a group channel, change its topic, or change who is in it.
    pub fn update_channel(&mut self, id: ChannelId, spec: &ChannelSpec) -> Result<Channel> {
        self.ensure_group(id)?;
        let tx = self.conn.transaction()?;
        tx.prepare_cached("UPDATE channels SET name = ?2, topic = ?3, lead_id = ?4, updated_at = ?5 WHERE id = ?1")?
            .execute(params![id.0, spec.name, spec.topic, spec.lead.map(|l| l.0), Timestamp::now().0])
            .map_err(|e| unique_or(e, || StoreError::ChannelNameTaken(spec.name.clone())))?;
        tx.prepare_cached("DELETE FROM channel_members WHERE channel_id = ?1")?.execute([id.0])?;
        set_members(&tx, id, &spec.members)?;
        tx.commit()?;
        Ok(Channel { id, kind: ChannelKind::Group, spec: spec.clone() })
    }

    /// Delete a group channel and its history.
    pub fn delete_channel(&self, id: ChannelId) -> Result<()> {
        self.ensure_group(id)?;
        self.conn.prepare_cached("DELETE FROM channels WHERE id = ?1")?.execute([id.0])?;
        Ok(())
    }

    fn ensure_group(&self, id: ChannelId) -> Result<()> {
        let kind: Option<String> = self
            .conn
            .prepare_cached("SELECT kind FROM channels WHERE id = ?1")?
            .query_row([id.0], |r| r.get(0))
            .optional()?;
        match kind.as_deref() {
            None => Err(StoreError::NoSuchChannel(id)),
            Some("direct") => Err(StoreError::DirectChannel),
            Some(_) => Ok(()),
        }
    }
}

fn set_members(tx: &Transaction<'_>, channel: ChannelId, members: &[AgentId]) -> Result<()> {
    let mut stmt = tx
        .prepare_cached("INSERT OR IGNORE INTO channel_members (channel_id, agent_id, position) VALUES (?1, ?2, ?3)")?;
    for (position, agent) in members.iter().enumerate() {
        stmt.execute(params![channel.0, agent.0, position as i64]).map_err(|e| match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::ConstraintViolation) => StoreError::NoSuchAgent(*agent),
            _ => e.into(),
        })?;
    }
    Ok(())
}
