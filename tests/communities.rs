#![cfg(feature = "server")]
use axum::{
    body::{to_bytes, Body},
    http::Request,
    Router,
};
use nexus_rp::{
    api::router,
    community::{config, AppState},
    discord::handle,
    model::*,
    store::Store,
};
use serde_json::{json, Value};
use std::{path::Path, sync::Arc};
use tower::ServiceExt;

const GUILDS: &str = r#"[{"id":"11","name":"A","roles":["33"]},{"id":"22","name":"B","roles":[]}]"#;

fn open(dir: &Path, legacy: Option<&str>) -> anyhow::Result<AppState> {
    AppState::open(
        dir,
        config(Some(GUILDS.into()), None, None)?,
        "42".repeat(32),
        &dir.join("community.sqlite"),
        legacy.map(String::from),
    )
}
fn command(g: &str, cmd: &str, opts: Value) -> Value {
    let options: Vec<_> = opts
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| json!({"name":k,"value":v}))
        .collect();
    json!({"type":2,"guild_id":g,"member":{"user":{"id":"7","username":"Pilote"},"roles":["33"]},"data":{"name":cmd,"options":options}})
}
fn modal(g: &str, id: &str, fields: Value) -> Value {
    let components: Vec<_> = fields
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| json!({"custom_id":k,"value":v}))
        .collect();
    let mut v = command(g, "", json!({}));
    v["type"] = json!(5);
    v["data"] = json!({"custom_id":id,"components":[{"components":components}]});
    v
}
async fn call(app: &Router, method: &str, path: &str, token: &str, data: Value) -> (u16, Value) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .body(Body::from(data.to_string()))
        .unwrap();
    let r = app.clone().oneshot(req).await.unwrap();
    let status = r.status().as_u16();
    let bytes = to_bytes(r.into_body(), 65536).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[tokio::test]
async fn two_guilds_one_router() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(open(dir.path(), None).unwrap());
    let app = router(state.clone());
    let get = |url: &str, token: &str| {
        let app = app.clone();
        let url = url.to_owned();
        let token = token.to_owned();
        async move { call(&app, "GET", &url, &token, Value::Null).await }
    };
    let a = &state.communities["11"].store;
    let b = &state.communities["22"].store;
    assert!(handle(&state, &command("99", "lier", json!({}))).is_err());
    let mut dm = command("11", "lier", json!({}));
    dm["guild_id"] = Value::Null;
    assert!(handle(&state, &dm).is_err());
    assert!(a.user("7").is_err() && b.user("7").is_err());
    let mut tokens = vec![];
    for (g, store, text) in [("11", a, "RP-A"), ("22", b, "RP-B")] {
        let r = handle(&state, &command(g, "lier", json!({}))).unwrap();
        let code = r["data"]["content"]
            .as_str()
            .unwrap()
            .split('`')
            .nth(1)
            .unwrap();
        let payload = json!({"code":code});
        let (status, result) = call(&app, "POST", "/auth/redeem", "", payload.clone()).await;
        assert_eq!(status, 200);
        assert_eq!(call(&app, "POST", "/auth/redeem", "", payload).await.0, 403);
        let token = result["token"].as_str().unwrap();
        tokens.push(token.to_string());
        assert_eq!(get("/me", token).await.1["guild"], g);
        let form = handle(&state, &command(g, "fiche_creer", json!({}))).unwrap();
        let id = form["data"]["custom_id"].as_str().unwrap();
        handle(
            &state,
            &modal(g, id, json!({"name":"Asha","server":"S","rp":text})),
        )
        .unwrap();
        let list = get("/characters?q=ash&page=0", token).await.1;
        assert!(list[0].get("rp").is_none());
        assert_eq!(get("/characters/mine", token).await.1, list);
        assert_eq!(
            get("/characters/exact?name=ASHA&server=s", token).await.1["rp"],
            text
        );
        store
            .identity(&Identity {
                id: "8".into(),
                ..Default::default()
            })
            .unwrap();
    }
    let (ta, tb) = (&tokens[0], &tokens[1]);
    let ca = &a.characters("7").unwrap()[0].id;
    let cb = &b.characters("7").unwrap()[0].id;
    assert_eq!(get("/me", &ta.replacen("11.", "22.", 1)).await.0, 401);
    let req = Request::builder()
        .uri("/me")
        .header("Authorization", format!("Bearer {ta}"))
        .header("x-guild-id", "22")
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 403);
    let path = format!("/characters/{ca}");
    assert_eq!(get(&path, tb).await.0, 403);
    assert_eq!(
        call(
            &app,
            "PUT",
            &path,
            tb,
            json!({"name":"Asha","server":"S","rp":"wrong"})
        )
        .await
        .0,
        403
    );
    assert!(handle(
        &state,
        &modal(
            "22",
            &format!("11:character:{ca}"),
            json!({"name":"Asha","server":"S"})
        )
    )
    .is_err());
    assert!(handle(&state, &modal("22", "22:place:", json!({"name":"Cantina"}))).is_err());
    handle(&state, &modal("11", "11:place:", json!({"name":"Cantina"}))).unwrap();
    let pid = &a.places("7").unwrap()[0].id;
    assert!(b.places("7").unwrap().is_empty());
    assert_eq!(
        call(
            &app,
            "PUT",
            &format!("/places/{pid}"),
            ta,
            json!({"name":"Interdit"})
        )
        .await
        .0,
        403
    );
    handle(
        &state,
        &command("11", "lieu_responsable", json!({"lieu":pid,"membre":"8"})),
    )
    .unwrap();
    assert!(a.places("8").unwrap()[0].can_edit);
    let scene = Scene {
        title: "Titre".into(),
        description: "Secret".into(),
        place_id: Some(pid.clone()),
        private: true,
        ..Default::default()
    };
    assert!(b.create_scene("7", &scene).is_err());
    let sid = a.create_scene("7", &scene).unwrap();
    let scene_url = format!("/scenes/{sid}");
    assert_eq!(get(&scene_url, tb).await.0, 403);
    assert!(b.invite("7", &sid, "8").is_err());
    assert!(a.join("7", &sid, cb).is_err() && b.join("7", &sid, cb).is_err());
    a.join("7", &sid, ca).unwrap();
    let locked = &a.scenes("8").unwrap()[0];
    assert!(
        locked.locked
            && locked.place_id.is_none()
            && locked.description.is_empty()
            && locked.participants.is_empty()
            && locked.owner.is_empty()
    );
    assert!(a.scene("8", &sid).is_err());
    a.invite("7", &sid, "8").unwrap();
    assert_eq!(a.scene("8", &sid).unwrap().participants.len(), 1);
    let mut moderation = command(
        "11",
        "moderer",
        json!({"personnage":ca,"motif":"test","masquer":true}),
    );
    handle(&state, &moderation).unwrap();
    assert!(a.scene("8", &sid).unwrap().participants.is_empty());
    assert!(a.character("8", Some(ca), "", "").is_err());
    assert_eq!(b.character("8", Some(cb), "", "").unwrap().rp, "RP-B");
    assert!(handle(
        &state,
        &command("22", "moderer", json!({"personnage":cb,"motif":"test"}))
    )
    .is_err());
    moderation["member"]["roles"] = json!([]);
    assert!(handle(&state, &moderation).is_err());
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("{path}/moderate"),
            ta,
            json!({"hidden":false,"reason":"x"})
        )
        .await
        .0,
        404
    );
    let pending = a.code("7").unwrap();
    handle(&state, &command("11", "revoquer", json!({"membre":"7"}))).unwrap();
    assert!(a.redeem(&pending).is_err());
    assert_eq!(get("/me", ta).await.0, 401);
    assert_eq!(get("/me", tb).await.0, 200);
    let db = rusqlite::Connection::open(dir.path().join("guild-22.sqlite")).unwrap();
    db.execute("UPDATE tokens SET expires=0", []).unwrap();
    assert_eq!(get("/me", tb).await.0, 401);
    b.purge().unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM tokens", [], |r| r.get::<_, usize>(0))
            .unwrap(),
        0
    );
}

#[test]
fn legacy_backup_assignment_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("community.sqlite");
    let store = Store::new(&legacy).unwrap();
    let _wal = rusqlite::Connection::open(&legacy).unwrap();
    _wal.execute_batch("SELECT * FROM users").unwrap();
    store
        .identity(&Identity {
            id: "7".into(),
            moderator: true,
            ..Default::default()
        })
        .unwrap();
    let cid = store
        .save_character(
            "7",
            &Character {
                name: "Asha".into(),
                server: "S".into(),
                rp: "avant".into(),
                ..Default::default()
            },
            None,
        )
        .unwrap();
    let token = store.redeem(&store.code("7").unwrap()).unwrap();
    assert!(open(dir.path(), None).is_err());
    for _ in 0..2 {
        let state = open(dir.path(), Some("11")).unwrap();
        assert!(!state.communities["11"].store.user("7").unwrap().moderator);
        assert!(state.communities["11"].store.authenticate(&token).is_err());
        assert!(state.communities["22"].store.user("7").is_err());
        assert_eq!(
            state.communities["11"]
                .store
                .character("7", Some(&cid), "", "")
                .unwrap()
                .rp,
            "avant"
        );
    }
    assert!(open(dir.path(), Some("22")).is_err());
    let backup = Store::new(legacy.with_extension("sqlite.before-nexus")).unwrap();
    assert_eq!(backup.authenticate(&token).unwrap(), "7");
    assert_eq!(
        backup.character("7", Some(&cid), "", "").unwrap().rp,
        "avant"
    );
}

#[test]
fn reject_ambiguous_configs() {
    let single = config(None, Some("11".into()), Some("33, 44".into())).unwrap();
    assert_eq!(single[0].roles, ["33", "44"]);
    assert!(config(Some(GUILDS.into()), Some("11".into()), None).is_err());
    for bad in [
        GUILDS.replace("22", "11"),
        GUILDS.replace("11", "../db"),
        GUILDS.replace("33", "11"),
        GUILDS.replace("B", "A"),
    ] {
        assert!(config(Some(bad), None, None).is_err());
    }
}

#[tokio::test]
async fn directory_pages_and_local_limits() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(open(dir.path(), None).unwrap());
    let app = router(state.clone());
    let mut tokens = Vec::new();
    for g in ["11", "22"] {
        let s = &state.communities[g].store;
        s.identity(&Identity {
            id: "7".into(),
            ..Default::default()
        })
        .unwrap();
        tokens.push(s.redeem(&s.code("7").unwrap()).unwrap());
    }
    for i in 0..26 {
        let character =
            json!({"name":format!("Pilote {i:02}"),"server":"S","rp":"public","hrp":"hrp"});
        assert_eq!(
            call(&app, "POST", "/characters", &tokens[0], character)
                .await
                .0,
            200
        );
    }
    let list = call(&app, "GET", "/characters?q=pilote", &tokens[0], Value::Null)
        .await
        .1;
    assert_eq!(list.as_array().unwrap().len(), 25);
    assert!(!list.to_string().contains("public") && !list.to_string().contains("hrp"));
    let last = call(&app, "GET", "/characters?page=1", &tokens[0], Value::Null)
        .await
        .1;
    assert_eq!(last[0]["name"], "Pilote 25");
    assert_eq!(
        call(&app, "GET", "/characters", &tokens[1], Value::Null)
            .await
            .1,
        json!([])
    );
    for _ in 26..60 {
        assert_eq!(
            call(
                &app,
                "POST",
                "/characters",
                &tokens[0],
                json!({"name":"","server":"S"})
            )
            .await
            .0,
            403
        );
    }
    assert_eq!(
        call(&app, "POST", "/characters", &tokens[0], json!({}))
            .await
            .0,
        429
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/characters",
            &tokens[1],
            json!({"name":"Pilote 25","server":"S"})
        )
        .await
        .0,
        200
    );
    // Logout must not share the exhausted write bucket.
    assert_eq!(
        call(&app, "POST", "/auth/logout", &tokens[0], Value::Null)
            .await
            .0,
        204
    );
    assert_eq!(
        call(&app, "GET", "/me", &tokens[0], Value::Null).await.0,
        401
    );
    assert_eq!(
        call(&app, "GET", "/me", &tokens[1], Value::Null).await.0,
        200
    );
    for _ in 0..60 {
        assert_eq!(
            call(
                &app,
                "POST",
                "/auth/redeem",
                "",
                json!({"code":"11.invalid"})
            )
            .await
            .0,
            403
        );
    }
    let code = state.communities["11"].store.code("7").unwrap();
    assert_eq!(
        call(&app, "POST", "/auth/redeem", "", json!({"code":code}))
            .await
            .0,
        429
    );
}

#[test]
fn discord_permissions_are_rechecked_on_submit_and_audited_locally() {
    let dir = tempfile::tempdir().unwrap();
    let state = open(dir.path(), None).unwrap();
    let result = handle(&state, &command("11", "lieu_creer", json!({}))).unwrap();
    let id = result["data"]["custom_id"].as_str().unwrap();
    let mut submitted = modal("11", id, json!({"name":"Cantina"}));
    submitted["member"]["roles"] = json!([]);
    assert!(handle(&state, &submitted).is_err());
    let s = &state.communities["11"].store;
    let c = Character {
        name: "Asha".into(),
        server: "S".into(),
        rp: "visible".into(),
        ..Default::default()
    };
    let cid = s.save_character("7", &c, None).unwrap();
    let mut reader = command("11", "fiche", json!({"personnage":"Asha","serveur":"S"}));
    reader["member"]["user"]["id"] = json!("8");
    reader["member"]["roles"] = json!([]);
    for hidden in [true, false] {
        handle(
            &state,
            &command(
                "11",
                "moderer",
                json!({"personnage":cid,"masquer":hidden,"motif":"test"}),
            ),
        )
        .unwrap();
        assert_eq!(handle(&state, &reader).is_err(), hidden);
        assert_eq!(s.directory("8", "", 0, false).unwrap().is_empty(), hidden);
    }
    for (g, count) in [("11", 2), ("22", 0)] {
        let db = rusqlite::Connection::open(dir.path().join(format!("guild-{g}.sqlite"))).unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM moderation WHERE actor='7'", [], |r| r
                .get::<_, usize>(0))
                .unwrap(),
            count
        );
    }
}

#[test]
fn server_demo_is_local_and_cannot_be_migrated() {
    let dir = tempfile::tempdir().unwrap();
    let demo = Store::community(&dir.path().join("demo-server.sqlite"), "demo", false).unwrap();
    demo.demo().unwrap();
    assert_eq!(demo.characters("demo").unwrap().len(), 3);
    let old_demo = Store::new(dir.path().join("community.sqlite")).unwrap();
    old_demo.demo().unwrap();
    assert!(open(dir.path(), Some("11")).is_err());
}

#[test]
fn oauth_device_session_is_short_rotatable_and_revocable() {
    use nexus_rp::model::Identity;
    use nexus_rp::store::{now, Store};
    let t = tempfile::tempdir().unwrap();
    let store = Store::community(&t.path().join("guild.sqlite"), "123", false).unwrap();
    let user = Identity {
        id: "789".into(),
        name: "Pilot".into(),
        moderator: false,
    };
    let first = store.issue_oauth(&user, "encrypted").unwrap();
    assert!(first.expires > now() && first.expires <= now() + 900);
    assert_eq!(store.authenticate(&first.token).unwrap(), user.id);
    let saved = store.oauth_device(&first.device).unwrap();
    assert_eq!(saved.uid, user.id);
    assert_eq!(saved.encrypted, "encrypted");
    assert!(store.oauth_device(&first.token).is_err());
    let renewed = store
        .renew_oauth(&first.device, &user.id, "rotated")
        .unwrap();
    assert_ne!(renewed.token, first.token);
    assert!(store.authenticate(&first.token).is_err());
    assert_eq!(store.authenticate(&renewed.token).unwrap(), user.id);
    assert!(store.renew_oauth(&first.device, "999", "bad").is_err());
    store.revoke_user(&user.id).unwrap();
    assert!(store.oauth_device(&first.device).is_err());
    assert!(store.authenticate(&renewed.token).is_err());
    assert!(store.renew_oauth(&first.device, &user.id, "bad").is_err());
}

#[test]
fn oauth_logout_and_expired_device_do_not_leave_a_reusable_credential() {
    use nexus_rp::{model::Identity, store::Store};
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("guild.sqlite");
    let store = Store::community(&path, "123", false).unwrap();
    let user = Identity {
        id: "789".into(),
        name: "Pilot".into(),
        moderator: false,
    };
    let first = store.issue_oauth(&user, "encrypted").unwrap();
    store.logout(&first.token).unwrap();
    assert!(store.oauth_device(&first.device).is_err());
    let next = store.issue_oauth(&user, "encrypted").unwrap();
    store.logout_oauth(&next.device).unwrap();
    assert!(store.authenticate(&next.token).is_err());
    let last = store.issue_oauth(&user, "encrypted").unwrap();
    rusqlite::Connection::open(path)
        .unwrap()
        .execute("UPDATE oauth_devices SET absolute=0", [])
        .unwrap();
    assert!(store.oauth_device(&last.device).is_err());
    assert!(store
        .renew_oauth(&last.device, &user.id, "encrypted")
        .is_err());
}

#[test]
fn restored_backup_invalidates_all_credentials_only_for_the_expected_guild() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("live.sqlite");
    let backup = dir.path().join("snapshot.sqlite");
    let store = Store::community(&live, "11", false).unwrap();
    let user = Identity {
        id: "7".into(),
        name: "Pilote".into(),
        moderator: false,
    };
    store.identity(&user).unwrap();
    let session = store.redeem(&store.code("7").unwrap()).unwrap();
    let oauth = store.issue_oauth(&user, "opaque").unwrap();
    let pending = store.code("7").unwrap();
    rusqlite::Connection::open(&live)
        .unwrap()
        .execute("VACUUM INTO ?1", [backup.to_str().unwrap()])
        .unwrap();
    store.revoke_user("7").unwrap();
    assert!(Store::invalidate_restored_auth(&backup, "22").is_err());
    let restored = Store::community(&backup, "11", false).unwrap();
    assert!(restored.authenticate(&session).is_ok());
    assert!(restored.oauth_device(&oauth.device).is_ok());
    for _ in 0..2 {
        Store::invalidate_restored_auth(&backup, "11").unwrap();
    }
    assert!(restored.authenticate(&session).is_err());
    assert!(restored.authenticate(&oauth.token).is_err());
    assert!(restored.renew_oauth(&oauth.device, "7", "opaque").is_err());
    assert!(restored.redeem(&pending).is_err());
    assert_eq!(restored.user("7").unwrap().name, "Pilote");
    assert!(restored.redeem(&restored.code("7").unwrap()).is_ok());
}

#[tokio::test]
async fn catalogs_are_bounded_and_details_respect_community_and_invitation() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(open(dir.path(), None).unwrap());
    let app = router(state.clone());
    let store = &state.communities["11"].store;
    for id in ["7", "8"] {
        store
            .identity(&Identity {
                id: id.into(),
                ..Default::default()
            })
            .unwrap();
    }
    let token = store.redeem(&store.code("8").unwrap()).unwrap();
    for i in 0..26 {
        handle(&state,&modal("11","11:place:",json!({"name":format!("Lieu {i:02}"),"description":"Texte privé","menu":"Carte détaillée"}))).unwrap();
        store
            .create_scene(
                "7",
                &Scene {
                    title: format!("Scène {i:02}"),
                    description: "Texte privé".into(),
                    private: true,
                    ..Default::default()
                },
            )
            .unwrap();
    }
    for path in ["/scenes", "/places"] {
        let (status, first) = call(&app, "GET", path, &token, Value::Null).await;
        assert_eq!(status, 200);
        assert_eq!(first.as_array().unwrap().len(), PAGE_SIZE);
        assert!(first[0].get("description").is_none());
        assert!(first[0].get("owner").is_none());
        assert!(first[0].get("can_edit").is_none());
        assert!(!first.to_string().contains("Texte privé"));
        let (_, last) = call(&app, "GET", &format!("{path}?page=1"), &token, Value::Null).await;
        assert_eq!(last.as_array().unwrap().len(), 1);
        assert!(!last.to_string().contains("Texte privé"));
        let id = last[0]["id"].as_str().unwrap();
        assert!(first.as_array().unwrap().iter().all(|v| v["id"] != id));
        let detail = format!("{path}/{id}");
        if path == "/scenes" {
            assert_eq!(last[0]["locked"], true);
            assert_eq!(call(&app, "GET", &detail, &token, Value::Null).await.0, 403);
            store.invite("7", id, "8").unwrap();
            assert!(!store.scenes_page("8", 1).unwrap()[0].locked);
        } else {
            assert_eq!(last[0]["name"], "Lieu 25");
            assert!(!last.to_string().contains("Carte détaillée"));
        }
        let (status, value) = call(&app, "GET", &detail, &token, Value::Null).await;
        assert_eq!(status, 200);
        assert_eq!(value["description"], "Texte privé");
        assert_eq!(
            call(
                &app,
                "GET",
                &format!("{path}?guild=22"),
                &token,
                Value::Null
            )
            .await
            .0,
            400
        );
    }
    assert!(handle(&state, &command("11", "scenes", json!({"page":2})))
        .unwrap()
        .to_string()
        .contains("Scène 25"));
    assert!(handle(&state, &command("11", "lieux", json!({"page":2})))
        .unwrap()
        .to_string()
        .contains("Lieu 25"));
}

#[tokio::test]
async fn storage_failure_never_exposes_database_details() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(open(dir.path(), None).unwrap());
    let s = &state.communities["11"].store;
    s.identity(&Identity {
        id: "7".into(),
        ..Default::default()
    })
    .unwrap();
    let token = s.redeem(&s.code("7").unwrap()).unwrap();
    rusqlite::Connection::open(dir.path().join("guild-11.sqlite"))
        .unwrap()
        .execute("ALTER TABLE places RENAME TO offline_places", [])
        .unwrap();
    let (status, body) = call(&router(state), "GET", "/places", &token, Value::Null).await;
    assert_eq!(status, 503);
    let reference = body["error"]
        .as_str()
        .unwrap()
        .strip_prefix("Service indisponible. Référence ")
        .unwrap();
    assert!(uuid::Uuid::parse_str(reference).is_ok());
}
