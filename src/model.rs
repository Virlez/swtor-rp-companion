use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// Only explicitly selected, static business messages may cross an API boundary.
#[derive(Debug)]
pub(crate) struct UserMessage(pub &'static str);

impl std::fmt::Display for UserMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for UserMessage {}

pub const PAGE_SIZE: usize = 25;

pub fn key(s: &str) -> String {
    s.trim().nfc().collect::<String>().to_lowercase()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Identity {
    pub id: String,
    pub name: String,
    pub moderator: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Character {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub owner: String,
    pub name: String,
    pub server: String,
    #[serde(default)]
    #[serde(skip_serializing_if = "String::is_empty")]
    pub rp: String,
    #[serde(default)]
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hrp: String,
    #[serde(default)]
    pub hidden: bool,
}

/// Après actualisation, retirer les données publiques d’une fiche devenue invisible.
pub fn refreshed_target(characters: &[Character], target: &Character) -> Character {
    characters
        .iter()
        .find(|c| key(&c.server) == key(&target.server) && key(&c.name) == key(&target.name))
        .cloned()
        .unwrap_or_else(|| Character {
            name: target.name.clone(),
            server: target.server.clone(),
            ..Default::default()
        })
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub menu: String,
    #[serde(default)]
    pub can_edit: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub owner: String,
    pub title: String,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_id: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub participants: Vec<Character>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PrivateEntry {
    pub observer: String,
    pub server: String,
    pub name: String,
    pub description: String,
    pub notes: String,
}
