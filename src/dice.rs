//! Native Rollz consumer. All histories and favorites remain on this PC.
use crate::model::key;
use anyhow::{ensure, Context, Result};
use rollz_core::{RandomOrgClient, RandomPolicy, RollBatch, RollLimits, RollMode};
use rusqlite::{params, Connection};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::Duration,
};

const MAX_FAVORITES: i64 = 30;
const MAX_HISTORY: i64 = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiceFavorite {
    pub name: String,
    pub formula: String,
    pub mode: RollMode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: i64,
    pub timestamp: i64,
    pub batch: RollBatch,
}

#[derive(Clone)]
pub struct DiceBook {
    path: PathBuf,
}

fn scoped(observer: &str) -> Result<()> {
    ensure!(!observer.trim().is_empty(), "Choisis ton personnage actif.");
    Ok(())
}

pub fn validate(formula: &str, mode: &RollMode) -> Result<()> {
    rollz_core::prepare_roll(formula.trim(), mode.clone(), &RollLimits::default())?;
    Ok(())
}

impl DiceBook {
    pub fn new(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let book = Self { path: path.into() };
        book.db()?.execute_batch(
            "CREATE TABLE IF NOT EXISTS dice_favorites(
                observer TEXT NOT NULL, label_key TEXT NOT NULL, label TEXT NOT NULL,
                formula TEXT NOT NULL, mode TEXT NOT NULL, PRIMARY KEY(observer,label_key)
             );
             CREATE TABLE IF NOT EXISTS dice_history(
                id INTEGER PRIMARY KEY, observer TEXT NOT NULL, timestamp INTEGER NOT NULL DEFAULT (unixepoch()), batch TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS dice_history_observer ON dice_history(observer,id DESC);",
        )?;
        Ok(book)
    }

    fn db(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        db.busy_timeout(Duration::from_secs(2))?;
        Ok(db)
    }

    pub fn favorites(&self, observer: &str) -> Result<Vec<DiceFavorite>> {
        scoped(observer)?;
        let db = self.db()?;
        let mut query = db.prepare(
            "SELECT label,formula,mode FROM dice_favorites WHERE observer=?1 ORDER BY label_key",
        )?;
        let rows = query.query_map([observer], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (name, formula, mode) = row?;
            Ok(DiceFavorite {
                name,
                formula,
                mode: serde_json::from_str(&mode)?,
            })
        })
        .collect()
    }

    pub fn save_favorite(&self, observer: &str, favorite: &DiceFavorite) -> Result<()> {
        scoped(observer)?;
        let label = favorite.name.trim();
        ensure!(
            !label.is_empty() && label.chars().count() <= 80,
            "Nom de favori : 1 à 80 caractères."
        );
        validate(&favorite.formula, &favorite.mode)?;
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM dice_favorites WHERE observer=?1 AND label_key<>?2",
            params![observer, key(label)],
            |r| r.get(0),
        )?;
        ensure!(count < MAX_FAVORITES, "Maximum 30 favoris par personnage.");
        tx.execute(
            "INSERT INTO dice_favorites VALUES(?1,?2,?3,?4,?5) ON CONFLICT(observer,label_key) DO UPDATE SET label=excluded.label,formula=excluded.formula,mode=excluded.mode",
            params![observer,key(label),label,favorite.formula.trim(),serde_json::to_string(&favorite.mode)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_favorite(&self, observer: &str, name: &str) -> Result<bool> {
        scoped(observer)?;
        Ok(self.db()?.execute(
            "DELETE FROM dice_favorites WHERE observer=?1 AND label_key=?2",
            params![observer, key(name)],
        )? != 0)
    }

    pub fn history(&self, observer: &str) -> Result<Vec<HistoryEntry>> {
        scoped(observer)?;
        let db = self.db()?;
        let mut query = db.prepare("SELECT id,timestamp,batch FROM dice_history WHERE observer=?1 ORDER BY id DESC LIMIT ?2")?;
        let rows = query.query_map(params![observer, MAX_HISTORY], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.map(|r| {
            let (id, timestamp, json) = r?;
            Ok(HistoryEntry {
                id,
                timestamp,
                batch: serde_json::from_str(&json)?,
            })
        })
        .collect()
    }

    fn record(&self, observer: &str, batch: &RollBatch) -> Result<()> {
        scoped(observer)?;
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO dice_history(observer,batch) VALUES(?1,?2)",
            params![observer, serde_json::to_string(batch)?],
        )?;
        tx.execute("DELETE FROM dice_history WHERE observer=?1 AND id NOT IN (SELECT id FROM dice_history WHERE observer=?1 ORDER BY id DESC LIMIT ?2)", params![observer,MAX_HISTORY])?;
        tx.commit()?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LocalSource {
    #[default]
    Crypto,
    PreferRandomOrg,
    TrueRandomOnly,
}

pub struct RollRequest {
    pub observer: String,
    pub formula: String,
    pub mode: RollMode,
    pub source: LocalSource,
}

pub struct CompletedRoll {
    pub observer: String,
    pub result: std::result::Result<RollBatch, String>,
    pub storage_error: Option<String>,
}

/// Single, bounded worker preserves the HTTP provider's process-local quota
/// and never blocks egui's render thread. A job retains its original observer.
pub struct RollWorker {
    tx: SyncSender<RollRequest>,
    rx: Receiver<CompletedRoll>,
    has_random_org: bool,
    in_flight: AtomicBool,
}

impl RollWorker {
    pub fn start(
        book: DiceBook,
        contact: Option<&str>,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        let provider = contact.map(RandomOrgClient::new).transpose()?;
        let has_random_org = provider.is_some();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (tx, requests) = mpsc::sync_channel::<RollRequest>(1);
        let (results, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("nexus-dice".into())
            .spawn(move || {
                while let Ok(job) = requests.recv() {
                    let limits = RollLimits::default();
                    let result = runtime
                        .block_on(async {
                            match job.source {
                                LocalSource::Crypto => {
                                    rollz_core::execute_crypto(&job.formula, job.mode, &limits)
                                        .await
                                }
                                LocalSource::PreferRandomOrg | LocalSource::TrueRandomOnly => {
                                    let policy = if job.source == LocalSource::TrueRandomOnly {
                                        RandomPolicy::TrueRandomOnly
                                    } else {
                                        RandomPolicy::PreferRandomOrg
                                    };
                                    match provider.as_ref() {
                                        Some(provider) => {
                                            provider
                                                .roll(&job.formula, job.mode, &limits, policy)
                                                .await
                                        }
                                        None => Err(rollz_core::RollError(
                                            "RANDOM.ORG non configuré.".into(),
                                        )),
                                    }
                                }
                            }
                        })
                        .map_err(|error| error.to_string());
                    let storage_error = result
                        .as_ref()
                        .ok()
                        .and_then(|batch| book.record(&job.observer, batch).err())
                        .map(|e| e.to_string());
                    if results
                        .send(CompletedRoll {
                            observer: job.observer,
                            result,
                            storage_error,
                        })
                        .is_err()
                    {
                        break;
                    }
                    wake();
                }
            })
            .context("Impossible de lancer le worker de dés")?;
        Ok(Self {
            tx,
            rx,
            has_random_org,
            in_flight: AtomicBool::new(false),
        })
    }

    pub fn has_random_org(&self) -> bool {
        self.has_random_org
    }

    pub fn submit(&self, job: RollRequest) -> Result<()> {
        scoped(&job.observer)?;
        validate(&job.formula, &job.mode)?;
        ensure!(
            job.source == LocalSource::Crypto || self.has_random_org,
            "RANDOM.ORG non configuré."
        );
        ensure!(
            !self.in_flight.swap(true, Ordering::AcqRel),
            "Jet déjà en cours."
        );
        if let Err(error) = self.tx.try_send(job) {
            self.in_flight.store(false, Ordering::Release);
            return Err(anyhow::anyhow!("Jet non lancé : {error}"));
        }
        Ok(())
    }

    pub fn try_recv(&self) -> std::result::Result<CompletedRoll, mpsc::TryRecvError> {
        let result = self.rx.try_recv();
        if result.is_ok() || matches!(result, Err(mpsc::TryRecvError::Disconnected)) {
            self.in_flight.store(false, Ordering::Release);
        }
        result
    }

    pub fn recv_timeout(
        &self,
        duration: Duration,
    ) -> std::result::Result<CompletedRoll, mpsc::RecvTimeoutError> {
        let result = self.rx.recv_timeout(duration);
        if result.is_ok() || matches!(result, Err(mpsc::RecvTimeoutError::Disconnected)) {
            self.in_flight.store(false, Ordering::Release);
        }
        result
    }
}
