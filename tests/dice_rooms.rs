#![cfg(feature = "server")]
use axum::{
    body::{to_bytes, Body},
    http::Request,
    Router,
};
use nexus_rp::{
    api::router,
    community::{config, AppState},
    model::Identity,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

async fn call(app: &Router, method: &str, path: &str, token: &str, body: Value) -> (u16, Value) {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let bytes = to_bytes(resp.into_body(), 2_000_000).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[tokio::test]
async fn guest_room_is_independent_of_discord_and_uses_server_entropy_and_scoped_tokens() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(
        AppState::open(
            dir.path(),
            config(
                Some(
                    r#"[{"id":"11","name":"A","roles":[]},{"id":"22","name":"B","roles":[]}]"#
                        .into(),
                ),
                None,
                None,
            )
            .unwrap(),
            "42".repeat(32),
            &dir.path().join("legacy.sqlite"),
            None,
        )
        .unwrap(),
    );
    let a = &state.communities["11"].store;
    let b = &state.communities["22"].store;
    let login = |store: &nexus_rp::store::Store, id: &str| {
        store
            .identity(&Identity {
                id: id.into(),
                name: id.into(),
                moderator: false,
            })
            .unwrap();
        store.redeem(&store.code(id).unwrap()).unwrap()
    };
    let discord_alice = login(a, "alice");
    let discord_bob = login(b, "bob");
    let app = router(state.clone());
    let (status, host) = call(
        &app,
        "POST",
        "/dice/rooms",
        "",
        json!({"name":"Cantina","nickname":"Asha"}),
    )
    .await;
    assert_eq!(status, 200);
    let id = host["room"]["id"].as_str().unwrap();
    let code = host["code"].as_str().unwrap();
    let host_token = host["token"].as_str().unwrap();
    assert_eq!(code.len(), 10);
    let path = format!("/dice/rooms/{id}");
    let rolls = format!("{path}/roll");
    assert_eq!(
        call(&app, "GET", &path, &discord_alice, Value::Null)
            .await
            .0,
        401
    );
    assert_eq!(call(&app, "GET", &path, code, Value::Null).await.0, 401);
    assert_eq!(
        call(&app, "GET", "/me", host_token, Value::Null).await.0,
        401
    );
    let (status, guest) = call(
        &app,
        "POST",
        "/dice/rooms/join",
        &discord_bob,
        json!({"code":code.to_lowercase(),"nickname":"Borin"}),
    )
    .await;
    assert_eq!(status, 200);
    let guest_token = guest["token"].as_str().unwrap();
    assert_eq!(guest["room"]["members"].as_array().unwrap().len(), 2);
    assert_eq!(
        call(
            &app,
            "POST",
            "/dice/rooms/join",
            "",
            json!({"code":code,"nickname":"BORIN"})
        )
        .await
        .0,
        403
    );
    assert_eq!(call(&app,"POST",&rolls,guest_token,json!({"formula":"1d1+4","mode":{},"request_id":"26b4d57d-1cd8-4fc7-a7c3-06d18bc6a55f","total":999})).await.0,422);
    let payload =
        json!({"formula":"1d1+4","mode":{},"request_id":"26b4d57d-1cd8-4fc7-a7c3-06d18bc6a55f"});
    let (status, result) = call(&app, "POST", &rolls, host_token, payload.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(
        result["rolls"][0]["batch"]["executions"][0]["result"]["total"],
        5
    );
    assert_eq!(
        result["rolls"][0]["batch"]["executions"][0]["result"]["randomSource"],
        "crypto"
    );
    assert_eq!(result["rolls"][0]["nickname"], "Asha");
    assert_eq!(
        call(&app, "POST", &rolls, host_token, payload).await.1["rolls"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        call(&app, "GET", &path, guest_token, Value::Null).await.1["rolls"][0]["batch"],
        result["rolls"][0]["batch"]
    );
    let last = result["rolls"][0]["id"].as_i64().unwrap();
    assert!(call(
        &app,
        "GET",
        &format!("{path}?after={last}"),
        guest_token,
        Value::Null
    )
    .await
    .1["rolls"]
        .as_array()
        .unwrap()
        .is_empty());
    let (_, other) = call(
        &app,
        "POST",
        "/dice/rooms",
        "",
        json!({"name":"Autre","nickname":"X"}),
    )
    .await;
    assert_eq!(
        call(
            &app,
            "GET",
            &path,
            other["token"].as_str().unwrap(),
            Value::Null
        )
        .await
        .0,
        401
    );
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("{path}/close"),
            guest_token,
            Value::Null
        )
        .await
        .0,
        403
    );
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("{path}/leave"),
            guest_token,
            Value::Null
        )
        .await
        .0,
        204
    );
    assert_eq!(
        call(&app, "GET", &path, guest_token, Value::Null).await.0,
        401
    );
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("{path}/close"),
            host_token,
            Value::Null
        )
        .await
        .0,
        204
    );
    assert_eq!(
        call(&app, "GET", &path, host_token, Value::Null).await.0,
        401
    );
}

#[tokio::test]
async fn expired_rooms_revoke_all_guests_and_purge_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rooms.sqlite");
    let store = nexus_rp::rooms::RoomStore::new(&path).unwrap();
    let state = Arc::new(AppState {
        communities: Default::default(),
        discord_key: None,
        demo: false,
        rooms: Some(store.clone()),
        oauth: None,
    });
    let app = router(state);
    let (_, host) = call(
        &app,
        "POST",
        "/dice/rooms",
        "",
        json!({"name":"Expiry","nickname":"Host"}),
    )
    .await;
    let id = host["room"]["id"].as_str().unwrap();
    let token = host["token"].as_str().unwrap();
    let code = host["code"].as_str().unwrap();
    let url = format!("/dice/rooms/{id}");
    let payload =
        json!({"formula":"1d1","mode":{},"request_id":"26b4d57d-1cd8-4fc7-a7c3-06d18bc6a55f"});
    assert_eq!(
        call(&app, "POST", &format!("{url}/roll"), token, payload)
            .await
            .0,
        200
    );
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute("UPDATE rooms SET expires=0 WHERE id=?1", [id])
        .unwrap();
    assert_eq!(call(&app, "GET", &url, token, Value::Null).await.0, 401);
    assert_eq!(
        call(
            &app,
            "POST",
            "/dice/rooms/join",
            "",
            json!({"code":code,"nickname":"Guest"})
        )
        .await
        .0,
        403
    );
    store.purge().unwrap();
    for table in ["rooms", "room_members", "room_rolls"] {
        let count: i64 = db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}

#[tokio::test]
async fn room_limits_and_storage_errors_are_not_invalid_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rooms.sqlite");
    let store = nexus_rp::rooms::RoomStore::new(&path).unwrap();
    let access = store.create("Fictive", "Host").unwrap();
    let url = format!("/dice/rooms/{}", access.room.id);
    let app = router(Arc::new(AppState {
        communities: Default::default(),
        discord_key: None,
        demo: false,
        rooms: Some(store),
        oauth: None,
    }));
    for _ in 0..40 {
        assert_eq!(
            call(&app, "GET", &url, &access.token, Value::Null).await.0,
            200
        );
    }
    let limited = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&url)
                .header("Authorization", format!("Bearer {}", access.token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(limited.status(), 429);
    assert_eq!(limited.headers()["retry-after"], "60");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute("ALTER TABLE room_members RENAME TO offline_members", [])
        .unwrap();
    let (status, body) = call(&app, "GET", &url, &access.token, Value::Null).await;
    assert_eq!(status, 503);
    assert!(!body.to_string().contains("room_members"));
    db.execute("ALTER TABLE offline_members RENAME TO room_members", [])
        .unwrap();
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("{url}/leave"),
            &access.token,
            Value::Null
        )
        .await
        .0,
        204
    );
    assert_eq!(
        call(&app, "GET", &url, &access.token, Value::Null).await.0,
        401
    );
}

#[tokio::test]
async fn generic_room_event_feed_keeps_legacy_rolls_and_scoped_authorization() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(
        AppState::open(
            dir.path(),
            config(
                Some(r#"[{"id":"11","name":"A","roles":[]}]"#.into()),
                None,
                None,
            )
            .unwrap(),
            "42".repeat(32),
            &dir.path().join("legacy.sqlite"),
            None,
        )
        .unwrap(),
    );
    let app = router(state.clone());
    let (status, host) = call(
        &app,
        "POST",
        "/rooms",
        "",
        json!({"name":"Room generique","nickname":"QA"}),
    )
    .await;
    assert_eq!(status, 200);
    let id = host["room"]["id"].as_str().unwrap();
    let token = host["token"].as_str().unwrap();
    let path = format!("/rooms/{id}/events");
    assert_eq!(call(&app, "GET", &path, "", Value::Null).await.0, 401);
    let command = json!({"type":"dice.roll","payload":{"formula":"2d1+3","request_id":"26b4d57d-1cd8-4fc7-a7c3-06d18bc6a55f"}});
    assert_eq!(
        call(
            &app,
            "POST",
            &path,
            token,
            json!({"type":"chat.message","payload":{"text":"x"}})
        )
        .await
        .0,
        422
    );
    let (status, page) = call(&app, "POST", &path, token, command.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(page["events"][0]["type"], "dice.roll");
    assert_eq!(
        page["events"][0]["payload"]["executions"][0]["result"]["total"],
        5
    );
    assert_eq!(page["events"][0]["member_id"], host["member_id"]);
    let cursor = page["events"][0]["id"].as_i64().unwrap();
    assert_eq!(page["next_after"], cursor);
    let legacy = format!("/dice/rooms/{id}/roll");
    let (status, r) = call(&app, "POST", &legacy, token, command["payload"].clone()).await;
    assert_eq!(status, 200);
    assert_eq!(r["rolls"].as_array().unwrap().len(), 1);
    assert_eq!(r["rolls"][0]["batch"], page["events"][0]["payload"]);
    let (status, p) = call(
        &app,
        "GET",
        &format!("{path}?after={cursor}"),
        token,
        Value::Null,
    )
    .await;
    assert_eq!(status, 200);
    assert!(p["events"].as_array().unwrap().is_empty());
    assert_eq!(p["next_after"], cursor);
    let (_, other) = call(
        &app,
        "POST",
        "/rooms",
        "",
        json!({"name":"Autre","nickname":"QA"}),
    )
    .await;
    assert_eq!(
        call(
            &app,
            "GET",
            &path,
            other["token"].as_str().unwrap(),
            Value::Null
        )
        .await
        .0,
        401
    );
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("/rooms/{id}/close"),
            token,
            Value::Null
        )
        .await
        .0,
        204
    );
    assert_eq!(call(&app, "GET", &path, token, Value::Null).await.0, 401);
}

#[tokio::test]
async fn legacy_room_rows_survive_event_kind_migration_and_cursor_pages_are_lossless() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        AppState::open(
            dir.path(),
            config(
                Some(r#"[{"id":"11","name":"A","roles":[]}]"#.into()),
                None,
                None,
            )
            .unwrap(),
            "42".repeat(32),
            &dir.path().join("legacy.sqlite"),
            None,
        )
        .unwrap()
    };
    let app = router(Arc::new(open()));
    let (_, host) = call(
        &app,
        "POST",
        "/dice/rooms",
        "",
        json!({"name":"Ancienne room","nickname":"QA"}),
    )
    .await;
    let rid = host["room"]["id"].as_str().unwrap();
    let token = host["token"].as_str().unwrap();
    let (_, roll) = call(
        &app,
        "POST",
        &format!("/dice/rooms/{rid}/roll"),
        token,
        json!({"formula":"1d1+2","request_id":"26b4d57d-1cd8-4fc7-a7c3-06d18bc6a55f"}),
    )
    .await;
    let expected = roll["rolls"][0]["batch"].clone();
    drop(app);
    let mut db = rusqlite::Connection::open(dir.path().join("dice-rooms.sqlite")).unwrap();
    db.execute("ALTER TABLE room_rolls DROP COLUMN kind", [])
        .unwrap();
    let tx = db.transaction().unwrap();
    for _ in 0..34 {
        tx.execute("INSERT INTO room_rolls(rid,member_id,nickname,request_id,at,batch) VALUES(?1,?2,'QA',?3,1,?4)",rusqlite::params![rid,host["member_id"].as_str().unwrap(),uuid::Uuid::new_v4().to_string(),expected.to_string()]).unwrap();
    }
    tx.commit().unwrap();
    drop(db);
    let app = router(Arc::new(open()));
    let path = format!("/rooms/{rid}/events");
    let (status, p) = call(&app, "GET", &format!("{path}?after=0"), token, Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(p["events"].as_array().unwrap().len(), 30);
    assert_eq!(p["has_more"], true);
    assert_eq!(p["events"][0]["payload"], expected);
    let cursor = p["next_after"].as_i64().unwrap();
    let (_, second) = call(
        &app,
        "GET",
        &format!("{path}?after={cursor}"),
        token,
        Value::Null,
    )
    .await;
    assert_eq!(second["events"].as_array().unwrap().len(), 5);
    assert_eq!(second["has_more"], false);
    assert!(second["events"][0]["id"].as_i64().unwrap() > cursor);
    let (_, latest) = call(&app, "GET", &path, token, Value::Null).await;
    assert_eq!(latest["next_after"], second["next_after"]);
    assert_eq!(latest["events"].as_array().unwrap().len(), 30);
}
