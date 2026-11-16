//! Stockage strictement local. Aucun client réseau dans ce module.
use crate::model::*;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub struct Notebook {
    path: PathBuf,
}
#[derive(Serialize, Deserialize)]
struct Export {
    format: String,
    version: u8,
    observer: String,
    entries: Vec<PrivateEntry>,
}

impl Notebook {
    pub fn new(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(p) = path.as_ref().parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(p)?;
        }
        let this = Self {
            path: path.as_ref().into(),
        };
        this.db()?.execute_batch("CREATE TABLE IF NOT EXISTS entries(observer TEXT NOT NULL,server TEXT NOT NULL,target TEXT NOT NULL,name TEXT NOT NULL,description TEXT NOT NULL,notes TEXT NOT NULL,PRIMARY KEY(observer,server,target));")?;
        Ok(this)
    }
    fn db(&self) -> Result<Connection> {
        Ok(Connection::open(&self.path)?)
    }
    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PrivateEntry> {
        Ok(PrivateEntry {
            observer: r.get(0)?,
            server: r.get(1)?,
            name: r.get(2)?,
            description: r.get(3)?,
            notes: r.get(4)?,
        })
    }
    fn validate(e: &PrivateEntry) -> Result<()> {
        ensure!(
            !e.observer.is_empty() && !e.name.trim().is_empty() && !e.server.trim().is_empty(),
            "Personnage actif, nom et serveur requis"
        );
        ensure!(
            e.name.len() <= 320
                && e.server.len() <= 320
                && e.description.len() <= 30000
                && e.notes.len() <= 30000,
            "Fiche privée trop longue"
        );
        Ok(())
    }
    pub fn save(&self, e: &PrivateEntry) -> Result<()> {
        Self::validate(e)?;
        self.db()?.execute("INSERT INTO entries VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(observer,server,target) DO UPDATE SET name=excluded.name,description=excluded.description,notes=excluded.notes",params![e.observer,key(&e.server),key(&e.name),e.name.trim(),e.description,e.notes])?;
        Ok(())
    }
    pub fn get(&self, observer: &str, server: &str, name: &str) -> Result<PrivateEntry> {
        Ok(self.db()?.query_row("SELECT observer,server,name,description,notes FROM entries WHERE observer=?1 AND server=?2 AND target=?3",params![observer,key(server),key(name)],Self::row).optional()?.unwrap_or(PrivateEntry{observer:observer.into(),server:server.into(),name:name.into(),..Default::default()}))
    }
    pub fn entries(&self, observer: &str) -> Result<Vec<PrivateEntry>> {
        let db = self.db()?;
        let mut q=db.prepare("SELECT observer,server,name,description,notes FROM entries WHERE observer=?1 ORDER BY name")?;
        let rows = q
            .query_map([observer], Self::row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
    pub fn export(&self, path: &Path, observer: &str) -> Result<()> {
        let payload = Export {
            format: "nexus-private-notebook".into(),
            version: 1,
            observer: observer.into(),
            entries: self.entries(observer)?,
        };
        std::fs::write(path, serde_json::to_vec_pretty(&payload)?)?;
        Ok(())
    }
    pub fn import(&self, path: &Path, observer: &str) -> Result<usize> {
        ensure!(!observer.is_empty(), "Choisis ton personnage actif");
        ensure!(
            std::fs::metadata(path)?.len() <= 5_000_000,
            "Export trop volumineux (maximum 5 Mo)"
        );
        let mut p: Export =
            serde_json::from_slice(&std::fs::read(path)?).context("Export invalide")?;
        ensure!(
            p.format == "nexus-private-notebook" && p.version == 1 && p.entries.len() <= 10000,
            "Format non reconnu"
        );
        for e in &mut p.entries {
            e.observer = observer.into();
            Self::validate(e)?;
        }
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let mut count = 0;
        for e in p.entries {
            count += tx.execute(
                "INSERT OR IGNORE INTO entries VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    observer,
                    key(&e.server),
                    key(&e.name),
                    e.name,
                    e.description,
                    e.notes
                ],
            )?;
        }
        tx.commit()?;
        Ok(count)
    }
}
