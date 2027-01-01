use super::*;
use eframe::egui::{
    self,
    epaint::{ClippedShape, Shape},
};

fn fixture(mode: LaunchMode) -> (tempfile::TempDir, egui::Context, App) {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let path = profile_directory(dir.path(), mode);
    std::fs::create_dir_all(&path).unwrap();
    let mut cfg = Config::default();
    cfg.updates.check_on_startup = false;
    cfg.local_characters = vec![
        Character {
            id: "local:a".into(),
            name: "Personnage QA au nom particulierement long pour le test de la barre de menu"
                .into(),
            server: "S".into(),
            ..Default::default()
        },
        Character {
            id: "local:b".into(),
            name: "Agent QA".into(),
            server: "S".into(),
            ..Default::default()
        },
    ];
    cfg.active = "local:a".into();
    std::fs::write(
        path.join("settings.json"),
        serde_json::to_vec(&cfg).unwrap(),
    )
    .unwrap();
    let app = App::new_at(&cc, mode, dir.path()).unwrap();
    (dir, ctx, app)
}

fn frame(ctx: &egui::Context, app: &mut App, width: f32, height: f32) -> Vec<ClippedShape> {
    let mut result = vec![];
    for _ in 0..3 {
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                ..Default::default()
            },
            |ctx| app.shell_ui(ctx),
        );
        result = out.shapes;
    }
    result
}
fn text_rects(shapes: &[ClippedShape], needle: &str) -> Vec<(egui::Rect, egui::Rect)> {
    fn walk(s: &Shape, clip: egui::Rect, needle: &str, result: &mut Vec<(egui::Rect, egui::Rect)>) {
        match s {
            Shape::Text(t) if t.galley.text().contains(needle) => {
                result.push((t.visual_bounding_rect(), clip))
            }
            Shape::Vec(ss) => {
                for s in ss {
                    walk(s, clip, needle, result);
                }
            }
            _ => {}
        }
    }
    let mut r = vec![];
    for s in shapes {
        walk(&s.shape, s.clip_rect, needle, &mut r);
    }
    r
}
fn clearly_visible(shapes: &[ClippedShape], text: &str) -> bool {
    text_rects(shapes, text)
        .iter()
        .any(|(rect, clip)| clip.expand(1.).contains_rect(*rect))
}
#[test]
fn active_name_does_not_push_navigation_into_page() {
    let (_dir, ctx, mut app) = fixture(LaunchMode::Alpha);
    let shapes = frame(&ctx, &mut app, 650., 520.);
    let rects = text_rects(&shapes, "Dés");
    assert!(
        rects
            .iter()
            .any(|(r, c)| r.top() < 155. && c.contains_rect(*r)),
        "tabs displaced: {rects:?}"
    );
}
#[test]
fn private_editor_locks_actor_switch() {
    let (_dir, _ctx, mut app) = fixture(LaunchMode::Alpha);
    app.create_private();
    assert!(matches!(app.editor, Some(Editor::Private(_))));
    assert!(!app.activate("local:b".into()).unwrap());
    assert_eq!(app.config.active, "local:a");
}
#[test]
fn narrow_private_page_retains_note_inputs() {
    let (_dir, ctx, mut app) = fixture(LaunchMode::Alpha);
    app.config.active = "local:b".into();
    app.select(Character {
        name: "Contact QA".into(),
        server: "S".into(),
        ..Default::default()
    });
    app.section = 2;
    let shapes = frame(&ctx, &mut app, 650., 520.);
    assert!(
        clearly_visible(&shapes, "Description personnelle"),
        "private form has no visible field"
    );
    assert!(
        clearly_visible(&shapes, "Enregistrer"),
        "save action clipped"
    );
}
#[test]
fn disconnected_catalog_has_explicit_login_state() {
    let (_dir, ctx, mut app) = fixture(LaunchMode::Community);
    app.tab = 1;
    let shapes = frame(&ctx, &mut app, 1080., 760.);
    assert!(clearly_visible(&shapes, "Se connecter avec Discord"));
    assert!(!clearly_visible(&shapes, "Créer une scène"));
    assert!(!clearly_visible(&shapes, "Aucune scène pour le moment"));
}
#[test]
fn compact_dice_primary_action_and_tabs_visible() {
    let (_dir, ctx, mut app) = fixture(LaunchMode::Alpha);
    app.config.active = "local:b".into();
    app.tab = DICE_TAB;
    let shapes = frame(&ctx, &mut app, 650., 520.);
    assert!(
        clearly_visible(&shapes, "Lancer en privé"),
        "roll CTA hidden"
    );
    assert!(
        clearly_visible(&shapes, "Favoris"),
        "favorites navigation hidden"
    );
    assert!(clearly_visible(&shapes, "Room"), "room navigation hidden");
}
#[test]
fn narrow_scene_detail_has_back_and_primary_action() {
    let (_dir, ctx, mut app) = fixture(LaunchMode::Community);
    app.client.token = "synthetic".into();
    app.config.user = Identity {
        id: "qa".into(),
        name: "QA".into(),
        moderator: false,
    };
    app.tab = 1;
    let scene = Scene {
        id: "scene".into(),
        title: "La scène QA".into(),
        description: "Description fictive".into(),
        ..Default::default()
    };
    app.scenes = vec![
        Scene {
            id: "unrelated".into(),
            title: "Autre scène".into(),
            ..Default::default()
        },
        scene.clone(),
    ];
    app.scene = Some(scene);
    let shapes = frame(&ctx, &mut app, 650., 520.);
    assert!(clearly_visible(&shapes, "Retour aux scènes"));
    assert!(
        clearly_visible(&shapes, "Rejoindre / renouveler"),
        "primary action hidden"
    );
}
#[test]
fn resize_round_trip_keeps_profile_and_navigation_reachable() {
    let (_dir, ctx, mut app) = fixture(LaunchMode::Alpha);
    app.select(Character {
        name: "Contact QA".into(),
        server: "S".into(),
        ..Default::default()
    });
    app.section = 2;
    app.note.description = "Description QA".into();
    for (width, height) in [
        (1080., 760.),
        (720., 640.),
        (650., 520.),
        (1440., 900.),
        (650., 520.),
        (1080., 760.),
    ] {
        let shapes = frame(&ctx, &mut app, width, height);
        assert!(clearly_visible(&shapes, "Dés"), "{width}×{height}");
        assert!(
            clearly_visible(&shapes, "Description personnelle"),
            "{width}×{height}"
        );
        assert!(clearly_visible(&shapes, "Enregistrer"), "{width}×{height}");
        assert_eq!(app.note.description, "Description QA");
        assert_eq!(app.config.active, "local:a");
    }
}
