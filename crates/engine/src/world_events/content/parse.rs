//! Content document parsers and template parameter helpers.

use serde_json::Value;

use super::events::EventsContent;
use super::firms::FirmsContent;

/// Parses the events content document from a raw JSON value.
#[must_use]
pub fn parse_events_content(value: &Value) -> EventsContent {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

/// Parses the firms content document from a raw JSON value.
#[must_use]
pub fn parse_firms_content(value: &Value) -> FirmsContent {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

/// Reads an integer parameter from a template `params` object.
#[must_use]
pub fn param_i64(params: &Value, key: &str) -> Option<i64> {
    params.get(key).and_then(Value::as_i64)
}

/// Reads an integer range `[min, max]` from params.
#[must_use]
pub fn param_range_i64(params: &Value, key: &str) -> Option<(i64, i64)> {
    let array = params.get(key)?.as_array()?;
    Some((array.first()?.as_i64()?, array.get(1)?.as_i64()?))
}

/// Reads a string list parameter from params.
#[must_use]
pub fn param_string_list(params: &Value, key: &str) -> Vec<String> {
    params
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        param_i64, param_range_i64, param_string_list, parse_events_content, parse_firms_content,
    };
    use crate::world_events::content::{EventsContent, FirmsContent};

    #[test]
    fn param_helpers_read_expected_shapes() {
        let params = json!({
            "count": 7,
            "range": [2, 5],
            "names": ["a", 3, "b"],
            "bad_range": [1]
        });
        assert_eq!(param_i64(&params, "count"), Some(7));
        assert_eq!(param_i64(&params, "missing"), None);
        assert_eq!(param_range_i64(&params, "range"), Some((2, 5)));
        assert_eq!(param_range_i64(&params, "bad_range"), None);
        assert_eq!(
            param_string_list(&params, "names"),
            vec!["a".to_string(), "b".to_string()]
        );
        assert!(param_string_list(&params, "missing").is_empty());
    }

    #[test]
    fn parsers_default_on_invalid_content() {
        let events = parse_events_content(&json!({"world_events": "not-a-list"}));
        assert_eq!(events, EventsContent::default());
        let firms = parse_firms_content(&json!({"archetypes": [{"id": "a", "name": "Alpha"}]}));
        assert_eq!(firms.archetypes.len(), 1);
        assert_eq!(firms.archetypes[0].name, "Alpha");
        assert_eq!(
            parse_firms_content(&json!({"archetypes": 4})),
            FirmsContent::default()
        );
    }
}
