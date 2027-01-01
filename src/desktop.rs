use crate::{
    event_notes::EventNotes,
    model::*,
    notebook::Notebook,
    rooms::{RoomAccess, SceneAccessInfo, SceneGuestAccess, SceneGuestView, SceneInviteCode},
    store::Store,
    theme, updates,
};
use anyhow::{ensure, Context, Result};
use eframe::egui::{self, Color32, RichText};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

const OVERLAY_RADIUS: u8 = 16;
const MIN_WINDOW_SIZE: egui::Vec2 = egui::vec2(650., 520.);
const MINI_BAR_SIZE: egui::Vec2 = egui::vec2(600., 54.);
const EVENT_NOTES_TAB: u8 = 3;
const DICE_TAB: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LaunchMode {
    Alpha,
    Demo,
    Community,
}

type WindowPosition = [i32; 2];

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct WindowPositions {
    main: Option<WindowPosition>,
    mini: Option<WindowPosition>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Config {
    url: String,
    #[serde(skip)]
    guild: String,
    #[serde(skip)]
    community: String,
    active: String,
    #[serde(skip)]
    user: Identity,
    #[serde(skip)]
    characters: Vec<Character>,
    rect: Option<[i32; 4]>,
    #[serde(default)]
    player_rect: Option<[i32; 4]>,
    #[serde(default)]
    local_characters: Vec<Character>,
    #[serde(default)]
    demo_without_examples: bool,
    #[serde(default)]
    ocr_setup_complete: bool,
    #[serde(default)]
    appearance: theme::Appearance,
    #[serde(default)]
    window_positions: WindowPositions,
    #[serde(default)]
    updates: updates::Preferences,
}

fn load_config(dir: &Path) -> Config {
    std::fs::read(dir.join("settings.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn profile_directory(root: &Path, mode: LaunchMode) -> PathBuf {
    match mode {
        LaunchMode::Alpha => {
            let local = root.join("local");
            let demo = root.join("demo");
            if !local.exists() && load_config(&demo).demo_without_examples {
                demo
            } else {
                local
            }
        }
        LaunchMode::Demo => root.join("demo"),
        LaunchMode::Community => root.join("community"),
    }
}

#[derive(Clone)]
struct Client {
    online: bool,
    url: String,
    token: String,
    demo: Option<Store>,
}
const SHARED: &str = match option_env!("NEXUS_SHARED_URL") {
    Some(url) => url,
    None => "",
};
const EXPIRED: &str = "Session terminée, relance /lier";
fn shared_origin() -> String {
    std::env::var("NEXUS_SHARED_URL")
        .ok()
        .and_then(|value| origin(&value).ok())
        .or_else(|| origin(SHARED).ok())
        .unwrap_or_default()
}
pub(crate) fn origin(raw: &str) -> Result<String> {
    let url = reqwest::Url::parse(raw).context("Adresse du service invalide")?;
    ensure!(
        url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
        "HTTPS requis pour un service distant"
    );
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.host_str().is_some(),
        "Adresse invalide"
    );

    Ok(url.origin().ascii_serialization())
}
impl Client {
    fn snapshot(&self) -> Result<Value> {
        let get = |path| self.call("GET", path, Value::Null);
        let user = get("/me")?;
        let mine = if self.demo.is_some() {
            get("/characters")?
        } else {
            get("/characters/mine")?
        };
        Ok(json!({"user":user,"characters":mine,"scenes":get("/scenes")?,"places":get("/places")?}))
    }

    fn call(&self, method: &str, path: &str, data: Value) -> Result<Value> {
        if let Some(s) = &self.demo {
            let uid = "demo";
            let parts: Vec<_> = path.trim_matches('/').split('/').collect();
            return match (method, parts.as_slice()) {
                ("GET", ["me"]) => Ok(serde_json::to_value(s.user(uid)?)?),
                ("GET", ["characters"]) => Ok(serde_json::to_value(s.characters(uid)?)?),
                ("GET", ["places"]) => Ok(serde_json::to_value(s.places(uid)?)?),
                ("GET", ["places", id]) => Ok(serde_json::to_value(s.place(uid, id)?)?),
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
        ensure!(self.online, "Fonction communautaire · Soon");
        let origin = origin(&self.url)?;
        let guest_path = path == "/scene-invitations/join" || path.starts_with("/scene-guests/");
        ensure!(
            !self.token.is_empty() || path == "/auth/redeem" || path == "/scene-invitations/join",
            "Utilise /lier pour te connecter"
        );
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let mut request = client.request(method.parse()?, format!("{origin}{path}"));
        if !self.token.is_empty() && path != "/auth/redeem" {
            request = request.bearer_auth(&self.token);
        }
        if !data.is_null() {
            request = request.json(&data);
        }
        let response = request
            .send()
            .context("Service inaccessible ; le carnet local reste disponible")?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            if guest_path {
                anyhow::bail!("Invitation ou session de scène invalide ou expirée.")
            }
            anyhow::bail!(EXPIRED)
        }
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

#[derive(Clone, Copy)]
enum Listing {
    Scenes,
    Places,
}

enum Job {
    Refresh,
    Mutation,
    Scene,
    SceneInfo(String),
    SceneCode(String),
    SceneCodeRevoked(String),
    SceneRoomEnter(String),
    SceneCreatedRoom(String),
    GuestEnter(String),
    GuestRefresh,
    GuestLeave,
    Place,
    Page(Listing, u32),
    Logout,
    Login(String),
    OAuthStart(String),
    OAuthPoll(String),
    OAuthLogin(String),
    OAuthRenew,
    Directory(u32, String),
    Detail(String),
    Ocr(OcrSubject),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OcrSubject {
    Target,
    Player,
}

impl OcrSubject {
    fn rect(self, config: &mut Config) -> &mut Option<[i32; 4]> {
        match self {
            Self::Target => &mut config.rect,
            Self::Player => &mut config.player_rect,
        }
    }
}

#[derive(Default)]
struct PlayerForm {
    name: String,
    server: String,
}
struct GuestForm {
    url: String,
    code: String,
    nickname: String,
}
struct GuestSession {
    origin: String,
    access: SceneGuestAccess,
}
#[derive(Clone)]
enum Editor {
    Character(Character),
    Private(PrivateEntry),
    Place(Place),
    Scene(Scene),
    Invite(String, String),
}

#[derive(Clone, Copy)]
struct OverlayWindow {
    #[cfg(windows)]
    hwnd: std::num::NonZeroIsize,
}

impl OverlayWindow {
    fn new(_cc: &eframe::CreationContext<'_>) -> Result<Self> {
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let RawWindowHandle::Win32(window) = _cc.window_handle()?.as_raw() else {
                anyhow::bail!("Fenêtre Windows de l’overlay introuvable");
            };
            Ok(Self { hwnd: window.hwnd })
        }
        #[cfg(not(windows))]
        Ok(Self {})
    }

    fn reveal(self, ctx: &egui::Context) {
        #[cfg(windows)]
        {
            use windows::Win32::{
                Foundation::HWND,
                UI::WindowsAndMessaging::{ShowWindowAsync, SW_SHOWNOACTIVATE},
            };
            // A hidden window may not paint, so restore it before asking egui to repaint.
            unsafe {
                let _ = ShowWindowAsync(HWND(self.hwnd.get() as _), SW_SHOWNOACTIVATE);
            }
        }
        #[cfg(not(windows))]
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.request_repaint();
    }

    fn is_minimized(self, _ctx: &egui::Context) -> bool {
        #[cfg(windows)]
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::IsIconic(self.hwnd()).as_bool()
        }
        #[cfg(not(windows))]
        _ctx.input(|input| input.viewport().minimized.unwrap_or(false))
    }

    #[cfg(windows)]
    fn hwnd(self) -> windows::Win32::Foundation::HWND {
        windows::Win32::Foundation::HWND(self.hwnd.get() as _)
    }

    #[cfg(windows)]
    fn outer_rect(self) -> Result<windows::Win32::Foundation::RECT> {
        use windows::Win32::{Foundation::RECT, UI::WindowsAndMessaging::GetWindowRect};
        let mut rect = RECT::default();
        unsafe { GetWindowRect(self.hwnd(), &mut rect)? };
        Ok(rect)
    }

    fn position(self, _ctx: &egui::Context) -> Option<WindowPosition> {
        #[cfg(windows)]
        {
            use windows::Win32::UI::WindowsAndMessaging::IsIconic;
            if unsafe { IsIconic(self.hwnd()).as_bool() } {
                return None;
            }
            self.outer_rect().ok().map(|rect| [rect.left, rect.top])
        }
        #[cfg(not(windows))]
        _ctx.input(|i| {
            i.viewport()
                .outer_rect
                .map(|rect| [rect.min.x.round() as i32, rect.min.y.round() as i32])
        })
    }

    fn restore_position(self, _ctx: &egui::Context, position: WindowPosition) -> Result<()> {
        #[cfg(windows)]
        {
            use windows::Win32::{
                Foundation::POINT,
                Graphics::Gdi::{
                    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
                },
            };
            let rect = self.outer_rect()?;
            let [x, y] = position;
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
            unsafe { GetMonitorInfoW(monitor, &mut info).ok()? };
            let area = info.rcWork;
            // Keep a saved window reachable if its monitor was removed or got smaller.
            self.move_to([
                x.min(area.right - (rect.right - rect.left).min(120))
                    .max(area.left),
                y.min(area.bottom - (rect.bottom - rect.top).min(48))
                    .max(area.top),
            ])?;
        }
        #[cfg(not(windows))]
        _ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            position[0] as f32,
            position[1] as f32,
        )));
        Ok(())
    }

    #[cfg(windows)]
    fn move_to(self, position: WindowPosition) -> Result<bool> {
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
        };
        let rect = self.outer_rect()?;
        if [rect.left, rect.top] == position {
            return Ok(false);
        }
        unsafe {
            SetWindowPos(
                self.hwnd(),
                None,
                position[0],
                position[1],
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            )?;
        }
        Ok(true)
    }

    #[cfg(windows)]
    fn drag_offset(self, press: egui::Pos2, scale: f32) -> Result<WindowPosition> {
        use windows::Win32::{Foundation::POINT, Graphics::Gdi::ClientToScreen};
        let rect = self.outer_rect()?;
        let mut point = POINT {
            x: (press.x * scale).round() as i32,
            y: (press.y * scale).round() as i32,
        };
        unsafe { ClientToScreen(self.hwnd(), &mut point).ok()? };
        Ok([point.x - rect.left, point.y - rect.top])
    }

    #[cfg(windows)]
    fn clip_to_client(self, scale: f32, applied: &mut Option<[i32; 5]>) -> Result<()> {
        use windows::Win32::{
            Foundation::{HWND, POINT, RECT},
            Graphics::Gdi::{ClientToScreen, CreateRoundRectRgn, DeleteObject, SetWindowRgn},
            UI::WindowsAndMessaging::{GetClientRect, GetWindowRect},
        };
        let hwnd = HWND(self.hwnd.get() as _);
        let mut outer = RECT::default();
        let mut client = RECT::default();
        let mut origin = POINT::default();
        unsafe {
            GetWindowRect(hwnd, &mut outer)?;
            GetClientRect(hwnd, &mut client)?;
            ClientToScreen(hwnd, &mut origin).ok()?;
        }
        if client.right <= 0 || client.bottom <= 0 {
            return Ok(());
        }
        // Win32 positions the region relative to the outer window, including resize borders.
        let left = origin.x - outer.left;
        let top = origin.y - outer.top;
        let diameter = (2. * f32::from(OVERLAY_RADIUS) * scale).round() as i32;
        let shape = [
            left,
            top,
            left + client.right,
            top + client.bottom,
            diameter,
        ];
        if *applied == Some(shape) {
            return Ok(());
        }
        unsafe {
            let region =
                CreateRoundRectRgn(shape[0], shape[1], shape[2], shape[3], diameter, diameter);
            ensure!(
                !region.is_invalid(),
                "Impossible de créer le contour de l’overlay"
            );
            if SetWindowRgn(hwnd, region, true) == 0 {
                let _ = DeleteObject(region);
                anyhow::bail!("Impossible d’appliquer le contour de l’overlay");
            }
        }
        *applied = Some(shape);
        Ok(())
    }

    #[cfg(windows)]
    fn apply_opacity(self, opacity: Option<u8>) -> Result<()> {
        use windows::Win32::{
            Foundation::{GetLastError, SetLastError, COLORREF, ERROR_SUCCESS, HWND},
            UI::WindowsAndMessaging::{
                GetLayeredWindowAttributes, GetWindowLongW, SetLayeredWindowAttributes,
                SetWindowLongW, GWL_EXSTYLE, LWA_ALPHA, WS_EX_LAYERED,
            },
        };
        let hwnd = HWND(self.hwnd.get() as _);
        let layered = WS_EX_LAYERED.0 as i32;
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let style_for_opacity = if opacity.is_some() {
                style | layered
            } else {
                style & !layered
            };
            if style != style_for_opacity {
                SetLastError(ERROR_SUCCESS);
                if SetWindowLongW(hwnd, GWL_EXSTYLE, style_for_opacity) == 0 {
                    GetLastError().ok()?;
                }
            }
            if let Some(alpha) = opacity {
                let mut current = 0;
                if GetLayeredWindowAttributes(hwnd, None, Some(&mut current), None).is_err()
                    || current != alpha
                {
                    SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA)?;
                }
            }
        }
        Ok(())
    }
}

pub struct App {
    alpha: bool,
    dir: PathBuf,
    config: Config,
    client: Client,
    book: Notebook,
    event_notes: EventNotes,
    dice: crate::dice_ui::DicePanel,
    scenes: Vec<Scene>,
    places: Vec<Place>,
    scene: Option<Scene>,
    scene_info: Option<SceneAccessInfo>,
    scene_code: Option<SceneInviteCode>,
    scene_create_room: bool,
    guest_form: Option<GuestForm>,
    guest_session: Option<GuestSession>,
    guest_error: Option<String>,
    room_transition: bool,
    scene_share_confirm: Option<(String, bool)>,
    scene_page: u32,
    place_page: u32,
    place: Option<Place>,
    scene_place: Option<Place>,
    target: Option<Character>,
    profile_list_only: bool,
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
    shared: bool,
    expires: i64,
    oauth_pending: Option<crate::oauth_client::Pending>,
    resume: Option<crate::oauth_client::Resume>,
    renew_after: Instant,
    directory: Vec<Character>,
    page: u32,
    rect_text: String,
    calibration: Option<(OcrSubject, crate::calibration::Calibration)>,
    ocr_setup: Option<OcrSubject>,
    editor: Option<Editor>,
    editor_error: Option<String>,
    player_error: Option<String>,
    ocr_name: Option<String>,
    player_form: Option<PlayerForm>,
    quit_confirmation: Option<String>,
    always_on_top: bool,
    compact: bool,
    mini_bar: Option<egui::Vec2>,
    pending_window_position: Option<WindowPosition>,
    save_window_position_at: Option<Instant>,
    #[cfg(windows)]
    drag_offset: Option<WindowPosition>,
    hidden: bool,
    initialize_window: bool,
    window: OverlayWindow,
    updates: updates::Checker,
    #[cfg(windows)]
    window_hook: crate::window_state::WindowHook,
    #[cfg(windows)]
    window_region: Option<[i32; 5]>,
    #[cfg(windows)]
    resume_opacity_at: Option<std::time::Instant>,
    hotkeys: crate::ocr::Hotkeys,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mode: LaunchMode) -> Result<Self> {
        let dirs = directories::ProjectDirs::from("fr", "NexusRP", "NexusRP")
            .context("Dossier utilisateur introuvable")?;
        Self::new_at(cc, mode, dirs.data_local_dir())
    }

    fn new_at(cc: &eframe::CreationContext<'_>, mode: LaunchMode, root: &Path) -> Result<Self> {
        let alpha = mode == LaunchMode::Alpha;
        let dir = profile_directory(root, mode);
        std::fs::create_dir_all(&dir)?;
        let settings = dir.join("settings.json");
        let mut config = if mode == LaunchMode::Community && settings.try_exists()? {
            serde_json::from_slice(&std::fs::read(&settings)?)
                .context("Réglages illisibles, profil conservé")?
        } else {
            load_config(&dir)
        };
        if mode != LaunchMode::Demo {
            config.characters.clear();
            config.user = Identity::default();
            if !config
                .local_characters
                .iter()
                .any(|character| character.id == config.active)
            {
                config.active = config
                    .local_characters
                    .first()
                    .map(|character| character.id.clone())
                    .unwrap_or_default();
            }
        }
        let store = if mode == LaunchMode::Demo {
            let s = Store::new(dir.join("demo.sqlite"))?;
            s.prepare_demo(!config.demo_without_examples)?;
            Some(s)
        } else {
            None
        };
        let client = Client {
            online: !alpha,
            url: config.url.clone(),
            token: String::new(),
            demo: store,
        };
        let book = Notebook::new(dir.join("private.sqlite"))?;
        let event_notes = EventNotes::load(&book)?;
        let dice = crate::dice_ui::DicePanel::new(&dir.join("private.sqlite"))?;
        let (tx, rx) = mpsc::channel();
        config.appearance.normalize();
        theme::apply(&cc.egui_ctx, config.appearance);
        let rect_text = config
            .rect
            .map(|r| r.map(|v| v.to_string()).join(", "))
            .unwrap_or_default();
        let window = OverlayWindow::new(cc)?;
        #[cfg(windows)]
        let window_hook = crate::window_state::WindowHook::install(window.hwnd(), &cc.egui_ctx)
            .context("Impossible de suivre les changements de la fenêtre Windows")?;
        let pending_window_position = config.window_positions.main;
        let ocr_setup = (alpha
            && cfg!(windows)
            && !config.ocr_setup_complete
            && (config.rect.is_none() || config.player_rect.is_none()))
        .then_some(if config.player_rect.is_some() {
            OcrSubject::Target
        } else {
            OcrSubject::Player
        });
        #[cfg(not(test))]
        let hotkeys = {
            let ctx = cc.egui_ctx.clone();
            let minimized_ctx = cc.egui_ctx.clone();
            crate::ocr::Hotkeys::new(
                move || window.reveal(&ctx),
                move || window.is_minimized(&minimized_ctx),
            )
        };
        #[cfg(test)]
        let hotkeys = crate::ocr::Hotkeys::disabled();
        let mut this = Self {
            alpha,
            service_url: config.url.clone(),
            shared: !shared_origin().is_empty(),
            expires: 0,
            oauth_pending: None,
            resume: None,
            renew_after: Instant::now(),
            directory: vec![],
            page: 0,
            dir,
            config,
            client,
            book,
            event_notes,
            dice,
            scenes: vec![],
            places: vec![],
            scene: None,
            scene_info: None,
            scene_code: None,
            scene_create_room: false,
            guest_form: None,
            guest_session: None,
            guest_error: None,
            room_transition: false,
            scene_share_confirm: None,
            scene_page: 0,
            place_page: 0,
            place: None,
            scene_place: None,
            target: None,
            profile_list_only: false,
            note: PrivateEntry::default(),
            tab: 0,
            section: if alpha { 2 } else { 0 },
            query: String::new(),
            status: if alpha {
                "Alpha · profil local"
            } else {
                "Connecte-toi avec Discord dans les paramètres (ou utilise /lier)."
            }
            .into(),
            busy: false,
            dirty: false,
            tx,
            rx,
            settings: false,
            code: String::new(),
            rect_text,
            calibration: None,
            ocr_setup,
            editor: None,
            editor_error: None,
            player_error: None,
            ocr_name: None,
            player_form: None,
            quit_confirmation: None,
            always_on_top: true,
            compact: false,
            mini_bar: None,
            pending_window_position,
            save_window_position_at: None,
            #[cfg(windows)]
            drag_offset: None,
            hidden: false,
            initialize_window: true,
            window,
            updates: updates::Checker::default(),
            #[cfg(windows)]
            window_hook,
            #[cfg(windows)]
            window_region: None,
            #[cfg(windows)]
            resume_opacity_at: None,
            hotkeys,
        };
        if mode == LaunchMode::Community {
            let backup = this.dir.join("settings.pre-communities.json");
            if settings.exists() && !backup.exists() {
                let old: Value = serde_json::from_slice(&std::fs::read(&settings)?)?;
                if old.get("token").is_some() || old.get("characters").is_some() {
                    std::fs::copy(settings, backup)?;
                }
            }
            this.persist()?;
            match crate::oauth_client::load(&this.dir) {
                Ok(Some(saved)) => {
                    this.shared = saved.url == shared_origin();
                    this.service_url = saved.url.clone();
                    this.resume = Some(saved);
                }
                Ok(None) => {}
                Err(_) => this.status = "Connexion mémorisée indisponible ; reconnecte-toi.".into(),
            }
        }
        if mode == LaunchMode::Demo {
            this.refresh(&cc.egui_ctx);
        }
        if this.config.updates.check_on_startup {
            this.updates.start(&cc.egui_ctx);
        }
        Ok(this)
    }
    fn persist(&self) -> Result<()> {
        let mut settings = json!(self.config);
        if self.client.online && self.client.demo.is_none() && !self.is_local_active() {
            settings["active"] = Value::String(String::new());
        }
        let tmp = self.dir.join("settings.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&settings)?)?;
        std::fs::rename(tmp, self.dir.join("settings.json"))?;
        Ok(())
    }
    fn save_note(&mut self) -> bool {
        if !self.dirty {
            return true;
        }
        if self.note.observer.is_empty() {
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
        self.room_transition = matches!(job, Job::SceneRoomEnter(_) | Job::SceneCreatedRoom(_));
        self.status = "Opération en cours…".into();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let window = self.window;
        std::thread::spawn(move || {
            let result = f().map_err(|e| e.to_string());
            let is_ocr = matches!(job, Job::Ocr(_));
            if tx.send((job, result)).is_ok() {
                if is_ocr {
                    window.reveal(&ctx);
                } else {
                    ctx.request_repaint();
                }
            }
        });
    }
    fn refresh(&mut self, ctx: &egui::Context) {
        if !self.save_note() {
            return;
        }
        let c = self.client.clone();
        if !self.client.token.is_empty() {
            self.directory.clear();
            self.scene = None;
            if let Some(t) = &self.target {
                self.target = Some(refreshed_target(&[], t));
            }
        }
        self.work(ctx, Job::Refresh, move || c.snapshot())
    }
    fn explicit_logout(&mut self, ctx: &egui::Context) {
        // Detach secrets before resetting local state. Only the original host sees them.
        let old = self.client.clone();
        let resume = self.resume.take();
        self.client.token.clear();
        let cleared = self.disconnect(ctx);
        let revoke = move || {
            let result = if let Some(device) = resume {
                crate::oauth_client::post(&device.url, "logout", json!({"device":device.device}))
            } else {
                old.call("POST", "/auth/logout", Value::Null)
            };
            result.map_err(|_|anyhow::anyhow!("Déconnexion locale. Révocation serveur non confirmée. Demande à la modération d’utiliser /revoquer."))
        };
        if cleared {
            self.work(ctx, Job::Logout, revoke);
            self.status = "Déconnexion locale. Confirmation du serveur en attente…".into();
        } else {
            // Preserve a more urgent draft or local credential error.
            std::thread::spawn(move || {
                let _ = revoke();
            });
        }
    }

    fn disconnect(&mut self, ctx: &egui::Context) -> bool {
        self.reset_session(ctx, true)
    }
    fn reset_session(&mut self, ctx: &egui::Context, revoke_device: bool) -> bool {
        self.oauth_pending = None;
        let oauth = self.resume.is_some();
        let mut clear_failed = false;
        if revoke_device {
            if let Some(device) = self.resume.take() {
                std::thread::spawn(move || {
                    let _ = crate::oauth_client::post(
                        &device.url,
                        "logout",
                        json!({"device":device.device}),
                    );
                });
            }
            // Do not allow automatic reconnection after explicit logout.
            if self.client.online && self.client.demo.is_none() {
                clear_failed = crate::oauth_client::clear(&self.dir).is_err();
            }
        }
        let saved = self.save_note();
        self.event_notes.save_pending(&self.book);
        // Les anciens producteurs ne peuvent plus alimenter cette session.
        (self.tx, self.rx) = mpsc::channel();
        self.busy = false;
        self.room_transition = false;
        if self.hidden && revoke_device {
            self.hidden = false;
            self.window.reveal(ctx);
        }
        if !oauth && !self.client.token.is_empty() {
            let old = self.client.clone();
            std::thread::spawn(move || {
                let _ = old.call("POST", "/auth/logout", Value::Null);
            });
        }
        self.client.token.clear();
        self.expires = 0;
        self.config.characters.clear();
        self.config.user = Identity::default();
        self.config.guild.clear();
        self.config.community.clear();
        if !self.is_local_active() {
            self.config.active.clear();
        }
        self.directory.clear();
        self.query.clear();
        self.page = 0;
        self.scene = None;
        self.scene_page = 0;
        self.scene_info = None;
        self.scene_code = None;
        self.scene_share_confirm = None;
        self.place_page = 0;
        self.place = None;
        self.scene_place = None;
        self.scenes.clear();
        self.places.clear();
        self.ocr_name = None;
        self.player_form = None;
        if !matches!(self.editor, Some(Editor::Private(_))) {
            self.editor = None;
        }
        if saved {
            self.target = None;
            self.note = PrivateEntry::default();
        } else if let Some(t) = &self.target {
            self.target = Some(refreshed_target(&[], t));
        }
        self.code.clear();
        if saved {
            self.status = EXPIRED.into();
        }
        if let Err(e) = self.persist() {
            self.status = e.to_string();
        }
        if clear_failed {
            self.status = "Impossible de supprimer la reprise locale ; utilise /revoquer sur Discord avant de relancer.".into();
        }
        saved && !clear_failed
    }
    fn login(&mut self, ctx: &egui::Context, url: String) {
        if !self.save_before_quit() {
            return;
        }
        if matches!(self.editor, Some(Editor::Private(_))) {
            self.status = "Termine la fiche privée avant de changer de communauté.".into();
            return;
        }
        let code = self.code.trim().to_owned();
        let previous = self.client.clone();
        self.client.token.clear();
        if !self.disconnect(ctx) {
            return;
        }
        self.work(ctx, Job::Login(url.clone()), move || {
            if !previous.token.is_empty() {
                let _ = previous.call("POST", "/auth/logout", Value::Null);
            }
            let mut c = Client {
                online: true,
                url: origin(&url)?,
                token: String::new(),
                demo: None,
            };
            let session = c.call("POST", "/auth/redeem", json!({"code":code}))?;
            c.token = session["token"]
                .as_str()
                .context("Session manquante")?
                .into();
            let mut v = c.snapshot()?;
            ensure!(
                v["user"]["guild"] == session["guild"],
                "Communauté incohérente"
            );
            v["session"] = session;
            Ok(v)
        });
    }
    fn oauth_start(&mut self, ctx: &egui::Context, url: String) {
        if self.busy || !self.save_before_quit() {
            return;
        }
        if matches!(self.editor, Some(Editor::Private(_))) {
            self.status = "Termine la fiche privée avant de changer de communauté.".into();
            return;
        }
        if !self.disconnect(ctx) {
            return;
        }
        self.work(ctx, Job::OAuthStart(url.clone()), move || {
            crate::oauth_client::post(&url, "start", json!({}))
        });
    }
    fn oauth_snapshot(url: &str, session: Value) -> Result<Value> {
        let c = Client {
            online: true,
            url: origin(url)?,
            token: session["token"]
                .as_str()
                .context("Session manquante")?
                .into(),
            demo: None,
        };
        let mut v = c.snapshot()?;
        ensure!(
            v["user"]["guild"] == session["guild"] && v["user"]["id"] == session["user_id"],
            "Communauté ou identité incohérente"
        );
        v["session"] = session;
        Ok(v)
    }
    fn oauth_claim(&mut self, ctx: &egui::Context, guild: String) {
        let Some(p) = self.oauth_pending.take() else {
            return;
        };
        self.work(ctx, Job::OAuthLogin(p.url.clone()), move || {
            let session = crate::oauth_client::post(
                &p.url,
                "claim",
                json!({"ticket":p.ticket,"guild":guild}),
            )?;
            // If initial snapshot fails, explicitly revoke the otherwise orphaned grant.
            let device = session["device"].as_str().unwrap_or_default().to_owned();
            let result = Self::oauth_snapshot(&p.url, session);
            if result.is_err() && !device.is_empty() {
                let _ = crate::oauth_client::post(&p.url, "logout", json!({"device":device}));
            }
            result
        });
    }
    fn oauth_tick(&mut self, ctx: &egui::Context) {
        if self.alpha || self.client.demo.is_some() {
            return;
        }
        if let Some(p) = &mut self.oauth_pending {
            if p.expires <= crate::store::now() {
                self.oauth_pending = None;
                self.status = "Autorisation expirée ; reconnecte-toi.".into();
                return;
            }
            if p.guilds.is_empty() && p.next <= Instant::now() && !self.busy {
                let url = p.url.clone();
                let ticket = p.ticket.clone();
                p.next = Instant::now() + Duration::from_secs(2);
                self.work(ctx, Job::OAuthPoll(ticket.clone()), move || {
                    crate::oauth_client::post(&url, "poll", json!({"ticket":ticket}))
                });
            }
            ctx.request_repaint_after(Duration::from_secs(2));
            return;
        }
        let Some(resume) = self.resume.clone() else {
            return;
        };
        let now = crate::store::now();
        if self.expires > 0 && self.expires <= now {
            self.reset_session(ctx, false);
            self.status = "Session arrivée à échéance ; reconnexion automatique.".into();
        }
        let needs_resume = self.client.token.is_empty();
        if (needs_resume || self.expires - now <= 60)
            && self.renew_after <= Instant::now()
            && !self.busy
        {
            self.renew_after = Instant::now() + Duration::from_secs(30);
            let job = if needs_resume {
                Job::OAuthLogin(resume.url.clone())
            } else {
                Job::OAuthRenew
            };
            self.work(ctx, job, move || {
                let session = crate::oauth_client::post(
                    &resume.url,
                    "refresh",
                    json!({"device":resume.device}),
                )?;
                if needs_resume {
                    Self::oauth_snapshot(&resume.url, session)
                } else {
                    Ok(session)
                }
            });
        }
        let deadline = (self.expires - now - 60).clamp(1, 60) as u64;
        ctx.request_repaint_after(Duration::from_secs(deadline.min(30)));
    }
    fn search(&mut self, ctx: &egui::Context, page: u32) {
        let c = self.client.clone();
        let query = self.query.clone();
        self.work(ctx, Job::Directory(page, query.clone()), move || {
            let mut url = reqwest::Url::parse(&c.url)?;
            url.query_pairs_mut()
                .append_pair("q", &query)
                .append_pair("page", &page.to_string());
            let path = format!("/characters?{}", url.query().unwrap_or_default());
            c.call("GET", &path, Value::Null)
        });
    }
    fn open_public(&mut self, ctx: &egui::Context, character: Character) {
        if self.client.token.is_empty() || character.id.is_empty() {
            self.select(character);
            return;
        }
        if self.busy || !self.save_note() {
            return;
        }
        let id = character.id.clone();
        self.select(refreshed_target(&[], &character));
        let c = self.client.clone();
        self.work(ctx, Job::Detail(id.clone()), move || {
            c.call("GET", &format!("/characters/{id}"), Value::Null)
        });
    }
    fn mutate(&mut self, ctx: &egui::Context, method: &str, path: String, data: Value) {
        let c = self.client.clone();
        let method = method.to_owned();
        self.work(ctx, Job::Mutation, move || c.call(&method, &path, data));
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if self.resume.is_none() && self.expires > 0 {
            let left = self.expires - crate::store::now();
            if left <= 0 {
                self.disconnect(ctx);
                return;
            }
            ctx.request_repaint_after(Duration::from_secs(left.min(86400) as u64));
        }
        while let Ok((job, result)) = self.rx.try_recv() {
            self.busy = false;
            self.room_transition = false;
            if matches!(job, Job::Ocr(_)) {
                self.hidden = false;
                // Synchronize egui's visibility after the native wakeup, before resizing.
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            if matches!(job, Job::Ocr(OcrSubject::Target)) {
                self.expand_window(ctx);
            }
            let editing_mutation =
                matches!(job, Job::Mutation | Job::SceneCreatedRoom(_)) && self.editor.is_some();
            let guest_enter = matches!(job, Job::GuestEnter(_));
            let guest_operation = matches!(
                job,
                Job::GuestRefresh | Job::GuestLeave | Job::SceneRoomEnter(_)
            );
            let result = result.and_then(|v| self.received(ctx, job, v).map_err(|e| e.to_string()));
            if let Err(e) = result {
                if e == crate::oauth_client::REAUTH {
                    self.disconnect(ctx);
                } else if e == EXPIRED {
                    if self.resume.is_some() {
                        self.reset_session(ctx, false);
                        self.renew_after = Instant::now();
                    } else {
                        self.disconnect(ctx);
                    }
                }
                if editing_mutation && self.editor.is_some() {
                    self.editor_error = Some(e.clone());
                }
                if guest_enter && self.guest_form.is_some() {
                    self.guest_error = Some(e.clone());
                }
                if guest_operation && e.contains("session de scène invalide") {
                    self.guest_session = None;
                }
                self.status = e;
            }
        }
        self.oauth_tick(ctx);
    }
    fn received(&mut self, ctx: &egui::Context, job: Job, v: Value) -> Result<()> {
        match job {
            Job::Directory(page, query) => {
                if query != self.query {
                    self.status.clear();
                    return Ok(());
                }
                self.directory = serde_json::from_value(v)?;
                self.page = page;
                self.status = "Annuaire actualisé".into();
            }
            Job::Detail(id) => {
                let c: Character = serde_json::from_value(v)?;
                if self
                    .target
                    .as_ref()
                    .is_some_and(|t| t.name == c.name && t.server == c.server)
                    && c.id == id
                {
                    self.target = Some(c);
                    self.profile_list_only = false;
                    self.status = "Fiche actualisée".into();
                }
            }
            Job::Refresh => {
                if self.client.demo.is_none() {
                    ensure!(
                        v["user"]["guild"] == self.config.guild,
                        "Communauté incohérente"
                    );
                    self.scene = None;
                    self.directory.clear();
                }
                self.config.user = serde_json::from_value(v["user"].clone())?;
                self.config.characters = serde_json::from_value(v["characters"].clone())?;
                self.scene_page = 0;
                self.place_page = 0;
                self.scene_place = None;
                self.place = None;
                self.scene = None;
                self.scenes = serde_json::from_value(v["scenes"].clone())?;
                self.places = serde_json::from_value(v["places"].clone())?;
                if self.active_character().is_none() {
                    if !self.save_note() {
                        return Ok(());
                    }
                    let active = self
                        .played_characters()
                        .next()
                        .map(|c| c.id.clone())
                        .unwrap_or_default();
                    self.config.active = active;
                    self.load_note()?;
                }
                if let Some(target) = &self.target {
                    self.target = Some(refreshed_target(
                        if self.client.demo.is_some() {
                            &self.config.characters
                        } else {
                            &[]
                        },
                        target,
                    ));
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
                self.editor_error = None;
                self.refresh(ctx);
            }
            Job::Scene => {
                let (scene, place, info): (Scene, Option<Place>, Option<SceneAccessInfo>) =
                    serde_json::from_value(v)?;
                self.scene = Some(scene);
                self.scene_place = place;
                self.scene_info = info;
                self.scene_code = None;
                self.scene_share_confirm = None;
                self.status = "Scène actualisée.".into();
            }
            Job::SceneInfo(id) => {
                if self.scene.as_ref().is_some_and(|s| s.id == id) {
                    self.scene_info = Some(serde_json::from_value(v)?);
                    self.status = "Association de scène actualisée.".into();
                }
            }
            Job::SceneCode(id) => {
                if self.scene.as_ref().is_some_and(|s| s.id == id) {
                    self.scene_code = Some(serde_json::from_value(v)?);
                    self.status = "Code de scène créé · valable 4 h.".into();
                    if let Some(info) = &mut self.scene_info {
                        info.guests.clear();
                    }
                }
            }
            Job::SceneCodeRevoked(id) => {
                if self.scene.as_ref().is_some_and(|s| s.id == id) {
                    self.scene_code = None;
                    self.status = "Accès invités révoqués.".into();
                    if let Some(info) = &mut self.scene_info {
                        info.guests.clear();
                    }
                }
            }
            Job::SceneRoomEnter(url) => {
                let access: RoomAccess = serde_json::from_value(v)?;
                self.dice.adopt_scene_room(access, url)?;
                self.tab = DICE_TAB;
                self.status = "Room de scène rejointe.".into();
            }
            Job::SceneCreatedRoom(url) => {
                let access: RoomAccess = serde_json::from_value(v["room"].clone())?;
                self.dice.adopt_scene_room(access, url)?;
                self.editor = None;
                self.editor_error = None;
                self.scene_create_room = false;
                self.refresh(ctx);
                self.status = "Scène et room créées.".into();
            }
            Job::GuestEnter(url) => {
                self.guest_session = Some(GuestSession {
                    origin: url,
                    access: serde_json::from_value(v)?,
                });
                self.guest_form = None;
                self.guest_error = None;
                self.tab = 1;
                self.status = "Scène rejointe en invité.".into();
            }
            Job::GuestRefresh => {
                if let Some(guest) = &mut self.guest_session {
                    guest.access.scene = serde_json::from_value::<SceneGuestView>(v)?;
                    self.status = "Scène invitée actualisée.".into();
                }
            }
            Job::GuestLeave => {
                self.guest_session = None;
                self.status = "Scène quittée.".into();
            }
            Job::Logout => self.status = "Déconnexion confirmée par le serveur.".into(),
            Job::Place => {
                self.place = Some(serde_json::from_value(v)?);
                self.status.clear();
            }
            Job::Page(list, page) => {
                if page > 0 && v.as_array().is_some_and(Vec::is_empty) {
                    self.status = "Fin de la liste.".into();
                    return Ok(());
                }
                match list {
                    Listing::Scenes => {
                        self.scenes = serde_json::from_value(v)?;
                        self.scene_page = page;
                        self.scene = None;
                        self.scene_place = None;
                    }
                    Listing::Places => {
                        self.places = serde_json::from_value(v)?;
                        self.place_page = page;
                        self.place = None;
                    }
                }
                self.status.clear();
            }
            Job::OAuthStart(url) => {
                let browser = crate::oauth_client::authorization_url(
                    v["url"].as_str().context("URL Discord absente")?,
                )?;
                let ticket = v["ticket"].as_str().context("Ticket absent")?.to_owned();
                let expires = v["expires"].as_i64().context("Expiration absente")?;
                ensure!(
                    ticket.len() == 64
                        && ticket.bytes().all(|b| b.is_ascii_alphanumeric())
                        && expires > crate::store::now()
                        && expires <= crate::store::now() + 310,
                    "Ticket invalide"
                );
                self.oauth_pending = Some(crate::oauth_client::Pending {
                    url,
                    browser: browser.clone(),
                    ticket,
                    expires,
                    next: Instant::now(),
                    guilds: vec![],
                });
                ctx.open_url(egui::OpenUrl::new_tab(browser));
                self.status = "Autorise Nexus dans ton navigateur, puis reviens ici.".into();
            }
            Job::OAuthPoll(ticket) => {
                let Some(p) = &mut self.oauth_pending else {
                    return Ok(());
                };
                if p.ticket != ticket {
                    return Ok(());
                }
                match v["status"].as_str() {
                    Some("pending") => self.status = "En attente de l’autorisation Discord…".into(),
                    Some("failed") => {
                        self.oauth_pending = None;
                        self.status =
                            "Connexion annulée ou communauté non autorisée ; réessaie.".into();
                    }
                    Some("ready") => {
                        p.guilds = serde_json::from_value(v["guilds"].clone())?;
                        ensure!(!p.guilds.is_empty(), "Aucune communauté autorisée");
                        if p.guilds.len() == 1 {
                            let guild = p.guilds[0].id.clone();
                            self.oauth_claim(ctx, guild);
                        } else {
                            self.settings = true;
                            self.status = "Sélectionne ta communauté.".into();
                        }
                    }
                    _ => anyhow::bail!("Réponse OAuth invalide"),
                }
            }
            Job::OAuthLogin(url) => {
                let resume = crate::oauth_client::Resume::new(
                    &url,
                    v["session"]["device"].as_str().context("Reprise absente")?,
                )?;
                let expected = v["session"]["token"]
                    .as_str()
                    .context("Session absente")?
                    .to_owned();
                self.received(ctx, Job::Login(url), v)?;
                ensure!(self.client.token == expected, "Session non installée");
                self.resume = Some(resume.clone());
                self.renew_after = Instant::now();
                match crate::oauth_client::save(&self.dir, &resume) {
                    Ok(true) => {}
                    Ok(false) => self
                        .status
                        .push_str(" · Connexion conservée pendant ce lancement."),
                    Err(_) => self
                        .status
                        .push_str(" · Impossible de mémoriser la connexion sur ce PC."),
                }
            }
            Job::OAuthRenew => {
                ensure!(
                    v["guild"].as_str() == Some(self.config.guild.as_str())
                        && v["user_id"].as_str() == Some(self.config.user.id.as_str())
                        && v["device"].as_str() == self.resume.as_ref().map(|r| r.device.as_str()),
                    "Renouvellement d’identité incohérent"
                );
                let expires = v["expires"].as_i64().context("Expiration absente")?;
                ensure!(
                    expires > crate::store::now() && expires <= crate::store::now() + 900,
                    "Session invalide"
                );
                self.client.token = v["token"].as_str().context("Session absente")?.into();
                self.expires = expires;
                self.status = "Session Discord renouvelée.".into();
            }
            Job::Login(url) => {
                if !self.save_note() {
                    return Ok(());
                }
                let guild = v["user"]["guild"].as_str().context("Guilde absente")?;
                let name = v["user"]["community"].as_str().context("Nom absent")?;
                let expires = v["session"]["expires"]
                    .as_i64()
                    .context("Expiration absente")?;
                ensure!(
                    expires > crate::store::now() && !guild.is_empty(),
                    "Session invalide"
                );
                self.reset_session(ctx, false);
                self.client.url = origin(&url)?;
                self.client.token = v["session"]["token"]
                    .as_str()
                    .context("Session absente")?
                    .into();
                self.expires = expires;
                ctx.request_repaint_after(Duration::from_secs(
                    (expires - crate::store::now()).clamp(0, 86400) as u64,
                ));
                self.config.url = self.client.url.clone();
                self.config.guild = guild.into();
                self.config.community = name.into();
                self.settings = false;
                if let Err(e) = self.received(ctx, Job::Refresh, v) {
                    self.disconnect(ctx);
                    return Err(e);
                }
            }
            Job::Ocr(subject) => {
                let name = v
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .context("Aucun texte reconnu ; vérifie la zone OCR")?;
                match subject {
                    OcrSubject::Target => {
                        self.ocr_name = Some(name.into());
                        self.status = "Confirme le nom reconnu avant d’ouvrir la fiche.".into();
                    }
                    OcrSubject::Player => {
                        if let Some(form) = &mut self.player_form {
                            form.name = name.into();
                        }
                        self.status = "Vérifie le nom et le serveur avant de confirmer.".into();
                    }
                }
            }
        }
        Ok(())
    }
    fn observer(&self) -> String {
        if self.is_local_active() {
            return self.config.active.clone();
        }
        if self.client.demo.is_some() {
            return format!("demo|{}|{}", self.config.user.id, self.config.active);
        }
        json!([
            self.client.url,
            self.config.guild,
            self.config.user.id,
            self.config.active
        ])
        .to_string()
    }
    fn load_note(&mut self) -> Result<()> {
        self.note = self.read_note()?;
        self.dirty = false;
        Ok(())
    }
    fn read_note(&self) -> Result<PrivateEntry> {
        match &self.target {
            Some(c) => self.book.get(&self.observer(), &c.server, &c.name),
            None => Ok(PrivateEntry::default()),
        }
    }
    fn select(&mut self, c: Character) {
        if self.save_note() {
            self.target = Some(c);
            if let Err(e) = self.load_note() {
                self.status = e.to_string();
            }
        }
    }
    fn played_characters(&self) -> impl Iterator<Item = &Character> {
        self.config
            .characters
            .iter()
            .filter(|c| c.owner == self.config.user.id)
            .chain(&self.config.local_characters)
    }
    fn active_character(&self) -> Option<&Character> {
        self.played_characters()
            .find(|c| c.id == self.config.active)
    }
    fn is_local_active(&self) -> bool {
        self.config
            .local_characters
            .iter()
            .any(|c| c.id == self.config.active)
    }
    fn activate(&mut self, id: String) -> Result<bool> {
        if id == self.config.active {
            return Ok(true);
        }
        if self.editor.is_some() {
            self.status = "Termine ou abandonne l’édition avant de changer de personnage.".into();
            return Ok(false);
        }
        if !self.save_note() {
            return Ok(false);
        }
        let previous = std::mem::replace(&mut self.config.active, id);
        let result = self.read_note().and_then(|note| {
            self.persist()?;
            Ok(note)
        });
        match result {
            Ok(note) => {
                self.note = note;
                Ok(true)
            }
            Err(error) => {
                self.config.active = previous;
                Err(error)
            }
        }
    }
    fn add_or_activate_player(&mut self, form: &PlayerForm) -> Result<bool> {
        let name = form.name.trim();
        let server = form.server.trim();
        ensure!(
            !name.is_empty()
                && name.chars().count() <= 80
                && !server.is_empty()
                && server.chars().count() <= 80,
            "Nom et serveur requis, 80 caractères maximum"
        );
        let existing = self
            .played_characters()
            .find(|c| key(&c.name) == key(name) && key(&c.server) == key(server))
            .map(|c| c.id.clone());
        if let Some(id) = existing {
            return self.activate(id);
        }
        let id = format!("local:{}", uuid::Uuid::new_v4());
        self.config.local_characters.push(Character {
            id: id.clone(),
            name: name.into(),
            server: server.into(),
            ..Default::default()
        });
        let result = self.activate(id);
        if !matches!(result, Ok(true)) {
            self.config.local_characters.pop();
        }
        result
    }
    fn begin_calibration(&mut self, ctx: &egui::Context, subject: OcrSubject) {
        if self.busy || !self.save_note() {
            return;
        }
        self.settings = false;
        self.prepare_viewport_resize(ctx);
        let saved = *subject.rect(&mut self.config);
        let setup = crate::calibration::Calibration::begin(
            ctx,
            saved,
            matches!(subject, OcrSubject::Player),
        );
        self.calibration = Some((subject, setup));
    }
    fn scan(&mut self, ctx: &egui::Context, subject: OcrSubject) {
        if self.calibration.is_some() || self.busy || !self.save_note() {
            return;
        }
        let Some(rect) = *subject.rect(&mut self.config) else {
            match subject {
                OcrSubject::Target => {
                    self.expand_window(ctx);
                    if self.alpha && self.hotkeys.available() {
                        self.ocr_setup = Some(OcrSubject::Target);
                    } else {
                        self.settings = true;
                    }
                    self.status = "Configure le rectangle du nom de cible.".into();
                }
                OcrSubject::Player => self.begin_calibration(ctx, subject),
            }
            return;
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        self.hidden = true;
        self.work(ctx, Job::Ocr(subject), move || {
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
            .active_character()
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

    fn community_connected(&self) -> bool {
        self.client.demo.is_some() || !self.client.token.is_empty()
    }

    fn connection_prompt(&mut self, ui: &mut egui::Ui, message: &str) {
        theme::card().show(ui, |ui| {
            ui.label(RichText::new(message).color(theme::MUTED));
            if ui
                .button(RichText::new("Se connecter avec Discord").color(theme::TEAL))
                .clicked()
            {
                self.settings = true;
            }
        });
    }

    fn profile_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let single = ui.available_width() < 740. || ui.available_height() < 360.;
        let detail = single && self.target.is_some() && !self.profile_list_only;
        ui.horizontal(|ui| {
            if detail {
                if ui.button("‹ Annuaire").clicked() {
                    self.profile_list_only = true;
                }
            } else {
                ui.heading("Personnages");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::new(RichText::new("Lire la cible").color(theme::GOLD)),
                    )
                    .on_hover_text("Reconnaître le nom de la cible · Ctrl+Alt+F")
                    .clicked()
                {
                    self.scan(ctx, OcrSubject::Target);
                }
            });
        });
        if !single {
            ui.label(
                RichText::new("Annuaire de la communauté et regards personnels.")
                    .size(12.)
                    .color(theme::MUTED),
            );
        }
        let height = ui.available_height().max(0.);
        let width = if single { ui.available_width() } else { 245. };
        if single {
            if detail {
                self.profile_detail(ui, ctx, height);
            } else {
                self.profile_list(ui, width, height);
            }
        } else {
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
    }

    fn profile_list(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        theme::card().inner_margin(12).show(ui, |ui| {
            ui.set_width(width - 26.);
            ui.set_min_height((height - 26.).max(0.));
            theme::caption(
                ui,
                if self.community_connected() {
                    "ANNUAIRE"
                } else {
                    "CARNET PERSONNEL"
                },
            );
            if !self.alpha
                && !self.community_connected()
                && (width >= 500. || self.target.is_some())
                && ui
                    .button(RichText::new("Se connecter avec Discord").color(theme::TEAL))
                    .clicked()
            {
                self.settings = true;
            }
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Rechercher un nom…")
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                self.page = 0;
                self.directory.clear();
            }
            let mut targets = self.config.characters.clone();
            if !self.client.token.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Rechercher").clicked() {
                        self.search(ui.ctx(), 0);
                    }
                    if self.page > 0 && ui.button("‹").clicked() {
                        self.search(ui.ctx(), self.page - 1);
                    }
                    ui.label(format!("{}", self.page + 1));
                    if self.directory.len() == 25 && ui.button("›").clicked() {
                        self.search(ui.ctx(), self.page + 1);
                    }
                });
                targets.extend(
                    self.directory
                        .iter()
                        .filter(|c| c.owner != self.config.user.id)
                        .cloned(),
                );
            }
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
                .max_height((ui.available_height() - 62.).max(20.))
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
                            self.open_public(ui.ctx(), c);
                        }
                    }
                    if count == 0 {
                        ui.label(
                            RichText::new(if !self.query.trim().is_empty() {
                                "Aucun personnage trouvé."
                            } else if self.community_connected() {
                                "Aucune fiche disponible."
                            } else {
                                "Aucune fiche privée. Crée une fiche pour ton carnet."
                            })
                            .color(theme::MUTED),
                        );
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                ui.menu_button("+ Fiche", |ui| {
                    if ui.button("Une fiche privée").clicked() {
                        self.create_private();
                        ui.close_menu();
                    }
                    let label = if self.alpha {
                        "Ma fiche communautaire · Soon"
                    } else {
                        "Ma fiche communautaire"
                    };
                    if ui
                        .add_enabled(self.community_connected(), egui::Button::new(label))
                        .clicked()
                    {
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
        let full_width = ui.available_width();
        theme::card().inner_margin(12).show(ui, |ui| {
            ui.set_width((full_width-26.).max(0.));
            ui.set_min_height((height-26.).max(0.));
            let Some(target)=self.target.clone() else {
                egui::ScrollArea::vertical().id_salt("empty-profile").max_height(ui.available_height()).show(ui,|ui|{
                    ui.heading("Retrouve un personnage");
                    if !self.alpha && !self.community_connected() {
                        self.connection_prompt(ui, "Connecte-toi pour accéder aux fiches de la communauté. Ton carnet reste local.");
                    }
                    ui.label(RichText::new("Sélectionne une fiche ou lis le nom de ta cible en jeu.").color(theme::MUTED));
                    if ui.button("Lire le nom de ma cible").clicked(){self.scan(ctx,OcrSubject::Target);}
                    ui.separator();
                    theme::caption(ui,"TON POINT DE VUE RESTE PRIVÉ");
                    ui.label("Chaque personnage actif possède son propre carnet.");
                    if ui.button("Créer une fiche personnelle").clicked(){self.create_private();}
                });
                return;
            };
            let narrow=ui.available_width()<450. || height<360.;
            ui.horizontal(|ui|{
                theme::avatar(ui,&target.name,theme::GOLD,if narrow{32.}else{46.});
                let name_width=(ui.available_width()-if narrow{86.}else{148.}).max(65.);
                ui.allocate_ui_with_layout(egui::vec2(name_width,if narrow{32.}else{46.}),egui::Layout::top_down(egui::Align::Min),|ui|{
                    ui.add(egui::Label::new(RichText::new(&target.name).size(if narrow{18.}else{24.}).strong()).truncate()).on_hover_text(&target.name);
                    if !narrow {ui.add(egui::Label::new(RichText::new(&target.server).size(12.).color(theme::MUTED)).truncate()).on_hover_text(&target.server);}
                });
                let label=if target.id.is_empty() {if narrow{"PRIVÉE"}else{"PERSONNELLE"}}else if narrow{"PUBLIQUE"}else{"COMMUNAUTAIRE"};
                theme::badge(ui,label,if target.id.is_empty(){theme::TEAL}else{theme::GOLD});
            });
            ui.horizontal_wrapped(|ui|{
                for (section,label) in [(0,if narrow{"RP"}else{"RP observable"}),(1,"Hors RP"),(2,if narrow{"Carnet privé"}else{"Mon carnet privé"})] {
                    let available=!self.alpha||section==2;
                    if ui.add_enabled(available,egui::Button::new(label).selected(self.section==section)).on_disabled_hover_text("Fonction communautaire indisponible en local").clicked(){self.section=section;}
                }
                if self.section==2{
                    if ui.add_enabled(self.dirty&&!self.config.active.is_empty(),egui::Button::new(RichText::new("Enregistrer mon carnet").color(theme::TEAL))).clicked(){self.save_note();}
                } else if target.owner==self.config.user.id&&!target.id.is_empty()&&self.community_connected()&&ui.button("Modifier ma fiche publique").clicked(){
                    self.editor=Some(Editor::Character(target.clone()));
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt(("detail", &target.server, &target.name)).max_height(ui.available_height().max(0.)).min_scrolled_height(0.).auto_shrink([false,false]).show(ui,|ui|{
                if self.section==2{
                    if !narrow {
                        theme::caption(ui,"MON PERSONNAGE SAIT OU CROIT SAVOIR…");
                        ui.label(RichText::new("Ces informations restent sur ce PC et ne sont jamais publiées.").size(12.).color(theme::MUTED));
                    }
                    ui.add_enabled_ui(!self.config.active.is_empty(),|ui|{
                        ui.label("Description personnelle");
                        self.dirty|=ui.add(egui::TextEdit::multiline(&mut self.note.description).hint_text("Son apparence, sa voix…").desired_rows(if narrow{2}else{3}).desired_width(f32::INFINITY)).changed();
                        ui.label("Notes de rencontre");
                        self.dirty|=ui.add(egui::TextEdit::multiline(&mut self.note.notes).hint_text("Ce que j’ai appris…").desired_rows(if narrow{3}else{5}).desired_width(f32::INFINITY)).changed();
                    });
                    if self.config.active.is_empty(){ui.label("Choisis ton personnage actif pour écrire dans son carnet.");}
                } else {
                    theme::caption(ui,if self.section==0{"CE QUI EST OBSERVABLE EN RP"}else{"INFORMATIONS HORS PERSONNAGE"});
                    let content=if self.section==0{&target.rp}else{&target.hrp};
                    if content.is_empty(){
                        ui.label(RichText::new("Aucune information publique pour le moment.").color(theme::MUTED));
                        if ui.link("Prendre mes propres notes").clicked(){self.section=2;}
                    }else{ui.label(content);}
                }
            });
        });
    }

    fn list_controls(&mut self, ui: &mut egui::Ui, list: Listing) {
        let (page, count, path) = match list {
            Listing::Scenes => (self.scene_page, self.scenes.len(), "scenes"),
            Listing::Places => (self.place_page, self.places.len(), "places"),
        };
        if self.client.demo.is_some() || (page == 0 && count < PAGE_SIZE) {
            return;
        }
        let mut target = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.busy && page > 0, egui::Button::new("Précédente"))
                .clicked()
            {
                target = Some(page - 1);
            }
            ui.label(format!("Page {}", page + 1));
            if ui
                .add_enabled(
                    !self.busy && count == PAGE_SIZE && page < 100000,
                    egui::Button::new("Suivante"),
                )
                .clicked()
            {
                target = Some(page + 1);
            }
        });
        if let Some(next) = target {
            let c = self.client.clone();
            self.work(ui.ctx(), Job::Page(list, next), move || {
                c.call("GET", &format!("/{path}?page={next}"), Value::Null)
            });
        }
    }
    fn enter_guest_form(&mut self) {
        if self.guest_form.is_none() {
            let url = if !self.client.url.is_empty() {
                self.client.url.clone()
            } else if !self.service_url.is_empty() {
                self.service_url.clone()
            } else {
                shared_origin()
            };
            self.guest_error = None;
            self.guest_form = Some(GuestForm {
                url,
                code: String::new(),
                nickname: self
                    .active_character()
                    .map(|c| c.name.clone())
                    .unwrap_or_default(),
            });
        }
    }

    fn guest_form_ui(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.guest_form.take() else {
            return;
        };
        let mut submit = false;
        let mut cancel = false;
        egui::Modal::new(egui::Id::new("scene-guest")).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 80.).clamp(280., 440.));
            ui.heading("Rejoindre une scène par code");
            ui.label(
                RichText::new(
                    "Accès invité à cette scène uniquement, aucun compte Discord nécessaire.",
                )
                .color(theme::MUTED),
            );
            ui.label("Adresse du service");
            ui.add(
                egui::TextEdit::singleline(&mut form.url)
                    .desired_width(f32::INFINITY)
                    .hint_text("https://nexus.example"),
            );
            ui.label("Code de scène ou invitation");
            if ui
                .add(
                    egui::TextEdit::singleline(&mut form.code)
                        .desired_width(f32::INFINITY)
                        .hint_text("SCN-…")
                        .char_limit(300),
                )
                .changed()
            {
                let parts = form.code.split_whitespace().collect::<Vec<_>>();
                if parts.len() == 2 && parts[1].to_ascii_uppercase().starts_with("SCN-") {
                    if let Ok(url) = origin(parts[0]) {
                        form.url = url;
                        form.code = parts[1].to_string();
                    }
                }
            }
            ui.label("Nom du personnage ou pseudo");
            ui.add(
                egui::TextEdit::singleline(&mut form.nickname)
                    .desired_width(f32::INFINITY)
                    .char_limit(80),
            );
            if let Some(error) = &self.guest_error {
                ui.colored_label(Color32::LIGHT_RED, error);
            }
            ui.horizontal(|ui| {
                submit = ui
                    .add_enabled(
                        !self.busy
                            && origin(&form.url).is_ok()
                            && !form.code.trim().is_empty()
                            && !form.nickname.trim().is_empty(),
                        egui::Button::new("Rejoindre"),
                    )
                    .clicked();
                cancel = ui
                    .add_enabled(!self.busy, egui::Button::new("Annuler"))
                    .clicked();
            });
        });
        if cancel {
            self.guest_error = None;
            return;
        }
        if submit {
            if let Ok(url) = origin(&form.url) {
                let c = Client {
                    online: true,
                    url: url.clone(),
                    token: String::new(),
                    demo: None,
                };
                let body = json!({"code":form.code.trim(),"nickname":form.nickname.trim()});
                self.guest_error = None;
                self.work(ctx, Job::GuestEnter(url), move || {
                    c.call("POST", "/scene-invitations/join", body)
                });
            }
        }
        self.guest_form = Some(form);
    }

    fn guest_scene_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(guest) = &self.guest_session else {
            return;
        };
        let view = guest.access.scene.clone();
        let id = guest.access.id.clone();
        let url = guest.origin.clone();
        let c = Client {
            online: true,
            url: url.clone(),
            token: guest.access.token.clone(),
            demo: None,
        };
        let path = format!("/scene-guests/{id}");
        ui.horizontal_wrapped(|ui| {
            ui.heading("Scène · invité");
            if ui
                .add_enabled(!self.busy, egui::Button::new("Actualiser"))
                .clicked()
            {
                let c = c.clone();
                let path = path.clone();
                self.work(ctx, Job::GuestRefresh, move || {
                    c.call("GET", &path, Value::Null)
                });
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new("Quitter la scène"))
                .on_hover_text("La room est indépendante ; tu peux la quitter dans Rollz.")
                .clicked()
            {
                let c = c.clone();
                let path = path.clone();
                self.work(ctx, Job::GuestLeave, move || {
                    c.call("DELETE", &path, Value::Null)
                });
            }
        });
        theme::card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.heading(&view.title);
            ui.label(&view.description);
            if let Some(room) = &view.room {
                ui.separator();
                ui.label(RichText::new(format!("Room · {}", room.name)).color(theme::TEAL));
                let already = self.dice.active_room_id() == Some(room.id.as_str());
                if already {
                    if ui.button("Ouvrir la room").clicked() {
                        self.dice.show_room();
                        self.tab = DICE_TAB;
                    }
                } else if ui
                    .add_enabled(
                        !self.busy && self.dice.room_available(),
                        egui::Button::new("Rejoindre la room"),
                    )
                    .on_disabled_hover_text("Quitte d’abord la room actuelle.")
                    .clicked()
                {
                    let c = c.clone();
                    let path = format!("{path}/room");
                    self.work(ctx, Job::SceneRoomEnter(url.clone()), move || {
                        c.call("POST", &path, Value::Null)
                    });
                }
            }
            theme::caption(ui, "PARTICIPANTS");
            ui.label(if view.participants.is_empty() {
                "Aucune présence déclarée".into()
            } else {
                view.participants.join(", ")
            });
            theme::caption(ui, "INVITÉS EXTÉRIEURS");
            ui.label(view.guests.join(", "));
            if let Some(place) = &view.place {
                ui.separator();
                theme::caption(ui, "LE LIEU DE LA SCÈNE");
                ui.strong(&place.name);
                ui.label(&place.description);
                ui.label(&place.menu);
            }
        });
    }

    fn scene_sharing_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, scene: &Scene) {
        let Some(info) = self.scene_info.clone() else {
            if self.client.demo.is_none() {
                ui.label(
                    RichText::new("Partage de scène indisponible sur ce service.")
                        .color(theme::MUTED),
                );
            }
            return;
        };
        let owner = scene.owner == self.config.user.id;
        let sid = scene.id.clone();
        let path = format!("/scenes/{sid}/room");
        let code_path = format!("/scenes/{sid}/invite-code");
        ui.separator();
        theme::caption(ui, "ROOM & INVITÉS EXTÉRIEURS");
        if let Some(room) = &info.room {
            ui.label(RichText::new(format!("Room associée · {}", room.name)).color(theme::TEAL));
            ui.horizontal_wrapped(|ui| {
                let already = self.dice.active_room_id() == Some(room.id.as_str());
                if already {
                    if ui.button("Ouvrir la room").clicked() {
                        self.dice.show_room();
                        self.tab = DICE_TAB;
                    }
                } else if ui
                    .add_enabled(
                        !self.busy && self.dice.room_available(),
                        egui::Button::new("Rejoindre la room"),
                    )
                    .on_disabled_hover_text("Quitte d’abord la room actuelle.")
                    .clicked()
                {
                    let name = self
                        .active_character()
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| self.config.user.name.clone());
                    let c = self.client.clone();
                    let url = c.url.clone();
                    let path = format!("{path}/join");
                    self.work(ctx, Job::SceneRoomEnter(url), move || {
                        c.call(
                            "POST",
                            &path,
                            json!({"nickname":name.chars().take(80).collect::<String>()}),
                        )
                    });
                }
                if owner
                    && ui
                        .add_enabled(!self.busy, egui::Button::new("Dissocier"))
                        .clicked()
                {
                    let c = self.client.clone();
                    let path = path.clone();
                    self.work(ctx, Job::SceneInfo(sid.clone()), move || {
                        c.call("DELETE", &path, Value::Null)
                    });
                }
            });
        } else if owner {
            if let Some((url, room_id, token)) = self
                .dice
                .room_host_link()
                .filter(|(url, _, _)| origin(&self.client.url).ok().as_ref() == Some(url))
            {
                let _ = url;
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Associer ma room"))
                    .clicked()
                {
                    let c = self.client.clone();
                    let path = path.clone();
                    self.work(ctx, Job::SceneInfo(sid.clone()), move || {
                        c.call("PUT", &path, json!({"room_id":room_id,"room_token":token}))
                    });
                }
            } else {
                ui.label(
                    RichText::new("Crée une room sur ce service pour pouvoir l’associer.")
                        .color(theme::MUTED),
                );
            }
        }
        if owner {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Générer un code de scène"))
                    .on_hover_text(
                        "Valable 4 h ; un nouveau code révoque le précédent et ses accès invités.",
                    )
                    .clicked()
                {
                    if info.guests.is_empty() && self.scene_code.is_none() {
                        let c = self.client.clone();
                        let path = code_path.clone();
                        self.work(ctx, Job::SceneCode(sid.clone()), move || {
                            c.call("POST", &path, Value::Null)
                        });
                    } else {
                        self.scene_share_confirm = Some((sid.clone(), true));
                    }
                }
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Révoquer les accès invités"))
                    .clicked()
                {
                    self.scene_share_confirm = Some((sid.clone(), false));
                }
            });
            if let Some((id, renew)) = self
                .scene_share_confirm
                .clone()
                .filter(|(id, _)| id == &sid)
            {
                ui.colored_label(theme::GOLD,"Cela invalidera le code existant et les accès de scène invités. La room restera indépendante.");
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("Confirmer"))
                        .clicked()
                    {
                        self.scene_share_confirm = None;
                        let c = self.client.clone();
                        let path = code_path.clone();
                        self.work(
                            ctx,
                            if renew {
                                Job::SceneCode(id.clone())
                            } else {
                                Job::SceneCodeRevoked(id.clone())
                            },
                            move || {
                                c.call(if renew { "POST" } else { "DELETE" }, &path, Value::Null)
                            },
                        );
                    }
                    if ui.button("Annuler").clicked() {
                        self.scene_share_confirm = None;
                    }
                });
            }
            if let Some(invite) = &self.scene_code {
                if invite.expires > crate::store::now() {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(&invite.code);
                        if ui.button("Copier le code").clicked() {
                            ctx.copy_text(invite.code.clone());
                        }
                        if ui.button("Copier l’invitation").clicked() {
                            ctx.copy_text(format!("{} {}", self.client.url, invite.code));
                        }
                    });
                    ui.label(
                        RichText::new("À partager avec les personnes invitées uniquement.")
                            .size(12.)
                            .color(theme::MUTED),
                    );
                }
            }
        }
        if !info.guests.is_empty() {
            ui.label(format!("Invités extérieurs : {}", info.guests.join(", ")));
        }
    }

    fn scenes_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.guest_session.is_some() {
            self.guest_scene_ui(ui, ctx);
            return;
        }
        if !self.community_connected() {
            ui.heading("Scènes RP");
            if self.alpha {
                ui.label(
                    RichText::new(
                        "Tu peux rejoindre une scène à partir d’un code, sans compte Discord.",
                    )
                    .color(theme::MUTED),
                );
            } else {
                self.connection_prompt(
                    ui,
                    "Connecte-toi pour consulter les scènes de la communauté.",
                );
            }
            if ui
                .button(RichText::new("Rejoindre par code").color(theme::TEAL))
                .clicked()
            {
                self.enter_guest_form();
            }
            return;
        }
        if self.scene.is_some() {
            if ui.button("‹ Retour aux scènes").clicked() {
                self.scene = None;
                self.scene_place = None;
                self.scene_info = None;
                self.scene_code = None;
                return;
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
                                !self.config.active.is_empty()
                                    && !self.is_local_active()
                                    && !self.busy,
                                egui::Button::new(
                                    RichText::new("Rejoindre / renouveler · 4 h")
                                        .color(theme::TEAL),
                                ),
                            )
                            .on_disabled_hover_text(
                                "Choisis un personnage communautaire pour rejoindre une scène.",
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
                        if s.owner == self.config.user.id
                            && ui.button("Inviter un membre").clicked()
                        {
                            self.editor = Some(Editor::Invite(s.id.clone(), String::new()));
                        }
                    });
                    self.scene_sharing_ui(ui, ctx, &s);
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
                                self.open_public(ctx, public);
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
                        .scene_place
                        .as_ref()
                        .filter(|p| Some(&p.id) == s.place_id.as_ref())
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
            return;
        }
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
                    self.scene_create_room = false;
                    self.editor = Some(Editor::Scene(Scene::default()));
                }
            });
        });
        if ui.button("Rejoindre par code").clicked() {
            self.enter_guest_form();
        }
        ui.add_space(8.);
        self.list_controls(ui, Listing::Scenes);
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
                        let detail: Scene = serde_json::from_value(c.call(
                            "GET",
                            &format!("/scenes/{}", scene.id),
                            Value::Null,
                        )?)?;
                        let place = if let Some(pid) = &detail.place_id {
                            Some(c.call("GET", &format!("/places/{pid}"), Value::Null)?)
                        } else {
                            None
                        };
                        let info = if c.demo.is_none() {
                            c.call("GET", &format!("/scenes/{}/room", scene.id), Value::Null)
                                .ok()
                        } else {
                            None
                        };
                        Ok(json!([detail, place, info]))
                    });
                }
            }
        }
    }

    fn places_ui(&mut self, ui: &mut egui::Ui) {
        if !self.community_connected() {
            ui.heading("Lieux & menus");
            self.connection_prompt(ui, "Connecte-toi pour accéder au catalogue des lieux.");
            return;
        }
        if let Some(detail) = self.place.clone() {
            if ui.button("‹ Retour aux lieux").clicked() {
                self.place = None;
                return;
            }
            theme::card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading(&detail.name);
                ui.label(&detail.description);
                ui.separator();
                theme::caption(ui, "MENU & INFORMATIONS RP");
                ui.label(&detail.menu);
                if detail.can_edit && ui.button("Modifier le lieu et sa carte").clicked() {
                    self.editor = Some(Editor::Place(detail));
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.heading("Lieux & menus");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.config.user.moderator && ui.button("+ Créer un lieu").clicked() {
                    self.editor = Some(Editor::Place(Place::default()));
                }
            });
        });
        ui.label(
            RichText::new("Les adresses et les cartes de la communauté.")
                .size(12.)
                .color(theme::MUTED),
        );
        self.list_controls(ui, Listing::Places);
        if self.places.is_empty() {
            theme::card().show(ui, |ui| {
                ui.label("L’annuaire des lieux est encore vide.");
            });
        }
        for p in self.places.clone() {
            let mut open = false;
            let row = theme::card().inner_margin(14).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    theme::avatar(ui, &p.name, theme::GOLD, 38.);
                    let width = (ui.available_width() - 110.).max(90.);
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, 38.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&p.name).size(16.).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&p.name);
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Lieu · menu RP")
                                        .size(12.)
                                        .color(theme::MUTED),
                                )
                                .truncate(),
                            );
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        open = ui
                            .add_enabled(!self.busy, egui::Button::new("Ouvrir"))
                            .clicked();
                    });
                });
            });
            if !self.busy && (row.response.interact(egui::Sense::click()).clicked() || open) {
                let c = self.client.clone();
                let id = p.id.clone();
                self.work(ui.ctx(), Job::Place, move || {
                    c.call("GET", &format!("/places/{id}"), Value::Null)
                });
            }
        }
    }

    fn editor_ui(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        let title = match &editor {
            Editor::Character(_) => "Fiche publique",
            Editor::Private(_) => "Créer une fiche privée",
            Editor::Place(_) => "Lieu & menu RP",
            Editor::Scene(_) => "Créer une scène",
            Editor::Invite(_, _) => "Inviter un membre",
        };
        egui::Modal::new(egui::Id::new("editor-dialog")).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 80.).clamp(280., 500.));
            ui.heading(title);
            if let Editor::Private(e) = &editor {
                let actor = if e.observer == self.observer() {
                    self.active_character()
                        .map(|c| c.name.as_str())
                        .unwrap_or("Personnage local")
                } else {
                    "Personnage d’origine"
                };
                ui.label(RichText::new(format!("Carnet privé · {actor}")).color(theme::TEAL));
            }
            if let Some(error) = &self.editor_error {
                ui.colored_label(Color32::LIGHT_RED, error);
            }
            ui.horizontal_wrapped(|ui| {
                save = ui
                    .add_enabled(!self.busy, egui::Button::new("Enregistrer"))
                    .clicked();
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Abandonner"))
                    .clicked()
                {
                    open = false;
                }
                if self.busy {
                    ui.spinner();
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((ctx.screen_rect().height() - 190.).max(100.))
                .show(ui, |ui| match &mut editor {
                    Editor::Character(c) => {
                        ui.label("Nom exact en jeu");
                        ui.add_enabled(
                            c.id.is_empty(),
                            egui::TextEdit::singleline(&mut c.name).desired_width(f32::INFINITY),
                        );
                        ui.label("Serveur SWTOR");
                        ui.add_enabled(
                            c.id.is_empty(),
                            egui::TextEdit::singleline(&mut c.server).desired_width(f32::INFINITY),
                        );
                        ui.label("RP observable");
                        ui.add(
                            egui::TextEdit::multiline(&mut c.rp)
                                .desired_rows(5)
                                .desired_width(f32::INFINITY),
                        );
                        ui.label("Hors RP");
                        ui.add(
                            egui::TextEdit::multiline(&mut c.hrp)
                                .desired_rows(5)
                                .desired_width(f32::INFINITY),
                        );
                    }
                    Editor::Private(e) => {
                        ui.label("Nom exact en jeu");
                        ui.add(
                            egui::TextEdit::singleline(&mut e.name).desired_width(f32::INFINITY),
                        );
                        ui.label("Serveur SWTOR");
                        ui.add(
                            egui::TextEdit::singleline(&mut e.server).desired_width(f32::INFINITY),
                        );
                        ui.label("Description personnelle");
                        ui.add(
                            egui::TextEdit::multiline(&mut e.description)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY),
                        );
                        ui.label("Notes");
                        ui.add(
                            egui::TextEdit::multiline(&mut e.notes)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY),
                        );
                    }
                    Editor::Place(p) => {
                        ui.label("Nom du lieu");
                        ui.add(
                            egui::TextEdit::singleline(&mut p.name).desired_width(f32::INFINITY),
                        );
                        ui.label("Description RP");
                        ui.add(
                            egui::TextEdit::multiline(&mut p.description)
                                .desired_rows(5)
                                .desired_width(f32::INFINITY),
                        );
                        ui.label("Menu et informations");
                        ui.add(
                            egui::TextEdit::multiline(&mut p.menu)
                                .desired_rows(5)
                                .desired_width(f32::INFINITY),
                        );
                    }
                    Editor::Scene(s) => {
                        ui.label("Titre de la scène");
                        ui.add(
                            egui::TextEdit::singleline(&mut s.title).desired_width(f32::INFINITY),
                        );
                        ui.checkbox(&mut s.private, "Privée · accès sur invitation");
                        if self.client.demo.is_none() {
                            ui.add_enabled_ui(self.dice.room_available(), |ui| {
                                ui.checkbox(&mut self.scene_create_room, "Créer une room associée");
                            });
                            if !self.dice.room_available() {
                                ui.label("Quitte ta room actuelle pour en créer une nouvelle.");
                            }
                        }
                        ui.label("Description");
                        ui.add(
                            egui::TextEdit::multiline(&mut s.description)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY),
                        );
                        self.list_controls(ui, Listing::Places);
                        egui::ComboBox::from_id_salt("scene-place")
                            .truncate()
                            .selected_text(
                                self.places
                                    .iter()
                                    .find(|p| Some(&p.id) == s.place_id.as_ref())
                                    .map(|p| p.name.as_str())
                                    .unwrap_or(if s.place_id.is_some() {
                                        "Lieu sélectionné sur une autre page"
                                    } else {
                                        "Aucun lieu"
                                    }),
                            )
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.place_id, None, "Aucun lieu");
                                for p in &self.places {
                                    ui.selectable_value(
                                        &mut s.place_id,
                                        Some(p.id.clone()),
                                        &p.name,
                                    );
                                }
                            });
                    }
                    Editor::Invite(_, uid) => {
                        ui.label(
                            "Identifiant Discord du membre (il doit avoir déjà utilisé le bot)",
                        );
                        ui.add(egui::TextEdit::singleline(uid).desired_width(f32::INFINITY));
                    }
                });
        });
        if !open {
            self.editor_error = None;
            return;
        }
        if save {
            self.editor_error = None;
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
                Editor::Scene(s) => {
                    if self.scene_create_room && self.client.demo.is_none() {
                        if !self.dice.room_available() {
                            self.editor_error = Some("Quitte d’abord la room actuelle.".into());
                        } else {
                            let nickname = self
                                .active_character()
                                .map(|c| c.name.clone())
                                .unwrap_or_else(|| self.config.user.name.clone())
                                .chars()
                                .take(80)
                                .collect::<String>();
                            let client = self.client.clone();
                            let url = client.url.clone();
                            self.work(ctx, Job::SceneCreatedRoom(url), move || {
                                client.call(
                                    "POST",
                                    "/scenes/with-room",
                                    json!({"scene":s,"nickname":nickname}),
                                )
                            });
                        }
                    } else {
                        self.mutate(ctx, "POST", "/scenes".into(), json!(s));
                    }
                }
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
                                if e.observer == self.observer() {
                                    self.select(Character {
                                        name: e.name,
                                        server: e.server,
                                        ..Default::default()
                                    });
                                    self.section = 2;
                                    self.status = "Fiche privée créée localement.".into();
                                } else {
                                    self.status =
                                        "Fiche enregistrée dans le carnet du personnage d’origine."
                                            .into();
                                }
                            }
                            Err(err) => {
                                self.editor_error = Some(err.to_string());
                                self.status = err.to_string();
                                self.editor = Some(Editor::Private(e));
                            }
                        }
                    } else {
                        self.editor_error = Some(self.status.clone());
                        self.editor = Some(Editor::Private(e));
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
            if self.alpha {
                ui.add_enabled(false, egui::Button::new("Connexion Discord · Soon"));
            } else if self.client.demo.is_none(){
                if !self.client.token.is_empty(){
                    ui.strong(format!("{} · {}",self.config.community,self.client.url));
                    if ui.button("Déconnexion").clicked(){self.explicit_logout(ctx);}
                }
                let shared=shared_origin();
                if ui.add_enabled(!shared.is_empty(),egui::RadioButton::new(self.shared,"Nexus partagé")).on_disabled_hover_text("Adresse du service partagé non configurée dans cette installation.").clicked(){self.shared=true;}
                ui.radio_value(&mut self.shared,false,"Serveur personnalisé");
                if self.shared && !shared.is_empty(){ui.label(&shared);}
                else{
                    self.shared=false;
                    ui.label("Adresse HTTPS (HTTP sur boucle locale uniquement)");
                    ui.text_edit_singleline(&mut self.service_url);
                }
                let url=if self.shared{shared}else{self.service_url.trim().to_owned()};
                if self.oauth_pending.is_some() {
                    let guilds=self.oauth_pending.as_ref().map(|p|p.guilds.clone()).unwrap_or_default();
                    if guilds.is_empty(){ui.label("Autorise Nexus dans ton navigateur.");if let Some(p)=&self.oauth_pending {if ui.button("Rouvrir Discord").clicked(){ctx.open_url(egui::OpenUrl::new_tab(p.browser.clone()));}}}
                    else{ui.strong("Choisis une communauté");for g in guilds {if ui.add_enabled(!self.busy,egui::Button::new(g.name)).clicked(){self.oauth_claim(ctx,g.id);}}}
                    if ui.button("Annuler la connexion").clicked(){self.oauth_pending=None;self.status="Connexion annulée.".into();}
                }else if self.client.token.is_empty() {
                    if ui.add_enabled(!self.busy && origin(&url).is_ok(),egui::Button::new("Se connecter avec Discord")).clicked(){self.oauth_start(ctx,url.clone());}
                    #[cfg(windows)]
                ui.small("La connexion OAuth se renouvelle automatiquement entre deux lancements.");
                #[cfg(not(windows))]
                ui.small("La connexion OAuth se renouvelle pendant ce lancement.");
                }
                ui.separator();
                ui.label("Code privé reçu avec /lier sur Discord (secours)");
                ui.add(egui::TextEdit::singleline(&mut self.code).password(true));
                if ui.add_enabled(!self.busy && !self.code.trim().is_empty() && origin(&url).is_ok(),egui::Button::new("Lier Discord")).clicked(){
                    self.login(ctx,url);
                }
            }
            ui.separator();
            ui.strong("Apparence de l’overlay");
            self.opacity_control(ui, ctx);
            ui.small("Diminue l’opacité pour voir le jeu derrière l’overlay.");
            ui.separator();
            self.updates_controls(ui, ctx);
            ui.separator();
            ui.strong("Zone OCR · nom de la cible");
            ui.label("Place un cadre directement sur le nom en jeu, puis ajuste-le à la souris.");
            let label=if self.config.rect.is_some(){"Déplacer / redimensionner la zone"}else{"Configurer la zone à la souris"};
            if ui.add_enabled(!self.busy,egui::Button::new(label)).clicked(){
                self.begin_calibration(ctx, OcrSubject::Target);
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
            ui.small("Carnet local non chiffré.");
            if !self.alpha && self.client.demo.is_none() {
                ui.small("OAuth : session renouvelable. /lier : code de secours, connexion temporaire de 24 h.");
            }
        });
        if !open {
            self.settings = false;
        }
    }

    fn capture_window_position(&mut self, ctx: &egui::Context) {
        if self.hidden || self.calibration.is_some() || self.pending_window_position.is_some() {
            return;
        }
        let Some(position) = self.window.position(ctx) else {
            return;
        };
        let slot = if self.mini_bar.is_some() {
            &mut self.config.window_positions.mini
        } else {
            &mut self.config.window_positions.main
        };
        if *slot != Some(position) {
            *slot = Some(position);
            self.save_window_position_at = Some(Instant::now() + Duration::from_millis(300));
        }
    }

    fn update_window_position(&mut self, ctx: &egui::Context) {
        if !self.hidden && self.calibration.is_none() {
            if let Some(position) = self.pending_window_position.take() {
                if let Err(error) = self.window.restore_position(ctx, position) {
                    self.status = format!("Position de la fenêtre indisponible : {error}");
                }
                ctx.request_repaint();
            } else {
                self.capture_window_position(ctx);
            }
        }
        if let Some(at) = self.save_window_position_at {
            match at.checked_duration_since(Instant::now()) {
                Some(remaining) => ctx.request_repaint_after(remaining),
                None => {
                    self.save_window_position_at = None;
                    if let Err(error) = self.persist() {
                        self.status = format!("Impossible de mémoriser la position : {error}");
                    }
                }
            }
        }
    }

    fn drag_area(&mut self, ui: &egui::Ui, area: egui::Rect) {
        let ctx = ui.ctx();
        if ui.rect_contains_pointer(area) {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
        let press = ui.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => Some(*pos),
                _ => None,
            })
        });
        let Some(press) = press.filter(|pos| {
            area.contains(*pos)
                && ctx
                    .layer_id_at(*pos)
                    .is_none_or(|layer| layer == ui.layer_id())
        }) else {
            return;
        };
        #[cfg(windows)]
        match self.window.drag_offset(press, ctx.pixels_per_point()) {
            Ok(offset) => {
                self.drag_offset = Some(offset);
                self.update_window_drag(ctx);
            }
            Err(error) => self.status = error.to_string(),
        }
        #[cfg(not(windows))]
        {
            let _ = press;
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }

    #[cfg(windows)]
    fn update_window_drag(&mut self, ctx: &egui::Context) {
        use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
        let Some([dx, dy]) = self.drag_offset else {
            return;
        };
        let (down, released) =
            ctx.input(|i| (i.pointer.primary_down(), i.pointer.primary_released()));
        if !down || self.hidden {
            self.drag_offset = None;
        }
        if self.hidden || (!down && !released) {
            return;
        }
        let mut cursor = POINT::default();
        let result = unsafe { GetCursorPos(&mut cursor) }
            .map_err(anyhow::Error::from)
            .and_then(|()| self.window.move_to([cursor.x - dx, cursor.y - dy]));
        match result {
            Ok(true) => ctx.request_repaint(),
            Ok(false) => {}
            Err(error) => {
                self.drag_offset = None;
                self.status = error.to_string();
            }
        }
    }

    fn collapse_window(&mut self, ctx: &egui::Context) {
        if !self.save_note() {
            return;
        }
        self.capture_window_position(ctx);
        let size = ctx.input(|i| {
            let viewport = i.viewport();
            let default = if self.compact {
                egui::vec2(720., 640.)
            } else {
                egui::vec2(1080., 760.)
            };
            viewport.inner_rect.map_or(default, |rect| rect.size())
        });
        self.mini_bar = Some(size);
        self.pending_window_position = self.config.window_positions.mini;
        self.prepare_viewport_resize(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(MINI_BAR_SIZE));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(MINI_BAR_SIZE));
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(false));
        ctx.request_repaint();
    }

    fn expand_window(&mut self, ctx: &egui::Context) {
        let Some(size) = self.mini_bar else {
            return;
        };
        self.capture_window_position(ctx);
        self.mini_bar = None;
        self.pending_window_position = self.config.window_positions.main;
        self.prepare_viewport_resize(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(MIN_WINDOW_SIZE));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        ctx.request_repaint();
    }

    fn open_notebook(&mut self, ctx: &egui::Context) {
        self.expand_window(ctx);
        self.tab = 0;
        self.section = 2;
        if self.target.is_none() {
            match self.book.entries(&self.observer()) {
                Ok(entries) => {
                    if let Some(entry) = entries.into_iter().next() {
                        let target = Character {
                            name: entry.name,
                            server: entry.server,
                            ..Default::default()
                        };
                        self.open_public(ctx, refreshed_target(&self.config.characters, &target));
                    }
                }
                Err(error) => self.status = error.to_string(),
            }
        }
    }

    fn paint_overlay(&self, ui: &egui::Ui) -> egui::Rect {
        let shell = ui.max_rect();
        ui.painter().rect_filled(
            shell,
            OVERLAY_RADIUS,
            self.config.appearance.overlay_background(),
        );
        ui.painter().rect_stroke(
            shell,
            OVERLAY_RADIUS,
            egui::Stroke::new(1_f32, theme::LINE),
            egui::StrokeKind::Inside,
        );
        shell
    }

    fn mini_bar_ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let shell = self.paint_overlay(ui);
                let mut bar = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("mini-bar")
                        .max_rect(shell.shrink2(egui::vec2(12., 5.)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                bar.spacing_mut().item_spacing.x = 8.;
                bar.spacing_mut().button_padding = egui::vec2(9., 6.);
                bar.add(
                    egui::Label::new(RichText::new("NEXUS").strong().color(theme::GOLD))
                        .selectable(false),
                )
                .on_hover_text("Glisser pour déplacer la mini-barre");
                let drag_right = bar
                    .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button("Ouvrir")
                            .on_hover_text("Rétablir la fenêtre principale")
                            .clicked()
                        {
                            self.expand_window(ctx);
                        }
                        if ui
                            .button("Dés")
                            .on_hover_text("Ouvrir le lanceur Rollz")
                            .clicked()
                        {
                            self.expand_window(ctx);
                            self.tab = DICE_TAB;
                        }
                        if ui
                            .button("Carnet")
                            .on_hover_text("Ouvrir le carnet privé")
                            .clicked()
                        {
                            self.open_notebook(ctx);
                        }
                        if ui
                            .add_enabled(
                                !self.busy,
                                egui::Button::new(
                                    RichText::new("Lire la cible").color(theme::GOLD),
                                ),
                            )
                            .on_hover_text("Lire le nom de la cible dans SWTOR")
                            .clicked()
                        {
                            self.scan(ctx, OcrSubject::Target);
                        }
                        let drag_right = ui.available_rect_before_wrap().right();
                        if let Some(notice) = self.dice.mini_notice(ctx) {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(notice).small().strong().color(theme::GOLD),
                                )
                                .selectable(false)
                                .truncate(),
                            )
                            .on_hover_text(notice);
                        } else if self.busy {
                            ui.spinner();
                        } else {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&self.status).small().color(theme::MUTED),
                                )
                                .selectable(false)
                                .truncate(),
                            )
                            .on_hover_text(&self.status);
                        }
                        drag_right
                    })
                    .inner;
                self.drag_area(
                    &bar,
                    egui::Rect::from_min_max(shell.min, egui::pos2(drag_right, shell.bottom())),
                );
                ui.advance_cursor_after_rect(shell);
            });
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
                ui.add(
                    egui::Label::new(RichText::new("NEXUS").size(23.).strong().color(theme::TEXT))
                        .selectable(false),
                );
                if !self.compact {
                    theme::caption(ui, "COMPAGNON RP");
                }
            });
            let drag_right = ui
                .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("×").size(23.)).frame(false))
                        .on_hover_text("Fermer Nexus")
                        .clicked()
                    {
                        self.quit_confirmation = Some(String::new());
                    }
                    if ui
                        .add(egui::Button::new("—").frame(false))
                        .on_hover_text("Réduire en mini-barre")
                        .clicked()
                    {
                        self.collapse_window(ctx);
                    }
                    if self.alpha {
                        theme::badge(ui, "ALPHA", theme::TEAL);
                    } else if self.client.demo.is_some() {
                        let mode = if self.config.demo_without_examples {
                            "LOCAL"
                        } else {
                            "DÉMO"
                        };
                        theme::badge(ui, mode, theme::TEAL);
                    } else if self.community_connected() {
                        ui.label(RichText::new("Connecté").color(theme::TEAL))
                            .on_hover_text(format!(
                                "{} · {}",
                                self.config.community, self.client.url
                            ));
                    } else {
                        ui.label(RichText::new("Discord non connecté").color(theme::GOLD));
                    }
                    ui.available_rect_before_wrap().right()
                })
                .inner;
            let title = brand.response.rect;
            self.drag_area(
                ui,
                egui::Rect::from_min_max(title.min, egui::pos2(drag_right, title.bottom())),
            );
        });
    }

    fn navigation(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            let previous = self.config.active.clone();
            let mut selected = previous.clone();
            let narrow = ui.available_width() < 800.;
            theme::caption(ui, "JE JOUE");
            egui::ComboBox::from_id_salt("active")
                .width(if self.compact || narrow { 145. } else { 210. })
                .truncate()
                .selected_text(
                    self.active_character()
                        .map(|c| c.name.as_str())
                        .unwrap_or("Choisir mon personnage"),
                )
                .show_ui(ui, |ui| {
                    for c in self.played_characters() {
                        ui.selectable_value(
                            &mut selected,
                            c.id.clone(),
                            format!("{} · {}", c.name, c.server),
                        );
                    }
                })
                .response
                .on_hover_text(
                    self.active_character()
                        .map(|c| format!("{} · {}", c.name, c.server))
                        .unwrap_or_default(),
                );
            if selected != previous {
                if let Err(e) = self.activate(selected) {
                    self.status = e.to_string();
                }
            }
            if ui
                .button(if narrow {
                    "Mon perso…"
                } else {
                    "Mon personnage…"
                })
                .clicked()
                && self.player_form.is_none()
            {
                self.player_form = Some(PlayerForm {
                    server: self
                        .active_character()
                        .map(|c| c.server.clone())
                        .unwrap_or_default(),
                    ..Default::default()
                });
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
                        self.prepare_viewport_resize(ctx);
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(if self.compact {
                            egui::vec2(720., 640.)
                        } else {
                            egui::vec2(1080., 760.)
                        }));
                    }
                    if self.hotkeys.available() && ui.button("Assistant OCR…").clicked() {
                        self.settings = false;
                        self.ocr_setup = Some(OcrSubject::Player);
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            !matches!(self.updates.state, updates::CheckState::Checking),
                            egui::Button::new("Vérifier les mises à jour…"),
                        )
                        .clicked()
                    {
                        self.updates.start(ctx);
                        self.settings = true;
                        ui.close_menu();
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
                let refresh_label = "Actualiser";
                if self.community_connected()
                    && ui
                        .add_enabled(!self.busy, egui::Button::new(refresh_label).frame(false))
                        .clicked()
                {
                    self.refresh(ctx);
                }
            });
        });
        ui.add_space(4.);
        let narrow_tabs = ui.available_width() < 700.;
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (0, "Personnages"),
                (1, "Scènes RP"),
                (2, "Lieux & menus"),
                (EVENT_NOTES_TAB, "Notes d’événement"),
                (DICE_TAB, "Dés · Rollz"),
            ] {
                let active = self.tab == tab;
                let available = !self.alpha || tab != 2;
                let label = if narrow_tabs && tab == EVENT_NOTES_TAB {
                    "Notes"
                } else {
                    label
                };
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
                if ui
                    .add_enabled(available, button)
                    .on_disabled_hover_text("Disponible en mode communautaire")
                    .clicked()
                {
                    self.tab = tab;
                }
            }
        });
    }

    fn shell_ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let shell = self.paint_overlay(ui);
                let inner = shell.shrink(18.);
                let mut header = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("overlay-header")
                        .max_rect(inner)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                if self.editor.is_some() || self.player_form.is_some() || self.guest_form.is_some()
                {
                    header.disable();
                }
                self.titlebar(&mut header, ctx);
                header.add_space(6.);
                self.navigation(&mut header, ctx);
                self.update_banner(&mut header);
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
                if self.room_transition && self.tab == DICE_TAB {
                    pane.disable();
                }
                if self.editor.is_some() || self.player_form.is_some() || self.guest_form.is_some()
                {
                    pane.disable();
                }
                match self.tab {
                    0 => self.profile_ui(&mut pane, ctx),
                    1 => {
                        egui::ScrollArea::vertical().show(&mut pane, |ui| self.scenes_ui(ui, ctx));
                    }
                    EVENT_NOTES_TAB => self.event_notes.show(&mut pane, &self.book),
                    DICE_TAB => {
                        let active = self.active_character();
                        let name = active.map(|c| c.name.clone()).unwrap_or_default();
                        let observer = active.map(|_| self.observer());
                        self.dice.show(&mut pane, observer, &name, &self.client.url);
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
                if show_shortcuts {
                    footer.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("Ctrl+Alt+F cible  /  Ctrl+Alt+O interface")
                                .size(10.)
                                .color(theme::MUTED),
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), 18.),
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
                    });
                } else {
                    footer
                        .add(
                            egui::Label::new(
                                RichText::new(&self.status).size(11.).color(theme::MUTED),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&self.status);
                }
                drop(footer);
                let corner = shell.right_bottom() - egui::vec2(7., 7.);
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

    fn updates_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.strong("Mises à jour de Nexus");
        ui.label(format!("Version installée : {}", updates::CURRENT_VERSION));
        if ui
            .checkbox(
                &mut self.config.updates.check_on_startup,
                "Vérifier au démarrage",
            )
            .changed()
        {
            if let Err(error) = self.persist() {
                self.status =
                    format!("Impossible d’enregistrer le réglage des mises à jour : {error}");
            }
        }
        if ui
            .add_enabled(
                !matches!(self.updates.state, updates::CheckState::Checking),
                egui::Button::new("Vérifier maintenant"),
            )
            .clicked()
        {
            self.updates.start(ctx);
        }
        match &self.updates.state {
            updates::CheckState::Idle => {
                ui.weak("Aucune vérification effectuée.");
            }
            updates::CheckState::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Recherche d’une nouvelle version…");
                });
            }
            updates::CheckState::Current => {
                ui.label("Aucune version plus récente disponible pour Windows.");
            }
            updates::CheckState::Available(update) => {
                ui.label(format!("Nexus {} est disponible.", update.version));
                ui.hyperlink_to("Voir la mise à jour et télécharger", &update.release_url);
                ui.small("Ferme Nexus puis lance le nouvel installateur. Tes carnets et réglages seront conservés.");
            }
            updates::CheckState::Failed(error) => {
                ui.label(error);
            }
        }
        ui.small("La vérification contacte GitHub. Aucun carnet ni réglage n’est envoyé.");
    }

    fn update_banner(&mut self, ui: &mut egui::Ui) {
        if self.updates.dismissed {
            return;
        }
        let updates::CheckState::Available(update) = &self.updates.state else {
            return;
        };
        egui::Frame::NONE
            .fill(theme::TEAL.gamma_multiply(0.10))
            .corner_radius(8)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("Nexus {} est disponible", update.version))
                            .color(theme::TEAL),
                    );
                    ui.hyperlink_to("Voir la mise à jour", &update.release_url);
                    if ui.button("Plus tard").clicked() {
                        self.updates.dismissed = true;
                    }
                });
            });
    }

    fn opacity_control(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut mode_changed = false;
        if cfg!(windows) {
            mode_changed = ui
                .checkbox(
                    &mut self.config.appearance.windows_compatibility,
                    "Transparence Windows",
                )
                .on_hover_text("Applique l’opacité à toute la fenêtre, texte compris.")
                .changed();
        }
        let label = if self.config.appearance.windows_opacity().is_some() {
            "Opacité de la fenêtre"
        } else {
            "Opacité du fond"
        };
        let response = ui.add(
            egui::Slider::new(&mut self.config.appearance.opacity_percent, 45..=100)
                .text(label)
                .suffix(" %"),
        );
        if mode_changed || response.changed() {
            theme::apply(ctx, self.config.appearance);
        }
        if mode_changed || response.drag_stopped() || (response.changed() && !response.dragged()) {
            if let Err(e) = self.persist() {
                self.status = format!("Impossible d’enregistrer l’apparence : {e}");
            }
        }
    }

    #[cfg(windows)]
    fn set_window_opacity(&mut self, ctx: &egui::Context, opacity: Option<u8>) {
        if let Err(error) = self.window.apply_opacity(opacity) {
            self.config.appearance.windows_compatibility = false;
            theme::apply(ctx, self.config.appearance);
            self.status = format!("Transparence Windows indisponible : {error}");
        }
    }

    fn prepare_viewport_resize(&mut self, _ctx: &egui::Context) {
        #[cfg(windows)]
        if self.config.appearance.windows_opacity().is_some() {
            // Let the OpenGL surface present at its new size before layering it again.
            let delay = Duration::from_millis(150);
            self.set_window_opacity(_ctx, None);
            self.resume_opacity_at = Some(std::time::Instant::now() + delay);
            _ctx.request_repaint();
            _ctx.request_repaint_after(delay);
        }
    }

    #[cfg(windows)]
    fn refresh_window_surface(&mut self, ctx: &egui::Context) -> bool {
        match self.window_hook.begin_frame() {
            crate::window_state::FrameAction::Suspended => return false,
            crate::window_state::FrameAction::Refresh => {
                self.window_region = None;
                self.prepare_viewport_resize(ctx);
            }
            crate::window_state::FrameAction::Stable => {}
        }
        if let Err(error) = self
            .window
            .clip_to_client(ctx.pixels_per_point(), &mut self.window_region)
        {
            self.status = error.to_string();
        }
        match self
            .resume_opacity_at
            .and_then(|when| when.checked_duration_since(Instant::now()))
        {
            Some(remaining) => ctx.request_repaint_after(remaining),
            None => {
                self.resume_opacity_at = None;
                self.set_window_opacity(ctx, self.config.appearance.windows_opacity());
            }
        }
        true
    }

    fn finish_ocr_setup(&mut self) {
        self.ocr_setup = None;
        self.config.ocr_setup_complete = true;
        self.status = if self.config.active.is_empty() {
            "Ajoute ton personnage dans Mon personnage…".into()
        } else {
            "Assistant OCR terminé.".into()
        };
        if let Err(error) = self.persist() {
            self.status = format!("Impossible d’enregistrer la fin de l’assistant : {error}");
        }
    }

    fn advance_ocr_setup(&mut self, subject: OcrSubject) {
        match subject {
            OcrSubject::Player => self.ocr_setup = Some(OcrSubject::Target),
            OcrSubject::Target => self.finish_ocr_setup(),
        }
    }

    fn ocr_setup_ui(&mut self, ctx: &egui::Context) {
        let Some(subject) = self.ocr_setup else {
            return;
        };
        let configured = subject.rect(&mut self.config).is_some();
        let (step, title, instruction) = match subject {
            OcrSubject::Player => (
                "Étape 1 sur 2",
                "Ton personnage",
                "Affiche ton propre nom dans l’interface de SWTOR.",
            ),
            OcrSubject::Target => (
                "Étape 2 sur 2",
                "Ta cible",
                "Sélectionne un personnage dans SWTOR pour afficher son nom.",
            ),
        };
        let dialog = egui::Modal::new(egui::Id::new("ocr-setup")).show(ctx, |ui| {
            ui.set_width(360.);
            ui.heading("Configurer la lecture OCR");
            ui.small(step);
            ui.strong(title);
            ui.label(instruction);
            ui.label(
                "Glisse le cadre autour du nom seul, ajuste ses bords, puis clique sur Valider.",
            );
            if configured {
                ui.weak("Une zone est déjà enregistrée.");
            }
            ui.horizontal_wrapped(|ui| {
                let place = ui
                    .button(if configured {
                        "Ajuster le cadre"
                    } else {
                        "Placer le cadre"
                    })
                    .clicked();
                let next = ui
                    .button(match (configured, subject) {
                        (false, _) => "Passer cette étape",
                        (true, OcrSubject::Player) => "Suivant",
                        (true, OcrSubject::Target) => "Terminer",
                    })
                    .clicked();
                let later = ui.button("Plus tard").clicked();
                (place, next, later)
            })
            .inner
        });
        let (place, next, later) = dialog.inner;
        if place {
            self.begin_calibration(ctx, subject);
        } else if next {
            self.advance_ocr_setup(subject);
        } else if later || dialog.should_close() {
            self.finish_ocr_setup();
        }
    }

    fn calibration_ui(&mut self, ctx: &egui::Context) {
        let Some((subject, mut setup)) = self.calibration.take() else {
            return;
        };
        let from_setup = self.ocr_setup == Some(subject);
        match setup.show(ctx, |ui, area| self.drag_area(ui, area)) {
            crate::calibration::Action::Continue => self.calibration = Some((subject, setup)),
            crate::calibration::Action::Cancel => {
                self.prepare_viewport_resize(ctx);
                setup.restore(ctx);
                self.pending_window_position = self.config.window_positions.main;
                self.settings = !from_setup && matches!(subject, OcrSubject::Target);
                self.status = "Réglage annulé. La zone précédente est conservée.".into();
            }
            crate::calibration::Action::Save(rect) => {
                let previous = subject.rect(&mut self.config).replace(rect.0);
                match self.persist() {
                    Ok(()) => {
                        self.prepare_viewport_resize(ctx);
                        setup.restore(ctx);
                        self.pending_window_position = self.config.window_positions.main;
                        match subject {
                            OcrSubject::Target => {
                                self.rect_text = rect.0.map(|v| v.to_string()).join(", ");
                                self.settings = !from_setup;
                                self.status =
                                    "Zone OCR enregistrée. Ctrl+Alt+F pour lire la cible.".into();
                            }
                            OcrSubject::Player => {
                                self.status =
                                    "Zone OCR enregistrée. Clique sur Lire mon nom en jeu.".into();
                            }
                        }
                        if from_setup {
                            self.advance_ocr_setup(subject);
                        }
                    }
                    Err(e) => {
                        *subject.rect(&mut self.config) = previous;
                        setup.error = format!("Impossible d’enregistrer : {e}");
                        self.calibration = Some((subject, setup));
                    }
                }
            }
        }
    }

    fn player_ui(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.player_form.take() else {
            return;
        };
        let mut open = true;
        let mut scan = false;
        let mut calibrate = false;
        let mut submit = false;
        egui::Modal::new(egui::Id::new("actor-dialog")).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 80.).clamp(280., 420.));
            ui.heading("Mon personnage");
            ui.add_enabled_ui(!self.busy, |ui| {
                ui.label("Nom exact en jeu");
                if ui
                    .add(egui::TextEdit::singleline(&mut form.name).desired_width(f32::INFINITY))
                    .changed()
                {
                    self.player_error = None;
                }
                ui.small(format!("{} / 80", form.name.chars().count()));
                ui.label("Serveur SWTOR");
                if ui
                    .add(egui::TextEdit::singleline(&mut form.server).desired_width(f32::INFINITY))
                    .changed()
                {
                    self.player_error = None;
                }
                if let Some(error) = &self.player_error {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
                let bad = form.name.chars().count() > 80 || form.server.chars().count() > 80;
                if bad {
                    ui.colored_label(
                        Color32::LIGHT_RED,
                        "Nom et serveur : 80 caractères maximum.",
                    );
                }
                if self.hotkeys.available() {
                    ui.horizontal_wrapped(|ui| {
                        scan = ui.button("Lire mon nom en jeu").clicked();
                        if self.config.player_rect.is_some() {
                            calibrate = ui.button("Régler la zone OCR").clicked();
                        }
                    });
                }
                ui.label(
                    RichText::new("Un nouveau personnage est enregistré sur ce PC.")
                        .size(12.)
                        .color(theme::MUTED),
                );
                ui.horizontal_wrapped(|ui| {
                    submit = ui
                        .add_enabled(
                            !bad && !form.name.trim().is_empty() && !form.server.trim().is_empty(),
                            egui::Button::new("Jouer ce personnage"),
                        )
                        .clicked();
                    if ui.button("Annuler").clicked() {
                        open = false;
                    }
                });
            });
        });
        if !open {
            self.player_error = None;
            return;
        }
        if submit {
            match self.add_or_activate_player(&form) {
                Ok(true) => {
                    self.player_error = None;
                    self.status = format!("Tu joues {} · {}", form.name.trim(), form.server.trim());
                    return;
                }
                Ok(false) => {}
                Err(error) => {
                    self.player_error = Some(error.to_string());
                    self.status = error.to_string();
                }
            }
        }
        self.player_form = Some(form);
        if scan {
            self.scan(ctx, OcrSubject::Player);
        } else if calibrate {
            self.begin_calibration(ctx, OcrSubject::Player);
        }
    }

    fn save_before_quit(&mut self) -> bool {
        if self.editor.is_some() {
            self.editor_error =
                Some("Termine ou abandonne l’édition avant de fermer Nexus.".into());
            return false;
        }
        if self.player_form.is_some() {
            self.player_error =
                Some("Termine ou annule la sélection avant de fermer Nexus.".into());
            return false;
        }
        if self.guest_form.is_some() {
            self.guest_error = Some("Termine ou annule l’invitation avant de fermer Nexus.".into());
            return false;
        }
        if !self.save_note() {
            return false;
        }
        if !self.event_notes.save_pending(&self.book) {
            if let Some(error) = &self.event_notes.error {
                self.status = format!("Note d’événement : {error}");
            }
            return false;
        }
        true
    }

    fn confirm_quit_ui(&mut self, ctx: &egui::Context) {
        let Some(error) = &self.quit_confirmation else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("confirm-quit")).show(ctx, |ui| {
            ui.heading("Quitter Nexus ?");
            ui.label("L’overlay et ses raccourcis seront fermés.");
            if !error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, error);
            }
            ui.horizontal(|ui| {
                let cancel = ui.button("Annuler").clicked();
                let quit = ui.button("Quitter Nexus").clicked();
                (cancel, quit)
            })
            .inner
        });
        let (cancel, quit) = modal.inner;
        if quit {
            if self.save_before_quit() {
                self.quit_confirmation = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.quit_confirmation = Some(self.status.clone());
            }
        } else if cancel || modal.should_close() {
            self.quit_confirmation = None;
        }
    }
}

#[cfg(all(test, windows))]
#[path = "window_render_tests.rs"]
mod render_tests;

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.updates.poll();
        if let Some(guest) = &self.guest_session {
            let left = guest.access.expires - crate::store::now();
            if left <= 0 {
                self.guest_session = None;
                self.status = "Invitation de scène expirée.".into();
            } else {
                ctx.request_repaint_after(Duration::from_secs(left.min(86400) as u64));
            }
        }
        if self.initialize_window {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                egui::WindowLevel::AlwaysOnTop,
            ));
            self.initialize_window = false;
        }
        self.poll(ctx);
        let observer = self.active_character().map(|_| self.observer());
        self.dice.synchronize(observer);
        self.dice.poll();
        self.dice.room_tick(ctx);
        for event in self.hotkeys.poll() {
            match event.action {
                1 if self.calibration.is_none()
                    && self.editor.is_none()
                    && self.player_form.is_none()
                    && self.quit_confirmation.is_none()
                    && self.ocr_setup.is_none() =>
                {
                    self.scan(ctx, OcrSubject::Target);
                }
                2 if self.calibration.is_none()
                    && self.quit_confirmation.is_none()
                    && self.ocr_setup.is_none() =>
                {
                    if self.hidden
                        || self.mini_bar.is_some()
                        || event.was_minimized
                        || self.window.is_minimized(ctx)
                    {
                        self.hidden = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        // The native wakeup displays the window before egui can paint it again.
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        self.expand_window(ctx);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    } else {
                        self.hidden = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    }
                }
                99 => {
                    self.status =
                        "Un raccourci global est déjà utilisé ; les boutons restent disponibles."
                            .into()
                }
                _ => {}
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.save_before_quit() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.event_notes.error.is_some() {
                self.expand_window(ctx);
                self.tab = EVENT_NOTES_TAB;
            }
        }
        // Keep OCR results, restore shortcuts and saving/closing operational while minimized.
        #[cfg(windows)]
        if !self.refresh_window_surface(ctx) {
            return;
        }
        #[cfg(windows)]
        self.update_window_drag(ctx);
        self.update_window_position(ctx);
        if self.calibration.is_some() {
            self.calibration_ui(ctx);
            return;
        }
        if self.mini_bar.is_some() {
            self.mini_bar_ui(ctx);
            return;
        }
        self.shell_ui(ctx);
        if self.mini_bar.is_some() {
            return;
        }
        self.editor_ui(ctx);
        self.settings_ui(ctx);
        self.player_ui(ctx);
        self.guest_form_ui(ctx);
        if let Some(mut name) = self.ocr_name.take() {
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("Confirmer le nom reconnu").collapsible(false).show(ctx,|ui|{ui.label("Corrige le nom si nécessaire. Aucun rapprochement approximatif automatique.");ui.text_edit_singleline(&mut name);ui.horizontal(|ui|{confirm=ui.button("Ouvrir sa fiche").clicked();cancel=ui.button("Annuler").clicked();});});
            if confirm {
                let server = self.active_character().map(|c| c.server.clone());
                if let Some(server) = server {
                    if !name.trim().is_empty() {
                        let c = self
                            .config
                            .characters
                            .iter()
                            .chain(&self.directory)
                            .find(|c| key(&c.name) == key(&name) && key(&c.server) == key(&server))
                            .cloned()
                            .unwrap_or(Character {
                                name: name.trim().into(),
                                server,
                                ..Default::default()
                            });
                        self.open_public(ctx, c);
                        self.tab = 0;
                    }
                } else {
                    self.status = "Choisis ton personnage actif.".into();
                }
            } else if !cancel {
                self.ocr_name = Some(name);
            }
        }
        self.confirm_quit_ui(ctx);
        if self.quit_confirmation.is_none() {
            self.ocr_setup_ui(ctx);
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_before_quit();
        let _ = self.persist();
    }
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0., 0., 0., 0.]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_reuses_only_an_existing_local_demo_profile() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let demo = root.join("demo");
        let local = root.join("local");
        std::fs::create_dir(&demo).unwrap();
        let settings = demo.join("settings.json");
        std::fs::write(&settings, serde_json::to_vec(&Config::default()).unwrap()).unwrap();
        assert_eq!(profile_directory(root, LaunchMode::Alpha), local);

        let cleaned = Config {
            demo_without_examples: true,
            ..Config::default()
        };
        std::fs::write(settings, serde_json::to_vec(&cleaned).unwrap()).unwrap();
        assert_eq!(profile_directory(root, LaunchMode::Alpha), demo);

        std::fs::create_dir(&local).unwrap();
        assert_eq!(profile_directory(root, LaunchMode::Alpha), local);
    }

    #[test]
    fn alpha_client_rejects_community_requests_before_using_the_url() {
        let client = Client {
            online: false,
            url: "invalid URL".into(),
            token: String::new(),
            demo: None,
        };
        let error = client.call("GET", "/characters", Value::Null).unwrap_err();
        assert!(error.to_string().contains("Soon"));
    }
}

#[cfg(all(test, not(windows)))]
#[path = "community_desktop_tests.rs"]
mod community_desktop_tests;

#[cfg(all(test, not(windows)))]
#[path = "ux_regression_tests.rs"]
mod ux_regression_tests;
