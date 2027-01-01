use crate::model::*;
use anyhow::{ensure, Context, Result};
use rand::{distributions::Alphanumeric, Rng};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn secret() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(48)
        .map(char::from)
        .collect()
}
fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[derive(Clone)]
pub struct Store {
    path: PathBuf,
    guild: String,
    permission: Option<bool>,
}

#[cfg(feature = "server")]
#[derive(serde::Serialize)]
pub struct OAuthGrant {
    pub token: String,
    pub device: String,
    pub expires: i64,
}
#[cfg(feature = "server")]
pub struct OAuthDevice {
    pub uid: String,
    pub encrypted: String,
}

impl Store {
    pub fn new(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(p) = path.as_ref().parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(p)?;
        }
        let this = Self {
            path: path.as_ref().into(),
            guild: String::new(),
            permission: None,
        };
        this.db()?.execute_batch("
          PRAGMA journal_mode=WAL;
          CREATE TABLE IF NOT EXISTS users(id TEXT PRIMARY KEY,name TEXT NOT NULL,moderator INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS codes(hash TEXT PRIMARY KEY,uid TEXT NOT NULL,expires INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS tokens(hash TEXT PRIMARY KEY,uid TEXT NOT NULL,expires INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS oauth_devices(hash TEXT PRIMARY KEY,uid TEXT NOT NULL,encrypted TEXT NOT NULL,session TEXT NOT NULL,expires INTEGER NOT NULL,absolute INTEGER NOT NULL);
          CREATE INDEX IF NOT EXISTS oauth_devices_uid ON oauth_devices(uid);
          CREATE TABLE IF NOT EXISTS characters(id TEXT PRIMARY KEY,owner TEXT NOT NULL,name TEXT NOT NULL,server TEXT NOT NULL,name_key TEXT NOT NULL,server_key TEXT NOT NULL,rp TEXT NOT NULL,hrp TEXT NOT NULL,hidden INTEGER NOT NULL DEFAULT 0,UNIQUE(server_key,name_key));
          CREATE TABLE IF NOT EXISTS places(id TEXT PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,menu TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS managers(pid TEXT NOT NULL,uid TEXT NOT NULL,PRIMARY KEY(pid,uid));
          CREATE TABLE IF NOT EXISTS scenes(id TEXT PRIMARY KEY,owner TEXT NOT NULL,title TEXT NOT NULL,private INTEGER NOT NULL,pid TEXT,description TEXT NOT NULL);
          CREATE INDEX IF NOT EXISTS scenes_page ON scenes(title,id);
          CREATE INDEX IF NOT EXISTS places_page ON places(name,id);
          CREATE TABLE IF NOT EXISTS invitations(sid TEXT NOT NULL,uid TEXT NOT NULL,PRIMARY KEY(sid,uid));
          CREATE TABLE IF NOT EXISTS presence(cid TEXT PRIMARY KEY,sid TEXT NOT NULL,expires INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS moderation(id TEXT PRIMARY KEY,actor TEXT NOT NULL,cid TEXT NOT NULL,reason TEXT NOT NULL,at INTEGER NOT NULL);
        ")?;
        Ok(this)
    }

    #[cfg(feature = "server")]
    pub fn community(path: &Path, guild: &str, legacy: bool) -> Result<Self> {
        if path.try_exists()? {
            let db =
                Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            let bound: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='community')",
                [],
                |r| r.get(0),
            )?;
            if bound {
                let current: String =
                    db.query_row("SELECT guild FROM community", [], |r| r.get(0))?;
                ensure!(current == guild, "Base déjà affectée à une autre guilde");
            } else {
                ensure!(
                    legacy,
                    "Base sans affectation, reprise explicite nécessaire"
                );
                let demo: bool = db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users WHERE id='demo')",
                    [],
                    |row| row.get(0),
                )?;
                ensure!(!demo, "Migration d'une démo interdite");
                let backup = path.with_extension("sqlite.before-nexus");
                ensure!(
                    !backup.try_exists()?,
                    "Vérifier la sauvegarde existante avant reprise"
                );
                db.execute(
                    "VACUUM INTO ?1",
                    [backup.to_str().context("Chemin invalide")?],
                )?;
            }
        }
        let mut store = Self::new(path)?;
        store.guild = guild.into();
        // Seule la démo locale utilise le rôle des données d'exemple.
        store.permission = (guild != "demo").then_some(false);
        let mut db = store.db()?;
        let tx = db.transaction()?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS community(guild TEXT PRIMARY KEY)")?;
        if tx.query_row("SELECT count(*) FROM community", [], |r| {
            r.get::<_, usize>(0)
        })? == 0
        {
            tx.execute("INSERT INTO community VALUES(?)", [guild])?;
            tx.execute_batch(
                "DELETE FROM codes; DELETE FROM tokens; DELETE FROM oauth_devices; UPDATE users SET moderator=0;",
            )?;
        }
        tx.commit()?;
        store.purge()?;
        Ok(store)
    }
    #[cfg(feature = "server")]
    pub(crate) fn for_interaction(&self, moderator: bool) -> Self {
        Self {
            permission: Some(moderator),
            ..self.clone()
        }
    }
    fn issue(&self) -> String {
        if self.guild.is_empty() {
            secret()
        } else {
            format!("{}.{}", self.guild, secret())
        }
    }
    /// Run offline on an explicitly identified community backup, never at normal startup.
    #[cfg(feature = "server")]
    pub fn invalidate_restored_auth(path: &Path, guild: &str) -> Result<()> {
        ensure!(
            crate::community::snowflake(guild),
            "Identifiant de guilde invalide"
        );
        let mut db =
            Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let matches: bool = tx.query_row(
            "SELECT count(*)=1 AND min(guild)=?1 FROM community",
            [guild],
            |r| r.get(0),
        )?;
        ensure!(matches, "La sauvegarde ne correspond pas à cette guilde");
        tx.execute_batch("DELETE FROM codes; DELETE FROM tokens; DELETE FROM oauth_devices;")?;
        let empty:bool=tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM codes) AND NOT EXISTS(SELECT 1 FROM tokens) AND NOT EXISTS(SELECT 1 FROM oauth_devices)", [], |r| r.get(0))?;
        ensure!(empty, "Purge de restauration incomplète");
        tx.commit()?;
        Ok(())
    }
    pub fn purge(&self) -> Result<()> {
        let db = self.db()?;
        db.execute("DELETE FROM codes WHERE expires<=?", [now()])?;
        db.execute("DELETE FROM tokens WHERE expires<=?", [now()])?;
        db.execute(
            "DELETE FROM oauth_devices WHERE expires<=?1 OR absolute<=?1",
            [now()],
        )?;
        Ok(())
    }
    fn db(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        Ok(db)
    }
    pub fn identity(&self, user: &Identity) -> Result<()> {
        self.db()?.execute("INSERT INTO users VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET name=excluded.name,moderator=excluded.moderator", params![user.id,user.name,user.moderator])?;
        Ok(())
    }
    pub fn user(&self, uid: &str) -> Result<Identity> {
        self.db()?
            .query_row(
                "SELECT id,name,moderator FROM users WHERE id=?1",
                [uid],
                |r| {
                    Ok(Identity {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        moderator: self.permission.unwrap_or(r.get(2)?),
                    })
                },
            )
            .optional()?
            .context(UserMessage("Compte non autorisé"))
    }
    pub fn code(&self, uid: &str) -> Result<String> {
        self.user(uid)?;
        let code = self.issue();
        self.purge()?;
        let mut connection = self.db()?;
        let db = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        db.execute(
            "DELETE FROM codes WHERE uid=?1 OR expires<?2",
            params![uid, now()],
        )?;
        db.execute(
            "INSERT INTO codes VALUES(?1,?2,?3)",
            params![hash(&code), uid, now() + 300],
        )?;
        db.commit()?;
        Ok(code)
    }
    pub fn redeem(&self, code: &str) -> Result<String> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let uid: String = tx
            .query_row(
                "SELECT uid FROM codes WHERE hash=?1 AND expires>?2",
                params![hash(code), now()],
                |r| r.get(0),
            )
            .optional()?
            .context(UserMessage("Code invalide ou expiré ; relance /lier"))?;
        tx.execute("DELETE FROM codes WHERE hash=?1", [hash(code)])?;
        let token = self.issue();
        tx.execute(
            "INSERT INTO tokens VALUES(?1,?2,?3)",
            params![hash(&token), uid, now() + 86400],
        )?;
        tx.commit()?;
        Ok(token)
    }
    pub fn authenticate(&self, token: &str) -> Result<String> {
        self.db()?
            .query_row(
                "SELECT uid FROM tokens WHERE hash=?1 AND expires>?2",
                params![hash(token), now()],
                |r| r.get(0),
            )
            .optional()?
            .context(UserMessage("Session expirée ou invalide ; relance /lier"))
    }
    pub fn logout(&self, token: &str) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let h = hash(token);
        tx.execute("DELETE FROM oauth_devices WHERE session=?1", [&h])?;
        tx.execute("DELETE FROM tokens WHERE hash=?1", [&h])?;
        tx.commit()?;
        Ok(())
    }
    #[cfg(feature = "server")]
    pub fn issue_oauth(&self, user: &Identity, encrypted: &str) -> Result<OAuthGrant> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let at = now();
        tx.execute(
            "DELETE FROM oauth_devices WHERE expires<=? OR absolute<=?",
            params![at, at],
        )?;
        tx.execute(
            "INSERT INTO users VALUES(?1,?2,0) ON CONFLICT(id) DO UPDATE SET name=excluded.name",
            params![user.id, user.name],
        )?;
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM oauth_devices WHERE uid=?",
            [&user.id],
            |r| r.get(0),
        )?;
        ensure!(
            count < 20,
            UserMessage("Trop d'appareils connectés ; déconnecte un ancien appareil")
        );
        let device = self.issue();
        let token = self.issue();
        let expires = at + 900;
        tx.execute(
            "INSERT INTO tokens VALUES(?1,?2,?3)",
            params![hash(&token), user.id, expires],
        )?;
        tx.execute(
            "INSERT INTO oauth_devices VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                hash(&device),
                user.id,
                encrypted,
                hash(&token),
                at + 30 * 86400,
                at + 90 * 86400
            ],
        )?;
        tx.commit()?;
        Ok(OAuthGrant {
            token,
            device,
            expires,
        })
    }
    #[cfg(feature = "server")]
    pub fn oauth_device(&self, device: &str) -> Result<OAuthDevice> {
        self.db()?.query_row("SELECT uid,encrypted FROM oauth_devices WHERE hash=?1 AND expires>?2 AND absolute>?2",params![hash(device),now()], |r| Ok(OAuthDevice {uid:r.get(0)?, encrypted:r.get(1)?})).optional()?.context(UserMessage("Connexion Discord expirée ou révoquée"))
    }
    #[cfg(feature = "server")]
    pub fn update_oauth_provider(&self, device: &str, uid: &str, encrypted: &str) -> Result<()> {
        ensure!(self.db()?.execute("UPDATE oauth_devices SET encrypted=?1 WHERE hash=?2 AND uid=?3 AND expires>?4 AND absolute>?4", params![encrypted,hash(device),uid,now()])?==1, UserMessage("Connexion Discord expirée ou révoquée"));
        Ok(())
    }
    #[cfg(feature = "server")]
    pub fn renew_oauth(&self, device: &str, uid: &str, encrypted: &str) -> Result<OAuthGrant> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let at = now();
        let (old, absolute): (String,i64) = tx.query_row("SELECT session,absolute FROM oauth_devices WHERE hash=?1 AND uid=?2 AND expires>?3 AND absolute>?3",params![hash(device),uid,at],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.context(UserMessage("Connexion Discord expirée ou révoquée"))?;
        let token = self.issue();
        let expires = (at + 900).min(absolute);
        tx.execute("DELETE FROM tokens WHERE hash=?", [&old])?;
        tx.execute(
            "INSERT INTO tokens VALUES(?1,?2,?3)",
            params![hash(&token), uid, expires],
        )?;
        tx.execute(
            "UPDATE oauth_devices SET encrypted=?1, session=?2, expires=?3 WHERE hash=?4",
            params![
                encrypted,
                hash(&token),
                (at + 30 * 86400).min(absolute),
                hash(device)
            ],
        )?;
        tx.commit()?;
        Ok(OAuthGrant {
            token,
            device: device.into(),
            expires,
        })
    }
    #[cfg(feature = "server")]
    pub fn logout_oauth(&self, device: &str) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM tokens WHERE hash IN(SELECT session FROM oauth_devices WHERE hash=?1)",
            [hash(device)],
        )?;
        tx.execute("DELETE FROM oauth_devices WHERE hash=?1", [hash(device)])?;
        tx.commit()?;
        Ok(())
    }
    fn character_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Character> {
        Ok(Character {
            id: r.get(0)?,
            owner: r.get(1)?,
            name: r.get(2)?,
            server: r.get(3)?,
            rp: r.get(4)?,
            hrp: r.get(5)?,
            hidden: r.get(6)?,
        })
    }
    pub fn characters(&self, uid: &str) -> Result<Vec<Character>> {
        self.user(uid)?;
        let db = self.db()?;
        let mut q=db.prepare("SELECT id,owner,name,server,rp,hrp,hidden FROM characters WHERE hidden=0 OR owner=?1 ORDER BY name")?;
        let rows = q
            .query_map([uid], Self::character_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
    pub fn directory(
        &self,
        uid: &str,
        query: &str,
        page: u32,
        mine: bool,
    ) -> Result<Vec<Character>> {
        ensure!(
            query.len() <= 320 && page <= 100000,
            UserMessage("Recherche trop longue")
        );
        self.user(uid)?;
        let db = self.db()?;
        let mut q = db.prepare(
            "SELECT id,owner,name,server,'','',hidden FROM characters
            WHERE (hidden=0 OR owner=?1) AND (NOT ?2 OR owner=?1) AND instr(name_key,?3)>0
            ORDER BY name_key,server_key LIMIT ?4 OFFSET ?5",
        )?;
        let rows = q
            .query_map(
                params![uid, mine, key(query), if mine { -1 } else { 25 }, page * 25],
                Self::character_row,
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
    pub fn character(
        &self,
        uid: &str,
        cid: Option<&str>,
        name: &str,
        server: &str,
    ) -> Result<Character> {
        self.user(uid)?;
        ensure!(
            name.len() <= 320 && server.len() <= 320,
            UserMessage("Recherche trop longue")
        );
        let db = self.db()?;
        let mut q=db.prepare("SELECT id,owner,name,server,rp,hrp,hidden FROM characters WHERE
            (hidden=0 OR owner=?1) AND (id=?2 OR (name_key=?3 AND (?4='' OR server_key=?4))) LIMIT 2")?;
        let mut rows = q.query_map(
            params![uid, cid, key(name), key(server)],
            Self::character_row,
        )?;
        let c = rows.next().context(UserMessage("Fiche introuvable"))??;
        ensure!(
            rows.next().is_none(),
            UserMessage("Nom ambigu, indique le serveur")
        );
        Ok(c)
    }
    pub fn save_character(&self, uid: &str, c: &Character, cid: Option<&str>) -> Result<String> {
        self.user(uid)?;
        ensure!(
            !c.name.trim().is_empty()
                && c.name.chars().count() <= 80
                && !c.server.trim().is_empty()
                && c.server.chars().count() <= 80,
            UserMessage("Nom et serveur requis, 80 caractères maximum")
        );
        ensure!(
            c.rp.len() <= 12000 && c.hrp.len() <= 12000,
            UserMessage("Fiche trop longue")
        );
        let db = self.db()?;
        if let Some(cid) = cid {
            let old = db
                .query_row(
                    "SELECT id,owner,name,server,rp,hrp,hidden FROM characters WHERE id=?1",
                    [cid],
                    Self::character_row,
                )
                .optional()?
                .context(UserMessage("Fiche introuvable"))?;
            ensure!(
                old.owner == uid,
                UserMessage("Seul le propriétaire peut modifier la fiche")
            );
            ensure!(
                old.name == c.name.trim() && old.server == c.server.trim(),
                UserMessage("Changement d’identité non pris en charge dans ce prototype")
            );
            db.execute(
                "UPDATE characters SET rp=?1,hrp=?2 WHERE id=?3",
                params![c.rp, c.hrp, cid],
            )?;
            return Ok(cid.into());
        }
        let cid = id();
        db.execute("INSERT INTO characters VALUES(?1,?2,?3,?4,?5,?6,?7,?8,0)", params![cid,uid,c.name.trim(),c.server.trim(),key(&c.name),key(&c.server),c.rp,c.hrp]).context(UserMessage("Ce nom existe peut-être déjà sur ce serveur ; contacte la modération en cas d’usurpation"))?;
        Ok(cid)
    }
    pub fn moderate(&self, uid: &str, cid: &str, hidden: bool, reason: &str) -> Result<()> {
        ensure!(
            self.user(uid)?.moderator,
            UserMessage("Réservé à la modération")
        );
        ensure!(
            !reason.trim().is_empty() && reason.len() <= 1000,
            UserMessage("Motif requis, 1000 octets maximum")
        );
        let mut db = self.db()?;
        let tx = db.transaction()?;
        ensure!(
            tx.execute(
                "UPDATE characters SET hidden=?1 WHERE id=?2",
                params![hidden, cid]
            )? > 0,
            UserMessage("Fiche introuvable")
        );
        tx.execute(
            "INSERT INTO moderation VALUES(?1,?2,?3,?4,?5)",
            params![id(), uid, cid, reason, now()],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn places(&self, uid: &str) -> Result<Vec<Place>> {
        self.places_page(uid, 0)
    }

    pub fn places_page(&self, uid: &str, page: u32) -> Result<Vec<Place>> {
        ensure!(page <= 100000, UserMessage("Page invalide"));
        let moderator = self.user(uid)?.moderator;
        let db = self.db()?;
        let mut q = db.prepare(
            "SELECT id,name,EXISTS(SELECT 1 FROM managers WHERE pid=places.id AND uid=?1)
            FROM places ORDER BY name,id LIMIT ?2 OFFSET ?3",
        )?;
        let rows = q
            .query_map(params![uid, PAGE_SIZE, page as usize * PAGE_SIZE], |r| {
                Ok(Place {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    can_edit: moderator || r.get::<_, bool>(2)?,
                    ..Default::default()
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn place(&self, uid: &str, pid: &str) -> Result<Place> {
        let moderator = self.user(uid)?.moderator;
        self.db()?.query_row("SELECT id,name,description,menu,EXISTS(SELECT 1 FROM managers WHERE pid=places.id AND uid=?1)
            FROM places WHERE id=?2", params![uid,pid],|r|Ok(Place{
            id:r.get(0)?,name:r.get(1)?,description:r.get(2)?,menu:r.get(3)?,can_edit:moderator||r.get::<_,bool>(4)?
        })).optional()?.context(UserMessage("Lieu introuvable"))
    }

    #[cfg(feature = "server")]
    pub(crate) fn find_place(&self, uid: &str, input: &str) -> Result<Place> {
        self.user(uid)?;
        let db = self.db()?;
        let mut q = db.prepare("SELECT id,name FROM places ORDER BY name,id")?;
        let mut rows = q.query([])?;
        let search = key(input);
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            if id == input || key(&row.get::<_, String>(1)?) == search {
                return self.place(uid, &id);
            }
        }
        anyhow::bail!(UserMessage(
            "Lieu introuvable, utilise son nom exact ou son identifiant"
        ))
    }

    pub fn save_place(&self, uid: &str, p: &Place, pid: Option<&str>) -> Result<String> {
        ensure!(
            !p.name.trim().is_empty()
                && p.name.len() <= 240
                && p.menu.len() <= 12000
                && p.description.len() <= 12000,
            UserMessage("Nom requis ou lieu trop long")
        );
        let moderator = self.user(uid)?.moderator;
        let db = self.db()?;
        if let Some(pid) = pid {
            let place = self.place(uid, pid)?;
            ensure!(
                place.can_edit,
                UserMessage("Réservé au responsable du lieu et à la modération")
            );
            db.execute(
                "UPDATE places SET name=?1,description=?2,menu=?3 WHERE id=?4",
                params![p.name, p.description, p.menu, pid],
            )?;
            Ok(pid.into())
        } else {
            ensure!(moderator, UserMessage("La modération doit créer les lieux"));
            let pid = id();
            db.execute(
                "INSERT INTO places VALUES(?1,?2,?3,?4)",
                params![pid, p.name, p.description, p.menu],
            )?;
            Ok(pid)
        }
    }
    pub fn manager(&self, uid: &str, pid: &str, guest: &str) -> Result<()> {
        ensure!(
            self.user(uid)?.moderator,
            UserMessage("Réservé à la modération")
        );
        self.user(guest)?;
        ensure!(
            self.db()?.query_row(
                "SELECT EXISTS(SELECT 1 FROM places WHERE id=?1)",
                [pid],
                |r| r.get::<_, bool>(0)
            )?,
            UserMessage("Lieu introuvable")
        );
        self.db()?.execute(
            "INSERT OR IGNORE INTO managers VALUES(?1,?2)",
            params![pid, guest],
        )?;
        Ok(())
    }
    fn scene_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Scene> {
        Ok(Scene {
            id: r.get(0)?,
            owner: r.get(1)?,
            title: r.get(2)?,
            private: r.get(3)?,
            place_id: r.get(4)?,
            description: r.get(5)?,
            ..Default::default()
        })
    }
    fn can_scene(db: &Connection, uid: &str, s: &Scene) -> Result<bool> {
        Ok(!s.private
            || s.owner == uid
            || db
                .query_row(
                    "SELECT 1 FROM invitations WHERE sid=?1 AND uid=?2",
                    params![s.id, uid],
                    |_| Ok(()),
                )
                .optional()?
                .is_some())
    }
    pub fn scenes(&self, uid: &str) -> Result<Vec<Scene>> {
        self.scenes_page(uid, 0)
    }

    pub fn scenes_page(&self, uid: &str, page: u32) -> Result<Vec<Scene>> {
        ensure!(page <= 100000, UserMessage("Page invalide"));
        self.user(uid)?;
        let db = self.db()?;
        let mut q=db.prepare("SELECT id,title,private,
            private AND owner<>?1 AND NOT EXISTS(SELECT 1 FROM invitations WHERE sid=scenes.id AND uid=?1)
            FROM scenes ORDER BY title,id LIMIT ?2 OFFSET ?3")?;
        let rows = q
            .query_map(params![uid, PAGE_SIZE, page as usize * PAGE_SIZE], |r| {
                Ok(Scene {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    private: r.get(2)?,
                    locked: r.get(3)?,
                    ..Default::default()
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
    pub fn scene(&self, uid: &str, sid: &str) -> Result<Scene> {
        self.user(uid)?;
        let db = self.db()?;
        let mut s = db
            .query_row(
                "SELECT id,owner,title,private,pid,description FROM scenes WHERE id=?1",
                [sid],
                Self::scene_row,
            )
            .optional()?
            .context(UserMessage("Scène introuvable"))?;
        ensure!(
            Self::can_scene(&db, uid, &s)?,
            UserMessage("Invitation requise pour cette scène privée")
        );
        let mut q=db.prepare("SELECT c.id,c.owner,c.name,c.server,'','',c.hidden FROM presence p JOIN characters c ON c.id=p.cid WHERE p.sid=?1 AND p.expires>?2 AND c.hidden=0 ORDER BY c.name")?;
        s.participants = q
            .query_map(params![sid, now()], Self::character_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(s)
    }
    #[cfg(feature = "server")]
    pub(crate) fn scene_for_guest(&self, sid: &str) -> Result<Scene> {
        let owner: String = self
            .db()?
            .query_row("SELECT owner FROM scenes WHERE id=?1", [sid], |r| r.get(0))
            .optional()?
            .context(UserMessage("Scène introuvable"))?;
        self.scene(&owner, sid)
    }
    pub fn create_scene(&self, uid: &str, s: &Scene) -> Result<String> {
        self.user(uid)?;
        ensure!(
            !s.title.trim().is_empty() && s.title.len() <= 240 && s.description.len() <= 6000,
            UserMessage("Titre requis ou scène trop longue")
        );
        if let Some(pid) = &s.place_id {
            ensure!(
                self.db()?.query_row(
                    "SELECT EXISTS(SELECT 1 FROM places WHERE id=?1)",
                    [pid],
                    |r| r.get::<_, bool>(0)
                )?,
                UserMessage("Lieu introuvable")
            );
        }
        let sid = id();
        self.db()?.execute(
            "INSERT INTO scenes VALUES(?1,?2,?3,?4,?5,?6)",
            params![sid, uid, s.title, s.private, s.place_id, s.description],
        )?;
        Ok(sid)
    }
    #[cfg(feature = "server")]
    pub(crate) fn rollback_new_scene(&self, uid: &str, sid: &str) -> Result<()> {
        self.db()?.execute("DELETE FROM scenes WHERE id=?1 AND owner=?2 AND NOT EXISTS(SELECT 1 FROM invitations WHERE sid=?1) AND NOT EXISTS(SELECT 1 FROM presence WHERE sid=?1)",params![sid,uid])?;
        Ok(())
    }
    pub fn invite(&self, uid: &str, sid: &str, guest: &str) -> Result<()> {
        let s = self.scene(uid, sid)?;
        ensure!(
            s.owner == uid,
            UserMessage("Seul l’organisateur peut inviter")
        );
        self.user(guest)?;
        self.db()?.execute(
            "INSERT OR IGNORE INTO invitations VALUES(?1,?2)",
            params![sid, guest],
        )?;
        Ok(())
    }
    pub fn join(&self, uid: &str, sid: &str, cid: &str) -> Result<()> {
        self.scene(uid, sid)?;
        ensure!(
            {
                let c = self.character(uid, Some(cid), "", "")?;
                c.owner == uid && !c.hidden
            },
            UserMessage("Choisis un de tes personnages publiés")
        );
        self.db()?.execute("INSERT INTO presence VALUES(?1,?2,?3) ON CONFLICT(cid) DO UPDATE SET sid=excluded.sid,expires=excluded.expires",params![cid,sid,now()+4*3600])?;
        Ok(())
    }
    pub fn leave(&self, uid: &str, cid: &str) -> Result<()> {
        self.db()?.execute("DELETE FROM presence WHERE cid=?1 AND cid IN(SELECT id FROM characters WHERE owner=?2)",params![cid,uid])?;
        Ok(())
    }
    pub fn demo(&self) -> Result<()> {
        self.prepare_demo(true)
    }
    pub(crate) fn prepare_demo(&self, include_examples: bool) -> Result<()> {
        self.identity(&Identity {
            id: "demo".into(),
            name: if include_examples {
                "Explorateur démo"
            } else {
                "Profil local"
            }
            .into(),
            moderator: true,
        })?;
        if !include_examples {
            return Ok(());
        }
        self.identity(&Identity {
            id: "other".into(),
            name: "Autre membre".into(),
            moderator: false,
        })?;
        if !self.characters("demo")?.is_empty() {
            return Ok(());
        }
        for (owner, name, rp) in [
            (
                "demo",
                "Asha Venn",
                "Une pilote à la veste usée. Une cicatrice traverse son sourcil.",
            ),
            (
                "demo",
                "Darth Soryn",
                "Une silhouette austère, gantée de noir.",
            ),
            (
                "other",
                "Kael Ordo",
                "Une armure cabossée et une voix filtrée par le casque.",
            ),
        ] {
            self.save_character(
                owner,
                &Character {
                    name: name.into(),
                    server: "The Leviathan".into(),
                    rp: rp.into(),
                    hrp: "Personnage fictif de démonstration. Demander avant conflit RP.".into(),
                    ..Default::default()
                },
                None,
            )?;
        }
        let pid=self.save_place("demo",&Place{name:"Cantina Nexus — exemple RP".into(),description:"Lieu fictif de démonstration, à remplacer par le contenu de la communauté.".into(),menu:"Thé de bord — 5 crédits\nCocktail du pilote — 12 crédits\nAssiette du voyageur — 18 crédits".into(),..Default::default()},None)?;
        self.create_scene(
            "demo",
            &Scene {
                title: "Une soirée à la cantina".into(),
                place_id: Some(pid.clone()),
                description: "Scène ouverte de démonstration.".into(),
                ..Default::default()
            },
        )?;
        self.create_scene(
            "other",
            &Scene {
                title: "Entretien privé".into(),
                private: true,
                place_id: Some(pid),
                description: "Ce contenu ne doit pas être accessible au compte démo.".into(),
                ..Default::default()
            },
        )?;
        Ok(())
    }
    pub fn revoke_user(&self, uid: &str) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        tx.execute("DELETE FROM tokens WHERE uid=?1", [uid])?;
        tx.execute("DELETE FROM codes WHERE uid=?1", [uid])?;
        tx.execute("DELETE FROM oauth_devices WHERE uid=?1", [uid])?;
        tx.commit()?;
        Ok(())
    }
}
