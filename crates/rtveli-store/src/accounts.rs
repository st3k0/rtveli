//! Accounts added to providers, each provider's in the order they're used.

use rtveli_model::{Account, AccountError, AccountId, ProviderKind, SignIn};
use rusqlite::params;

use crate::{Result, Store, StoreError, unique_or};

fn kind_of(id: &str) -> Option<ProviderKind> {
    ProviderKind::ALL.into_iter().find(|k| k.id() == id)
}

fn taken(kind: ProviderKind, name: &str) -> impl FnOnce() -> StoreError {
    let (provider, name) = (kind.label().to_string(), name.to_string());
    move || StoreError::Account(AccountError::Taken { provider, name })
}

impl Store {
    /// Every account, each provider's in order.
    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut stmt =
            self.conn.prepare_cached("SELECT id, kind, name, sign_in FROM accounts ORDER BY kind, position, id")?;
        let rows = stmt.query_map([], |row| {
            Ok((AccountId(row.get(0)?), row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, kind, name, sign_in) = row?;
            // A provider this build doesn't know (written by a newer one) has no use here.
            let Some(kind) = kind_of(&kind) else { continue };
            out.push(Account { id, kind, name, sign_in: serde_json::from_str(&sign_in)? });
        }
        Ok(out)
    }

    /// Add an account after its provider's others.
    pub fn add_account(&self, kind: ProviderKind, name: &str, sign_in: &SignIn) -> Result<AccountId> {
        self.conn
            .prepare_cached(
                "INSERT INTO accounts (kind, name, sign_in, position)
                 SELECT ?1, ?2, ?3, COALESCE(MAX(position) + 1, 0) FROM accounts WHERE kind = ?1",
            )?
            .execute(params![kind.id(), name, serde_json::to_string(sign_in)?])
            .map_err(|e| unique_or(e, taken(kind, name)))?;
        Ok(AccountId(self.conn.last_insert_rowid()))
    }

    /// Change an account's name and how it signs in.
    pub fn update_account(&self, account: &Account) -> Result<()> {
        let changed = self
            .conn
            .prepare_cached("UPDATE accounts SET name = ?2, sign_in = ?3 WHERE id = ?1")?
            .execute(params![account.id.0, account.name, serde_json::to_string(&account.sign_in)?])
            .map_err(|e| unique_or(e, taken(account.kind, &account.name)))?;
        if changed == 0 {
            return Err(StoreError::Account(AccountError::NoSuchAccount));
        }
        Ok(())
    }

    /// Remove an account. Sessions saved on it can't be picked up any more (another account may
    /// get its id later); notes kept with them stay.
    pub fn delete_account(&mut self, account: AccountId) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.prepare_cached("DELETE FROM accounts WHERE id = ?1")?.execute([account.0])?;
        tx.prepare_cached("UPDATE sessions SET session_id = '', account = NULL WHERE account = ?1")?
            .execute([account.0])?;
        tx.prepare_cached("UPDATE thread_sessions SET session_id = '', account = NULL WHERE account = ?1")?
            .execute([account.0])?;
        tx.commit()?;
        Ok(())
    }

    /// Put a provider's accounts in this order.
    pub fn order_accounts(&mut self, order: &[AccountId]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (position, id) in order.iter().enumerate() {
            tx.prepare_cached("UPDATE accounts SET position = ?2 WHERE id = ?1")?
                .execute(params![id.0, i64::try_from(position).unwrap_or(i64::MAX)])?;
        }
        tx.commit()?;
        Ok(())
    }
}
