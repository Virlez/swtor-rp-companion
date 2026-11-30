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
}

impl Store {
    pub fn new(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(p) = path.as_ref().parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(p)?;
        }
        let this = Self {
            path: path.as_ref().into(),
        };
        this.db()?.execute_batch("
          PRAGMA journal_mode=WAL;
          CREATE TABLE IF NOT EXISTS users(id TEXT PRIMARY KEY,name TEXT NOT NULL,moderator INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS codes(hash TEXT PRIMARY KEY,uid TEXT NOT NULL,expires INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS tokens(hash TEXT PRIMARY KEY,uid TEXT NOT NULL,expires INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS characters(id TEXT PRIMARY KEY,owner TEXT NOT NULL,name TEXT NOT NULL,server TEXT NOT NULL,name_key TEXT NOT NULL,server_key TEXT NOT NULL,rp TEXT NOT NULL,hrp TEXT NOT NULL,hidden INTEGER NOT NULL DEFAULT 0,UNIQUE(server_key,name_key));
          CREATE TABLE IF NOT EXISTS places(id TEXT PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,menu TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS managers(pid TEXT NOT NULL,uid TEXT NOT NULL,PRIMARY KEY(pid,uid));
          CREATE TABLE IF NOT EXISTS scenes(id TEXT PRIMARY KEY,owner TEXT NOT NULL,title TEXT NOT NULL,private INTEGER NOT NULL,pid TEXT,description TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS invitations(sid TEXT NOT NULL,uid TEXT NOT NULL,PRIMARY KEY(sid,uid));
          CREATE TABLE IF NOT EXISTS presence(cid TEXT PRIMARY KEY,sid TEXT NOT NULL,expires INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS moderation(id TEXT PRIMARY KEY,actor TEXT NOT NULL,cid TEXT NOT NULL,reason TEXT NOT NULL,at INTEGER NOT NULL);
        ")?;
        Ok(this)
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
                        moderator: r.get(2)?,
                    })
                },
            )
            .optional()?
            .context("Compte non autorisé")
    }
    pub fn code(&self, uid: &str) -> Result<String> {
        self.user(uid)?;
        let code = secret();
        let db = self.db()?;
        db.execute(
            "DELETE FROM codes WHERE uid=?1 OR expires<?2",
            params![uid, now()],
        )?;
        db.execute(
            "INSERT INTO codes VALUES(?1,?2,?3)",
            params![hash(&code), uid, now() + 300],
        )?;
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
            .context("Code invalide ou expiré ; relance /lier")?;
        tx.execute("DELETE FROM codes WHERE hash=?1", [hash(code)])?;
        let token = secret();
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
            .context("Session expirée ou invalide ; relance /lier")
    }
    pub fn logout(&self, token: &str) -> Result<()> {
        self.db()?
            .execute("DELETE FROM tokens WHERE hash=?1", [hash(token)])?;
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
    pub fn save_character(&self, uid: &str, c: &Character, cid: Option<&str>) -> Result<String> {
        self.user(uid)?;
        ensure!(
            !c.name.trim().is_empty()
                && c.name.chars().count() <= 80
                && !c.server.trim().is_empty()
                && c.server.chars().count() <= 80,
            "Nom et serveur requis, 80 caractères maximum"
        );
        ensure!(
            c.rp.len() <= 12000 && c.hrp.len() <= 12000,
            "Fiche trop longue"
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
                .context("Fiche introuvable")?;
            ensure!(
                old.owner == uid,
                "Seul le propriétaire peut modifier la fiche"
            );
            ensure!(
                old.name == c.name.trim() && old.server == c.server.trim(),
                "Changement d’identité non pris en charge dans ce prototype"
            );
            db.execute(
                "UPDATE characters SET rp=?1,hrp=?2 WHERE id=?3",
                params![c.rp, c.hrp, cid],
            )?;
            return Ok(cid.into());
        }
        let cid = id();
        db.execute("INSERT INTO characters VALUES(?1,?2,?3,?4,?5,?6,?7,?8,0)", params![cid,uid,c.name.trim(),c.server.trim(),key(&c.name),key(&c.server),c.rp,c.hrp]).context("Ce nom existe peut-être déjà sur ce serveur ; contacte la modération en cas d’usurpation")?;
        Ok(cid)
    }
    pub fn moderate(&self, uid: &str, cid: &str, hidden: bool, reason: &str) -> Result<()> {
        ensure!(self.user(uid)?.moderator, "Réservé à la modération");
        ensure!(
            !reason.trim().is_empty() && reason.len() <= 1000,
            "Motif requis, 1000 octets maximum"
        );
        let mut db = self.db()?;
        let tx = db.transaction()?;
        ensure!(
            tx.execute(
                "UPDATE characters SET hidden=?1 WHERE id=?2",
                params![hidden, cid]
            )? > 0,
            "Fiche introuvable"
        );
        tx.execute(
            "INSERT INTO moderation VALUES(?1,?2,?3,?4,?5)",
            params![id(), uid, cid, reason, now()],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn places(&self, uid: &str) -> Result<Vec<Place>> {
        let moderator = self.user(uid)?.moderator;
        let db = self.db()?;
        let mut q=db.prepare("SELECT id,name,description,menu,EXISTS(SELECT 1 FROM managers WHERE pid=places.id AND uid=?1) FROM places ORDER BY name")?;
        let rows = q
            .query_map([uid], |r| {
                Ok(Place {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    menu: r.get(3)?,
                    can_edit: moderator || r.get::<_, bool>(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
    pub fn save_place(&self, uid: &str, p: &Place, pid: Option<&str>) -> Result<String> {
        ensure!(
            !p.name.trim().is_empty()
                && p.name.len() <= 240
                && p.menu.len() <= 12000
                && p.description.len() <= 12000,
            "Nom requis ou lieu trop long"
        );
        let moderator = self.user(uid)?.moderator;
        let db = self.db()?;
        if let Some(pid) = pid {
            let place = self
                .places(uid)?
                .into_iter()
                .find(|p| p.id == pid)
                .context("Lieu introuvable")?;
            ensure!(
                place.can_edit,
                "Réservé au responsable du lieu et à la modération"
            );
            db.execute(
                "UPDATE places SET name=?1,description=?2,menu=?3 WHERE id=?4",
                params![p.name, p.description, p.menu, pid],
            )?;
            Ok(pid.into())
        } else {
            ensure!(moderator, "La modération doit créer les lieux");
            let pid = id();
            db.execute(
                "INSERT INTO places VALUES(?1,?2,?3,?4)",
                params![pid, p.name, p.description, p.menu],
            )?;
            Ok(pid)
        }
    }
    pub fn manager(&self, uid: &str, pid: &str, guest: &str) -> Result<()> {
        ensure!(self.user(uid)?.moderator, "Réservé à la modération");
        self.user(guest)?;
        ensure!(
            self.places(uid)?.iter().any(|p| p.id == pid),
            "Lieu introuvable"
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
        self.user(uid)?;
        let db = self.db()?;
        let mut q =
            db.prepare("SELECT id,owner,title,private,pid,description FROM scenes ORDER BY title")?;
        let rows = q
            .query_map([], Self::scene_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|s| {
                if Self::can_scene(&db, uid, &s)? {
                    Ok(s)
                } else {
                    Ok(Scene {
                        id: s.id,
                        title: s.title,
                        private: true,
                        locked: true,
                        ..Default::default()
                    })
                }
            })
            .collect()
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
            .context("Scène introuvable")?;
        ensure!(
            Self::can_scene(&db, uid, &s)?,
            "Invitation requise pour cette scène privée"
        );
        let mut q=db.prepare("SELECT c.id,c.owner,c.name,c.server,'','',c.hidden FROM presence p JOIN characters c ON c.id=p.cid WHERE p.sid=?1 AND p.expires>?2 AND c.hidden=0 ORDER BY c.name")?;
        s.participants = q
            .query_map(params![sid, now()], Self::character_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(s)
    }
    pub fn create_scene(&self, uid: &str, s: &Scene) -> Result<String> {
        self.user(uid)?;
        ensure!(
            !s.title.trim().is_empty() && s.title.len() <= 240 && s.description.len() <= 6000,
            "Titre requis ou scène trop longue"
        );
        if let Some(pid) = &s.place_id {
            ensure!(
                self.places(uid)?.iter().any(|p| &p.id == pid),
                "Lieu introuvable"
            );
        }
        let sid = id();
        self.db()?.execute(
            "INSERT INTO scenes VALUES(?1,?2,?3,?4,?5,?6)",
            params![sid, uid, s.title, s.private, s.place_id, s.description],
        )?;
        Ok(sid)
    }
    pub fn invite(&self, uid: &str, sid: &str, guest: &str) -> Result<()> {
        let s = self.scene(uid, sid)?;
        ensure!(s.owner == uid, "Seul l’organisateur peut inviter");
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
            self.characters(uid)?
                .iter()
                .any(|c| c.id == cid && c.owner == uid && !c.hidden),
            "Choisis un de tes personnages publiés"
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
        self.db()?
            .execute("DELETE FROM tokens WHERE uid=?1", [uid])?;
        Ok(())
    }
}
