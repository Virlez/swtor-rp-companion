use crate::{
    dice::{self, DiceBook, DiceFavorite, HistoryEntry, LocalSource, RollRequest, RollWorker},
    theme,
};
use eframe::egui::{self, Color32, RichText};
use rollz_core::{AdvantageMode, RandomSource, RollBatch, RollMode, Token, TotalKind};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const NOTICE_DURATION: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, PartialEq, Eq)]
enum SideTab {
    Favorites,
    Rooms,
    History,
}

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
    room: crate::room_ui::RoomPanel,
    side_tab: SideTab,
    quantity: u32,
    modifier: i32,
    expert: bool,
    compact_sidebar: bool,
    confirm_remove: Option<String>,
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
            room: crate::room_ui::RoomPanel::default(),
            side_tab: SideTab::Favorites,
            quantity: 1,
            modifier: 0,
            expert: false,
            compact_sidebar: false,
            confirm_remove: None,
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
        self.confirm_remove = None;
        self.compact_sidebar = false;
        self.mode = RollMode::default();
        self.source = LocalSource::Crypto;
        self.quantity = 1;
        self.modifier = 0;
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

    pub(crate) fn active_room_id(&self) -> Option<&str> {
        self.room.active_id()
    }
    pub(crate) fn show_room(&mut self) {
        self.side_tab = SideTab::Rooms;
        self.compact_sidebar = true;
    }
    pub(crate) fn room_available(&self) -> bool {
        self.room.available_for_join()
    }
    pub(crate) fn room_host_link(&self) -> Option<(String, String, String)> {
        self.room.host_link()
    }
    pub(crate) fn adopt_scene_room(
        &mut self,
        access: crate::rooms::RoomAccess,
        origin: String,
    ) -> anyhow::Result<()> {
        self.room.adopt_scene_room(access, origin)?;
        self.side_tab = SideTab::Rooms;
        self.compact_sidebar = true;
        Ok(())
    }
    pub(crate) fn room_tick(&mut self, ctx: &egui::Context) {
        self.room.tick(ctx);
    }

    pub(crate) fn mini_notice(&mut self, ctx: &egui::Context) -> Option<&str> {
        if let Some(text) = self.room.notice(ctx) {
            return Some(text);
        }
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

    fn add_die(&mut self, sides: u32) {
        if !self.expert {
            // Merge only a single plain positive group of the same type.
            // Never rewrite a signed, advanced or multi-formula expression.
            if let Some((count, existing)) = self.formula.trim().split_once('d') {
                if count.chars().all(|c| c.is_ascii_digit())
                    && existing.parse::<u32>().ok() == Some(sides)
                {
                    if let Ok(count) = count.parse::<u32>() {
                        if count > 0 && count <= 100 {
                            if let Some(total) =
                                count.checked_add(self.quantity).filter(|n| *n <= 100)
                            {
                                self.formula = format!("{total}d{sides}");
                            } else {
                                self.status = "Maximum 100 dés par formule.".into();
                            }
                            return;
                        }
                    }
                }
            }
        }
        if !self.formula.trim().is_empty() {
            self.formula.push('+');
        }
        self.formula.push_str(&format!("{}d{sides}", self.quantity));
    }

    fn mode_warning(&self) -> Option<&'static str> {
        let (request, mode) = rollz_core::prepare_roll(
            self.formula.trim(),
            self.mode.clone(),
            &rollz_core::RollLimits::default(),
        )
        .ok()?;
        let groups = request.formulas[0]
            .tokens
            .iter()
            .filter(|t| matches!(t, Token::Dice { .. }))
            .count();
        if mode.success_mode && groups > 1 {
            Some("Pair/Impair : seul le premier groupe de dés est lancé. Les autres sont ignorés.")
        } else if mode.advantage_mode != AdvantageMode::None && groups > 1 {
            Some("Avantage/Désavantage : seul le premier groupe bénéficie du mode.")
        } else {
            None
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        observer: Option<String>,
        name: &str,
        community_origin: &str,
    ) {
        self.synchronize(observer);
        self.poll();
        self.room.prefill_address(community_origin);
        let observer = self.observer.clone();
        if observer.is_none() && self.side_tab == SideTab::Favorites {
            self.side_tab = SideTab::Rooms;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("ROLLZ").size(23.).strong().color(theme::GOLD));
            theme::caption(ui, "LANCEUR DE DÉS");
            let display = if observer.is_some() { name } else { "INVITÉ" };
            ui.add(
                egui::Label::new(RichText::new(display).color(theme::TEAL).size(12.)).truncate(),
            )
            .on_hover_text(display);
            if self.room.joined() {
                theme::badge(ui, "ROOM CONNECTÉE", theme::TEAL);
            }
        });
        let compact = ui.available_width() < 740. || ui.available_height() < 380.;
        if compact {
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(!self.compact_sidebar, "Jet").clicked() {
                    self.compact_sidebar = false;
                }
                for (tab, label) in [
                    (SideTab::Favorites, "Favoris"),
                    (SideTab::Rooms, "Room"),
                    (SideTab::History, "Historique"),
                ] {
                    if ui
                        .selectable_label(self.compact_sidebar && self.side_tab == tab, label)
                        .clicked()
                    {
                        self.compact_sidebar = true;
                        self.side_tab = tab;
                    }
                }
            });
            if !self.compact_sidebar {
                self.roll_actions(ui, observer.is_some(), true);
                if let Some(batch) = &self.last {
                    ui.label(
                        RichText::new(format!("Dernier jet · {}", summary(batch)))
                            .strong()
                            .color(theme::GOLD),
                    );
                }
            }
            egui::ScrollArea::vertical()
                .id_salt(if self.compact_sidebar {
                    "dice-compact-side"
                } else {
                    "dice-compact-jet"
                })
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.compact_sidebar {
                        self.side_content(ui, observer.as_deref(), name);
                    } else {
                        self.composer(ui, observer.is_some(), false);
                        self.result_panel(ui);
                    }
                });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("dice-panel")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = ui.available_width();
                    let left = (width - 12.) * 0.60;
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(left, 0.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(left);
                                self.composer(ui, observer.is_some(), true);
                                self.result_panel(ui);
                            },
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2((width - left - 12.).max(230.), 0.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                self.sidebar(ui, observer.as_deref(), name);
                            },
                        );
                    });
                });
        }
    }

    fn composer(&mut self, ui: &mut egui::Ui, has_actor: bool, show_actions: bool) {
        theme::card().inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.;
            ui.spacing_mut().button_padding.y = 5.;
            ui.horizontal(|ui| {
                theme::caption(ui, "CONSTRUIRE UN JET");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.selectable_value(&mut self.expert, true, "Expert");
                    ui.selectable_value(&mut self.expert, false, "Classique");
                });
            });
            ui.add(
                egui::TextEdit::singleline(&mut self.formula)
                    .font(egui::FontId::monospace(19.))
                    .hint_text("Ex. 2d6 + 3")
                    .char_limit(500)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
                ui.spacing_mut().interact_size.y = 28.;
                ui.allocate_ui_with_layout(
                    egui::vec2(208., 28.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label("Quantité");
                        if ui
                            .add_sized([32., 28.], egui::Button::new("−"))
                            .on_hover_text("Diminuer la quantité")
                            .clicked()
                        {
                            self.quantity = self.quantity.saturating_sub(1).max(1);
                        }
                        ui.add_sized(
                            [58., 28.],
                            egui::DragValue::new(&mut self.quantity)
                                .range(1..=100)
                                .prefix("× "),
                        );
                        if ui
                            .add_sized([32., 28.], egui::Button::new("+"))
                            .on_hover_text("Augmenter la quantité")
                            .clicked()
                        {
                            self.quantity = (self.quantity + 1).min(100);
                        }
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(190., 28.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label("Modif.");
                        if ui
                            .add_sized([32., 28.], egui::Button::new("−"))
                            .on_hover_text("Diminuer le modificateur")
                            .clicked()
                        {
                            self.modifier = (self.modifier - 1).max(-9999);
                        }
                        ui.add_sized(
                            [58., 28.],
                            egui::DragValue::new(&mut self.modifier).range(-9999..=9999),
                        );
                        if ui
                            .add_sized([32., 28.], egui::Button::new("+"))
                            .on_hover_text("Augmenter le modificateur")
                            .clicked()
                        {
                            self.modifier = (self.modifier + 1).min(9999);
                        }
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(158., 28.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if ui
                            .add_sized([76., 28.], egui::Button::new("Ajouter"))
                            .on_hover_text("Ajouter le modificateur à la formule")
                            .clicked()
                            && self.modifier != 0
                        {
                            self.formula.push_str(&format!("{:+}", self.modifier));
                        }
                        if ui
                            .add_sized([76., 28.], egui::Button::new("Effacer"))
                            .clicked()
                        {
                            self.formula.clear();
                            self.modifier = 0;
                            self.quantity = 1;
                            self.status.clear();
                        }
                    },
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
                for sides in [4, 6, 8, 10, 12, 20, 100] {
                    if die_button(ui, sides).clicked() {
                        self.add_die(sides);
                    }
                }
            });
            if self.expert {
                ui.horizontal_wrapped(|ui| {
                    for (token, help) in [
                        ("R", "Relancer les dés inférieurs ou égaux"),
                        (">=", "Seuil de réussite"),
                        (";", "Formule suivante"),
                        ("x", "Répétition : nombre x formule"),
                        ("-", "Soustraire"),
                    ] {
                        if ui.button(token).on_hover_text(help).clicked() {
                            self.formula.push_str(token);
                        }
                    }
                });
            }
            ui.separator();
            theme::caption(ui, "MODE DE JEU");
            let mut selected = if self.mode.success_mode {
                3
            } else {
                match self.mode.advantage_mode {
                    AdvantageMode::None => 0,
                    AdvantageMode::Advantage => 1,
                    AdvantageMode::Disadvantage => 2,
                }
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding = egui::vec2(7., 6.);
                for (value, label) in ["Normal", "Avantage", "Désavantage", "Pair/Impair"]
                    .iter()
                    .enumerate()
                {
                    ui.selectable_value(&mut selected, value, *label);
                }
            });
            self.mode = RollMode {
                advantage_mode: match selected {
                    1 => AdvantageMode::Advantage,
                    2 => AdvantageMode::Disadvantage,
                    _ => AdvantageMode::None,
                },
                success_mode: selected == 3,
            };
            ui.horizontal_wrapped(|ui| {
                theme::caption(ui, "ALÉATOIRE PRIVÉ");
                egui::ComboBox::from_id_salt("dice-source")
                    .selected_text(match self.source {
                        LocalSource::Crypto => "Crypto locale",
                        LocalSource::PreferRandomOrg => "RANDOM.ORG + secours",
                        LocalSource::TrueRandomOnly => "RANDOM.ORG strict",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.source, LocalSource::Crypto, "Crypto locale");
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
            });
            if show_actions {
                self.roll_actions(ui, has_actor, false);
            }
        });
    }

    fn roll_actions(&mut self, ui: &mut egui::Ui, has_actor: bool, compact: bool) {
        let validity = dice::validate(&self.formula, &self.mode);
        if let Some(warning) = self.mode_warning() {
            ui.label(RichText::new(warning).size(12.).color(theme::GOLD));
        } else if !self.formula.trim().is_empty() {
            if let Err(error) = &validity {
                ui.label(
                    RichText::new(error.to_string())
                        .size(12.)
                        .color(Color32::LIGHT_RED),
                );
            }
        }
        ui.horizontal_wrapped(|ui| {
            let room = self.room.joined();
            let button = egui::Button::new(
                RichText::new("Lancer en privé")
                    .strong()
                    .color(Color32::from_rgb(10, 18, 27)),
            )
            .fill(theme::GOLD)
            .min_size(egui::vec2(
                if room { 145. } else { ui.available_width() },
                if compact { 32. } else { 42. },
            ));
            if ui
                .add_enabled(validity.is_ok() && !self.pending && has_actor, button)
                .clicked()
            {
                if let Err(e) = self.launch(ui.ctx()) {
                    self.status = e.to_string();
                }
            }
            if room
                && ui
                    .add_enabled(
                        self.room.can_roll(&self.formula, &self.mode),
                        egui::Button::new(
                            RichText::new("Lancer dans la room")
                                .strong()
                                .color(Color32::from_rgb(10, 18, 27)),
                        )
                        .fill(theme::TEAL)
                        .min_size(egui::vec2(145., if compact { 32. } else { 42. })),
                    )
                    .clicked()
            {
                if let Err(e) = self.room.share_roll(ui.ctx(), &self.formula, &self.mode) {
                    self.status = e.to_string();
                }
            }
            if self.pending {
                ui.spinner();
            }
        });
        if !has_actor {
            ui.label(
                RichText::new(
                    "Choisis un personnage pour les jets privés ; les rooms acceptent un pseudo.",
                )
                .size(12.)
                .color(theme::MUTED),
            );
        } else if !self.status.is_empty() {
            ui.add(
                egui::Label::new(RichText::new(&self.status).size(12.).color(theme::MUTED))
                    .truncate(),
            )
            .on_hover_text(&self.status);
        }
    }

    fn result_panel(&self, ui: &mut egui::Ui) {
        theme::card().inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.;
            if let Some(batch) = &self.last {
                render_batch(ui, batch);
            } else {
                theme::caption(ui, "DERNIER JET PRIVÉ");
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("—").size(36.).color(theme::MUTED));
                    ui.weak("Les résultats apparaissent ici.");
                });
            }
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, observer: Option<&str>, name: &str) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(7., 6.);
            ui.selectable_value(&mut self.side_tab, SideTab::Favorites, "Favoris");
            ui.selectable_value(&mut self.side_tab, SideTab::Rooms, "Room");
            ui.selectable_value(&mut self.side_tab, SideTab::History, "Historique");
        });
        self.side_content(ui, observer, name);
    }
    fn side_content(&mut self, ui: &mut egui::Ui, observer: Option<&str>, name: &str) {
        match self.side_tab {
            SideTab::Favorites => self.favorites_ui(ui, observer),
            SideTab::Rooms => self.room.show(ui, name, &self.formula, &self.mode),
            SideTab::History => self.history_ui(ui),
        }
    }

    fn favorites_ui(&mut self, ui: &mut egui::Ui, observer: Option<&str>) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.heading("Mes favoris");
            let Some(actor) = observer else {
                ui.weak("Choisis ton personnage actif.");
                return;
            };
            ui.weak("Une collection par personnage. Clique pour charger une formule.");
            ui.add(
                egui::TextEdit::singleline(&mut self.favorite_name)
                    .hint_text("Nom du favori")
                    .char_limit(80)
                    .desired_width(f32::INFINITY),
            );
            if ui
                .add_enabled(
                    !self.favorite_name.trim().is_empty()
                        && dice::validate(&self.formula, &self.mode).is_ok(),
                    egui::Button::new("★ Enregistrer la formule")
                        .min_size(egui::vec2(ui.available_width(), 34.)),
                )
                .clicked()
            {
                let favorite = DiceFavorite {
                    name: self.favorite_name.clone(),
                    formula: self.formula.clone(),
                    mode: self.mode.clone(),
                };
                match self.book.save_favorite(actor, &favorite) {
                    Ok(()) => {
                        self.favorite_name.clear();
                        self.status = "Favori enregistré.".into();
                        self.refresh();
                    }
                    Err(e) => self.status = e.to_string(),
                }
            }
            ui.separator();
            if self.favorites.is_empty() {
                ui.weak("Aucun favori pour ce personnage.");
            }
            let mut remove = None;
            for favorite in &self.favorites {
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(100, 145, 173, 20))
                    .inner_margin(8)
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                if ui
                                    .button(
                                        RichText::new(&favorite.name).strong().color(theme::GOLD),
                                    )
                                    .clicked()
                                {
                                    self.formula = favorite.formula.clone();
                                    self.mode = favorite.mode.clone();
                                    self.compact_sidebar = false;
                                }
                                ui.label(RichText::new(&favorite.formula).monospace().small());
                                ui.label(
                                    RichText::new(favorite_mode_label(favorite))
                                        .small()
                                        .color(theme::TEAL),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_sized([100., 28.], egui::Button::new("Supprimer…"))
                                        .on_hover_text("Supprimer ce favori")
                                        .clicked()
                                    {
                                        remove = Some(favorite.name.clone());
                                    }
                                },
                            );
                        });
                    });
            }
            if let Some(name) = remove {
                self.confirm_remove = Some(name);
            }
            if let Some(name) = self.confirm_remove.clone() {
                ui.separator();
                ui.label(format!("Supprimer le favori « {name} » ?"));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Confirmer la suppression").clicked() {
                        self.confirm_remove = None;
                        match self.book.delete_favorite(actor, &name) {
                            Ok(_) => self.refresh(),
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                    if ui.button("Annuler").clicked() {
                        self.confirm_remove = None;
                    }
                });
            }
        });
    }

    fn history_ui(&mut self, ui: &mut egui::Ui) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.heading("Historique privé");
            ui.weak("Les 30 derniers jets du personnage.");
            if self.history.is_empty() {
                ui.weak("Aucun jet enregistré.");
            }
            for entry in &self.history {
                ui.push_id(entry.id, |ui| {
                    if ui
                        .button(format!("{} · {}", entry.batch.input, summary(&entry.batch)))
                        .clicked()
                    {
                        self.last = Some(entry.batch.clone());
                        self.compact_sidebar = false;
                    }
                });
            }
        });
    }
}

fn favorite_mode_label(favorite: &DiceFavorite) -> &'static str {
    if favorite.mode.success_mode || favorite.mode.advantage_mode != AdvantageMode::None {
        return mode_label(&favorite.mode);
    }
    if let Ok((request, _)) = rollz_core::prepare_roll(
        &favorite.formula,
        favorite.mode.clone(),
        &rollz_core::RollLimits::default(),
    ) {
        let mut threshold = false;
        let mut reroll = false;
        for token in request.formulas.iter().flat_map(|f| &f.tokens) {
            if let Token::Dice {
                success_threshold,
                reroll_at_or_below,
                ..
            } = token
            {
                threshold |= success_threshold.is_some();
                reroll |= reroll_at_or_below.is_some();
            }
        }
        match (threshold, reroll) {
            (true, true) => "Seuil + relance",
            (true, false) => "Seuil de réussite",
            (false, true) => "Relance",
            _ => mode_label(&favorite.mode),
        }
    } else {
        mode_label(&favorite.mode)
    }
}

fn mode_label(mode: &RollMode) -> &'static str {
    if mode.success_mode {
        "Pair/Impair"
    } else {
        match mode.advantage_mode {
            AdvantageMode::None => "Normal",
            AdvantageMode::Advantage => "Avantage",
            AdvantageMode::Disadvantage => "Désavantage",
        }
    }
}

fn die_button(ui: &mut egui::Ui, sides: u32) -> egui::Response {
    let response = ui.add_sized(
        [60., 45.],
        egui::Button::new(RichText::new(format!("d{sides}")).strong().size(16.)),
    );
    let points = match sides {
        4 => 3,
        6 => 4,
        8 => 4,
        10 => 5,
        12 => 6,
        20 => 6,
        _ => 8,
    };
    let center = response.rect.center();
    let radius = if sides == 4 { 21. } else { 20. };
    let rotation = if sides == 6 {
        std::f32::consts::FRAC_PI_4
    } else {
        -std::f32::consts::FRAC_PI_2
    };
    let path = (0..points)
        .map(|i| {
            let angle = rotation + i as f32 * std::f32::consts::TAU / points as f32;
            center + egui::vec2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    ui.painter().add(egui::Shape::closed_line(
        path,
        egui::Stroke::new(
            1.2_f32,
            if response.hovered() {
                theme::GOLD
            } else {
                theme::TEAL.gamma_multiply(0.55)
            },
        ),
    ));
    response.on_hover_text(format!("Ajouter un d{sides} (quantité sélectionnée)"))
}

fn total_text(result: &rollz_core::RollResult) -> String {
    if result.total_kind == TotalKind::Successes {
        format!(
            "{} {}",
            result.total,
            if result.total.unsigned_abs() <= 1 {
                "réussite"
            } else {
                "réussites"
            }
        )
    } else {
        result.total.to_string()
    }
}

pub(crate) fn summary(batch: &RollBatch) -> String {
    let count = batch.executions.len();
    let totals = batch
        .executions
        .iter()
        .take(3)
        .map(|e| total_text(&e.result))
        .collect::<Vec<_>>()
        .join(" · ");
    if count == 1 && batch.executions[0].result.total_kind == TotalKind::Successes {
        totals
    } else {
        format!("Jet : {totals}{}", if count > 3 { " …" } else { "" })
    }
}

pub(crate) fn render_batch(ui: &mut egui::Ui, batch: &RollBatch) {
    for (index, execution) in batch.executions.iter().enumerate() {
        let result = &execution.result;
        ui.push_id(index, |ui| {
            if ui.available_width() < 540. {
                ui.label(
                    RichText::new(total_text(result))
                        .size(26.)
                        .strong()
                        .color(theme::GOLD),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&execution.formula).monospace().strong())
                            .truncate(),
                    )
                    .on_hover_text(&execution.formula);
                    theme::badge(
                        ui,
                        match result.random_source {
                            Some(RandomSource::Randomorg) => "RANDOM.ORG",
                            Some(RandomSource::Crypto) => "CRYPTO SYSTÈME",
                            None => "SOURCE NON RENSEIGNÉE",
                        },
                        theme::TEAL,
                    );
                });
                if result.critical_failure == Some(true) {
                    ui.label(RichText::new("Échec critique").color(Color32::LIGHT_RED));
                }
                if batch.executions.len() == 1 {
                    render_details(ui, result);
                } else {
                    egui::CollapsingHeader::new("Détail des dés")
                        .show(ui, |ui| render_details(ui, result));
                }
                return;
            }
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    theme::caption(
                        ui,
                        if result.total_kind == TotalKind::Successes {
                            "RÉUSSITES"
                        } else {
                            "TOTAL"
                        },
                    );
                    ui.label(
                        RichText::new(total_text(result))
                            .size(if result.total_kind == TotalKind::Successes {
                                26.
                            } else {
                                36.
                            })
                            .strong()
                            .color(theme::GOLD),
                    );
                });
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&execution.formula).monospace().strong());
                        theme::badge(
                            ui,
                            match result.random_source {
                                Some(RandomSource::Randomorg) => "RANDOM.ORG",
                                Some(RandomSource::Crypto) => "CRYPTO SYSTÈME",
                                None => "SOURCE NON RENSEIGNÉE",
                            },
                            theme::TEAL,
                        );
                    });
                    if result.critical_failure == Some(true) {
                        ui.label(RichText::new("Échec critique").color(Color32::LIGHT_RED));
                    }
                    if batch.executions.len() == 1 {
                        render_details(ui, result);
                    } else {
                        egui::CollapsingHeader::new("Détail des dés")
                            .show(ui, |ui| render_details(ui, result));
                    }
                });
            });
        });
        if index + 1 < batch.executions.len() {
            ui.separator();
        }
    }
}

fn render_details(ui: &mut egui::Ui, result: &rollz_core::RollResult) {
    for (token, detail) in result.tokens.iter().zip(&result.token_results) {
        match (token, detail) {
            (Token::Dice { raw, sides, .. }, Some(detail)) => {
                if detail.ignored {
                    ui.label(format!("{raw} : ignoré"));
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
                    ui.label(RichText::new(raw).small().color(theme::MUTED));
                    for (i, &value) in detail.final_rolls.iter().enumerate() {
                        let color = if detail.success_matches.get(i) == Some(&true) {
                            theme::TEAL
                        } else if detail.success_matches.get(i) == Some(&false) {
                            theme::MUTED
                        } else if value == *sides {
                            theme::GOLD
                        } else {
                            theme::TEXT
                        };
                        let label = if detail.reroll_mask.get(i) == Some(&true) {
                            format!(
                                "{} -> {value}",
                                detail.original_rolls.get(i).copied().unwrap_or(value)
                            )
                        } else {
                            value.to_string()
                        };
                        // Frames measure after their contents; explicitly wrap a complete chip before allocating it.
                        let chip_width = ui
                            .painter()
                            .layout_no_wrap(label.clone(), egui::FontId::proportional(15.), color)
                            .size()
                            .x
                            + 22.;
                        if ui.available_size_before_wrap().x < chip_width {
                            ui.end_row();
                        }
                        egui::Frame::NONE
                            .fill(color.gamma_multiply(0.10))
                            .stroke(egui::Stroke::new(1_f32, color.gamma_multiply(0.45)))
                            .corner_radius(6)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(label).strong().color(color))
                                        .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            });
                    }
                    ui.weak(format!("= {}", detail.subtotal));
                });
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
            }
            (Token::Modifier { value, .. }, _) => {
                ui.weak(format!("Modificateur : {value:+}"));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn success_labels_use_explicit_singular_plural_and_mixed_totals() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        for (formula, expected) in [
            ("5d1>=1", "5 réussites"),
            ("1d1>=1", "1 réussite"),
            ("1d1>=2", "0 réussite"),
        ] {
            let batch = runtime
                .block_on(rollz_core::execute_crypto(
                    formula,
                    RollMode::default(),
                    &rollz_core::RollLimits::default(),
                ))
                .unwrap();
            assert_eq!(total_text(&batch.executions[0].result), expected);
            assert_eq!(summary(&batch), expected);
        }
        let mixed = runtime
            .block_on(rollz_core::execute_crypto(
                "1d1>=1;1d1+2",
                RollMode::default(),
                &rollz_core::RollLimits::default(),
            ))
            .unwrap();
        assert_eq!(summary(&mixed), "Jet : 1 réussite · 3");
    }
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

#[cfg(test)]
mod ux_tests {
    use super::*;
    use eframe::egui::epaint::{ClippedShape, Shape};
    fn draw(
        panel: &mut DicePanel,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<ClippedShape> {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1044., 532.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| panel.show(ui, Some("actor".into()), "QA", ""));
            },
        )
        .shapes
    }
    fn text_position(shapes: &[ClippedShape], label: &str) -> egui::Pos2 {
        fn find(s: &Shape, label: &str) -> Option<egui::Pos2> {
            match s {
                Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                Shape::Vec(ss) => ss.iter().find_map(|s| find(s, label)),
                _ => None,
            }
        }
        shapes
            .iter()
            .find_map(|s| find(&s.shape, label))
            .unwrap_or_else(|| panic!("Missing {label}"))
    }
    fn click(panel: &mut DicePanel, ctx: &egui::Context, label: &str) {
        let s = draw(panel, ctx, vec![]);
        let p = text_position(&s, label);
        draw(
            panel,
            ctx,
            vec![
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        draw(
            panel,
            ctx,
            vec![egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
    #[test]
    fn narrow_room_roll_details_fit_all_dice_inside_column() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut draws = 0;
        let batch = runtime
            .block_on(rollz_core::execute_roll(
                "6d6R2>=4",
                RollMode::default(),
                |count, _| {
                    draws += 1;
                    std::future::ready(Ok(vec![if draws == 1 { 1 } else { 5 }; count as usize]))
                },
            ))
            .unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::Appearance::default());
        let mut shapes = vec![];
        for _ in 0..3 {
            shapes = ctx
                .run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(390., 520.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| render_batch(ui, &batch));
                    },
                )
                .shapes;
        }
        let dice = shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "1 -> 5" => {
                    Some((t.visual_bounding_rect(), s.clip_rect))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(dice.len(), 6);
        assert!(
            dice.iter().all(|(r, c)| c.expand(1.).contains_rect(*r)),
            "dice clipped: {dice:?}"
        );
    }
    #[test]
    fn reroll_result_uses_glyphs_supported_by_native_font() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut draws = 0;
        let batch = runtime
            .block_on(rollz_core::execute_roll(
                "1d6R2>=4",
                RollMode::default(),
                |count, sides| {
                    assert_eq!((count, sides), (1, 6));
                    draws += 1;
                    std::future::ready(Ok(vec![if draws == 1 { 2 } else { 5 }]))
                },
            ))
            .unwrap();
        assert_eq!(draws, 2);
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::Appearance::default());
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| render_details(ui, &batch.executions[0].result));
        });
        let labels = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t)
                    if t.galley.text().starts_with("2 ") && t.galley.text().ends_with(" 5") =>
                {
                    Some(t.galley.text())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(labels.len(), 1);
        assert!(
            ctx.fonts(|f| f.has_glyphs(&egui::FontId::proportional(15.), labels[0])),
            "missing glyph in {labels:?}"
        );
    }
    #[test]
    fn quantity_and_modifier_stepper_controls_share_a_centerline() {
        let dir = tempfile::tempdir().unwrap();
        let mut panel = DicePanel::new(&dir.path().join("dice.sqlite")).unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::Appearance::default());
        draw(&mut panel, &ctx, vec![]);
        let shapes = draw(&mut panel, &ctx, vec![]);
        let mut centers = vec![];
        for shape in &shapes {
            if let Shape::Text(t) = &shape.shape {
                if ["−", "+", "× 1", "0", "Ajouter", "Effacer"].contains(&t.galley.text()) {
                    centers.push((
                        t.galley.text().to_owned(),
                        t.visual_bounding_rect().center().y,
                    ));
                }
            }
        }
        assert_eq!(centers.len(), 8, "stepper text count: {centers:?}");
        let min = centers
            .iter()
            .map(|(_, y)| *y)
            .fold(f32::INFINITY, f32::min);
        let max = centers
            .iter()
            .map(|(_, y)| *y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(max - min <= 2., "misaligned controls: {centers:?}");
    }
    #[test]
    fn two_classic_die_clicks_do_not_produce_ignored_group() {
        let dir = tempfile::tempdir().unwrap();
        let mut panel = DicePanel::new(&dir.path().join("dice.sqlite")).unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::Appearance::default());
        draw(&mut panel, &ctx, vec![]);
        click(&mut panel, &ctx, "d6");
        click(&mut panel, &ctx, "d6");
        assert_eq!(panel.formula, "2d6");
    }
    #[test]
    fn pair_mode_warns_before_multiple_groups_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let mut panel = DicePanel::new(&dir.path().join("dice.sqlite")).unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::Appearance::default());
        panel.synchronize(Some("actor".into()));
        panel.formula = "1d6+1d8".into();
        panel.mode.success_mode = true;
        let shapes = draw(&mut panel, &ctx, vec![]);
        assert!(
            shapes.iter().any(
                |s| matches!(&s.shape,Shape::Text(t) if t.galley.text().contains("premier groupe"))
            ),
            "ignored dice warning missing"
        );
    }
}
