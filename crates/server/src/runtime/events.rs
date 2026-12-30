//! Runtime event broadcast and event-log command recording.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use engine::event_log::{AccountDelta, CommandLogMeta, MAX_EVENT_LOG_ACCOUNT_DELTAS};
use engine::world::{World, WorldDelta, WorldMarker};
use serde_json::Value;
use tracing::warn;

use crate::runtime::state::RuntimeState;

impl RuntimeState {
    /// Broadcasts an SSE event payload; ignored when no clients are connected.
    /// The hub assigns the epoch-qualified monotonic event id and retains the
    /// event for replay; the legacy raw channel is also fed for existing tests.
    pub fn broadcast(&self, event: Value) {
        self.observability.metrics().record_broadcast();
        self.event_hub.publish(event.clone());
        let _ = self.events.send(event);
    }

    pub(crate) fn event_log_head_revision(&self) -> u64 {
        self.event_log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .head_revision()
    }

    pub(crate) fn event_log_base_world(
        &self,
        base_revision: u64,
        world: &World,
        marker: &WorldMarker,
    ) -> Option<World> {
        let marker_matches = self
            .event_log_marker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            == Some(marker);
        (self.event_log_head_revision() != base_revision || !marker_matches).then(|| world.clone())
    }

    fn bot_actor_for_id(world: &World, id: &str) -> Option<String> {
        world
            .bots
            .bots
            .values()
            .find(|bot| bot.actor_id == id || bot.id == id)
            .map(|bot| bot.actor_id.clone())
    }

    fn infer_event_venue(delta: &WorldDelta) -> Option<&'static str> {
        for (field, venue) in [
            ("market", "market"),
            ("vault", "vault"),
            ("quiet", "quiet"),
            ("exchange", "exchange"),
            ("wanted", "wanted"),
            ("lots", "lots"),
            ("predictions", "predictions"),
            ("credit", "credit"),
            ("office", "office"),
            ("games", "games"),
            ("active_session", "session"),
            ("speed", "session"),
            ("operator_paused", "operator"),
            ("profiles", "profiles"),
            ("ledger", "economy"),
        ] {
            if delta.sets.contains_key(field) || delta.removes.iter().any(|key| key == field) {
                return Some(venue);
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(crate) fn record_event_log_command(
        &self,
        command: &str,
        explicit_meta: Option<&CommandLogMeta>,
        base_revision: u64,
        base_world: Option<&World>,
        base_next_ledger_id: u64,
        base_next_tape_id: u64,
        delta: Option<&WorldDelta>,
        after_world: &World,
    ) {
        let Some(delta) = delta else {
            return;
        };
        let account_deltas: Vec<AccountDelta> =
            if let Some(meta) = explicit_meta.filter(|meta| !meta.account_deltas.is_empty()) {
                meta.account_deltas.clone()
            } else {
                after_world
                    .ledger
                    .iter()
                    .filter(|entry| entry.id >= base_next_ledger_id)
                    .take(MAX_EVENT_LOG_ACCOUNT_DELTAS)
                    .map(|entry| {
                        AccountDelta::new(
                            &entry.profile_id,
                            entry.wallet,
                            entry.kind,
                            entry.amount_cents,
                            entry.balance_after_cents,
                        )
                    })
                    .collect()
            };
        let mut refs = BTreeMap::new();
        let mut fields: Vec<String> = delta
            .sets
            .keys()
            .chain(delta.removes.iter())
            .cloned()
            .collect();
        fields.sort();
        fields.dedup();
        if !fields.is_empty() {
            refs.insert("fields".to_string(), fields.join(","));
        }
        if let Some(first) = account_deltas.first() {
            refs.insert("profile_id".to_string(), first.profile_id.clone());
        }
        let mut account_id = explicit_meta
            .and_then(|meta| meta.account_id.clone())
            .or_else(|| account_deltas.first().map(|delta| delta.profile_id.clone()));
        let mut agent_id = explicit_meta.and_then(|meta| meta.agent_id.clone());
        if agent_id.is_none() {
            for delta in &account_deltas {
                if let Some(actor) = Self::bot_actor_for_id(after_world, &delta.profile_id) {
                    agent_id = Some(actor);
                    break;
                }
            }
        }
        let mut venue = explicit_meta
            .and_then(|meta| meta.venue.clone())
            .or_else(|| Self::infer_event_venue(delta).map(str::to_string));
        let mut sku_slots = 0usize;
        for tape in after_world
            .tape
            .entries
            .iter()
            .filter(|entry| entry.id >= base_next_tape_id)
        {
            if venue.is_none() {
                venue = Some(tape.venue.as_str().to_string());
            }
            if account_id.is_none() {
                account_id = (!tape.buyer_id.is_empty())
                    .then(|| tape.buyer_id.clone())
                    .or_else(|| (!tape.seller_id.is_empty()).then(|| tape.seller_id.clone()));
            }
            if agent_id.is_none() {
                agent_id = Self::bot_actor_for_id(after_world, &tape.buyer_id)
                    .or_else(|| Self::bot_actor_for_id(after_world, &tape.seller_id));
            }
            if sku_slots < 4 && !tape.sku.is_empty() {
                let key = if sku_slots == 0 {
                    "sku".to_string()
                } else {
                    format!("sku_{}", sku_slots + 1)
                };
                refs.entry(key).or_insert_with(|| tape.sku.clone());
                sku_slots = sku_slots.saturating_add(1);
            }
        }
        if let Some(meta) = explicit_meta {
            for (key, value) in &meta.refs {
                refs.insert(key.clone(), value.clone());
            }
        }
        if !refs.contains_key("base_id")
            && let Some((_, sku)) = refs
                .iter()
                .find(|(key, _)| key.as_str() == "sku" || key.starts_with("sku_"))
            && let Some(meta) = after_world.catalog.sku(sku)
            && !meta.base_id.is_empty()
        {
            refs.insert("base_id".to_string(), meta.base_id.clone());
        }
        let final_command = explicit_meta
            .map(|meta| meta.command.trim())
            .filter(|value| !value.is_empty())
            .unwrap_or(command);
        let meta = CommandLogMeta {
            command: final_command.to_string(),
            agent_id,
            account_id,
            venue,
            amount_cents: explicit_meta.and_then(|meta| meta.amount_cents),
            refs,
            account_deltas,
        };
        let mut log = self
            .event_log
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(base) = base_world {
            if let Err(err) = log.rebase_to_world(base) {
                warn!(%err, "event log rebase failed");
                return;
            }
        } else if log.head_revision() != base_revision
            && let Err(err) = log.rebase_to_world(after_world)
        {
            warn!(%err, "event log rebase failed");
            return;
        }
        match log.record_command(&meta, delta, after_world) {
            Ok(_) => {
                *self
                    .event_log_marker
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) =
                    Some(after_world.persistence_marker());
            }
            Err(err) => {
                warn!(%err, command, "event log command capture failed");
            }
        }
    }

    pub(crate) fn log_command_name<'a>(
        explicit: Option<&'a str>,
        delta: Option<&WorldDelta>,
    ) -> &'a str {
        if let Some(command) = explicit {
            return command;
        }
        let Some(delta) = delta else {
            return "state.commit";
        };
        for (field, name) in [
            ("profiles", "profile.mutation"),
            ("market", "market.mutation"),
            ("vault", "vault.mutation"),
            ("quiet", "quiet.mutation"),
            ("exchange", "exchange.mutation"),
            ("wanted", "wanted.mutation"),
            ("lots", "lots.mutation"),
            ("predictions", "predictions.mutation"),
            ("credit", "credit.mutation"),
            ("ledger", "economy.ledger"),
            ("operator_paused", "operator.pause"),
            ("speed", "session.speed"),
        ] {
            if delta.sets.contains_key(field) || delta.removes.iter().any(|key| key == field) {
                return name;
            }
        }
        "state.commit"
    }
}
