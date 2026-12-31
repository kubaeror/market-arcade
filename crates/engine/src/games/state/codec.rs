use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::games::prizes::OutcomeKind;

/// One delivered outcome in the compact wire response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameOutcomeWire {
    /// Delivered inventory kind.
    pub kind: OutcomeKind,
    /// Minted instance or stack id.
    pub item_id: String,
    /// Exact delivered SKU.
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Estimated intrinsic value in cents.
    pub estimated_value_cents: i64,
    /// Case/battle/upgrader roll in bps.
    pub roll_bps: i64,
    /// Unique rolled float in micro-units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub float_micro: Option<i64>,
    /// Unique pattern tier key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_tier: Option<String>,
    /// Unique pattern seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_seed: Option<u32>,
}

/// Compact persisted history outcome tuple.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactOutcome {
    /// Delivered inventory kind.
    pub kind: OutcomeKind,
    /// Minted instance or stack id.
    pub item_id: String,
    /// Exact delivered SKU.
    pub sku: String,
    /// Estimated intrinsic value in cents.
    pub estimated_value_cents: i64,
    /// Roll in bps.
    pub roll_bps: i64,
    /// Unique rolled float in micro-units.
    pub float_micro: Option<i64>,
    /// Unique pattern tier key.
    pub pattern_tier: Option<String>,
    /// Unique pattern seed.
    pub pattern_seed: Option<u32>,
}

impl CompactOutcome {
    /// Builds a compact outcome from a wire outcome.
    #[must_use]
    pub fn from_wire(wire: &GameOutcomeWire) -> Self {
        Self {
            kind: wire.kind,
            item_id: wire.item_id.clone(),
            sku: wire.sku.clone(),
            estimated_value_cents: wire.estimated_value_cents,
            roll_bps: wire.roll_bps,
            float_micro: wire.float_micro,
            pattern_tier: wire.pattern_tier.clone(),
            pattern_seed: wire.pattern_seed,
        }
    }

    /// Rebuilds the wire outcome from this compact tuple.
    #[must_use]
    pub fn to_wire(&self) -> GameOutcomeWire {
        GameOutcomeWire {
            kind: self.kind,
            item_id: self.item_id.clone(),
            sku: self.sku.clone(),
            display_name: None,
            estimated_value_cents: self.estimated_value_cents,
            roll_bps: self.roll_bps,
            float_micro: self.float_micro,
            pattern_tier: self.pattern_tier.clone(),
            pattern_seed: self.pattern_seed,
        }
    }
}

impl Serialize for CompactOutcome {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut tuple = serializer.serialize_tuple(8)?;
        let kind = match self.kind {
            OutcomeKind::Instance => "i",
            OutcomeKind::Stack => "s",
        };
        tuple.serialize_element(kind)?;
        tuple.serialize_element(&self.item_id)?;
        tuple.serialize_element(&self.sku)?;
        tuple.serialize_element(&self.estimated_value_cents)?;
        tuple.serialize_element(&self.roll_bps)?;
        tuple.serialize_element(&self.float_micro)?;
        tuple.serialize_element(&self.pattern_tier)?;
        tuple.serialize_element(&self.pattern_seed)?;
        tuple.end()
    }
}

impl<'de> Deserialize<'de> for CompactOutcome {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct CompactOutcomeVisitor;

        impl<'de> Visitor<'de> for CompactOutcomeVisitor {
            type Value = CompactOutcome;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an 8-element compact game outcome array")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let kind: String = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let kind = match kind.as_str() {
                    "i" => OutcomeKind::Instance,
                    "s" => OutcomeKind::Stack,
                    _ => {
                        return Err(de::Error::invalid_value(
                            de::Unexpected::Str(&kind),
                            &"\"i\" or \"s\"",
                        ));
                    }
                };
                let item_id: String = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(1, &self))?;
                let sku: String = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(2, &self))?;
                let estimated_value_cents: i64 = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(3, &self))?;
                let roll_bps: i64 = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(4, &self))?;
                let float_micro: Option<i64> = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(5, &self))?;
                let pattern_tier: Option<String> = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(6, &self))?;
                let pattern_seed: Option<u32> = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(7, &self))?;
                if seq.next_element::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::invalid_length(9, &self));
                }
                Ok(CompactOutcome {
                    kind,
                    item_id,
                    sku,
                    estimated_value_cents,
                    roll_bps,
                    float_micro,
                    pattern_tier,
                    pattern_seed,
                })
            }
        }

        deserializer.deserialize_tuple(8, CompactOutcomeVisitor)
    }
}

#[allow(clippy::option_option)]
pub(super) fn deserialize_patch_threshold<'de, D>(
    deserializer: D,
) -> Result<Option<Option<i64>>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<i64>::deserialize(deserializer)?;
    Ok(Some(value))
}

#[allow(clippy::option_option, clippy::ref_option)]
pub(super) fn serialize_patch_threshold<S>(
    value: &Option<Option<i64>>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(Some(threshold)) => serializer.serialize_i64(*threshold),
        Some(None) | None => serializer.serialize_none(),
    }
}
