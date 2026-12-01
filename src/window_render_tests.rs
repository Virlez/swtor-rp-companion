//! Runs the actual overlay and OpenGL renderer against an isolated temporary profile.
//! The window stays off-screen and does not register global hotkeys or access GitHub.
use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, IsIconic, ShowWindowAsync, GWL_EXSTYLE, SW_MINIMIZE, SW_SHOWNOACTIVATE,
    WS_EX_LAYERED,
};
use winit::platform::windows::EventLoopBuilderExtWindows;

// Fit the 1024 × 768 desktop provided by the Windows CI runner.
const TEST_WINDOW_SIZE: egui::Vec2 = egui::vec2(900., 700.);

struct RenderCheck {
    app: App,
    outcome: Arc<Mutex<Option<std::result::Result<(), String>>>>,
    baseline: Option<Arc<egui::ColorImage>>,
    stage: usize,
    ready_at: Instant,
    started: Instant,
    screenshot_pending: bool,
    saw_minimized: Arc<AtomicBool>,
    recovery_observed: bool,
    _profile: tempfile::TempDir,
    hotkey_sender: Sender<crate::ocr::HotkeyEvent>,
}

impl RenderCheck {
    fn finish(&self, ctx: &egui::Context, result: std::result::Result<(), String>) {
        *self.outcome.lock().unwrap() = Some(result);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn check_image(&self, image: &egui::ColorImage, ctx: &egui::Context) -> Result<()> {
        let logical_size = match self.stage {
            2 => egui::vec2(720., 640.),
            4 => MINI_BAR_SIZE,
            _ => TEST_WINDOW_SIZE,
        };
        let expected = (logical_size * ctx.pixels_per_point()).round();
        ensure!(
            image.size == [expected.x as usize, expected.y as usize],
            "étape {} : dimensions {:?}, attendues {:?}",
            self.stage,
            image.size,
            expected
        );
        let visible = image
            .pixels
            .iter()
            .filter(|pixel| {
                u32::from(pixel.r()) + u32::from(pixel.g()) + u32::from(pixel.b()) > 450
            })
            .count();
        ensure!(visible > 100, "étape {} : image vide ou noire", self.stage);
        if matches!(self.stage, 1 | 3 | 5 | 6) {
            let baseline = self.baseline.as_ref().unwrap();
            let different = image
                .pixels
                .iter()
                .zip(&baseline.pixels)
                .filter(|(left, right)| {
                    left.r().abs_diff(right.r()) > 24
                        || left.g().abs_diff(right.g()) > 24
                        || left.b().abs_diff(right.b()) > 24
                })
                .count();
            ensure!(
                different * 100 < image.pixels.len() * 3,
                "étape {} : rendu altéré après restauration ({different} pixels)",
                self.stage
            );
        }
        if matches!(self.stage, 1 | 2 | 3 | 5 | 6) {
            ensure!(
                self.recovery_observed,
                "étape {} : transparence Windows non réinitialisée après le changement de fenêtre",
                self.stage
            );
        }
        Ok(())
    }

    fn advance(&mut self, ctx: &egui::Context, image: Arc<egui::ColorImage>) -> Result<()> {
        self.check_image(&image, ctx)?;
        match self.stage {
            0 => {
                self.baseline = Some(image);
                let window = self.app.window;
                let wake = ctx.clone();
                let observed = self.saw_minimized.clone();
                // Exercise real WM_SIZE messages with no rendered frame required in between.
                std::thread::spawn(move || {
                    unsafe {
                        let _ = ShowWindowAsync(window.hwnd(), SW_MINIMIZE);
                    }
                    std::thread::sleep(Duration::from_millis(180));
                    observed.store(
                        unsafe { IsIconic(window.hwnd()).as_bool() },
                        Ordering::Relaxed,
                    );
                    unsafe {
                        let _ = ShowWindowAsync(window.hwnd(), SW_SHOWNOACTIVATE);
                    }
                    wake.request_repaint();
                });
            }
            1 => {
                ensure!(
                    self.saw_minimized.load(Ordering::Relaxed),
                    "la fenêtre de test ne s’est pas réellement réduite"
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(720., 640.)));
            }
            2 => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(TEST_WINDOW_SIZE)),
            3 => self.app.collapse_window(ctx),
            4 => self.app.expand_window(ctx),
            5 => {
                let window = self.app.window;
                let wake = ctx.clone();
                let sender = self.hotkey_sender.clone();
                std::thread::spawn(move || {
                    unsafe {
                        let _ = ShowWindowAsync(window.hwnd(), SW_MINIMIZE);
                    }
                    std::thread::sleep(Duration::from_millis(180));
                    // Queue the original state before the native wakeup restores the HWND.
                    let was_minimized = unsafe { IsIconic(window.hwnd()).as_bool() };
                    let _ = sender.send(crate::ocr::HotkeyEvent {
                        action: 2,
                        was_minimized,
                    });
                    unsafe {
                        let _ = ShowWindowAsync(window.hwnd(), SW_SHOWNOACTIVATE);
                    }
                    wake.request_repaint();
                });
            }
            _ => {
                self.finish(ctx, Ok(()));
                return Ok(());
            }
        }
        self.stage += 1;
        self.recovery_observed = false;
        self.screenshot_pending = false;
        self.ready_at = Instant::now() + Duration::from_millis(450);
        Ok(())
    }
}

impl eframe::App for RenderCheck {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.update(ctx, frame);
        if self.stage > 0 && self.app.resume_opacity_at.is_some() {
            let style = unsafe { GetWindowLongW(self.app.window.hwnd(), GWL_EXSTYLE) };
            self.recovery_observed |= style & WS_EX_LAYERED.0 as i32 == 0;
        }
        if self.started.elapsed() > Duration::from_secs(12) {
            self.finish(ctx, Err(format!("Délai dépassé à l’étape {}", self.stage)));
            return;
        }
        let screenshot = ctx.input(|input| {
            input.events.iter().find_map(|event| {
                if let egui::Event::Screenshot { image, .. } = event {
                    Some(image.clone())
                } else {
                    None
                }
            })
        });
        if let Some(image) = screenshot {
            if let Err(error) = self.advance(ctx, image) {
                self.finish(ctx, Err(error.to_string()));
            }
        } else if Instant::now() >= self.ready_at
            && !self.screenshot_pending
            && !self.app.window.is_minimized(ctx)
        {
            self.screenshot_pending = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        ctx.request_repaint_after(Duration::from_millis(20));
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.app.on_exit(gl);
    }
}

#[test]
fn real_overlay_pixels_survive_minimize_restore_resize_and_mini_bar() {
    let profile = tempfile::tempdir().unwrap();
    std::fs::create_dir(profile.path().join("local")).unwrap();
    let mut config = Config {
        ocr_setup_complete: true,
        ..Default::default()
    };
    config.appearance.opacity_percent = 100;
    config.appearance.windows_compatibility = true;
    config.updates.check_on_startup = false;
    std::fs::write(
        profile.path().join("local/settings.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
    let outcome = Arc::new(Mutex::new(None));
    let result = outcome.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_transparent(true)
            .with_position([20000., 20000.])
            .with_inner_size(TEST_WINDOW_SIZE)
            .with_min_inner_size(MIN_WINDOW_SIZE),
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "Nexus · test de rendu",
        options,
        Box::new(move |cc| {
            let mut app = App::new_at(cc, LaunchMode::Alpha, profile.path())?;
            let (hotkeys, hotkey_sender) = crate::ocr::Hotkeys::test_channel();
            app.hotkeys = hotkeys;
            Ok(Box::new(RenderCheck {
                app,
                outcome,
                baseline: None,
                stage: 0,
                ready_at: Instant::now() + Duration::from_millis(450),
                started: Instant::now(),
                screenshot_pending: false,
                saw_minimized: Arc::new(AtomicBool::new(false)),
                recovery_observed: false,
                _profile: profile,
                hotkey_sender,
            }))
        }),
    )
    .unwrap();
    result
        .lock()
        .unwrap()
        .take()
        .expect("Le test de rendu s’est fermé avant son résultat")
        .unwrap();
}
