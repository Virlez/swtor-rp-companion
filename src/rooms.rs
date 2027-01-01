//! Temporary shared dice rooms are deliberately independent of Discord guilds.
//! A room token cannot authenticate to a community Store.
use rollz_core::{RollBatch, RollLimits, RollMode};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomMember {
    pub id: String,
    pub nickname: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomRoll {
    pub id: i64,
    pub member_id: String,
    pub nickname: String,
    pub timestamp: i64,
    pub batch: RollBatch,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomSnapshot {
    pub id: String,
    pub name: String,
    pub expires: i64,
    pub is_host: bool,
    pub members: Vec<RoomMember>,
    pub rolls: Vec<RoomRoll>,
}

#[derive(Serialize, Deserialize)]
pub struct RoomAccess {
    pub token: String,
    pub code: String,
    pub member_id: String,
    pub room: RoomSnapshot,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedRoll {
    pub formula: String,
    #[serde(default)]
    pub mode: RollMode,
    pub request_id: String,
}

/// Stable, server-authored event envelope. Other event kinds can be added
/// without changing room membership, cursors or the legacy dice API.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomEvent {
    pub id: i64,
    pub member_id: String,
    pub nickname: String,
    pub timestamp: i64,
    #[serde(flatten)]
    pub content: RoomEventContent,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum RoomEventContent {
    #[serde(rename = "dice.roll")]
    DiceRoll(RollBatch),
}
#[derive(Deserialize)]
#[serde(tag = "type", content = "payload", deny_unknown_fields)]
pub enum RoomCommand {
    #[serde(rename = "dice.roll")]
    DiceRoll(SharedRoll),
}
#[derive(Serialize, Deserialize)]
pub struct RoomEventsPage {
    pub events: Vec<RoomEvent>,
    pub next_after: i64,
    pub has_more: bool,
}
/// Non-secret projection used when an organizer links a room to a scene.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomLink {
    pub id: String,
    pub name: String,
    pub expires: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SceneAccessInfo {
    pub room: Option<RoomLink>,
    pub guests: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SceneGuestView {
    pub title: String,
    pub description: String,
    pub place: Option<SceneGuestPlace>,
    pub participants: Vec<String>,
    pub guests: Vec<String>,
    pub room: Option<RoomLink>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SceneGuestPlace {
    pub name: String,
    pub description: String,
    pub menu: String,
}
#[derive(Serialize, Deserialize)]
pub struct SceneGuestAccess {
    pub id: String,
    pub token: String,
    pub expires: i64,
    pub scene: SceneGuestView,
}
#[derive(Serialize, Deserialize)]
pub struct SceneInviteCode {
    pub code: String,
    pub expires: i64,
}

pub fn room_limits() -> RollLimits {
    RollLimits {
        max_repeat_count: 5,
        max_formulas_per_request: 5,
        max_dice_per_formula: 100,
        max_input_length: 500,
    }
}

#[cfg(feature = "server")]
mod server {
    use super::*;
    use crate::{
        community::RateLimited,
        model::{key, UserMessage},
        store::now,
    };
    use anyhow::{ensure, Context, Result};
    use rand::{distributions::Alphanumeric, Rng};
    use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
    use sha2::{Digest, Sha256};
    use std::{
        collections::HashMap,
        path::{Path, PathBuf},
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    };

    #[derive(Debug)]
    pub(crate) struct InvalidSession;
    impl std::fmt::Display for InvalidSession {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Session de room invalide ou expirée.")
        }
    }
    impl std::error::Error for InvalidSession {}

    #[derive(Debug)]
    pub(crate) struct InvalidSceneGuest;
    impl std::fmt::Display for InvalidSceneGuest {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Invitation ou session de scène invalide ou expirée.")
        }
    }
    impl std::error::Error for InvalidSceneGuest {}
    pub(crate) struct SceneGuest {
        pub id: String,
        pub guild: String,
        pub sid: String,
        pub nickname: String,
        pub expires: i64,
    }

    const TTL: i64 = 8 * 3600;
    const MAX_ROOMS: i64 = 50;
    const MAX_MEMBERS: i64 = 32;
    const MAX_ROLLS: i64 = 500;
    const MAX_ROOM_BYTES: i64 = 2 * 1024 * 1024;
    const CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

    #[derive(Clone)]
    pub struct RoomStore {
        path: PathBuf,
        // Rate limits contain no raw code or token.
        rates: Arc<Mutex<HashMap<String, (Instant, u32)>>>,
    }

    fn digest(value: &str) -> String {
        format!("{:x}", Sha256::digest(value.as_bytes()))
    }
    fn identifier() -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn token() -> String {
        format!(
            "room.{}",
            rand::thread_rng()
                .sample_iter(&Alphanumeric)
                .take(48)
                .map(char::from)
                .collect::<String>()
        )
    }
    fn code() -> String {
        let mut rng = rand::thread_rng();
        (0..10)
            .map(|_| CODE_ALPHABET[rng.gen_range(0..CODE_ALPHABET.len())] as char)
            .collect()
    }
    fn clean_code(raw: &str) -> Result<String> {
        ensure!(raw.len() <= 16, UserMessage("Code de room invalide."));
        let normalized = raw.trim().replace('-', "").to_ascii_uppercase();
        ensure!(
            normalized.len() == 10 && normalized.bytes().all(|b| CODE_ALPHABET.contains(&b)),
            UserMessage("Code de room invalide.")
        );
        Ok(normalized)
    }
    fn label(raw: &str, max: usize) -> Result<&str> {
        let value = raw.trim();
        ensure!(
            !value.is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control),
            UserMessage("Nom invalide.")
        );
        Ok(value)
    }

    #[derive(Clone)]
    pub(crate) struct Member {
        id: String,
        nickname: String,
        host: bool,
    }

    impl RoomStore {
        pub fn new(path: impl AsRef<Path>) -> Result<Self> {
            let path = path.as_ref();
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            let service = Self {
                path: path.into(),
                rates: Arc::default(),
            };
            service.db()?.execute_batch(
                "PRAGMA journal_mode=WAL;
                CREATE TABLE IF NOT EXISTS rooms(id TEXT PRIMARY KEY, code_hash TEXT NOT NULL UNIQUE, name TEXT NOT NULL, expires INTEGER NOT NULL);
                CREATE TABLE IF NOT EXISTS room_members(id TEXT PRIMARY KEY, rid TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
                    token_hash TEXT NOT NULL UNIQUE, nickname TEXT NOT NULL, nick_key TEXT NOT NULL, host INTEGER NOT NULL, UNIQUE(rid,nick_key));
                CREATE TABLE IF NOT EXISTS room_rolls(id INTEGER PRIMARY KEY AUTOINCREMENT, rid TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
                    member_id TEXT NOT NULL, nickname TEXT NOT NULL, request_id TEXT NOT NULL, at INTEGER NOT NULL, batch TEXT NOT NULL,
                    UNIQUE(rid,member_id,request_id));
                CREATE INDEX IF NOT EXISTS room_rolls_rid ON room_rolls(rid,id);
                CREATE TABLE IF NOT EXISTS scene_room_links(guild TEXT NOT NULL,sid TEXT NOT NULL,rid TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,PRIMARY KEY(guild,sid));
                CREATE TABLE IF NOT EXISTS scene_invite_codes(guild TEXT NOT NULL,sid TEXT NOT NULL,code_hash TEXT NOT NULL UNIQUE,expires INTEGER NOT NULL,PRIMARY KEY(guild,sid));
                CREATE TABLE IF NOT EXISTS scene_guests(id TEXT PRIMARY KEY,guild TEXT NOT NULL,sid TEXT NOT NULL,token_hash TEXT NOT NULL UNIQUE,nickname TEXT NOT NULL,nick_key TEXT NOT NULL,
                  FOREIGN KEY(guild,sid) REFERENCES scene_invite_codes(guild,sid) ON DELETE CASCADE,UNIQUE(guild,sid,nick_key));
                ")?;
            // Expand the legacy table in place. Old dice rows keep their IDs and payload.
            let mut db = service.db()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let has_kind = {
                let mut statement = tx.prepare("PRAGMA table_info(room_rolls)")?;
                let names = statement
                    .query_map([], |r| r.get::<_, String>(1))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                names.iter().any(|name| name == "kind")
            };
            if !has_kind {
                tx.execute(
                    "ALTER TABLE room_rolls ADD COLUMN kind TEXT NOT NULL DEFAULT 'dice.roll'",
                    [],
                )?;
            }
            tx.commit()?;
            service.purge()?;
            Ok(service)
        }
        fn db(&self) -> Result<Connection> {
            let db = Connection::open(&self.path)?;
            db.busy_timeout(Duration::from_secs(3))?;
            db.pragma_update(None, "foreign_keys", true)?;
            Ok(db)
        }
        pub fn purge(&self) -> Result<()> {
            let db = self.db()?;
            db.execute("DELETE FROM rooms WHERE expires<=?1", [now()])?;
            db.execute("DELETE FROM scene_invite_codes WHERE expires<=?1", [now()])?;
            Ok(())
        }
        pub(crate) fn limit(&self, bucket: String, max: u32) -> Result<()> {
            let mut rates = self
                .rates
                .lock()
                .map_err(|_| anyhow::anyhow!("Service de rooms indisponible."))?;
            if rates.len() >= 4096 {
                rates.retain(|_, (t, _)| t.elapsed() < Duration::from_secs(60));
            }
            ensure!(
                rates.len() < 4096 || rates.contains_key(&bucket),
                RateLimited
            );
            let entry = rates.entry(bucket).or_insert((Instant::now(), 0));
            if entry.0.elapsed() >= Duration::from_secs(60) {
                *entry = (Instant::now(), 0);
            }
            ensure!(entry.1 < max, RateLimited);
            entry.1 += 1;
            Ok(())
        }
        fn add_member(
            tx: &Connection,
            rid: &str,
            nickname: &str,
            host: bool,
        ) -> Result<(Member, String)> {
            let count: i64 = tx.query_row(
                "SELECT count(*) FROM room_members WHERE rid=?1",
                [rid],
                |r| r.get(0),
            )?;
            ensure!(count < MAX_MEMBERS, UserMessage("Room complète."));
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM room_members WHERE rid=?1 AND nick_key=?2)",
                params![rid, key(nickname)],
                |r| r.get(0),
            )?;
            ensure!(
                !exists,
                UserMessage("Ce nom est déjà utilisé dans cette room.")
            );
            let member = Member {
                id: identifier(),
                nickname: nickname.into(),
                host,
            };
            let secret = token();
            tx.execute(
                "INSERT INTO room_members VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    member.id,
                    rid,
                    digest(&secret),
                    nickname,
                    key(nickname),
                    host
                ],
            )?;
            Ok((member, secret))
        }
        pub fn create(&self, name: &str, nickname: &str) -> Result<RoomAccess> {
            let name = label(name, 80)?;
            let nickname = label(nickname, 80)?;
            self.limit("public:create".into(), 12)?;
            let mut db = self.db()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("DELETE FROM rooms WHERE expires<=?1", [now()])?;
            let count: i64 = tx.query_row("SELECT count(*) FROM rooms", [], |r| r.get(0))?;
            ensure!(
                count < MAX_ROOMS,
                UserMessage("Service complet ; réessaie plus tard.")
            );
            let rid = identifier();
            let join_code = loop {
                let candidate = code();
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM rooms WHERE code_hash=?1)",
                    [digest(&candidate)],
                    |r| r.get(0),
                )?;
                if !exists {
                    break candidate;
                }
            };
            tx.execute(
                "INSERT INTO rooms VALUES(?1,?2,?3,?4)",
                params![rid, digest(&join_code), name, now() + TTL],
            )?;
            let (member, secret) = Self::add_member(&tx, &rid, nickname, true)?;
            tx.commit()?;
            Ok(RoomAccess {
                token: secret,
                code: join_code,
                member_id: member.id.clone(),
                room: self.snapshot(&rid, &member, None)?,
            })
        }
        pub fn join(&self, raw_code: &str, nickname: &str) -> Result<RoomAccess> {
            let nickname = label(nickname, 80)?;
            self.limit("public:join".into(), 60)?;
            let join_code = clean_code(raw_code)?;
            let mut db = self.db()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("DELETE FROM rooms WHERE expires<=?1", [now()])?;
            let rid: String = tx
                .query_row(
                    "SELECT id FROM rooms WHERE code_hash=?1 AND expires>?2",
                    params![digest(&join_code), now()],
                    |r| r.get(0),
                )
                .optional()?
                .context(UserMessage("Code invalide ou room expirée."))?;
            let (member, secret) = Self::add_member(&tx, &rid, nickname, false)?;
            tx.commit()?;
            Ok(RoomAccess {
                token: secret,
                code: join_code,
                member_id: member.id.clone(),
                room: self.snapshot(&rid, &member, None)?,
            })
        }
        pub(crate) fn authenticate(&self, rid: &str, secret: &str) -> Result<Member> {
            ensure!(
                rid.len() <= 36 && secret.starts_with("room.") && secret.len() == 53,
                InvalidSession
            );
            // Budget for all configured seats: 15 polls + 20 rolls/min, with headroom.
            self.limit("public:auth".into(), (MAX_ROOMS * MAX_MEMBERS * 40) as u32)?;
            Self::auth_db(&self.db()?, rid, secret)
        }
        fn auth_db(db: &Connection, rid: &str, secret: &str) -> Result<Member> {
            db.query_row("SELECT m.id,m.nickname,m.host FROM room_members m JOIN rooms r ON r.id=m.rid WHERE r.id=?1 AND m.token_hash=?2 AND r.expires>?3",
                params![rid,digest(secret),now()],|r|Ok(Member{id:r.get(0)?,nickname:r.get(1)?,host:r.get(2)?}))
                .optional()?.context(InvalidSession)
        }
        pub(crate) fn limit_snapshot(&self, member: &Member) -> Result<()> {
            self.limit(format!("read:{}", member.id), 40)
        }
        pub(crate) fn snapshot(
            &self,
            rid: &str,
            member: &Member,
            after: Option<i64>,
        ) -> Result<RoomSnapshot> {
            let db = self.db()?;
            let (name,expires):(String,i64)=db.query_row("SELECT r.name,r.expires FROM rooms r JOIN room_members m ON m.rid=r.id WHERE r.id=?1 AND m.id=?2 AND r.expires>?3",params![rid,member.id,now()],|r|Ok((r.get(0)?,r.get(1)?)))?;
            let mut query =
                db.prepare("SELECT id,nickname FROM room_members WHERE rid=?1 ORDER BY nickname")?;
            let members = query
                .query_map([rid], |r| {
                    Ok(RoomMember {
                        id: r.get(0)?,
                        nickname: r.get(1)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut query=db.prepare("SELECT id,member_id,nickname,at,batch FROM room_rolls WHERE rid=?1 AND kind='dice.roll' AND id>?2 ORDER BY id DESC LIMIT 30")?;
            let rows = query.query_map(params![rid, after.unwrap_or(0)], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?;
            let rolls = rows
                .map(|row| {
                    let (id, member_id, nickname, timestamp, body) = row?;
                    Ok(RoomRoll {
                        id,
                        member_id,
                        nickname,
                        timestamp,
                        batch: serde_json::from_str(&body)?,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(RoomSnapshot {
                id: rid.into(),
                name,
                expires,
                is_host: member.host,
                members,
                rolls,
            })
        }
        pub(crate) fn events(
            &self,
            rid: &str,
            member: &Member,
            after: Option<i64>,
        ) -> Result<RoomEventsPage> {
            ensure!(
                after.is_none_or(|v| v >= 0),
                UserMessage("Curseur de room invalide.")
            );
            let mut db = self.db()?;
            let tx = db.transaction()?;
            ensure!(tx.query_row("SELECT EXISTS(SELECT 1 FROM rooms r JOIN room_members m ON m.rid=r.id WHERE r.id=?1 AND m.id=?2 AND r.expires>?3)",params![rid,member.id,now()],|r|r.get::<_,bool>(0))?,InvalidSession);
            let mut events = {
                let sql = if after.is_some() {
                    "SELECT id,member_id,nickname,at,kind,batch FROM room_rolls WHERE rid=?1 AND id>?2 ORDER BY id ASC LIMIT 31"
                } else {
                    "SELECT id,member_id,nickname,at,kind,batch FROM room_rolls WHERE rid=?1 AND id>?2 ORDER BY id DESC LIMIT 30"
                };
                let mut q = tx.prepare(sql)?;
                let rows = q.query_map(params![rid, after.unwrap_or(0)], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                })?;
                rows.map(|r| {
                    let (id, member_id, nickname, timestamp, kind, payload) = r?;
                    let content = match kind.as_str() {
                        "dice.roll" => RoomEventContent::DiceRoll(serde_json::from_str(&payload)?),
                        _ => anyhow::bail!("Type d’événement inconnu"),
                    };
                    Ok(RoomEvent {
                        id,
                        member_id,
                        nickname,
                        timestamp,
                        content,
                    })
                })
                .collect::<Result<Vec<_>>>()?
            };
            tx.commit()?;
            let has_more = events.len() > 30;
            events.truncate(30);
            if after.is_none() {
                events.reverse();
            }
            let next_after = events
                .last()
                .map(|event| event.id)
                .unwrap_or(after.unwrap_or(0));
            Ok(RoomEventsPage {
                events,
                next_after,
                has_more,
            })
        }
        pub(crate) fn scene_link(&self, guild: &str, sid: &str) -> Result<Option<RoomLink>> {
            Ok(self.db()?.query_row("SELECT r.id,r.name,r.expires FROM scene_room_links l JOIN rooms r ON r.id=l.rid WHERE l.guild=?1 AND l.sid=?2 AND r.expires>?3",params![guild,sid,now()],|r|Ok(RoomLink{id:r.get(0)?,name:r.get(1)?,expires:r.get(2)?})).optional()?)
        }
        /// Community authorization is checked by the caller; host authorization and the link write are atomic.
        pub(crate) fn attach_scene(
            &self,
            guild: &str,
            sid: &str,
            rid: &str,
            secret: &str,
        ) -> Result<()> {
            let member = self.authenticate(rid, secret)?;
            ensure!(
                member.host,
                UserMessage("Seul le créateur de la room peut l’associer.")
            );
            let mut db = self.db()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let current = Self::auth_db(&tx, rid, secret)?;
            ensure!(current.host, InvalidSession);
            tx.execute("INSERT INTO scene_room_links(guild,sid,rid) VALUES(?1,?2,?3) ON CONFLICT(guild,sid) DO UPDATE SET rid=excluded.rid",params![guild,sid,rid])?;
            tx.commit()?;
            Ok(())
        }
        pub(crate) fn unlink_scene(&self, guild: &str, sid: &str) -> Result<()> {
            self.db()?.execute(
                "DELETE FROM scene_room_links WHERE guild=?1 AND sid=?2",
                params![guild, sid],
            )?;
            Ok(())
        }
        /// Only invoked after authorization of the linked scene, never based on a client-supplied room id.
        pub(crate) fn join_linked_scene(
            &self,
            guild: &str,
            sid: &str,
            nickname: &str,
        ) -> Result<RoomAccess> {
            self.join_scene_room_impl(guild, sid, nickname, None)
        }
        pub(crate) fn join_linked_scene_guest(
            &self,
            guest: &SceneGuest,
            secret: &str,
        ) -> Result<RoomAccess> {
            self.join_scene_room_impl(
                &guest.guild,
                &guest.sid,
                &guest.nickname,
                Some((&guest.id, secret)),
            )
        }
        fn join_scene_room_impl(
            &self,
            guild: &str,
            sid: &str,
            nickname: &str,
            guest: Option<(&str, &str)>,
        ) -> Result<RoomAccess> {
            let nickname = label(nickname, 80)?;
            self.limit("public:join".into(), 60)?;
            let mut db = self.db()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if let Some((id, secret)) = guest {
                ensure!(tx.query_row("SELECT EXISTS(SELECT 1 FROM scene_guests g JOIN scene_invite_codes i ON i.guild=g.guild AND i.sid=g.sid WHERE g.id=?1 AND g.token_hash=?2 AND g.guild=?3 AND g.sid=?4 AND i.expires>?5)",params![id,digest(secret),guild,sid,now()],|r|r.get::<_,bool>(0))?,InvalidSceneGuest);
            }
            let rid:String=tx.query_row("SELECT r.id FROM scene_room_links l JOIN rooms r ON r.id=l.rid WHERE l.guild=?1 AND l.sid=?2 AND r.expires>?3",params![guild,sid,now()],|r|r.get(0)).optional()?.context(UserMessage("Aucune room active associée à cette scène."))?;
            let (member, secret) = Self::add_member(&tx, &rid, nickname, false)?;
            tx.commit()?;
            Ok(RoomAccess {
                token: secret,
                code: String::new(),
                member_id: member.id.clone(),
                room: self.snapshot(&rid, &member, None)?,
            })
        }
        pub(crate) fn scene_guest_names(&self, guild: &str, sid: &str) -> Result<Vec<String>> {
            let db = self.db()?;
            let mut q=db.prepare("SELECT g.nickname FROM scene_guests g JOIN scene_invite_codes i ON i.guild=g.guild AND i.sid=g.sid WHERE g.guild=?1 AND g.sid=?2 AND i.expires>?3 ORDER BY g.nickname")?;
            let names = q
                .query_map(params![guild, sid, now()], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            Ok(names)
        }
        pub(crate) fn create_scene_code(&self, guild: &str, sid: &str) -> Result<SceneInviteCode> {
            self.limit("public:scene-issue".into(), 60)?;
            let mut db = self.db()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "DELETE FROM scene_invite_codes WHERE expires<=?1 OR (guild=?2 AND sid=?3)",
                params![now(), guild, sid],
            )?;
            let count: i64 =
                tx.query_row("SELECT count(*) FROM scene_invite_codes", [], |r| r.get(0))?;
            ensure!(
                count < 500,
                UserMessage("Limite des invitations de scène atteinte.")
            );
            let invite = format!(
                "SCN-{}",
                (0..16)
                    .map(
                        |_| CODE_ALPHABET[rand::thread_rng().gen_range(0..CODE_ALPHABET.len())]
                            as char
                    )
                    .collect::<String>()
            );
            let expires = now() + 4 * 3600;
            tx.execute(
                "INSERT INTO scene_invite_codes(guild,sid,code_hash,expires) VALUES(?1,?2,?3,?4)",
                params![guild, sid, digest(&invite), expires],
            )?;
            tx.commit()?;
            Ok(SceneInviteCode {
                code: invite,
                expires,
            })
        }
        pub(crate) fn revoke_scene_code(&self, guild: &str, sid: &str) -> Result<()> {
            self.db()?.execute(
                "DELETE FROM scene_invite_codes WHERE guild=?1 AND sid=?2",
                params![guild, sid],
            )?;
            Ok(())
        }
        pub(crate) fn join_scene_guest(
            &self,
            raw: &str,
            nickname: &str,
        ) -> Result<(SceneGuest, String)> {
            self.limit("public:scene-join".into(), 60)?;
            let nickname = label(nickname, 80)?;
            ensure!(raw.len() <= 32, InvalidSceneGuest);
            let code = raw.trim().to_ascii_uppercase();
            ensure!(
                code.len() == 20
                    && code.starts_with("SCN-")
                    && code.as_bytes()[4..]
                        .iter()
                        .all(|c| CODE_ALPHABET.contains(c)),
                InvalidSceneGuest
            );
            let mut db = self.db()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (guild,sid,expires):(String,String,i64)=tx.query_row("SELECT guild,sid,expires FROM scene_invite_codes WHERE code_hash=?1 AND expires>?2",params![digest(&code),now()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.context(InvalidSceneGuest)?;
            let count: i64 = tx.query_row(
                "SELECT count(*) FROM scene_guests WHERE guild=?1 AND sid=?2",
                params![guild, sid],
                |r| r.get(0),
            )?;
            ensure!(count < 32, UserMessage("Scène complète."));
            ensure!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM scene_guests WHERE guild=?1 AND sid=?2 AND nick_key=?3)",params![guild,sid,key(nickname)],|r|r.get::<_,bool>(0))?,UserMessage("Ce pseudo est déjà utilisé dans cette scène."));
            let id = identifier();
            let secret = format!(
                "scene.{}",
                rand::thread_rng()
                    .sample_iter(&Alphanumeric)
                    .take(48)
                    .map(char::from)
                    .collect::<String>()
            );
            tx.execute("INSERT INTO scene_guests(id,guild,sid,token_hash,nickname,nick_key) VALUES(?1,?2,?3,?4,?5,?6)",params![id,guild,sid,digest(&secret),nickname,key(nickname)])?;
            tx.commit()?;
            Ok((
                SceneGuest {
                    id,
                    guild,
                    sid,
                    nickname: nickname.into(),
                    expires,
                },
                secret,
            ))
        }
        pub(crate) fn authenticate_scene_guest(
            &self,
            id: &str,
            secret: &str,
        ) -> Result<SceneGuest> {
            ensure!(
                id.len() <= 36 && secret.starts_with("scene.") && secret.len() == 54,
                InvalidSceneGuest
            );
            self.limit("public:scene-auth".into(), 2000)?;
            let guest=self.db()?.query_row("SELECT g.id,g.guild,g.sid,g.nickname,i.expires FROM scene_guests g JOIN scene_invite_codes i ON i.guild=g.guild AND i.sid=g.sid WHERE g.id=?1 AND g.token_hash=?2 AND i.expires>?3",params![id,digest(secret),now()],|r|Ok(SceneGuest{id:r.get(0)?,guild:r.get(1)?,sid:r.get(2)?,nickname:r.get(3)?,expires:r.get(4)?})).optional()?.context(InvalidSceneGuest)?;
            self.limit(format!("scene:guest:{}", guest.id), 40)?;
            Ok(guest)
        }
        pub(crate) fn leave_scene_guest(&self, id: &str) -> Result<()> {
            self.db()?
                .execute("DELETE FROM scene_guests WHERE id=?1", [id])?;
            Ok(())
        }

        pub(crate) async fn roll(
            &self,
            rid: &str,
            secret: &str,
            member: &Member,
            request: SharedRoll,
        ) -> Result<RoomSnapshot> {
            ensure!(
                uuid::Uuid::parse_str(&request.request_id).is_ok()
                    && request.request_id.len() == 36,
                UserMessage("Identifiant de jet invalide.")
            );
            self.limit(format!("roll:{}", member.id), 20)?;
            let existing:bool=self.db()?.query_row("SELECT EXISTS(SELECT 1 FROM room_rolls WHERE rid=?1 AND member_id=?2 AND request_id=?3)",
                params![rid,member.id,request.request_id],|r|r.get(0))?;
            if existing {
                return self.snapshot(rid, member, None);
            }
            let batch =
                rollz_core::execute_crypto(request.formula.trim(), request.mode, &room_limits())
                    .await
                    .map_err(|_| UserMessage("Formule de jet invalide ou indisponible."))?;
            let encoded = serde_json::to_string(&batch)?;
            let mut db = self.db()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let current = Self::auth_db(&tx, rid, secret)?;
            ensure!(member.id == current.id, InvalidSession);
            let (count, bytes): (i64, i64) = tx.query_row(
                "SELECT count(*),coalesce(sum(length(batch)),0) FROM room_rolls WHERE rid=?1",
                [rid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            ensure!(
                count < MAX_ROLLS && bytes + encoded.len() as i64 <= MAX_ROOM_BYTES,
                UserMessage("Historique de room plein ; crée une nouvelle room.")
            );
            tx.execute("INSERT OR IGNORE INTO room_rolls(rid,member_id,nickname,request_id,at,batch,kind) VALUES(?1,?2,?3,?4,?5,?6,'dice.roll')",
                params![rid,current.id,current.nickname,request.request_id,now(),encoded])?;
            tx.commit()?;
            self.snapshot(rid, &current, None)
        }
        pub(crate) fn leave(&self, rid: &str, member: &Member) -> Result<()> {
            self.db()?.execute(
                "DELETE FROM room_members WHERE rid=?1 AND id=?2",
                params![rid, member.id],
            )?;
            Ok(())
        }
        pub(crate) fn close(&self, rid: &str, member: &Member) -> Result<()> {
            ensure!(
                member.host,
                UserMessage("Seul le créateur peut fermer la room.")
            );
            self.db()?.execute("DELETE FROM rooms WHERE id=?1 AND EXISTS(SELECT 1 FROM room_members WHERE rid=?1 AND id=?2 AND host=1)",params![rid,member.id])?;
            Ok(())
        }
    }
}

#[cfg(feature = "server")]
pub use server::RoomStore;
#[cfg(feature = "server")]
pub(crate) use server::{InvalidSceneGuest, InvalidSession, SceneGuest};
