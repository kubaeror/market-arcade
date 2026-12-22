//! Newsroom channels, wire/headline templates and Gazette sections.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NewsContent {
    #[serde(default)]
    pub channels: Vec<NewsChannel>,
    #[serde(default)]
    pub wire_templates: Vec<WireTemplate>,
    #[serde(default)]
    pub headline_templates: Vec<HeadlineTemplate>,
    #[serde(default)]
    pub gazette_sections: Vec<GazetteSection>,
    #[serde(default)]
    pub placeholder_vocabulary: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NewsChannel {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub cadence: String,
    #[serde(default)]
    pub tone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WireTemplate {
    pub id: String,
    pub channel: String,
    pub trigger: String,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HeadlineTemplate {
    pub id: String,
    pub section: String,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GazetteSection {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
}
