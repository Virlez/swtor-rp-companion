use crate::{model::*, notebook::Notebook, store::Store, theme};
use anyhow::{ensure, Context, Result};
use eframe::egui::{self, Color32, RichText};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Config {
    url: String,
    token: String,
    active: String,
    user: Identity,
    characters: Vec<Character>,
    rect: Option<[i32; 4]>,
    #[serde(default)]
    appearance: theme::Appearance,
}
#[derive(Clone)]
struct Client {
    url: String,
    token: String,
    demo: Option<Store>,
}
impl Client {
    fn call(&self, method: &str, path: &str, data: Value) -> Result<Value> {
        if let Some(s) = &self.demo {
            let uid = "demo";
            let parts: Vec<_> = path.trim_matches('/').split('/').collect();
            return match (method, parts.as_slice()) {
                ("GET", ["me"]) => Ok(serde_json::to_value(s.user(uid)?)?),
                ("GET", ["characters"]) => Ok(serde_json::to_value(s.characters(uid)?)?),
                ("GET", ["places"]) => Ok(serde_json::to_value(s.places(uid)?)?),
                ("GET", ["scenes"]) => Ok(serde_json::to_value(s.scenes(uid)?)?),
                ("GET", ["scenes", id]) => Ok(serde_json::to_value(s.scene(uid, id)?)?),
                ("POST", ["characters"]) => {
                    Ok(json!({"id":s.save_character(uid,&serde_json::from_value(data)?,None)?}))
                }
                ("PUT", ["characters", id]) => {
                    Ok(json!({"id":s.save_character(uid,&serde_json::from_value(data)?,Some(id))?}))
                }
                ("POST", ["places"]) => {
                    Ok(json!({"id":s.save_place(uid,&serde_json::from_value(data)?,None)?}))
                }
                ("PUT", ["places", id]) => {
                    Ok(json!({"id":s.save_place(uid,&serde_json::from_value(data)?,Some(id))?}))
                }
                ("POST", ["scenes"]) => {
                    Ok(json!({"id":s.create_scene(uid,&serde_json::from_value(data)?)?}))
                }
                ("POST", ["scenes", id, "join"]) => {
                    s.join(uid, id, data["character_id"].as_str().unwrap_or_default())?;
                    Ok(Value::Null)
                }
                ("POST", ["scenes", id, "invite"]) => {
                    s.invite(uid, id, data["user_id"].as_str().unwrap_or_default())?;
                    Ok(Value::Null)
                }
                ("POST", ["presence", "leave"]) => {
                    s.leave(uid, data["character_id"].as_str().unwrap_or_default())?;
                    Ok(Value::Null)
                }
                _ => anyhow::bail!("Action indisponible en démo"),
            };
        }
        let url = reqwest::Url::parse(&self.url).context("Adresse du service invalide")?;
        ensure!(
            url.scheme() == "https"
                || (url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
            "HTTPS requis pour un service distant"
        );
        ensure!(
            url.username().is_empty() && url.password().is_none(),
            "Adresse invalide"
        );
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let mut request = client
            .request(
                method.parse()?,
                format!("{}{}", self.url.trim_end_matches('/'), path),
            )
            .bearer_auth(&self.token);
        if !data.is_null() {
            request = request.json(&data);
        }
        let response = request
            .send()
            .context("Service inaccessible ; le carnet local reste disponible")?;
        let status = response.status();
        let body = response.text()?;
        if !status.is_success() {
            let v: Value = serde_json::from_str(&body).unwrap_or_default();
            anyhow::bail!(
                "{}",
                v["error"]
                    .as_str()
                    .unwrap_or("Action refusée par le service")
            );
        }
        Ok(if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&body)?
        })
    }
}

enum Job {
    Refresh,
    Mutation,
    Scene,
    Login(String),
    Ocr,
}
#[derive(Clone)]
enum Editor {
    Character(Character),
    Private(PrivateEntry),
    Place(Place),
    Scene(Scene),
    Invite(String, String),
}

pub struct App {
    dir: PathBuf,
    config: Config,
    client: Client,
    book: Notebook,
    scenes: Vec<Scene>,
    places: Vec<Place>,
    scene: Option<Scene>,
    target: Option<Character>,
    note: PrivateEntry,
    tab: u8,
    section: u8,
    query: String,
    status: String,
    busy: bool,
    dirty: bool,
    tx: Sender<(Job, std::result::Result<Value, String>)>,
    rx: Receiver<(Job, std::result::Result<Value, String>)>,
    settings: bool,
    code: String,
    service_url: String,
    rect_text: String,
    calibration: Option<crate::calibration::Calibration>,
    editor: Option<Editor>,
    ocr_name: Option<String>,
    always_on_top: bool,
    compact: bool,
    hidden: bool,
    initialize_window: bool,
    hotkeys: crate::ocr::Hotkeys,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, demo: bool) -> Result<Self> {
        let dirs = directories::ProjectDirs::from("fr", "NexusRP", "NexusRP")
            .context("Dossier utilisateur introuvable")?;
        let dir = dirs
            .data_local_dir()
            .join(if demo { "demo" } else { "community" });
        std::fs::create_dir_all(&dir)?;
        let mut config: Config = std::fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if config.url.is_empty() {
            config.url = "http://127.0.0.1:8765".into();
        }
        let store = if demo {
            let s = Store::new(dir.join("demo.sqlite"))?;
            s.demo()?;
            Some(s)
        } else {
            None
        };
        let client = Client {
            url: config.url.clone(),
            token: config.token.clone(),
            demo: store,
        };
        let book = Notebook::new(dir.join("private.sqlite"))?;
        let (tx, rx) = mpsc::channel();
        config.appearance.normalize();
        theme::apply(&cc.egui_ctx, config.appearance);
        let rect_text = config
            .rect
            .map(|r| r.map(|v| v.to_string()).join(", "))
            .unwrap_or_default();
        let mut this = Self {
            service_url: config.url.clone(),
            dir,
            config,
            client,
            book,
            scenes: vec![],
            places: vec![],
            scene: None,
            target: None,
            note: PrivateEntry::default(),
            tab: 0,
            section: 0,
            query: String::new(),
            status: "Lie ton compte avec /lier sur Discord, puis ouvre les paramètres.".into(),
            busy: false,
            dirty: false,
            tx,
            rx,
            settings: false,
            code: String::new(),
            rect_text,
            calibration: None,
            editor: None,
            ocr_name: None,
            always_on_top: true,
            compact: false,
            hidden: false,
            initialize_window: true,
            hotkeys: crate::ocr::Hotkeys::new(&cc.egui_ctx),
        };
        if demo || !this.client.token.is_empty() {
            this.refresh(&cc.egui_ctx);
        }
        Ok(this)
    }
    fn persist(&self) -> Result<()> {
        std::fs::write(
            self.dir.join("settings.json"),
            serde_json::to_vec_pretty(&self.config)?,
        )?;
        Ok(())
    }
    fn save_note(&mut self) -> bool {
        if !self.dirty {
            return true;
        }
        if self.config.active.is_empty() {
            self.status = "Choisis ton personnage actif avant de remplir le carnet.".into();
            return false;
        }
        match self.book.save(&self.note) {
            Ok(()) => {
                self.dirty = false;
                self.status = "Carnet enregistré sur ce PC. Aucune donnée privée transmise.".into();
                true
            }
            Err(e) => {
                self.status = e.to_string();
                false
            }
        }
    }
    fn work(
        &mut self,
        ctx: &egui::Context,
        job: Job,
        f: impl FnOnce() -> Result<Value> + Send + 'static,
    ) {
        if self.busy {
            self.status = "Une opération est déjà en cours…".into();
            return;
        }
        self.busy = true;
        self.status = "Opération en cours…".into();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = f().map_err(|e| e.to_string());
            if matches!(job, Job::Ocr) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            let _ = tx.send((job, result));
            ctx.request_repaint();
        });
    }
    fn refresh(&mut self, ctx: &egui::Context) {
        if !self.save_note() {
            return;
        }
        let c = self.client.clone();
        self.work(ctx,Job::Refresh,move||Ok(json!({"user":c.call("GET","/me",Value::Null)?,"characters":c.call("GET","/characters",Value::Null)?,"scenes":c.call("GET","/scenes",Value::Null)?,"places":c.call("GET","/places",Value::Null)?})))
    }
    fn mutate(&mut self, ctx: &egui::Context, method: &str, path: String, data: Value) {
        let c = self.client.clone();
        let method = method.to_owned();
        self.work(ctx, Job::Mutation, move || c.call(&method, &path, data));
    }
    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((job, result)) = self.rx.try_recv() {
            self.busy = false;
            if matches!(job, Job::Ocr) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                self.hidden = false;
            }
            let result = result.and_then(|v| self.received(ctx, job, v).map_err(|e| e.to_string()));
            if let Err(e) = result {
                self.status = e;
            }
        }
    }
    fn received(&mut self, ctx: &egui::Context, job: Job, v: Value) -> Result<()> {
        match job {
            Job::Refresh => {
                self.config.user = serde_json::from_value(v["user"].clone())?;
                self.config.characters = serde_json::from_value(v["characters"].clone())?;
                self.scenes = serde_json::from_value(v["scenes"].clone())?;
                self.places = serde_json::from_value(v["places"].clone())?;
                if !self
                    .config
                    .characters
                    .iter()
                    .any(|c| c.id == self.config.active && c.owner == self.config.user.id)
                {
                    if !self.save_note() {
                        return Ok(());
                    }
                    self.config.active = self
                        .config
                        .characters
                        .iter()
                        .find(|c| c.owner == self.config.user.id)
                        .map(|c| c.id.clone())
                        .unwrap_or_default();
                    self.load_note()?;
                }
                if let Some(target) = &self.target {
                    self.target = Some(refreshed_target(&self.config.characters, target));
                }
                self.persist()?;
                self.status = format!(
                    "{} · {} fiches · données actualisées",
                    self.config.user.name,
                    self.config.characters.len()
                );
            }
            Job::Mutation => {
                self.editor = None;
                self.refresh(ctx);
            }
            Job::Scene => {
                self.scene = Some(serde_json::from_value(v)?);
                self.status = "Scène actualisée.".into();
            }
            Job::Login(url) => {
                if !self.save_note() {
                    return Ok(());
                }
                self.client = Client {
                    url: url.clone(),
                    token: v["token"].as_str().context("Session manquante")?.into(),
                    demo: None,
                };
                self.config = Config {
                    url,
                    token: self.client.token.clone(),
                    rect: self.config.rect,
                    appearance: self.config.appearance,
                    ..Default::default()
                };
                self.target = None;
                self.note = PrivateEntry::default();
                self.scenes.clear();
                self.places.clear();
                self.scene = None;
                self.code.clear();
                self.settings = false;
                self.persist()?;
                self.refresh(ctx);
            }
            Job::Ocr => {
                self.ocr_name = Some(
                    v.as_array()
                        .and_then(|a| a.first())
                        .and_then(Value::as_str)
                        .context("Aucun texte reconnu ; vérifie la zone OCR")?
                        .into(),
                );
                self.status = "Confirme le nom reconnu avant d’ouvrir la fiche.".into();
            }
        }
        Ok(())
    }
    fn observer(&self) -> String {
        format!(
            "{}|{}|{}",
            if self.client.demo.is_some() {
                "demo"
            } else {
                &self.client.url
            },
            self.config.user.id,
            self.config.active
        )
    }
    fn load_note(&mut self) -> Result<()> {
        if let Some(c) = &self.target {
            self.note = self.book.get(&self.observer(), &c.server, &c.name)?;
        } else {
            self.note = PrivateEntry::default();
        }
        self.dirty = false;
        Ok(())
    }
    fn select(&mut self, c: Character) {
        if self.save_note() {
            self.target = Some(c);
            if let Err(e) = self.load_note() {
                self.status = e.to_string();
            }
        }
    }
    fn own(&self) -> Vec<Character> {
        self.config
            .characters
            .iter()
            .filter(|c| c.owner == self.config.user.id)
            .cloned()
            .collect()
    }
    fn scan(&mut self, ctx: &egui::Context) {
        if self.calibration.is_some() || self.busy || !self.save_note() {
            return;
        }
        let Some(rect) = self.config.rect else {
            self.settings = true;
            self.status = "Configure le rectangle du nom de cible.".into();
            return;
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        self.hidden = true;
        self.work(ctx, Job::Ocr, move || {
            std::thread::sleep(Duration::from_millis(300));
            Ok(serde_json::to_value(crate::ocr::recognize(rect)?)?)
        });
    }
    fn create_private(&mut self) {
        if self.config.active.is_empty() {
            self.status = "Choisis ton personnage actif avant de créer une fiche privée.".into();
            return;
        }
        let server = self
            .own()
            .iter()
            .find(|c| c.id == self.config.active)
            .map(|c| c.server.clone())
            .unwrap_or_default();
        self.editor = Some(Editor::Private(PrivateEntry {
            observer: self.observer(),
            server,
            ..Default::default()
        }));
    }

    fn notebook_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Carnet…", |ui| {
            ui.set_min_width(180.);
            ui.add_enabled_ui(!self.config.active.is_empty(), |ui| {
                if ui.button("Exporter mes fiches privées").clicked() && self.save_note() {
                    ui.close_menu();
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("private-export.json")
                        .save_file()
                    {
                        self.status = match self.book.export(&path, &self.observer()) {
                            Ok(()) => {
                                "Export créé. Ce fichier contient tes notes privées en clair."
                                    .into()
                            }
                            Err(e) => e.to_string(),
                        };
                    }
                }
                if ui.button("Importer un carnet").clicked() && self.save_note() {
                    ui.close_menu();
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Carnet JSON", &["json"])
                        .pick_file()
                    {
                        self.status = match self.book.import(&path, &self.observer()) {
                            Ok(n) => {
                                let _ = self.load_note();
                                format!("{n} fiches importées ; fiches existantes conservées.")
                            }
                            Err(e) => e.to_string(),
                        };
                    }
                }
            });
            ui.separator();
            ui.small("Privé · enregistré sur cet ordinateur");
        });
    }

    fn profile_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let tight = ui.available_height() < 360.;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.heading("Personnages");
                if !tight {
                    ui.label(
                        RichText::new("Annuaire de la communauté et regards personnels.")
                            .size(12.)
                            .color(theme::MUTED),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::new(RichText::new("Lire la cible").color(theme::GOLD))
                            .fill(theme::GOLD.gamma_multiply(0.10)),
                    )
                    .on_hover_text("Reconnaître le nom de la cible · Ctrl+Alt+F")
                    .clicked()
                {
                    self.scan(ctx);
                }
            });
        });
        ui.add_space(8.);
        let height = (ui.available_height() - 8.).max(100.);
        let width = if ui.available_width() < 820. {
            190.
        } else {
            245.
        };
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| self.profile_list(ui, width, height),
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| self.profile_detail(ui, ctx, height),
            );
        });
    }

    fn profile_list(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        theme::card().inner_margin(12).show(ui, |ui| {
            ui.set_width(width - 26.);
            theme::caption(ui, "ANNUAIRE");
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Rechercher un nom…")
                    .desired_width(f32::INFINITY),
            );
            let mut targets = self.config.characters.clone();
            for entry in self.book.entries(&self.observer()).unwrap_or_default() {
                if !targets.iter().any(|c| {
                    key(&c.name) == key(&entry.name) && key(&c.server) == key(&entry.server)
                }) {
                    targets.push(Character {
                        name: entry.name,
                        server: entry.server,
                        ..Default::default()
                    });
                }
            }
            targets.sort_by_key(|c| key(&c.name));
            let query = key(&self.query);
            let mut count = 0;
            egui::ScrollArea::vertical()
                .id_salt("people")
                .max_height((height - 148.).max(24.))
                .min_scrolled_height(24.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for c in targets
                        .into_iter()
                        .filter(|c| key(&c.name).contains(&query))
                    {
                        count += 1;
                        let selected = self.target.as_ref().is_some_and(|t| {
                            key(&t.name) == key(&c.name) && key(&t.server) == key(&c.server)
                        });
                        let color = if c.id.is_empty() {
                            theme::TEAL
                        } else {
                            theme::GOLD
                        };
                        let row = egui::Frame::NONE
                            .fill(if selected {
                                theme::GOLD.gamma_multiply(0.08)
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(egui::Stroke::new(
                                1_f32,
                                if selected {
                                    theme::GOLD.gamma_multiply(0.3)
                                } else {
                                    Color32::TRANSPARENT
                                },
                            ))
                            .corner_radius(9)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((width - 46.).max(60.));
                                ui.horizontal(|ui| {
                                    theme::avatar(ui, &c.name, color, 32.);
                                    ui.vertical(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&c.name).size(14.).strong(),
                                            )
                                            .truncate(),
                                        );
                                        ui.label(
                                            RichText::new(if c.id.is_empty() {
                                                "Fiche personnelle"
                                            } else {
                                                "Fiche communautaire"
                                            })
                                            .size(10.)
                                            .color(theme::MUTED),
                                        );
                                    });
                                });
                            });
                        let response = row
                            .response
                            .interact(egui::Sense::click())
                            .on_hover_text(&c.server);
                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if response.clicked() {
                            self.select(c);
                        }
                    }
                    if count == 0 {
                        ui.label(RichText::new("Aucun personnage trouvé.").color(theme::MUTED));
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                ui.menu_button("+ Fiche", |ui| {
                    if ui.button("Une fiche privée").clicked() {
                        self.create_private();
                        ui.close_menu();
                    }
                    if ui.button("Ma fiche communautaire").clicked() {
                        self.editor = Some(Editor::Character(Character {
                            server: "The Leviathan".into(),
                            ..Default::default()
                        }));
                        ui.close_menu();
                    }
                });
                self.notebook_menu(ui);
            });
        });
    }

    fn profile_detail(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, height: f32) {
        theme::card().inner_margin(20).show(ui,|ui|{
            ui.set_min_size(egui::vec2(ui.available_width(),(height-42.).max(130.)));
            let Some(target)=self.target.clone() else{
                egui::ScrollArea::vertical().id_salt("empty-profile").max_height((height-50.).max(60.)).auto_shrink([false,false]).show(ui,|ui|{
                ui.add_space(if height<330.{8.}else{30.});
                theme::avatar(ui,"R P",theme::GOLD,56.);
                ui.add_space(12.);
                ui.heading("Retrouve un personnage");
                ui.label(RichText::new("Sélectionne une fiche dans l’annuaire ou lis le nom de ta cible en jeu.").color(theme::MUTED));
                ui.add_space(12.);
                if ui.button("Lire le nom de ma cible").clicked(){self.scan(ctx);}
                ui.add_space(20.);
                ui.separator();
                theme::caption(ui,"TON POINT DE VUE RESTE PRIVÉ");
                ui.label("Chaque personnage actif possède son propre carnet. Tu peux y décrire une personne, même sans fiche publique.");
                if ui.link("Créer une fiche personnelle").clicked(){self.create_private();}
                });
                return;
            };
            let narrow=ui.available_width()<450.;
            ui.horizontal(|ui|{
                theme::avatar(ui,&target.name,theme::GOLD,46.);
                let name_width=(ui.available_width()-if narrow{96.}else{148.}).max(65.);
                ui.allocate_ui_with_layout(egui::vec2(name_width,46.),egui::Layout::top_down(egui::Align::Min),|ui|{
                    ui.add(egui::Label::new(RichText::new(&target.name).size(24.).strong()).truncate()).on_hover_text(&target.name);
                    ui.add(egui::Label::new(RichText::new(&target.server).size(12.).color(theme::MUTED)).truncate());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    let label=if target.id.is_empty(){if narrow{"PRIVÉE"}else{"PERSONNELLE"}}else if narrow{"PUBLIQUE"}else{"COMMUNAUTAIRE"};
                    theme::badge(ui,label,if target.id.is_empty(){theme::TEAL}else{theme::GOLD});
                });
            });
            ui.add_space(8.);
            ui.horizontal(|ui|{
                for (section,label) in [(0,if narrow{"RP"}else{"RP observable"}),(1,"Hors RP"),(2,if narrow{"Carnet privé"}else{"Mon carnet privé"})]{
                    let selected=self.section==section;
                    if ui.add(egui::Button::new(RichText::new(label).color(if selected{theme::TEAL}else{theme::MUTED})).fill(if selected{theme::TEAL.gamma_multiply(0.1)}else{Color32::TRANSPARENT})).clicked(){self.section=section;}
                }
            });
            ui.separator();
            let has_actions=self.section==2||(target.owner==self.config.user.id&&!target.id.is_empty());
            let body_height=(ui.available_height()-if has_actions{60.}else{12.}).max(12.);
            egui::ScrollArea::vertical().id_salt("detail").max_height(body_height).min_scrolled_height(12.).auto_shrink([false,false]).show(ui,|ui|{
                if self.section==2{
                    theme::caption(ui,"MON PERSONNAGE SAIT OU CROIT SAVOIR…");
                    ui.label(RichText::new("Ces informations restent sur ce PC et ne sont jamais publiées.").size(12.).color(theme::MUTED));
                    ui.add_enabled_ui(!self.config.active.is_empty(),|ui|{
                        ui.label("Description personnelle");
                        self.dirty|=ui.add(egui::TextEdit::multiline(&mut self.note.description).hint_text("Son apparence, sa voix, ce que j’ai remarqué…").desired_rows(3).desired_width(f32::INFINITY)).changed();
                        ui.label("Notes de rencontre");
                        self.dirty|=ui.add(egui::TextEdit::multiline(&mut self.note.notes).hint_text("Ce que j’ai appris au fil des scènes…").desired_rows(5).desired_width(f32::INFINITY)).changed();
                    });
                    if self.config.active.is_empty(){ui.label("Choisis ton personnage actif pour écrire dans son carnet.");}
                }else{
                    theme::caption(ui,if self.section==0{"CE QUI EST OBSERVABLE EN RP"}else{"INFORMATIONS HORS PERSONNAGE"});
                    ui.add_space(4.);
                    let content=if self.section==0{&target.rp}else{&target.hrp};
                    if content.is_empty(){ui.label(RichText::new("Aucune information publique pour le moment.").color(theme::MUTED));if ui.link("Prendre mes propres notes").clicked(){self.section=2;}}
                    else{ui.label(content);}
                }
            });
            if has_actions{ui.separator();
            ui.horizontal_wrapped(|ui|{
                if self.section==2{
                    if ui.add_enabled(self.dirty&&!self.config.active.is_empty(),egui::Button::new(RichText::new("Enregistrer mon carnet").color(theme::TEAL))).clicked(){self.save_note();}
                    if !self.dirty&&!narrow{ui.label(RichText::new("Carnet local").size(11.).color(theme::MUTED));}
                }
                if target.owner==self.config.user.id&&!target.id.is_empty()&&ui.button("Modifier ma fiche publique").clicked(){self.editor=Some(Editor::Character(target));}
            });}
        });
    }

    fn scenes_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 175.).max(150.);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 48.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.heading("Scènes RP");
                    ui.label(
                        RichText::new(
                            "Retrouve une scène et déclare la présence de ton personnage.",
                        )
                        .size(12.)
                        .color(theme::MUTED),
                    );
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("+ Créer une scène").clicked() {
                    self.editor = Some(Editor::Scene(Scene::default()));
                }
            });
        });
        ui.add_space(8.);
        if self.scenes.is_empty() {
            theme::card().show(ui, |ui| {
                ui.label("Aucune scène pour le moment.");
                ui.weak("Crée la première scène de la communauté.");
            });
        }
        for scene in self.scenes.clone() {
            let selected = self.scene.as_ref().is_some_and(|s| s.id == scene.id);
            let mut open = false;
            let row = theme::card()
                .inner_margin(14)
                .stroke(egui::Stroke::new(
                    1_f32,
                    if selected {
                        theme::TEAL.gamma_multiply(0.45)
                    } else {
                        theme::LINE
                    },
                ))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        theme::avatar(
                            ui,
                            &scene.title,
                            if scene.locked {
                                theme::MUTED
                            } else {
                                theme::TEAL
                            },
                            38.,
                        );
                        let width = (ui.available_width() - 110.).max(90.);
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, 38.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&scene.title).size(16.).strong(),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&scene.title);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(if scene.locked {
                                            "Sur invitation · accès réservé"
                                        } else if scene.private {
                                            "Scène privée · accès autorisé"
                                        } else {
                                            "Scène publique · ouverte à la communauté"
                                        })
                                        .size(12.)
                                        .color(theme::MUTED),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            open = ui
                                .add_enabled(
                                    !scene.locked && !self.busy,
                                    egui::Button::new(if selected {
                                        "Actualiser"
                                    } else {
                                        "Ouvrir"
                                    }),
                                )
                                .clicked();
                        });
                    });
                });
            if row.response.interact(egui::Sense::click()).clicked() || open {
                if scene.locked {
                    self.scene = None;
                    self.status = "Demande une invitation à l’organisateur.".into();
                } else {
                    let c = self.client.clone();
                    self.work(ctx, Job::Scene, move || {
                        c.call("GET", &format!("/scenes/{}", scene.id), Value::Null)
                    });
                }
            }
        }
        if let Some(s) = self.scene.clone() {
            ui.add_space(8.);
            theme::card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 105.).max(90.);
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, 30.),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&s.title).size(23.).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&s.title);
                        },
                    );
                    theme::badge(
                        ui,
                        if s.private { "PRIVÉE" } else { "PUBLIQUE" },
                        theme::TEAL,
                    );
                });
                if !s.description.is_empty() {
                    ui.label(&s.description);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !self.config.active.is_empty() && !self.busy,
                            egui::Button::new(
                                RichText::new("Rejoindre / renouveler · 4 h").color(theme::TEAL),
                            ),
                        )
                        .clicked()
                    {
                        self.mutate(
                            ctx,
                            "POST",
                            format!("/scenes/{}/join", s.id),
                            json!({"character_id":self.config.active}),
                        );
                        self.scene = None;
                    }
                    if s.participants.iter().any(|p| p.id == self.config.active)
                        && ui.button("Quitter la scène").clicked()
                    {
                        self.mutate(
                            ctx,
                            "POST",
                            "/presence/leave".into(),
                            json!({"character_id":self.config.active}),
                        );
                        self.scene = None;
                    }
                    if s.owner == self.config.user.id && ui.button("Inviter un membre").clicked() {
                        self.editor = Some(Editor::Invite(s.id.clone(), String::new()));
                    }
                });
                ui.add_space(6.);
                theme::caption(ui, "PARTICIPANTS DÉCLARÉS");
                ui.horizontal_wrapped(|ui| {
                    for character in &s.participants {
                        if ui.button(&character.name).clicked() {
                            let public = self
                                .config
                                .characters
                                .iter()
                                .find(|p| p.id == character.id)
                                .cloned()
                                .unwrap_or(character.clone());
                            self.select(public);
                            self.tab = 0;
                        }
                    }
                });
                if s.participants.is_empty() {
                    ui.label(
                        RichText::new("Personne n’a encore déclaré sa présence.")
                            .color(theme::MUTED),
                    );
                }
                if let Some(p) = self
                    .places
                    .iter()
                    .find(|p| Some(&p.id) == s.place_id.as_ref())
                    .cloned()
                {
                    ui.separator();
                    theme::caption(ui, "LE LIEU DE LA SCÈNE");
                    ui.label(RichText::new(&p.name).size(19.).color(theme::GOLD));
                    ui.label(&p.description);
                    ui.add_space(8.);
                    theme::caption(ui, "MENU & INFORMATIONS RP");
                    ui.label(&p.menu);
                }
            });
        }
    }

    fn places_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - if self.config.user.moderator { 170. } else { 0. })
                .max(150.);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 48.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.heading("Lieux & menus");
                    ui.label(
                        RichText::new("Les adresses et les cartes de la communauté.")
                            .size(12.)
                            .color(theme::MUTED),
                    );
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.config.user.moderator && ui.button("+ Créer un lieu").clicked() {
                    self.editor = Some(Editor::Place(Place::default()));
                }
            });
        });
        ui.add_space(8.);
        if self.places.is_empty() {
            theme::card().show(ui, |ui| {
                ui.label("L’annuaire des lieux est encore vide.");
                ui.weak("La modération peut créer un lieu et désigner ses responsables.");
            });
        }
        for p in self.places.clone() {
            theme::card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                egui::CollapsingHeader::new(RichText::new(&p.name).size(18.).color(theme::GOLD))
                    .id_salt(&p.id)
                    .default_open(self.places.len() == 1)
                    .show(ui, |ui| {
                        ui.add_space(6.);
                        ui.label(&p.description);
                        ui.add_space(12.);
                        theme::caption(ui, "MENU & INFORMATIONS RP");
                        ui.label(&p.menu);
                        if p.can_edit {
                            ui.separator();
                            if ui.button("Modifier le lieu et sa carte").clicked() {
                                self.editor = Some(Editor::Place(p.clone()));
                            }
                        }
                    });
            });
        }
    }

    fn editor_ui(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        egui::Window::new("Édition").open(&mut open).default_width(530.).resizable(true).show(ctx,|ui|{
            egui::ScrollArea::vertical().max_height(530.).show(ui,|ui|{
                match &mut editor {
                    Editor::Character(c)=>{ui.label("Ma fiche publique · identité fixe après création");ui.add_enabled(c.id.is_empty(),egui::TextEdit::singleline(&mut c.name).hint_text("Nom exact en jeu"));ui.add_enabled(c.id.is_empty(),egui::TextEdit::singleline(&mut c.server).hint_text("Serveur"));ui.label("RP observable");ui.add(egui::TextEdit::multiline(&mut c.rp).desired_rows(5).desired_width(f32::INFINITY));ui.label("Hors RP");ui.add(egui::TextEdit::multiline(&mut c.hrp).desired_rows(5).desired_width(f32::INFINITY));},
                    Editor::Private(e)=>{ui.label("Fiche strictement locale, propre à mon personnage actif");ui.add(egui::TextEdit::singleline(&mut e.name).hint_text("Nom exact en jeu"));ui.add(egui::TextEdit::singleline(&mut e.server).hint_text("Serveur"));ui.label("Description personnelle");ui.add(egui::TextEdit::multiline(&mut e.description).desired_rows(5));ui.label("Notes");ui.add(egui::TextEdit::multiline(&mut e.notes).desired_rows(5));},
                    Editor::Place(p)=>{ui.add(egui::TextEdit::singleline(&mut p.name).hint_text("Nom du lieu"));ui.label("Description RP");ui.add(egui::TextEdit::multiline(&mut p.description).desired_rows(5));ui.label("Menu et informations");ui.add(egui::TextEdit::multiline(&mut p.menu).desired_rows(6));},
                    Editor::Scene(s)=>{ui.add(egui::TextEdit::singleline(&mut s.title).hint_text("Titre de la scène"));ui.checkbox(&mut s.private,"Privée · accès sur invitation");ui.label("Description");ui.text_edit_multiline(&mut s.description);egui::ComboBox::from_id_salt("scene-place").selected_text(self.places.iter().find(|p|Some(&p.id)==s.place_id.as_ref()).map(|p|p.name.as_str()).unwrap_or("Aucun lieu")).show_ui(ui,|ui|{ui.selectable_value(&mut s.place_id,None,"Aucun lieu");for p in &self.places{ui.selectable_value(&mut s.place_id,Some(p.id.clone()),&p.name);}});},
                    Editor::Invite(_,uid)=>{ui.label("Identifiant Discord du membre (il doit avoir déjà utilisé le bot)");ui.text_edit_singleline(uid);}
                }
                save=ui.add_enabled(!self.busy,egui::Button::new("Enregistrer")).clicked();
            });
        });
        if save {
            if !matches!(editor, Editor::Private(_)) {
                self.editor = Some(editor.clone());
            }
            match editor {
                Editor::Character(c) => self.mutate(
                    ctx,
                    if c.id.is_empty() { "POST" } else { "PUT" },
                    if c.id.is_empty() {
                        "/characters".into()
                    } else {
                        format!("/characters/{}", c.id)
                    },
                    json!(c),
                ),
                Editor::Place(p) => self.mutate(
                    ctx,
                    if p.id.is_empty() { "POST" } else { "PUT" },
                    if p.id.is_empty() {
                        "/places".into()
                    } else {
                        format!("/places/{}", p.id)
                    },
                    json!(p),
                ),
                Editor::Scene(s) => self.mutate(ctx, "POST", "/scenes".into(), json!(s)),
                Editor::Invite(sid, uid) => self.mutate(
                    ctx,
                    "POST",
                    format!("/scenes/{sid}/invite"),
                    json!({"user_id":uid.trim()}),
                ),
                Editor::Private(e) => {
                    if self.save_note() {
                        let existing = self.book.get(&e.observer, &e.server, &e.name);
                        match existing.and_then(|old| {
                            ensure!(
                                old.description.is_empty() && old.notes.is_empty(),
                                "Une fiche privée existe déjà ; sélectionne-la pour la modifier"
                            );
                            self.book.save(&e)
                        }) {
                            Ok(()) => {
                                self.select(Character {
                                    name: e.name,
                                    server: e.server,
                                    ..Default::default()
                                });
                                self.section = 2;
                                self.status = "Fiche privée créée localement.".into();
                            }
                            Err(err) => {
                                self.status = err.to_string();
                                self.editor = Some(Editor::Private(e));
                            }
                        }
                    }
                }
            }
        } else if open {
            self.editor = Some(editor);
        }
    }
    fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.settings {
            return;
        }
        let mut open = true;
        egui::Window::new("Paramètres").open(&mut open).default_width(520.).vscroll(true).show(ctx,|ui|{
            ui.label("Service communautaire (HTTPS hors localhost)");
            ui.text_edit_singleline(&mut self.service_url);
            ui.label("Code privé reçu avec /lier sur Discord");
            ui.add(egui::TextEdit::singleline(&mut self.code).password(true));
            if ui.add_enabled(!self.busy&&!self.code.trim().is_empty(),egui::Button::new("Lier Discord")).clicked(){
                let c=Client{url:self.service_url.trim().into(),token:String::new(),demo:None};
                let code=self.code.trim().to_owned();let url=c.url.clone();
                self.work(ctx,Job::Login(url),move||c.call("POST","/auth/redeem",json!({"code":code})));
            }
            ui.separator();
            ui.strong("Apparence de l’overlay");
            self.opacity_control(ui, ctx);
            ui.small("Le fond laisse voir le jeu sans estomper le texte. Augmente l’opacité si le décor est très clair.");
            ui.separator();
            ui.strong("Zone OCR · nom de la cible");
            ui.label("Place un cadre directement sur le nom en jeu, puis ajuste-le à la souris.");
            let label=if self.config.rect.is_some(){"Déplacer / redimensionner la zone"}else{"Configurer la zone à la souris"};
            if ui.add_enabled(!self.busy,egui::Button::new(label)).clicked() && self.save_note(){
                self.settings=false;
                self.calibration=Some(crate::calibration::Calibration::begin(ctx,self.config.rect));
            }
            if let Some(rect)=self.config.rect{
                let rect=crate::calibration::PixelRect(rect);
                ui.small(format!("Zone enregistrée : {} × {} pixels",rect.width(),rect.height()));
            }else{ui.weak("Aucune zone configurée pour le moment.");}
            egui::CollapsingHeader::new("Avancé : saisir les coordonnées").show(ui,|ui|{
                ui.label("Gauche, haut, droite, bas — pixels physiques de l’écran.");
                ui.text_edit_singleline(&mut self.rect_text);
                if ui.button("Enregistrer les coordonnées").clicked(){
                    let parsed=self.rect_text.split(',').map(|v|v.trim().parse::<i32>()).collect::<std::result::Result<Vec<_>,_>>();
                    match parsed.ok().and_then(|v|<[i32;4]>::try_from(v).ok()){
                        Some(rect)=>match crate::calibration::PixelRect(rect).validate(){
                            Ok(())=>{let old=self.config.rect;self.config.rect=Some(rect);self.status=match self.persist(){Ok(())=>"Zone OCR enregistrée. Ctrl+Alt+F pour lire la cible.".into(),Err(e)=>{self.config.rect=old;e.to_string()}};},
                            Err(e)=>self.status=e.to_string(),
                        },
                        None=>self.status="Saisis quatre coordonnées valides, séparées par des virgules.".into(),
                    }
                }
            });
            ui.weak("Fenêtré sans bordure recommandé. Réajuste le cadre après un changement d’interface.");
            ui.separator();
            ui.small(format!("Données locales : {}",self.dir.display()));
            ui.small("Prototype : jeton local en clair (24 h), carnet non chiffré. Aucun relevé de performance validé pour le moment.");
        });
        if !open {
            self.settings = false;
        }
    }

    fn titlebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            let brand = ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(28., 28.), egui::Sense::hover());
                ui.painter().circle_stroke(
                    rect.center(),
                    10.,
                    egui::Stroke::new(1.5_f32, theme::GOLD),
                );
                ui.painter().circle_filled(rect.center(), 3., theme::TEAL);
                ui.painter().line_segment(
                    [rect.left_center(), rect.right_center()],
                    egui::Stroke::new(1_f32, theme::GOLD),
                );
                ui.label(RichText::new("NEXUS").size(23.).strong().color(theme::TEXT));
                if !self.compact {
                    theme::caption(ui, "COMPAGNON RP");
                }
            });
            if brand.response.interact(egui::Sense::drag()).drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(RichText::new("×").size(23.)).frame(false))
                    .on_hover_text("Fermer Nexus")
                    .clicked()
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui
                    .add(egui::Button::new("—").frame(false))
                    .on_hover_text("Réduire la fenêtre")
                    .clicked()
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                if self.client.demo.is_some() {
                    theme::badge(ui, "DÉMO", theme::TEAL);
                }
            });
        });
    }

    fn navigation(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            let own = self.own();
            let previous = self.config.active.clone();
            let mut selected = previous.clone();
            theme::caption(ui, "JE JOUE");
            egui::ComboBox::from_id_salt("active")
                .width(if self.compact { 150. } else { 210. })
                .selected_text(
                    own.iter()
                        .find(|c| c.id == previous)
                        .map(|c| c.name.as_str())
                        .unwrap_or("Choisir mon personnage"),
                )
                .show_ui(ui, |ui| {
                    for c in own {
                        ui.selectable_value(&mut selected, c.id, &c.name);
                    }
                });
            if selected != previous && self.save_note() {
                self.config.active = selected;
                if let Err(e) = self.load_note().and_then(|_| self.persist()) {
                    self.status = e.to_string();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("Options", |ui| {
                    ui.set_min_width(270.);
                    self.opacity_control(ui, ctx);
                    ui.separator();
                    if ui
                        .checkbox(&mut self.always_on_top, "Toujours au-dessus du jeu")
                        .changed()
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                            if self.always_on_top {
                                egui::WindowLevel::AlwaysOnTop
                            } else {
                                egui::WindowLevel::Normal
                            },
                        ));
                    }
                    if ui.checkbox(&mut self.compact, "Format compact").changed() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(if self.compact {
                            egui::vec2(720., 640.)
                        } else {
                            egui::vec2(1080., 760.)
                        }));
                    }
                    if ui
                        .button("Paramètres…")
                        .on_hover_text("Connexion Discord, apparence et zone OCR")
                        .clicked()
                    {
                        self.settings = true;
                        ui.close_menu();
                    }
                });
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Actualiser").frame(false))
                    .clicked()
                {
                    self.refresh(ctx);
                }
            });
        });
        ui.add_space(4.);
        ui.horizontal(|ui| {
            for (tab, label) in [(0, "Personnages"), (1, "Scènes RP"), (2, "Lieux & menus")] {
                let active = self.tab == tab;
                let button = egui::Button::new(RichText::new(label).color(if active {
                    theme::GOLD
                } else {
                    theme::MUTED
                }))
                .fill(if active {
                    theme::GOLD.gamma_multiply(0.10)
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(egui::Stroke::new(
                    1_f32,
                    if active {
                        theme::GOLD.gamma_multiply(0.3)
                    } else {
                        Color32::TRANSPARENT
                    },
                ));
                if ui.add(button).clicked() {
                    self.tab = tab;
                }
            }
        });
    }

    fn shell_ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(8))
            .show(ctx, |ui| {
                let shell = ui.max_rect();
                ui.painter()
                    .rect_filled(shell, 16, self.config.appearance.background());
                ui.painter().rect_stroke(
                    shell,
                    16,
                    egui::Stroke::new(1_f32, theme::LINE),
                    egui::StrokeKind::Inside,
                );
                let inner = shell.shrink(18.);
                let mut header = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("overlay-header")
                        .max_rect(inner)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                self.titlebar(&mut header, ctx);
                header.add_space(6.);
                self.navigation(&mut header, ctx);
                header.add_space(4.);
                header.separator();
                let page_top = header.cursor().top();
                drop(header);
                let footer_rect = egui::Rect::from_min_max(
                    egui::pos2(inner.left(), inner.bottom() - 20.),
                    inner.max,
                );
                let pane_rect = egui::Rect::from_min_max(
                    egui::pos2(inner.left(), page_top),
                    egui::pos2(inner.right(), footer_rect.top() - 20.),
                );
                let mut pane = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("overlay-page")
                        .max_rect(pane_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                pane.set_clip_rect(pane_rect.intersect(ui.clip_rect()));
                match self.tab {
                    0 => self.profile_ui(&mut pane, ctx),
                    1 => {
                        egui::ScrollArea::vertical().show(&mut pane, |ui| self.scenes_ui(ui, ctx));
                    }
                    _ => {
                        egui::ScrollArea::vertical().show(&mut pane, |ui| self.places_ui(ui));
                    }
                }
                drop(pane);
                ui.painter().hline(
                    inner.left()..=inner.right(),
                    footer_rect.top() - 8.,
                    egui::Stroke::new(1_f32, theme::LINE),
                );
                let mut footer = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("overlay-status")
                        .max_rect(footer_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                if self.busy {
                    footer.spinner();
                } else {
                    let (r, _) =
                        footer.allocate_exact_size(egui::vec2(6., 6.), egui::Sense::hover());
                    footer.painter().circle_filled(r.center(), 3., theme::TEAL);
                }
                let show_shortcuts = !self.compact && inner.width() > 800.;
                let shortcut_width = if show_shortcuts { 270. } else { 0. };
                footer.allocate_ui_with_layout(
                    egui::vec2((footer.available_width() - shortcut_width).max(60.), 18.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&self.status).size(11.).color(theme::MUTED),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&self.status);
                    },
                );
                if show_shortcuts {
                    footer.label(
                        RichText::new("Ctrl+Alt+F  cible   /   Ctrl+Alt+O  masquer")
                            .size(10.)
                            .color(theme::MUTED),
                    );
                }
                drop(footer);
                let corner = ui.max_rect().right_bottom() - egui::vec2(2., 2.);
                let grip = egui::Rect::from_min_max(corner - egui::vec2(14., 14.), corner);
                let response =
                    ui.interact(grip, ui.id().with("resize-overlay"), egui::Sense::drag());
                if response.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                }
                if ctx.input(|i| {
                    i.pointer.button_pressed(egui::PointerButton::Primary)
                        && i.pointer.interact_pos().is_some_and(|p| grip.contains(p))
                }) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(
                        egui::ResizeDirection::SouthEast,
                    ));
                }
                for offset in [4., 9.] {
                    ui.painter().line_segment(
                        [
                            corner - egui::vec2(offset, 0.),
                            corner - egui::vec2(0., offset),
                        ],
                        egui::Stroke::new(1_f32, theme::MUTED),
                    );
                }
                ui.advance_cursor_after_rect(shell);
            });
    }

    fn opacity_control(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let response = ui.add(
            egui::Slider::new(&mut self.config.appearance.opacity_percent, 45..=100)
                .text("Opacité du fond")
                .suffix(" %"),
        );
        if response.changed() {
            theme::apply(ctx, self.config.appearance);
        }
        if response.drag_stopped() || (response.changed() && !response.dragged()) {
            if let Err(e) = self.persist() {
                self.status = format!("Impossible d’enregistrer l’apparence : {e}");
            }
        }
    }

    fn calibration_ui(&mut self, ctx: &egui::Context) {
        let Some(mut setup) = self.calibration.take() else {
            return;
        };
        match setup.show(ctx) {
            crate::calibration::Action::Continue => self.calibration = Some(setup),
            crate::calibration::Action::Cancel => {
                setup.restore(ctx);
                self.settings = true;
                self.status = "Réglage annulé. La zone précédente est conservée.".into();
            }
            crate::calibration::Action::Save(rect) => {
                let previous = self.config.rect;
                self.config.rect = Some(rect.0);
                match self.persist() {
                    Ok(()) => {
                        self.rect_text = rect.0.map(|v| v.to_string()).join(", ");
                        setup.restore(ctx);
                        self.settings = true;
                        self.status = "Zone OCR enregistrée. Ctrl+Alt+F pour lire la cible.".into();
                    }
                    Err(e) => {
                        self.config.rect = previous;
                        setup.error = format!("Impossible d’enregistrer : {e}");
                        self.calibration = Some(setup);
                    }
                }
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.initialize_window {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                egui::WindowLevel::AlwaysOnTop,
            ));
            self.initialize_window = false;
        }
        self.poll(ctx);
        for event in self.hotkeys.poll() {
            match event {
                1 if self.calibration.is_none() => self.scan(ctx),
                2 if self.calibration.is_none() => {
                    self.hidden = !self.hidden;
                    if !self.hidden {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(!self.hidden));
                }
                99 => {
                    self.status =
                        "Un raccourci global est déjà utilisé ; les boutons restent disponibles."
                            .into()
                }
                _ => {}
            }
        }
        if self.calibration.is_some() {
            self.calibration_ui(ctx);
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.save_note() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.shell_ui(ctx);
        self.editor_ui(ctx);
        self.settings_ui(ctx);
        if let Some(mut name) = self.ocr_name.take() {
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("Confirmer le nom reconnu").collapsible(false).show(ctx,|ui|{ui.label("Corrige le nom si nécessaire. Aucun rapprochement approximatif automatique.");ui.text_edit_singleline(&mut name);ui.horizontal(|ui|{confirm=ui.button("Ouvrir sa fiche").clicked();cancel=ui.button("Annuler").clicked();});});
            if confirm {
                let server = self
                    .own()
                    .iter()
                    .find(|c| c.id == self.config.active)
                    .map(|c| c.server.clone());
                if let Some(server) = server {
                    if !name.trim().is_empty() {
                        let c = self
                            .config
                            .characters
                            .iter()
                            .find(|c| key(&c.name) == key(&name) && key(&c.server) == key(&server))
                            .cloned()
                            .unwrap_or(Character {
                                name: name.trim().into(),
                                server,
                                ..Default::default()
                            });
                        self.select(c);
                        self.tab = 0;
                    }
                } else {
                    self.status = "Choisis ton personnage actif.".into();
                }
            } else if !cancel {
                self.ocr_name = Some(name);
            }
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_note();
        let _ = self.persist();
    }
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0., 0., 0., 0.]
    }
}
