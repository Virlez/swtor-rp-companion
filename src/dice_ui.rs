use crate::{
    dice::{self, DiceBook, DiceFavorite, HistoryEntry, LocalSource, RollRequest, RollWorker},
    theme,
};
use eframe::egui::{self, RichText};
use rollz_core::{AdvantageMode, RandomSource, RollBatch, RollMode, Token, TotalKind};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const NOTICE_DURATION: Duration = Duration::from_secs(8);

pub(crate) struct DicePanel {
    book: DiceBook,
    worker: Option<RollWorker>,
    contact: Option<String>,
    observer: Option<String>,
    formula: String,
    favorite_name: String,
    mode: RollMode,
    source: LocalSource,
    favorites: Vec<DiceFavorite>,
    history: Vec<HistoryEntry>,
    last: Option<RollBatch>,
    pending: bool,
    status: String,
    notice: Option<(Instant, String)>,
}

impl DicePanel {
    pub(crate) fn new(path: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            book: DiceBook::new(path)?,
            worker: None,
            contact: std::env::var("NEXUS_ROLLZ_CONTACT")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            observer: None,
            formula: String::new(),
            favorite_name: String::new(),
            mode: RollMode::default(),
            source: LocalSource::Crypto,
            favorites: vec![],
            history: vec![],
            last: None,
            pending: false,
            status: String::new(),
            notice: None,
        })
    }

    fn refresh(&mut self) {
        let Some(observer) = self.observer.as_deref() else {
            return;
        };
        match (self.book.favorites(observer), self.book.history(observer)) {
            (Ok(favorites), Ok(history)) => {
                self.favorites = favorites;
                self.history = history;
            }
            (Err(error), _) | (_, Err(error)) => {
                self.status = format!("Carnet de dés indisponible : {error}")
            }
        }
    }

    pub(crate) fn synchronize(&mut self, observer: Option<String>) {
        if self.observer == observer {
            return;
        }
        self.observer = observer;
        self.formula.clear();
        self.favorite_name.clear();
        self.mode = RollMode::default();
        self.source = LocalSource::Crypto;
        self.history.clear();
        self.favorites.clear();
        self.last = None;
        self.notice = None;
        self.status.clear();
        self.refresh();
    }

    pub(crate) fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        match worker.try_recv() {
            Ok(done) => {
                self.pending = false;
                // The worker saved against its original identity, never the active
                // identity at completion; don't display another character's result.
                if self.observer.as_deref() == Some(&done.observer) {
                    match done.result {
                        Ok(batch) => {
                            self.notice = Some((Instant::now() + NOTICE_DURATION, summary(&batch)));
                            self.last = Some(batch);
                            self.status = done
                                .storage_error
                                .map(|e| format!("Jet réussi mais historique non enregistré : {e}"))
                                .unwrap_or_default();
                            self.refresh();
                        }
                        Err(error) => {
                            self.last = None;
                            self.status = format!("Jet non effectué : {error}");
                        }
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.worker = None;
                self.pending = false;
                self.status = "Worker de dés interrompu ; réessaie.".into();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    pub(crate) fn mini_notice(&mut self, ctx: &egui::Context) -> Option<&str> {
        if let Some((deadline, text)) = &self.notice {
            if let Some(left) = deadline.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(left);
                return Some(text);
            }
        }
        None
    }

    fn launch(&mut self, ctx: &egui::Context) -> anyhow::Result<()> {
        anyhow::ensure!(!self.pending, "Jet déjà en cours.");
        let observer = self
            .observer
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Choisis ton personnage actif."))?;
        if self.worker.is_none() {
            let wake_ctx = ctx.clone();
            let started =
                RollWorker::start(self.book.clone(), self.contact.as_deref(), move || {
                    wake_ctx.request_repaint()
                });
            self.worker = Some(match started {
                Ok(worker) => worker,
                Err(_) if self.source == LocalSource::Crypto && self.contact.is_some() => {
                    // A malformed optional contact cannot prevent local rolls.
                    self.contact = None;
                    let wake_ctx = ctx.clone();
                    RollWorker::start(self.book.clone(), None, move || wake_ctx.request_repaint())?
                }
                Err(error) => return Err(error),
            });
        }
        let worker = self.worker.as_ref().unwrap();
        worker.submit(RollRequest {
            observer,
            formula: self.formula.clone(),
            mode: self.mode.clone(),
            source: self.source,
        })?;
        self.pending = true;
        self.status = "Jet en cours…".into();
        self.last = None;
        Ok(())
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, observer: Option<String>, name: &str) {
        self.synchronize(observer);
        self.poll();
        ui.heading("Rollz · Dés personnels");
        ui.weak("Jets privés et favoris sur ce PC uniquement. Aucun jet publié.");
        let Some(observer) = self.observer.clone() else {
            ui.label("Choisis un personnage actif pour lancer les dés et enregistrer tes favoris.");
            return;
        };
        ui.label(RichText::new(name).color(theme::TEAL));
        egui::ScrollArea::vertical()
            .id_salt("dice-panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                theme::card().show(ui, |ui| {
                    ui.label("Formule");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.formula)
                            .hint_text("2d6+3 ; 1d20")
                            .char_limit(500)
                            .desired_width(f32::INFINITY),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for side in [4, 6, 8, 10, 12, 20, 100] {
                            if ui.button(format!("d{side}")).clicked() {
                                if !self.formula.trim().is_empty() {
                                    self.formula.push('+');
                                }
                                self.formula.push_str(&format!("1d{side}"));
                            }
                        }
                        if ui.button("Effacer").clicked() {
                            self.formula.clear();
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        let mut mode = if self.mode.success_mode {
                            3
                        } else {
                            match self.mode.advantage_mode {
                                AdvantageMode::None => 0,
                                AdvantageMode::Advantage => 1,
                                AdvantageMode::Disadvantage => 2,
                            }
                        };
                        egui::ComboBox::from_id_salt("dice-mode")
                            .selected_text(["Normal", "Avantage", "Désavantage", "Réussites"][mode])
                            .show_ui(ui, |ui| {
                                for (value, label) in
                                    ["Normal", "Avantage", "Désavantage", "Réussites"]
                                        .iter()
                                        .enumerate()
                                {
                                    ui.selectable_value(&mut mode, value, *label);
                                }
                            });
                        self.mode = RollMode {
                            advantage_mode: match mode {
                                1 => AdvantageMode::Advantage,
                                2 => AdvantageMode::Disadvantage,
                                _ => AdvantageMode::None,
                            },
                            success_mode: mode == 3,
                        };
                        egui::ComboBox::from_id_salt("dice-source")
                            .selected_text(match self.source {
                                LocalSource::Crypto => "Crypto locale",
                                LocalSource::PreferRandomOrg => "RANDOM.ORG + secours",
                                LocalSource::TrueRandomOnly => "RANDOM.ORG strict",
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.source,
                                    LocalSource::Crypto,
                                    "Crypto locale",
                                );
                                ui.add_enabled_ui(self.contact.is_some(), |ui| {
                                    ui.selectable_value(
                                        &mut self.source,
                                        LocalSource::PreferRandomOrg,
                                        "RANDOM.ORG + secours",
                                    );
                                    ui.selectable_value(
                                        &mut self.source,
                                        LocalSource::TrueRandomOnly,
                                        "RANDOM.ORG strict",
                                    );
                                });
                            });
                        let validity = dice::validate(&self.formula, &self.mode);
                        if ui
                            .add_enabled(
                                validity.is_ok() && !self.pending,
                                egui::Button::new("Lancer"),
                            )
                            .clicked()
                        {
                            if let Err(e) = self.launch(ui.ctx()) {
                                self.status = e.to_string();
                            }
                        }
                        if self.pending {
                            ui.spinner();
                        }
                    });
                    if !self.formula.trim().is_empty() {
                        if let Err(error) = dice::validate(&self.formula, &self.mode) {
                            ui.small(RichText::new(error.to_string()).color(theme::MUTED));
                        }
                    }
                    if self.contact.is_none() {
                        ui.weak("RANDOM.ORG requiert un contact public configuré par l’opérateur.");
                    }
                    if !self.status.is_empty() {
                        ui.label(&self.status);
                    }
                });
                if let Some(batch) = &self.last {
                    theme::card().show(ui, |ui| render_batch(ui, batch));
                }
                ui.add_space(6.);
                theme::card().show(ui, |ui| {
                    ui.heading("Favoris du personnage");
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.favorite_name)
                                .hint_text("Nom du favori")
                                .char_limit(80)
                                .desired_width(160.),
                        );
                        if ui
                            .add_enabled(
                                !self.favorite_name.trim().is_empty(),
                                egui::Button::new("Enregistrer la formule"),
                            )
                            .clicked()
                        {
                            let favorite = DiceFavorite {
                                name: self.favorite_name.clone(),
                                formula: self.formula.clone(),
                                mode: self.mode.clone(),
                            };
                            match self.book.save_favorite(&observer, &favorite) {
                                Ok(()) => {
                                    self.favorite_name.clear();
                                    self.status = "Favori enregistré.".into();
                                    self.refresh();
                                }
                                Err(e) => self.status = e.to_string(),
                            }
                        }
                    });
                    let mut remove = None;
                    for favorite in &self.favorites {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button(&favorite.name)
                                .on_hover_text(&favorite.formula)
                                .clicked()
                            {
                                self.formula = favorite.formula.clone();
                                self.mode = favorite.mode.clone();
                            }
                            ui.weak(&favorite.formula);
                            if ui.small_button("Supprimer").clicked() {
                                remove = Some(favorite.name.clone());
                            }
                        });
                    }
                    if let Some(name) = remove {
                        match self.book.delete_favorite(&observer, &name) {
                            Ok(_) => self.refresh(),
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                });
                ui.add_space(6.);
                theme::card().show(ui, |ui| {
                    ui.heading("Historique · 30 derniers jets");
                    if self.history.is_empty() {
                        ui.weak("Aucun jet enregistré.");
                    }
                    for entry in &self.history {
                        let totals = entry
                            .batch
                            .executions
                            .iter()
                            .take(6)
                            .map(|e| e.result.total.to_string())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        ui.push_id(entry.id, |ui| {
                            if ui
                                .button(format!(
                                    "{} → {}{}",
                                    entry.batch.input,
                                    totals,
                                    if entry.batch.executions.len() > 6 {
                                        " …"
                                    } else {
                                        ""
                                    }
                                ))
                                .clicked()
                            {
                                self.last = Some(entry.batch.clone());
                            }
                        });
                    }
                });
            });
    }
}
fn summary(batch: &RollBatch) -> String {
    let count = batch.executions.len();
    let totals = batch
        .executions
        .iter()
        .take(3)
        .map(|e| e.result.total.to_string())
        .collect::<Vec<_>>()
        .join(" · ");
    if count == 1 && batch.executions[0].result.total_kind == TotalKind::Successes {
        format!("Réussites : {totals}")
    } else {
        format!("Jet : {totals}{}", if count > 3 { " …" } else { "" })
    }
}

fn render_batch(ui: &mut egui::Ui, batch: &RollBatch) {
    ui.heading("Résultat");
    for (index, execution) in batch.executions.iter().enumerate() {
        let result = &execution.result;
        ui.push_id(index, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} : {}",
                        if result.total_kind == TotalKind::Successes {
                            "Réussites"
                        } else {
                            "Total"
                        },
                        result.total
                    ))
                    .size(20.)
                    .strong()
                    .color(theme::GOLD),
                );
                ui.label(&execution.formula);
                ui.weak(match result.random_source {
                    Some(RandomSource::Randomorg) => "RANDOM.ORG",
                    Some(RandomSource::Crypto) => "Crypto locale / secours",
                    None => "Source non renseignée",
                });
            });
            if result.critical_failure == Some(true) {
                ui.label("Échec critique");
            }
            egui::CollapsingHeader::new("Détail des dés")
                .default_open(batch.executions.len() == 1)
                .show(ui, |ui| {
                    for (token, detail) in result.tokens.iter().zip(&result.token_results) {
                        match (token, detail) {
                            (Token::Dice { raw, .. }, Some(detail)) => {
                                if detail.ignored {
                                    ui.label(format!("{raw} : ignoré"));
                                    continue;
                                }
                                let rolls = detail
                                    .final_rolls
                                    .iter()
                                    .map(u32::to_string)
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                ui.label(format!("{raw} : [{rolls}] → {}", detail.subtotal));
                                if !detail.original_rolls.is_empty() {
                                    ui.weak(format!(
                                        "Avant relances : {:?}",
                                        detail.original_rolls
                                    ));
                                }
                                if let Some(pair) = detail.advantage_pair {
                                    ui.weak(format!(
                                        "Paire : {:?} ; conservé : {}",
                                        pair,
                                        detail.kept_first.unwrap_or_default()
                                    ));
                                }
                                if !detail.bonus_rolls.is_empty() {
                                    ui.weak(format!("Bonus : {:?}", detail.bonus_rolls));
                                }
                                if !detail.success_matches.is_empty() {
                                    ui.weak(format!("Réussites : {}", detail.success_count));
                                }
                            }
                            (Token::Modifier { value, .. }, _) => {
                                ui.label(format!("Modificateur : {value:+}"));
                            }
                            _ => {}
                        }
                    }
                });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notice_survives_minimized_poll_then_expires_and_is_cleared_on_actor_change() {
        let temp = tempfile::tempdir().unwrap();
        let mut panel = DicePanel::new(&temp.path().join("private.sqlite")).unwrap();
        let ctx = egui::Context::default();
        panel.synchronize(Some("alice".into()));
        panel.formula = "1d1+2".into();
        panel.launch(&ctx).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        // The mini-bar calls poll even when the dice tab is hidden.
        while panel.pending {
            assert!(Instant::now() < deadline);
            panel.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(panel.mini_notice(&ctx), Some("Jet : 3"));
        panel.notice.as_mut().unwrap().0 = Instant::now() - Duration::from_millis(1);
        assert!(panel.mini_notice(&ctx).is_none());
        panel.notice = Some((Instant::now() + NOTICE_DURATION, "Jet : 3".into()));
        panel.synchronize(Some("bob".into()));
        assert!(panel.mini_notice(&ctx).is_none());
        assert!(panel.history.is_empty() && panel.last.is_none());
    }
}
