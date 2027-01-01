use crate::{model::UserMessage, store::Store};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Mutex,
    time::Instant,
};

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Guild {
    pub id: String,
    pub name: String,
    pub roles: Vec<String>,
}

pub fn snowflake(s: &str) -> bool {
    s.parse::<u64>()
        .is_ok_and(|id| id != 0 && id.to_string() == s)
}

pub fn config(
    shared: Option<String>,
    single: Option<String>,
    roles: Option<String>,
) -> Result<Vec<Guild>> {
    let guilds: Vec<Guild> = if let Some(raw) = shared {
        ensure!(
            single.is_none() && roles.is_none(),
            "Choisir une seule configuration Discord"
        );
        serde_json::from_str(&raw)?
    } else {
        let id = single.context("DISCORD_GUILD_ID ou NEXUS_GUILDS requis")?;
        vec![Guild {
            name: format!("Discord {id}"),
            id,
            roles: roles
                .filter(|s| !s.is_empty())
                .map(|s| s.split(',').map(|r| r.trim().into()).collect())
                .unwrap_or_default(),
        }]
    };
    ensure!(!guilds.is_empty(), "Aucune guilde");
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for g in &guilds {
        ensure!(
            snowflake(&g.id)
                && ids.insert(&g.id)
                && !g.name.trim().is_empty()
                && g.name.len() <= 160
                && names.insert(crate::model::key(&g.name)),
            "Guilde invalide ou ambiguë"
        );
        let mut unique = HashSet::new();
        ensure!(
            g.roles
                .iter()
                .all(|r| snowflake(r) && unique.insert(r) && r != &g.id),
            "Rôle invalide, dupliqué ou @everyone"
        );
    }
    Ok(guilds)
}

#[derive(Debug)]
pub(crate) struct RateLimited;
impl std::fmt::Display for RateLimited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Trop de requêtes, réessaie dans une minute.")
    }
}
impl std::error::Error for RateLimited {}

pub struct Community {
    pub guild: Guild,
    pub store: Store,
    limits: Mutex<HashMap<String, (Instant, u32)>>,
}
impl Community {
    pub fn new(guild: Guild, store: Store) -> Self {
        Self {
            guild,
            store,
            limits: Mutex::default(),
        }
    }
    pub fn limit(&self, key: String, max: u32) -> Result<()> {
        let mut limits = self
            .limits
            .lock()
            .map_err(|_| anyhow::anyhow!("Service indisponible"))?;
        if limits.len() >= 4096 && !limits.contains_key(&key) {
            limits.retain(|_, (time, _)| time.elapsed().as_secs() < 60);
            ensure!(limits.len() < 4096, RateLimited);
        }
        let entry = limits.entry(key).or_insert((Instant::now(), 0));
        if entry.0.elapsed().as_secs() >= 60 {
            *entry = (Instant::now(), 0);
        }
        ensure!(entry.1 < max, RateLimited);
        entry.1 += 1;
        Ok(())
    }
}

pub struct AppState {
    pub communities: HashMap<String, Community>,
    pub discord_key: Option<String>,
    pub demo: bool,
    pub rooms: Option<crate::rooms::RoomStore>,
    pub oauth: Option<crate::oauth::OAuthService>,
}
impl AppState {
    pub fn open(
        dir: &Path,
        guilds: Vec<Guild>,
        key: String,
        legacy: &Path,
        assignment: Option<String>,
    ) -> Result<Self> {
        ensure!(hex::decode(&key)?.len() == 32, "Clé Discord invalide");
        let migrate = legacy.try_exists()?;
        if migrate || assignment.is_some() {
            ensure!(
                migrate && guilds.iter().any(|g| Some(&g.id) == assignment.as_ref()),
                "Ancienne base : vérifier NEXUS_DB et définir NEXUS_LEGACY_GUILD_ID"
            );
        }
        let mut communities = HashMap::new();
        for guild in guilds {
            let path = dir.join(format!("guild-{}.sqlite", guild.id));
            let path = if Some(&guild.id) == assignment.as_ref() {
                ensure!(!path.try_exists()?, "Deux bases pour cette guilde");
                legacy
            } else {
                &path
            };
            let store = Store::community(path, &guild.id, Some(&guild.id) == assignment.as_ref())?;
            communities.insert(guild.id.clone(), Community::new(guild, store));
        }
        Ok(Self {
            communities,
            discord_key: Some(key),
            demo: false,
            oauth: None,
            rooms: Some(crate::rooms::RoomStore::new(dir.join("dice-rooms.sqlite"))?),
        })
    }
    pub fn resolve(&self, secret: &str) -> Result<&Community> {
        ensure!(secret.len() <= 80, UserMessage("Secret invalide"));
        let (id, _) = secret
            .split_once('.')
            .context(UserMessage("Connexion requise"))?;
        self.communities
            .get(id)
            .context(UserMessage("Communauté inconnue"))
    }
}
