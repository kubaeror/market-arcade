use crate::world::World;

use super::replay::{EventLogError, ReplayLog, value_fingerprint};

impl ReplayLog {
    pub(super) fn prune_to_caps(&mut self) -> Result<usize, EventLogError> {
        if self.entries.len() <= self.max_entries && self.total_bytes <= self.max_bytes {
            return Ok(0);
        }
        let target_len = if self.entries.len() > self.max_entries {
            self.max_entries
                .saturating_mul(3)
                .div_ceil(4)
                .clamp(1, self.max_entries)
        } else {
            self.entries.len().saturating_sub(1).max(1)
        };
        let mut dropped = 0usize;
        while (self.entries.len() > self.max_entries || self.total_bytes > self.max_bytes)
            && self.entries.len() > 1
            && (self.entries.len() > target_len || self.total_bytes > self.max_bytes)
        {
            let entry = self.entries.remove(0);
            let bytes = serde_json::to_vec(&entry)
                .map_err(|err| EventLogError::Serialization(err.to_string()))?
                .len();
            self.total_bytes = self.total_bytes.saturating_sub(bytes);
            let delta = entry
                .delta
                .as_ref()
                .ok_or(EventLogError::MissingDelta { seq: entry.seq })?;
            if delta.base_revision != self.checkpoint_revision {
                return Err(EventLogError::ChainGap {
                    expected: self.checkpoint_revision,
                    actual: delta.base_revision,
                });
            }
            World::apply_delta_value(&mut self.checkpoint_value, delta).map_err(|err| {
                EventLogError::CorruptLog {
                    message: err.to_string(),
                }
            })?;
            self.checkpoint_revision = delta.revision;
            self.checkpoint_tick = entry.tick;
            self.projection.remove_entry(&entry);
            dropped = dropped.saturating_add(1);
        }
        if dropped > 0 {
            self.checkpoint_fingerprint = value_fingerprint(&self.checkpoint_value)?;
            self.projection.fix_first_revision(&self.entries);
        }
        Ok(dropped)
    }
}
