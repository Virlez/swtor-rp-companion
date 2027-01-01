use crate::{
    desktop::origin,
    dice_ui::{render_batch, summary},
    rooms::{room_limits, RoomAccess, RoomSnapshot, SharedRoll},
    theme,
};
use eframe::egui::{self, RichText};
use rollz_core::RollMode;
use serde_json::{json, Value};
use std::{
    io::Read,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_secs(4);
const NOTICE: Duration = Duration::from_secs(8);
const MAX_RESPONSE: u64 = 4_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Create,
    Join,
    Poll,
    Roll,
    Leave,
    Close,
}
struct Request {
    origin: String,
    path: String,
    token: Option<String>,
    action: Action,
    body: Value,
}
struct Answer {
    action: Action,
    origin: String,
    result: Result<Value, (u16, String)>,
}
struct Worker {
    tx: Sender<Request>,
    rx: Receiver<Answer>,
}

impl Worker {
    fn new(ctx: egui::Context) -> anyhow::Result<Self> {
        let (tx, requests) = mpsc::channel::<Request>();
        let (answers, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("nexus-rooms".into())
            .spawn(move || {
                let client = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(8))
                    .redirect(reqwest::redirect::Policy::none())
                    .build();
                while let Ok(request) = requests.recv() {
                    let result = match &client {
                        Ok(client) => call(client, &request),
                        Err(_) => Err((0, "Client HTTPS indisponible.".into())),
                    };
                    if answers
                        .send(Answer {
                            action: request.action,
                            origin: request.origin,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                    ctx.request_repaint();
                }
            })?;
        Ok(Self { tx, rx })
    }
}
fn call(client: &reqwest::blocking::Client, request: &Request) -> Result<Value, (u16, String)> {
    let method = if request.action == Action::Poll {
        reqwest::Method::GET
    } else {
        reqwest::Method::POST
    };
    let mut call = client.request(method, format!("{}{}", request.origin, request.path));
    if let Some(token) = &request.token {
        call = call.bearer_auth(token);
    }
    if !request.body.is_null() {
        call = call.json(&request.body);
    }
    let response = call
        .send()
        .map_err(|_| (0, "Serveur de room inaccessible.".into()))?;
    let status = response.status();
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE)
    {
        return Err((0, "Réponse de room trop volumineuse.".into()));
    }
    let mut bytes = vec![];
    response
        .take(MAX_RESPONSE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| (0, "Réponse de room interrompue.".into()))?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err((0, "Réponse de room trop volumineuse.".into()));
    }
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .map_err(|_| (status.as_u16(), "Réponse de room invalide.".into()))?
    };
    if !status.is_success() {
        return Err((
            status.as_u16(),
            body["error"]
                .as_str()
                .unwrap_or("Action de room refusée.")
                .into(),
        ));
    }
    Ok(body)
}

pub(crate) struct RoomPanel {
    worker: Option<Worker>,
    pending: bool,
    pending_action: Option<Action>,
    queued: Option<Request>,
    address: String,
    room_name: String,
    nickname: String,
    join_code: String,
    access: Option<RoomAccess>,
    connected_origin: String,
    high_water: i64,
    next_poll: Instant,
    notice: Option<(Instant, String)>,
    status: String,
    nickname_initialized: bool,
    confirm_close: bool,
}

impl Default for RoomPanel {
    fn default() -> Self {
        Self {
            worker: None,
            pending: false,
            pending_action: None,
            queued: None,
            address: std::env::var("NEXUS_ROOM_URL")
                .ok()
                .filter(|v| !v.is_empty())
                .or_else(|| {
                    std::env::var("NEXUS_SHARED_URL")
                        .ok()
                        .filter(|v| !v.is_empty())
                })
                .unwrap_or_else(|| option_env!("NEXUS_SHARED_URL").unwrap_or_default().into()),
            room_name: "Room RP".into(),
            nickname: String::new(),
            join_code: String::new(),
            access: None,
            connected_origin: String::new(),
            high_water: 0,
            next_poll: Instant::now(),
            notice: None,
            status: String::new(),
            nickname_initialized: false,
            confirm_close: false,
        }
    }
}

impl RoomPanel {
    fn request(
        &mut self,
        ctx: &egui::Context,
        action: Action,
        path: String,
        body: Value,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.user_busy() && (!self.pending || action != Action::Poll),
            "Action de room déjà en cours."
        );
        if self.worker.is_none() {
            self.worker = Some(Worker::new(ctx.clone())?);
        }
        let base = if self.access.is_some() {
            self.connected_origin.clone()
        } else {
            origin(&self.address)?
        };
        let token = self.access.as_ref().map(|session| session.token.clone());
        let request = Request {
            origin: base,
            path,
            token,
            action,
            body,
        };
        if self.pending {
            // Reserve exactly one user command while the harmless read finishes.
            self.queued = Some(request);
            return Ok(());
        }
        self.send(request)
    }

    fn send(&mut self, request: Request) -> anyhow::Result<()> {
        let action = request.action;
        self.worker
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Client de room interrompu."))?
            .tx
            .send(request)?;
        self.pending = true;
        self.pending_action = Some(action);
        Ok(())
    }

    fn user_busy(&self) -> bool {
        self.queued.is_some() || self.pending_action.is_some_and(|a| a != Action::Poll)
    }

    fn set_access(&mut self, access: RoomAccess, origin: String) {
        self.high_water = access.room.rolls.iter().map(|r| r.id).max().unwrap_or(0);
        self.access = Some(access);
        self.connected_origin = origin;
        self.notice = None;
        self.confirm_close = false;
        self.status = "Room rejointe. Seuls ses participants voient tes jets.".into();
    }

    fn refresh_snapshot(&mut self, mut snapshot: RoomSnapshot) {
        let Some(access) = self.access.as_mut() else {
            return;
        };
        if snapshot.id != access.room.id {
            return;
        }
        if let Some(newest) = snapshot
            .rolls
            .iter()
            .filter(|r| r.id > self.high_water)
            .max_by_key(|r| r.id)
        {
            self.notice = Some((
                Instant::now() + NOTICE,
                format!("{} · {}", summary(&newest.batch), newest.nickname),
            ));
        }
        self.high_water = self
            .high_water
            .max(snapshot.rolls.iter().map(|r| r.id).max().unwrap_or(0));
        snapshot.rolls.extend(access.room.rolls.iter().cloned());
        snapshot
            .rolls
            .sort_unstable_by_key(|r| std::cmp::Reverse(r.id));
        snapshot.rolls.dedup_by_key(|r| r.id);
        snapshot.rolls.truncate(30);
        access.room = snapshot;
    }

    fn forget(&mut self) {
        self.access = None;
        self.connected_origin.clear();
        self.high_water = 0;
        self.notice = None;
        self.confirm_close = false;
        self.queued = None;
    }

    pub(crate) fn tick(&mut self, ctx: &egui::Context) {
        if let Some(worker) = &self.worker {
            match worker.rx.try_recv() {
                Ok(answer) => {
                    self.pending = false;
                    self.pending_action = None;
                    self.next_poll = Instant::now() + POLL;
                    match answer.result {
                        Ok(value) => match answer.action {
                            Action::Create | Action::Join => match serde_json::from_value(value) {
                                Ok(access) => self.set_access(access, answer.origin),
                                Err(_) => self.status = "Réponse de room invalide.".into(),
                            },
                            Action::Poll | Action::Roll => match serde_json::from_value(value) {
                                Ok(snapshot) => {
                                    self.refresh_snapshot(snapshot);
                                    self.status.clear();
                                }
                                Err(_) => self.status = "Historique de room invalide.".into(),
                            },
                            Action::Leave | Action::Close => {
                                self.forget();
                                self.status = if answer.action == Action::Close {
                                    "Room fermée."
                                } else {
                                    "Room quittée."
                                }
                                .into();
                            }
                        },
                        Err((status, message)) => {
                            if status == 401 {
                                self.forget();
                            }
                            if matches!(status, 429 | 503) {
                                let delay = if status == 429 { 60 } else { 15 };
                                self.next_poll = Instant::now() + Duration::from_secs(delay);
                                // Never replay a queued command when a poll failed.
                                if self.queued.take().is_some() {
                                    self.status = format!("{message} Action en attente annulée.");
                                    ctx.request_repaint_after(Duration::from_secs(delay));
                                    return;
                                }
                            }
                            self.status =
                                if answer.action == Action::Roll && matches!(status, 0 | 503) {
                                    format!("{message} Vérifie l’historique avant de relancer.")
                                } else {
                                    message
                                };
                        }
                    }
                    if let Some(request) = self.queued.take() {
                        if self.access.is_some() {
                            if let Err(e) = self.send(request) {
                                self.status = e.to_string();
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = false;
                    self.pending_action = None;
                    self.queued = None;
                    self.status =
                        "Client de room interrompu ; vérifie l’historique avant de relancer."
                            .into();
                    self.worker = None;
                    self.next_poll = Instant::now() + POLL;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(access) = &self.access {
            if !self.pending && Instant::now() >= self.next_poll {
                let path = format!("/dice/rooms/{}?after={}", access.room.id, self.high_water);
                if let Err(e) = self.request(ctx, Action::Poll, path, Value::Null) {
                    self.status = e.to_string();
                    self.next_poll = Instant::now() + POLL;
                }
            }
            if !self.pending {
                ctx.request_repaint_after(self.next_poll.saturating_duration_since(Instant::now()));
            }
        }
    }

    pub(crate) fn notice(&self, ctx: &egui::Context) -> Option<&str> {
        let (deadline, text) = self.notice.as_ref()?;
        let left = deadline.checked_duration_since(Instant::now())?;
        ctx.request_repaint_after(left);
        Some(text)
    }

    pub(crate) fn prefill_address(&mut self, url: &str) {
        if self.address.is_empty() && !url.is_empty() {
            self.address = url.into();
        }
    }

    pub(crate) fn active_id(&self) -> Option<&str> {
        self.access.as_ref().map(|a| a.room.id.as_str())
    }
    pub(crate) fn available_for_join(&self) -> bool {
        self.access.is_none() && !self.pending
    }
    pub(crate) fn host_link(&self) -> Option<(String, String, String)> {
        let session = self.access.as_ref()?;
        session.room.is_host.then(|| {
            (
                self.connected_origin.clone(),
                session.room.id.clone(),
                session.token.clone(),
            )
        })
    }
    pub(crate) fn adopt_scene_room(
        &mut self,
        access: RoomAccess,
        origin: String,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.available_for_join(),
            "Quitte la room en cours avant d’en rejoindre une autre."
        );
        self.set_access(access, origin);
        self.next_poll = Instant::now();
        Ok(())
    }
    pub(crate) fn joined(&self) -> bool {
        self.access.is_some()
    }

    pub(crate) fn can_roll(&self, formula: &str, mode: &RollMode) -> bool {
        self.joined()
            && !self.user_busy()
            && rollz_core::prepare_roll(formula.trim(), mode.clone(), &room_limits()).is_ok()
    }
    pub(crate) fn share_roll(
        &mut self,
        ctx: &egui::Context,
        formula: &str,
        mode: &RollMode,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.can_roll(formula, mode),
            "Jet de room indisponible ou formule invalide."
        );
        let id = self.access.as_ref().unwrap().room.id.clone();
        let body = serde_json::to_value(SharedRoll {
            formula: formula.into(),
            mode: mode.clone(),
            request_id: uuid::Uuid::new_v4().to_string(),
        })?;
        self.request(ctx, Action::Roll, format!("/dice/rooms/{id}/roll"), body)
    }
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, name: &str, formula: &str, mode: &RollMode) {
        self.tick(ui.ctx());
        let width = ui.available_width();
        theme::card().show(ui, |ui| {
            ui.set_width((width - 34.).max(0.));
            ui.horizontal(|ui| {
                ui.heading("Rooms de dés");
                // Background reads must not shift controls under the cursor.
                if self.user_busy() {
                    ui.spinner();
                }
            });
            if !self.status.is_empty() {
                ui.label(&self.status);
            }
            if self.access.is_none() {
                self.lobby(ui, name);
            } else {
                self.active(ui, formula, mode);
            }
        });
    }

    fn lobby(&mut self, ui: &mut egui::Ui, name: &str) {
        ui.weak("Aucun compte Discord nécessaire. Les noms sont déclaratifs ; le serveur calcule les jets.");
        if !self.nickname_initialized && !name.is_empty() {
            if self.nickname.is_empty() {
                self.nickname = name.into();
            }
            self.nickname_initialized = true;
        }
        ui.label("Nom du personnage ou pseudo");
        if ui
            .add(
                egui::TextEdit::singleline(&mut self.nickname)
                    .hint_text("Pseudo RP")
                    .char_limit(80)
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            self.nickname_initialized = true;
        }
        egui::CollapsingHeader::new("Adresse du service")
            .default_open(self.address.is_empty())
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.address)
                        .hint_text("https://nexus.example")
                        .desired_width(f32::INFINITY),
                );
            });
        if self.address.is_empty() {
            ui.weak("Renseigne l’adresse HTTPS du service, ou colle une invitation complète.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.room_name)
                    .hint_text("Nom de la room")
                    .char_limit(80)
                    .desired_width(150.),
            );
            if ui
                .add_enabled(!self.pending, egui::Button::new("Créer"))
                .clicked()
            {
                let body = json!({"name":self.room_name,"nickname":self.nickname});
                if let Err(e) = self.request(ui.ctx(), Action::Create, "/dice/rooms".into(), body) {
                    self.status = e.to_string();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.join_code)
                    .hint_text("Code ou invitation")
                    .char_limit(300)
                    .desired_width(200.),
            );
            if ui
                .add_enabled(!self.pending, egui::Button::new("Rejoindre"))
                .clicked()
            {
                let input = self.join_code.trim().to_owned();
                let parts = input.split_whitespace().collect::<Vec<_>>();
                let code = if parts.len() == 2
                    && (parts[0].starts_with("https://") || parts[0].starts_with("http://"))
                {
                    self.address = parts[0].into();
                    parts[1].to_owned()
                } else {
                    input
                };
                let body = json!({"code":code,"nickname":self.nickname});
                if let Err(e) =
                    self.request(ui.ctx(), Action::Join, "/dice/rooms/join".into(), body)
                {
                    self.status = e.to_string();
                }
            }
        });
    }

    fn active(&mut self, ui: &mut egui::Ui, formula: &str, mode: &RollMode) {
        let user_busy = self.user_busy();
        let access = self.access.as_ref().unwrap();
        let id = access.room.id.clone();
        let host = access.room.is_host;
        ui.label(RichText::new(&access.room.name).color(theme::GOLD).strong());
        if access.code.is_empty() {
            ui.label(
                RichText::new("Accès par invitation de scène · code réservé à l’hôte")
                    .size(12.)
                    .color(theme::MUTED),
            );
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Code : {}", access.code));
                if ui.button("Copier le code").clicked() {
                    ui.ctx().copy_text(access.code.clone());
                }
                if ui.button("Copier l’invitation").clicked() {
                    ui.ctx()
                        .copy_text(format!("{} {}", self.connected_origin, access.code));
                }
            });
        }
        ui.weak(format!(
            "{} participant(s) · noms déclaratifs · source crypto serveur",
            access.room.members.len()
        ));
        let names = access
            .room
            .members
            .iter()
            .map(|p| p.nickname.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        ui.label(names);
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!user_busy, egui::Button::new("Quitter"))
                .clicked()
            {
                action = Some(Action::Leave);
            }
            if host
                && ui
                    .add_enabled(!user_busy, egui::Button::new("Fermer la room"))
                    .clicked()
            {
                self.confirm_close = true;
            }
        });
        if self.confirm_close {
            ui.label("Fermer efface l’historique commun.");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!user_busy, egui::Button::new("Confirmer"))
                    .clicked()
                {
                    action = Some(Action::Close);
                    self.confirm_close = false;
                }
                if ui.button("Annuler").clicked() {
                    self.confirm_close = false;
                }
            });
        }
        if !formula.trim().is_empty()
            && rollz_core::prepare_roll(formula.trim(), mode.clone(), &room_limits()).is_err()
        {
            ui.weak("Formule incompatible avec les limites des rooms (5 répétitions, 5 formules, 100 dés/formule).");
        }
        ui.weak("Utilise « Lancer dans la room » près de la formule.");
        for roll in &access.room.rolls {
            ui.push_id(roll.id, |ui| {
                egui::CollapsingHeader::new(format!(
                    "{} · {}",
                    roll.nickname,
                    summary(&roll.batch)
                ))
                .default_open(false)
                .show(ui, |ui| render_batch(ui, &roll.batch));
            });
        }
        if let Some(action) = action {
            let suffix = if action == Action::Leave {
                "leave"
            } else {
                "close"
            };
            if let Err(e) = self.request(
                ui.ctx(),
                action,
                format!("/dice/rooms/{id}/{suffix}"),
                Value::Null,
            ) {
                self.status = e.to_string();
            }
        }
    }
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::*;
    use crate::{api::router, community::AppState, rooms::RoomStore};

    #[test]
    fn temporary_failures_keep_room_access_and_never_repeat_a_roll() {
        let dir = tempfile::tempdir().unwrap();
        let store = RoomStore::new(dir.path().join("room.sqlite")).unwrap();
        let ctx = egui::Context::default();
        let (tx, requests) = mpsc::channel();
        let (responses, rx) = mpsc::channel();
        let mut panel = RoomPanel {
            worker: Some(Worker { tx, rx }),
            ..Default::default()
        };
        let access = store.create("Salle", "Pilote").unwrap();
        let id = access.member_id.clone();
        let snapshot = json!(&access.room);
        panel.set_access(access, "https://nexus.example".into());
        for status in [429, 503, 401] {
            responses
                .send(Answer {
                    action: Action::Roll,
                    origin: panel.connected_origin.clone(),
                    result: Err((status, "Erreur".into())),
                })
                .unwrap();
            panel.tick(&ctx);
            assert!(requests.try_recv().is_err());
            if status == 401 {
                assert!(!panel.joined());
            } else {
                assert!(panel.next_poll > Instant::now() + POLL);
                assert_eq!(panel.access.as_ref().unwrap().member_id, id);
                responses
                    .send(Answer {
                        action: Action::Poll,
                        origin: panel.connected_origin.clone(),
                        result: Ok(snapshot.clone()),
                    })
                    .unwrap();
                panel.tick(&ctx);
                assert_eq!(panel.access.as_ref().unwrap().member_id, id);
            }
        }
    }

    fn wait(panel: &mut RoomPanel, ctx: &egui::Context) {
        let until = Instant::now() + Duration::from_secs(8);
        while panel.pending {
            assert!(Instant::now() < until, "room operation did not return");
            panel.tick(ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn two_guest_clients_share_a_roll_while_polling_and_the_hidden_host_gets_the_notice() {
        let temp = tempfile::tempdir().unwrap();
        let state = std::sync::Arc::new(AppState {
            communities: Default::default(),
            discord_key: None,
            demo: false,
            rooms: Some(RoomStore::new(temp.path().join("rooms.sqlite")).unwrap()),
            oauth: None,
        });
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (stop, shutdown) = tokio::sync::oneshot::channel::<()>();
        let server = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                    axum::serve(listener, router(state))
                        .with_graceful_shutdown(async {
                            let _ = shutdown.await;
                        })
                        .await
                        .unwrap();
                });
        });
        let ctx = egui::Context::default();
        let mut host = RoomPanel {
            address: base.clone(),
            ..Default::default()
        };
        let mut guest = RoomPanel {
            address: base,
            ..Default::default()
        };
        host.request(
            &ctx,
            Action::Create,
            "/dice/rooms".into(),
            json!({"name":"Room test","nickname":"Langer"}),
        )
        .unwrap();
        wait(&mut host, &ctx);
        let code = host.access.as_ref().unwrap().code.clone();
        guest
            .request(
                &ctx,
                Action::Join,
                "/dice/rooms/join".into(),
                json!({"code":code,"nickname":"Echo"}),
            )
            .unwrap();
        wait(&mut guest, &ctx);
        // The user can click a sharing action during an in-flight poll; never
        // discard it or publish twice. No dedicated visible window is required.
        guest.next_poll = Instant::now();
        guest.tick(&ctx);
        assert!(guest.pending);
        guest
            .share_roll(&ctx, "1d1+4", &RollMode::default())
            .unwrap();
        wait(&mut guest, &ctx);
        host.next_poll = Instant::now();
        host.tick(&ctx);
        wait(&mut host, &ctx);
        let room = &host.access.as_ref().unwrap().room;
        assert_eq!(room.rolls.len(), 1);
        assert_eq!(room.rolls[0].nickname, "Echo");
        assert!(host.notice(&ctx).unwrap().contains("Jet : 5 · Echo"));
        // Expiration doesn't steal a focus or open the dice tab.
        host.notice.as_mut().unwrap().0 = Instant::now() - Duration::from_millis(1);
        assert!(host.notice(&ctx).is_none());
        let id = room.id.clone();
        host.next_poll = Instant::now();
        host.tick(&ctx);
        host.request(
            &ctx,
            Action::Close,
            format!("/dice/rooms/{id}/close"),
            Value::Null,
        )
        .unwrap();
        wait(&mut host, &ctx);
        assert!(host.access.is_none());
        guest.next_poll = Instant::now();
        guest.tick(&ctx);
        wait(&mut guest, &ctx);
        assert!(guest.access.is_none());
        drop(host);
        drop(guest);
        let _ = stop.send(());
        server.join().unwrap();
    }
}

#[cfg(test)]
mod ux_tests {
    use super::*;
    #[test]
    fn background_poll_does_not_move_room_controls() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::Appearance::default());
        let mut panel = RoomPanel::default();
        panel.set_access(
            RoomAccess {
                token: "qa-token".into(),
                code: "QATESTROOM".into(),
                member_id: "qa".into(),
                room: RoomSnapshot {
                    id: "test".into(),
                    name: "QA Room".into(),
                    expires: 0,
                    is_host: false,
                    members: vec![],
                    rolls: vec![],
                },
            },
            "https://nexus.example".into(),
        );
        panel.next_poll = Instant::now() + Duration::from_secs(60);
        let mut y = vec![];
        for pending in [false, true] {
            panel.pending = pending;
            panel.pending_action = pending.then_some(Action::Poll);
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(614., 300.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| panel.show(ui, "QA", "2d6", &RollMode::default()));
                },
            );
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::epaint::Shape::Text(t) if t.galley.text() == "Copier le code" => {
                        Some(t.visual_bounding_rect().top())
                    }
                    _ => None,
                })
                .unwrap();
            y.push(pos);
        }
        assert!((y[0] - y[1]).abs() <= 1., "poll moved the controls: {y:?}");
    }
}
