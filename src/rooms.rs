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
                ")?;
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
            self.db()?
                .execute("DELETE FROM rooms WHERE expires<=?1", [now()])?;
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
            let mut query=db.prepare("SELECT id,member_id,nickname,at,batch FROM room_rolls WHERE rid=?1 AND id>?2 ORDER BY id DESC LIMIT 30")?;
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
            tx.execute("INSERT OR IGNORE INTO room_rolls(rid,member_id,nickname,request_id,at,batch) VALUES(?1,?2,?3,?4,?5,?6)",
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
pub(crate) use server::InvalidSession;
#[cfg(feature = "server")]
pub use server::RoomStore;
