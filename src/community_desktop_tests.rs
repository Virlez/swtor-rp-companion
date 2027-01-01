use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

fn wait(app: &mut App, ctx: &egui::Context) {
    let start = Instant::now();
    while app.busy {
        app.poll(ctx);
        assert!(start.elapsed() < Duration::from_secs(8));
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Le faux service observe les en-têtes réellement émis, y compris au changement d'hôte.
fn service(guilds: &'static [&'static str]) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        for guild in guilds {
            for path in [
                "/auth/redeem",
                "/me",
                "/characters/mine",
                "/scenes",
                "/places",
                "/auth/logout",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&stream);
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    headers.push_str(&line.to_lowercase());
                }
                let length = headers
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "))
                    .unwrap_or("0")
                    .parse()
                    .unwrap();
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                assert!(!String::from_utf8_lossy(&body).contains("privé"));
                assert!(headers.lines().next().unwrap().contains(path));
                if path == "/auth/redeem" {
                    assert!(!headers.contains("authorization:"));
                } else {
                    assert!(headers.contains(&format!("authorization: bearer {guild}.secret")));
                }
                let data=match path {
                    "/auth/redeem"=>json!({"guild":guild,"token":format!("{guild}.secret"),"expires":crate::store::now()+60}),
                    "/me"=>json!({"id":"7","name":"Pilote","moderator":false,"guild":guild,"community":guild}),
                    "/characters/mine"=>json!([{"id":"same","name":"Asha","server":"S","owner":"7"}]),
                    _=>json!([]),
                }.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    data.len(),
                    data
                )
                .unwrap();
            }
        }
    });
    (url, thread)
}
#[test]
fn transition_preserves_notes_and_rejects_late_results() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let dir = root.path().join("community");
    std::fs::create_dir(&dir).unwrap();
    let mut settings = json!(Config::default());
    settings["updates"]["check_on_startup"] = json!(false);
    settings["token"] = json!("legacy");
    settings["characters"] = json!([{"name":"old","server":"S"}]);
    std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
    let mut app = App::new_at(&cc, LaunchMode::Community, root.path()).unwrap();
    assert!(app.config.characters.is_empty() && app.client.token.is_empty());
    let (url, first) = service(&["11", "22"]);
    let (custom, second) = service(&["33"]);
    let mut observers = vec![];
    for (host, guild) in [(&url, "11"), (&url, "22"), (&custom, "33")] {
        let late = app.tx.clone();
        app.code = "fictif".into();
        app.login(&ctx, host.clone());
        assert!(late
            .send((Job::Scene, Ok(json!({"title":"ancien"}))))
            .is_err());
        assert!(app.config.characters.is_empty() && app.target.is_none() && app.scene.is_none());
        wait(&mut app, &ctx);
        assert_eq!(app.config.guild, guild, "{}", app.status);
        assert_eq!(app.config.active, "same");
        app.select(Character {
            name: "Cible".into(),
            server: "S".into(),
            rp: "ancien".into(),
            ..Default::default()
        });
        assert!(app.note.notes.is_empty());
        app.note.notes = format!("privé {guild}");
        app.dirty = true;
        app.scene = Some(Scene::default());
        observers.push((app.observer(), guild));
    }
    app.expires = 1;
    app.poll(&ctx);
    assert!(app.client.token.is_empty() && app.target.is_none() && app.scenes.is_empty());
    first.join().unwrap();
    second.join().unwrap();
    for (observer, guild) in observers {
        assert_eq!(
            app.book.get(&observer, "S", "Cible").unwrap().notes,
            format!("privé {guild}")
        );
    }
    app.code = "invalide".into();
    app.login(&ctx, "http://distante.invalid".into());
    wait(&mut app, &ctx);
    assert!(app.client.token.is_empty() && app.config.characters.is_empty());
    let raw = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    assert!(!raw.contains("secret") && !raw.contains("legacy") && !raw.contains("Asha"));
}

#[test]
fn local_and_demo_keep_distinct_profiles_and_no_network() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    for mode in [LaunchMode::Alpha, LaunchMode::Demo] {
        let dir = profile_directory(root.path(), mode);
        std::fs::create_dir(&dir).unwrap();
        let mut config = Config::default();
        config.updates.check_on_startup = false;
        config.url = "adresse invalide".into();
        config.local_characters.push(Character {
            id: "local".into(),
            name: "Moi".into(),
            server: "S".into(),
            ..Default::default()
        });
        config.active = "local".into();
        std::fs::write(
            dir.join("settings.json"),
            serde_json::to_vec(&config).unwrap(),
        )
        .unwrap();
        let mut app = App::new_at(&cc, mode, root.path()).unwrap();
        wait(&mut app, &ctx);
        assert_eq!(app.observer(), "local");
        assert!(app.client.token.is_empty());
        assert_eq!(app.config.characters.is_empty(), mode == LaunchMode::Alpha);
        assert_eq!(app.client.demo.is_some(), mode == LaunchMode::Demo);
    }
}

#[test]
fn require_an_origin_and_keep_http_local() {
    for raw in [
        "http://example.invalid",
        "https://user@example.invalid",
        "https://example.invalid/path",
        "https://example.invalid/?url=a",
        "https://example.invalid/#id",
    ] {
        assert!(origin(raw).is_err());
    }
    assert_eq!(
        origin("https://EXAMPLE.invalid:443/").unwrap(),
        "https://example.invalid"
    );
    assert!(origin("http://[::1]:8765").is_ok());
}

#[test]
fn oauth_login_and_renewal_preserve_character_and_reject_identity_switch() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let dir = root.path().join("community");
    std::fs::create_dir(&dir).unwrap();
    let mut config = Config::default();
    config.updates.check_on_startup = false;
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
    let mut app = App::new_at(&cc, LaunchMode::Community, root.path()).unwrap();
    let url = "http://127.0.0.1:9";
    let device = format!("123.{}", "Z".repeat(48));
    let session = json!({"token":"123.initial","device":device,"guild":"123","community":"Test","user_id":"789","expires":crate::store::now()+900});
    let payload = json!({"session":session,"user":{"id":"789","name":"Pilot","moderator":false,"guild":"123","community":"Test"},"characters":[{"id":"actor","name":"Pilot","server":"S","owner":"789"}],"scenes":[],"places":[]});
    app.received(&ctx, Job::OAuthLogin(url.into()), payload)
        .unwrap();
    assert_eq!(app.client.token, "123.initial");
    assert_eq!(app.config.active, "actor");
    assert_eq!(app.resume.as_ref().unwrap().device, device);
    let observer = app.observer();
    let next = json!({"token":"123.renewed","device":device,"guild":"123","user_id":"789","expires":crate::store::now()+900});
    app.received(&ctx, Job::OAuthRenew, next.clone()).unwrap();
    assert_eq!(app.client.token, "123.renewed");
    assert_eq!(app.observer(), observer);
    let mut wrong = next;
    wrong["user_id"] = json!("456");
    wrong["token"] = json!("123.wrong");
    assert!(app.received(&ctx, Job::OAuthRenew, wrong).is_err());
    assert_eq!(app.client.token, "123.renewed");
    let raw = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    assert!(!raw.contains(&device) && !raw.contains("123.renewed"));
}

#[test]
fn logout_reports_unconfirmed_revocation_and_clears_catalogs() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let dir = root.path().join("community");
    std::fs::create_dir(&dir).unwrap();
    let mut config = Config::default();
    config.updates.check_on_startup = false;
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
    let mut app = App::new_at(&cc, LaunchMode::Community, root.path()).unwrap();
    app.client.url = "invalid origin".into();
    app.client.token = "11.fictif".into();
    app.received(
        &ctx,
        Job::Page(Listing::Places, 1),
        json!([{"id":"p","name":"Salle"}]),
    )
    .unwrap();
    app.received(
        &ctx,
        Job::Page(Listing::Scenes, 1),
        json!([{"id":"s","title":"Essai","private":false,"locked":false}]),
    )
    .unwrap();
    app.received(
        &ctx,
        Job::Place,
        json!({"id":"p","name":"Salle","menu":"Carte"}),
    )
    .unwrap();
    assert_eq!(app.place.as_ref().unwrap().menu, "Carte");
    assert_eq!(app.scene_page, 1);
    app.explicit_logout(&ctx);
    wait(&mut app, &ctx);
    assert!(app.status.contains("non confirmée"));
    assert!(
        app.client.token.is_empty()
            && app.place.is_none()
            && app.places.is_empty()
            && app.scenes.is_empty()
    );
    assert_eq!((app.scene_page, app.place_page), (0, 0));
}
