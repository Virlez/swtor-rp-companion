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
    let r = app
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
    let status = r.status().as_u16();
    let raw = to_bytes(r.into_body(), 2_000_000).await.unwrap();
    (status, serde_json::from_slice(&raw).unwrap_or_default())
}
#[tokio::test]
async fn private_scene_room_association_and_external_guest_code_have_strict_scope() {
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
    let login = |guild: &str, id: &str| {
        let s = &state.communities[guild].store;
        s.identity(&Identity {
            id: id.into(),
            name: id.into(),
            moderator: false,
        })
        .unwrap();
        s.redeem(&s.code(id).unwrap()).unwrap()
    };
    let owner = login("11", "owner");
    let other = login("11", "other");
    let cross = login("22", "cross");
    let app = router(state.clone());
    let (status, scene) = call(
        &app,
        "POST",
        "/scenes",
        &owner,
        json!({"title":"Scene privee","private":true,"description":"Seulement invitation"}),
    )
    .await;
    assert_eq!(status, 200);
    let id = scene["id"].as_str().unwrap();
    let path = format!("/scenes/{id}/room");
    let code_path = format!("/scenes/{id}/invite-code");
    let (status, host) = call(
        &app,
        "POST",
        "/rooms",
        "",
        json!({"name":"Room scene","nickname":"Organisateur"}),
    )
    .await;
    assert_eq!(status, 200);
    let rid = host["room"]["id"].as_str().unwrap();
    let host_token = host["token"].as_str().unwrap();
    let (_, guest_room) = call(
        &app,
        "POST",
        "/rooms/join",
        "",
        json!({"code":host["code"],"nickname":"Invite room seul"}),
    )
    .await;
    let link = json!({"room_id":rid,"room_token":host_token});
    assert_eq!(call(&app, "PUT", &path, &other, link.clone()).await.0, 403);
    assert_eq!(call(&app, "PUT", &path, &cross, link.clone()).await.0, 403);
    assert_eq!(
        call(
            &app,
            "PUT",
            &path,
            &owner,
            json!({"room_id":rid,"room_token":guest_room["token"]})
        )
        .await
        .0,
        403
    );
    assert_eq!(call(&app, "PUT", &path, &owner, link).await.0, 200);
    assert_eq!(call(&app, "GET", &path, &other, Value::Null).await.0, 403);
    assert_eq!(
        call(&app, "GET", &path, host_token, Value::Null).await.0,
        401
    );
    assert_eq!(
        call(&app, "POST", &code_path, &other, Value::Null).await.0,
        403
    );
    let (status, invitation) = call(&app, "POST", &code_path, &owner, Value::Null).await;
    assert_eq!(status, 200);
    let code = invitation["code"].as_str().unwrap();
    assert!(code.starts_with("SCN-"));
    // The guest supplies no community token at all.
    let (status, guest) = call(
        &app,
        "POST",
        "/scene-invitations/join",
        "",
        json!({"code":code,"nickname":"Exterieur QA"}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(guest["scene"]["title"], "Scene privee");
    assert_eq!(guest["scene"]["room"]["id"], rid);
    let serialized = guest.to_string();
    assert!(
        !serialized.contains(host_token)
            && !serialized.contains(host["code"].as_str().unwrap())
            && !serialized.contains("guild")
    );
    let gid = guest["id"].as_str().unwrap();
    let token = guest["token"].as_str().unwrap();
    let guest_path = format!("/scene-guests/{gid}");
    assert_eq!(
        call(&app, "GET", &guest_path, token, Value::Null).await.0,
        200
    );
    assert_eq!(
        call(&app, "GET", &guest_path, host_token, Value::Null)
            .await
            .0,
        401
    );
    assert_eq!(
        call(&app, "GET", "/characters", token, Value::Null).await.0,
        401
    );
    assert_eq!(call(&app, "GET", &path, token, Value::Null).await.0, 401);
    let (status, entered) = call(
        &app,
        "POST",
        &format!("{guest_path}/room"),
        token,
        Value::Null,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(entered["room"]["id"], rid);
    assert_eq!(entered["code"], "");
    // Code rotation/revocation also revokes guest scene access, but does not close the independent room.
    assert_eq!(
        call(&app, "DELETE", &code_path, &owner, Value::Null)
            .await
            .0,
        204
    );
    assert_eq!(
        call(&app, "GET", &guest_path, token, Value::Null).await.0,
        401
    );
    assert_ne!(
        call(
            &app,
            "POST",
            "/scene-invitations/join",
            "",
            json!({"code":code,"nickname":"Autre"})
        )
        .await
        .0,
        200
    );
    assert_eq!(
        call(
            &app,
            "GET",
            &format!("/rooms/{rid}"),
            entered["token"].as_str().unwrap(),
            Value::Null
        )
        .await
        .0,
        200
    );
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("/rooms/{rid}/close"),
            host_token,
            Value::Null
        )
        .await
        .0,
        204
    );
    assert!(call(&app, "GET", &path, &owner, Value::Null).await.1["room"].is_null());
}

#[tokio::test]
async fn scene_can_create_room_automatically_and_guest_can_join_scene_without_room() {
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
    let store = &state.communities["11"].store;
    store
        .identity(&Identity {
            id: "owner".into(),
            name: "Owner".into(),
            moderator: false,
        })
        .unwrap();
    let token = store.redeem(&store.code("owner").unwrap()).unwrap();
    let app = router(state.clone());
    let (status, result) = call(
        &app,
        "POST",
        "/scenes/with-room",
        &token,
        json!({"scene":{"title":"Scene auto","private":true},"nickname":"MJ"}),
    )
    .await;
    assert_eq!(status, 200);
    let id = result["id"].as_str().unwrap();
    let room_id = result["room"]["room"]["id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            "GET",
            &format!("/scenes/{id}/room"),
            &token,
            Value::Null
        )
        .await
        .1["room"]["id"],
        room_id
    );
    assert!(result["room"]["room"]["is_host"].as_bool().unwrap());
    let (_, plain) = call(
        &app,
        "POST",
        "/scenes",
        &token,
        json!({"title":"Sans room","private":true}),
    )
    .await;
    let sid = plain["id"].as_str().unwrap();
    let (_, invite) = call(
        &app,
        "POST",
        &format!("/scenes/{sid}/invite-code"),
        &token,
        Value::Null,
    )
    .await;
    let (status, guest) = call(
        &app,
        "POST",
        "/scene-invitations/join",
        "",
        json!({"code":invite["code"],"nickname":"Invite"}),
    )
    .await;
    assert_eq!(status, 200);
    assert!(guest["scene"]["room"].is_null());
    let db = rusqlite::Connection::open(dir.path().join("dice-rooms.sqlite")).unwrap();
    db.execute(
        "UPDATE scene_invite_codes SET expires=0 WHERE sid=?1",
        [sid],
    )
    .unwrap();
    assert_eq!(
        call(
            &app,
            "GET",
            &format!("/scene-guests/{}", guest["id"].as_str().unwrap()),
            guest["token"].as_str().unwrap(),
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
            "/scene-invitations/join",
            "",
            json!({"code":invite["code"],"nickname":"Autre"})
        )
        .await
        .0,
        401
    );
}
