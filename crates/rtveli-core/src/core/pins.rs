//! Pinned chats: each reader's own (a person on a server, or `None`: the person at this
//! computer), in the order they pinned them, so they follow that person to every client.

use std::collections::HashMap;

use rtveli_model::{ChannelId, PersonId};
use rtveli_store::{Store, StoreError};

use super::Core;
use crate::CoreError;

/// Every reader's pins, from the store.
pub(super) fn load(store: &Store) -> Result<HashMap<Option<PersonId>, Vec<ChannelId>>, StoreError> {
    let mut pins: HashMap<Option<PersonId>, Vec<ChannelId>> = HashMap::new();
    for (reader, channel) in store.pins()? {
        pins.entry(reader).or_default().push(channel);
    }
    Ok(pins)
}

impl Core {
    /// The chats `reader` pinned, in the order they pinned them.
    pub fn pinned_for(&self, reader: Option<PersonId>) -> &[ChannelId] {
        self.pins.get(&reader).map_or(&[], Vec::as_slice)
    }

    pub(super) fn pin_chat(&mut self, channel: ChannelId, pinned: bool) -> Result<(), CoreError> {
        self.channel(channel).ok_or(StoreError::NoSuchChannel(channel))?;
        let reader = self.reader();
        let pins = self.pins.entry(reader).or_default();
        if pins.contains(&channel) == pinned {
            return Ok(());
        }
        if pinned {
            self.store.pin(reader, channel)?;
            pins.push(channel);
        } else {
            self.store.unpin(reader, channel)?;
            pins.retain(|&c| c != channel);
        }
        Ok(())
    }
}
