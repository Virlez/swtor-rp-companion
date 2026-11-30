//! Réglage visuel local : fenêtre transparente déplaçable et huit poignées natives.
use anyhow::{ensure, Context, Result};
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, ResizeDirection, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect(pub [i32; 4]);

impl PixelRect {
    pub fn width(self) -> i64 {
        self.0[2] as i64 - self.0[0] as i64
    }
    pub fn height(self) -> i64 {
        self.0[3] as i64 - self.0[1] as i64
    }
    pub fn validate(self) -> Result<()> {
        ensure!(
            (1..=2000).contains(&self.width()) && (1..=600).contains(&self.height()),
            "Le cadre doit mesurer au maximum 2000 × 600 pixels. Réduis-le avec ses poignées."
        );
        Ok(())
    }
    fn from_points(rect: Rect, scale: f32) -> Self {
        Self(
            [
                rect.min.x * scale,
                rect.min.y * scale,
                rect.max.x * scale,
                rect.max.y * scale,
            ]
            .map(|v| v.round() as i32),
        )
    }
    fn in_points(self, scale: f32) -> Rect {
        Rect::from_min_max(
            Pos2::new(self.0[0] as f32 / scale, self.0[1] as f32 / scale),
            Pos2::new(self.0[2] as f32 / scale, self.0[3] as f32 / scale),
        )
    }
    fn contains(self, other: Self) -> bool {
        self.0[0] <= other.0[0]
            && self.0[1] <= other.0[1]
            && self.0[2] >= other.0[2]
            && self.0[3] >= other.0[3]
    }
    fn fit_inside(self, desktop: Self) -> Self {
        let width = self.width().min(desktop.width()).max(1);
        let height = self.height().min(desktop.height()).max(1);
        let x = (self.0[0] as i64).clamp(desktop.0[0] as i64, desktop.0[2] as i64 - width);
        let y = (self.0[1] as i64).clamp(desktop.0[1] as i64, desktop.0[3] as i64 - height);
        Self([x as i32, y as i32, (x + width) as i32, (y + height) as i32])
    }
}

/// Corners first, then edges. The centre remains a move target, even on a narrow zone.
fn resize_direction(rect: Rect, p: Pos2) -> Option<ResizeDirection> {
    let x = 8.0_f32.min(rect.width() / 3.0);
    let y = 8.0_f32.min(rect.height() / 3.0);
    let left = p.x <= rect.left() + x;
    let right = p.x >= rect.right() - x;
    let top = p.y <= rect.top() + y;
    let bottom = p.y >= rect.bottom() - y;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, _, _, _) => Some(ResizeDirection::West),
        (_, true, _, _) => Some(ResizeDirection::East),
        (_, _, true, _) => Some(ResizeDirection::North),
        (_, _, _, true) => Some(ResizeDirection::South),
        _ => None,
    }
}

fn cursor(direction: Option<ResizeDirection>) -> CursorIcon {
    match direction {
        Some(ResizeDirection::North | ResizeDirection::South) => CursorIcon::ResizeVertical,
        Some(ResizeDirection::East | ResizeDirection::West) => CursorIcon::ResizeHorizontal,
        Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast) => CursorIcon::ResizeNwSe,
        Some(ResizeDirection::NorthEast | ResizeDirection::SouthWest) => CursorIcon::ResizeNeSw,
        None => CursorIcon::Grab,
    }
}

pub enum Action {
    Continue,
    Save(PixelRect),
    Cancel,
}

pub struct Calibration {
    title: String,
    viewport: egui::ViewportId,
    initial: PixelRect,
    default: PixelRect,
    pub current: PixelRect,
    scale: f32,
    root_position: Option<Pos2>,
    root_size: Vec2,
    placement: Option<PixelRect>,
    placement_attempts: u8,
    position_known: bool,
    player: bool,
    pub error: String,
}

impl Calibration {
    pub fn begin(ctx: &egui::Context, saved: Option<[i32; 4]>, player: bool) -> Self {
        let scale = ctx.pixels_per_point();
        let (root_position, root_size, centre) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.outer_rect.map(|r| r.min * scale),
                v.inner_rect
                    .map(|r| r.size() * scale)
                    .unwrap_or(Vec2::new(1080., 760.)),
                v.inner_rect
                    .map(|r| r.center() + Vec2::new(0., r.height() * 0.15))
                    .unwrap_or(Pos2::new(550., 470.)),
            )
        });
        let default = PixelRect::from_points(
            Rect::from_center_size(centre, Vec2::new(340. / scale, 48. / scale)),
            scale,
        );
        let default = desktop_bounds().map_or(default, |b| default.fit_inside(b));
        let initial = saved
            .map(PixelRect)
            .filter(|r| r.validate().is_ok())
            .filter(|r| desktop_bounds().is_none_or(|b| b.contains(*r)))
            .unwrap_or(default);
        let title = format!("Nexus — Zone OCR — {}", uuid::Uuid::new_v4());
        let viewport = egui::ViewportId::from_hash_of(&title);
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(360., 300.)));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(480., 350.)));
        ctx.request_repaint();
        Self {
            title,
            viewport,
            initial,
            default,
            current: initial,
            scale,
            root_position,
            root_size,
            placement: Some(initial),
            placement_attempts: 0,
            position_known: false,
            player,
            error: String::new(),
        }
    }

    pub fn restore(&self, ctx: &egui::Context) {
        let scale = ctx.pixels_per_point();
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(650., 520.)));
        if let Some(position) = self.root_position {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position / scale));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.root_size / scale));
        ctx.request_repaint();
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        drag_panel: impl FnOnce(&egui::Ui, Rect),
    ) -> Action {
        let mut save = false;
        let mut cancel =
            ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape));
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        egui::CentralPanel::default().show(ctx,|ui|{
            let title = ui.add(egui::Label::new(egui::RichText::new("Régler la zone OCR").heading()).selectable(false))
                .on_hover_text("Glisser le titre pour déplacer ce panneau");
            drag_panel(ui, Rect::from_min_max(title.rect.min, Pos2::new(ui.max_rect().right(), title.rect.bottom())));
            ui.label(if self.player { "Nom de ton personnage" } else { "Nom du personnage ciblé" });
            ui.separator();
            ui.label(if self.player { "1. Affiche ton propre nom dans l’interface de SWTOR." } else { "1. Affiche SWTOR avec une cible sélectionnée." });
            ui.label("2. Glisse le centre du cadre doré sur son nom.");
            ui.label("3. Tire un bord ou un coin pour ajuster la zone.");
            ui.weak("Encadre uniquement le nom, sans le titre ni la guilde.");
            ui.add_space(8.);
            ui.label(format!("Taille : {} × {} pixels",self.current.width(),self.current.height()));
            if !self.error.is_empty(){ui.colored_label(Color32::LIGHT_RED,&self.error);}
            ui.horizontal(|ui|{
                save=ui.add_enabled(self.position_known,egui::Button::new("Valider")).clicked();
                cancel|=ui.button("Annuler").clicked();
                if ui.button("Recentrer le cadre").clicked(){self.placement=Some(self.default);self.placement_attempts=0;}
            });
            ui.small("Entrée : valider · Échap : annuler. Tu peux déplacer cette fenêtre pour dégager le jeu.");
        });
        save |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
        let initial = self.initial.in_points(self.scale);
        ctx.show_viewport_immediate(
            self.viewport,
            egui::ViewportBuilder::default()
                .with_title(&self.title)
                .with_decorations(false)
                .with_transparent(true)
                .with_position(initial.min)
                .with_inner_size(initial.size())
                .with_min_inner_size([36. / self.scale, 18. / self.scale])
                .with_max_inner_size([2000. / self.scale, 600. / self.scale])
                .with_resizable(true)
                .with_window_level(egui::WindowLevel::AlwaysOnTop),
            |zone_ctx, class| {
                if class == egui::ViewportClass::Embedded {
                    self.error =
                        "Le réglage visuel nécessite l’application native et plusieurs fenêtres."
                            .into();
                    return;
                }
                if let Some(goal) = self.placement {
                    match place_window(zone_ctx, &self.title, goal) {
                        Ok(()) => {
                            self.placement_attempts += 1;
                            self.error.clear();
                            zone_ctx.request_repaint();
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
                match window_rect(zone_ctx, &self.title) {
                    Ok(rect) => {
                        self.current = rect;
                        self.position_known = true;
                        if self.placement.is_some_and(|goal| goal == rect)
                            || self.placement_attempts >= 3
                        {
                            self.placement = None;
                        }
                    }
                    Err(e) => {
                        self.position_known = false;
                        self.error = e.to_string();
                    }
                }
                cancel |= zone_ctx
                    .input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape));
                save |= zone_ctx.input(|i| i.key_pressed(egui::Key::Enter));
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(Color32::from_rgba_premultiplied(3, 5, 8, 12)))
                    .show(zone_ctx, |ui| {
                        let rect = ui.max_rect();
                        let response = ui.interact(
                            rect,
                            ui.id().with("move-ocr-zone"),
                            egui::Sense::click_and_drag(),
                        );
                        let direction = response.hover_pos().map(|p| resize_direction(rect, p));
                        if let Some(direction) = direction {
                            zone_ctx.set_cursor_icon(cursor(direction));
                        }
                        // Start on press: a thin corner can be left before a drag threshold is reached.
                        let press = zone_ctx.input(|i| {
                            if i.pointer.button_pressed(egui::PointerButton::Primary) {
                                i.pointer.interact_pos()
                            } else {
                                None
                            }
                        });
                        if let Some(point) = press.filter(|p| rect.contains(*p)) {
                            let direction = resize_direction(rect, point);
                            zone_ctx.send_viewport_cmd(match direction {
                                Some(d) => egui::ViewportCommand::BeginResize(d),
                                None => egui::ViewportCommand::StartDrag,
                            });
                        }
                        let gold = Color32::from_rgb(255, 206, 115);
                        ui.painter().rect_stroke(
                            rect.shrink(1.5),
                            0.,
                            egui::Stroke::new(2_f32, gold),
                            egui::StrokeKind::Inside,
                        );
                        let r = rect.shrink(4.);
                        for point in [
                            r.left_top(),
                            r.center_top(),
                            r.right_top(),
                            r.left_center(),
                            r.right_center(),
                            r.left_bottom(),
                            r.center_bottom(),
                            r.right_bottom(),
                        ] {
                            ui.painter().rect_filled(
                                Rect::from_center_size(point, Vec2::splat(6.)),
                                1.,
                                gold,
                            );
                        }
                    });
            },
        );
        if cancel {
            return Action::Cancel;
        }
        if save {
            if !self.position_known {
                self.error = "Attends que le cadre soit affiché avant de valider.".into();
            } else {
                match self.current.validate() {
                    Ok(()) => return Action::Save(self.current),
                    Err(e) => self.error = e.to_string(),
                }
            }
        }
        Action::Continue
    }
}

#[cfg(windows)]
fn handle(title: &str) -> Result<windows::Win32::Foundation::HWND> {
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::FindWindowW(
            None,
            windows::core::PCWSTR(title.as_ptr()),
        )
        .context("Cadre OCR en cours d’ouverture…")
    }
}

#[cfg(windows)]
fn window_rect(_ctx: &egui::Context, title: &str) -> Result<PixelRect> {
    use windows::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::GetClientRect,
    };
    let hwnd = handle(title)?;
    let mut rect = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        GetClientRect(hwnd, &mut rect)?;
        ClientToScreen(hwnd, &mut origin).ok()?;
    }
    Ok(PixelRect([
        origin.x,
        origin.y,
        origin.x + rect.right,
        origin.y + rect.bottom,
    ]))
}

#[cfg(windows)]
fn place_window(ctx: &egui::Context, title: &str, rect: PixelRect) -> Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE,
    };
    let hwnd = handle(title)?;
    // Windows may add invisible resize borders. Restore the CLIENT rectangle, not those borders.
    let current = window_rect(ctx, title)?;
    let mut outer = windows::Win32::Foundation::RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut outer)?;
    }
    let left = current.0[0] - outer.left;
    let top = current.0[1] - outer.top;
    let right = outer.right - current.0[2];
    let bottom = outer.bottom - current.0[3];
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            rect.0[0] - left,
            rect.0[1] - top,
            rect.width() as i32 + left + right,
            rect.height() as i32 + top + bottom,
            SWP_NOACTIVATE,
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn desktop_bounds() -> Option<PixelRect> {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        Some(PixelRect([
            x,
            y,
            x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        ]))
    }
}

#[cfg(not(windows))]
fn window_rect(ctx: &egui::Context, _title: &str) -> Result<PixelRect> {
    ctx.input(|i| i.viewport().inner_rect)
        .map(|r| PixelRect::from_points(r, ctx.pixels_per_point()))
        .context("Position du cadre indisponible sur cette plateforme")
}
#[cfg(not(windows))]
fn place_window(ctx: &egui::Context, _title: &str, rect: PixelRect) -> Result<()> {
    let rect = rect.in_points(ctx.pixels_per_point());
    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(rect.min));
    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(rect.size()));
    Ok(())
}
#[cfg(not(windows))]
fn desktop_bounds() -> Option<PixelRect> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dpi_conversion_keeps_negative_monitor_coordinates() {
        for scale in [1., 1.25, 1.5, 2.] {
            let rect = PixelRect([-1800, 240, -1480, 288]);
            assert_eq!(PixelRect::from_points(rect.in_points(scale), scale), rect);
        }
    }
    #[test]
    fn size_validation_rejects_overflow_and_empty_regions() {
        for r in [
            [0, 0, 0, 20],
            [0, 0, 20, 0],
            [0, 0, 2001, 20],
            [0, 0, 20, 601],
            [i32::MIN, 0, i32::MAX, 20],
        ] {
            assert!(PixelRect(r).validate().is_err());
        }
        assert!(PixelRect([-320, -20, 0, 28]).validate().is_ok());
    }
    #[test]
    fn all_eight_handles_are_reachable_and_centre_moves() {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(320., 48.));
        for (p, expected) in [
            (r.left_top(), ResizeDirection::NorthWest),
            (r.center_top(), ResizeDirection::North),
            (r.right_top(), ResizeDirection::NorthEast),
            (r.left_center(), ResizeDirection::West),
            (r.right_center(), ResizeDirection::East),
            (r.left_bottom(), ResizeDirection::SouthWest),
            (r.center_bottom(), ResizeDirection::South),
            (r.right_bottom(), ResizeDirection::SouthEast),
        ] {
            assert_eq!(resize_direction(r, p), Some(expected));
        }
        assert_eq!(resize_direction(r, r.center()), None);
    }
    #[test]
    fn smallest_zone_keeps_a_move_target() {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(36., 18.));
        assert_eq!(resize_direction(r, r.center()), None);
    }
    #[test]
    fn an_unplugged_monitor_does_not_keep_an_invisible_saved_zone() {
        let desktop = PixelRect([0, 0, 1920, 1080]);
        assert!(!desktop.contains(PixelRect([-1200, 200, -800, 250])));
        assert!(desktop.contains(PixelRect([100, 200, 500, 250])));
    }
    #[test]
    fn recenter_fits_the_frame_inside_the_visible_desktop() {
        let desktop = PixelRect([-1920, 0, 1920, 1080]);
        let frame = PixelRect([1800, 1070, 2140, 1118]).fit_inside(desktop);
        assert!(desktop.contains(frame));
        assert_eq!(frame.width(), 340);
        assert_eq!(frame.height(), 48);
    }
}
