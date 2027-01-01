#![cfg(feature = "server")]
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use nexus_rp::{
    api::{router, AppState},
    community::{Community, Guild},
    model::*,
    store::Store,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

fn state(s: Store) -> AppState {
    let guild = Guild {
        id: "guild".into(),
        name: "Test".into(),
        roles: vec!["mod".into()],
    };
    AppState {
        communities: [("guild".into(), Community::new(guild, s))].into(),
        demo: false,
        discord_key: None,
        rooms: None,
        oauth: None,
    }
}

#[tokio::test]
async fn api_enforces_private_scene_access_and_does_not_expose_demo_login() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::community(&d.path().join("db.sqlite"), "guild", false).unwrap();
    for id in ["a", "b"] {
        s.identity(&Identity {
            id: id.into(),
            name: id.into(),
            moderator: false,
        })
        .unwrap();
    }
    let sid = s
        .create_scene(
            "a",
            &Scene {
                title: "Visible".into(),
                private: true,
                description: "SECRET".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let token = s.redeem(&s.code("b").unwrap()).unwrap();
    let app = router(Arc::new(state(s)));
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/scenes")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 65536)
        .await
        .unwrap();
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v[0]["locked"], true);
    assert!(!String::from_utf8_lossy(&bytes).contains("SECRET"));
    for path in [format!("/scenes/{sid}"), "/characters".into()] {
        let response = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/scenes/{sid}"))
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/auth/demo")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[test]
fn discord_signature_rejects_modified_body_and_old_timestamps() {
    use ed25519_dalek::{Signer, SigningKey};
    let key = SigningKey::from_bytes(&[42; 32]);
    let public = hex::encode(key.verifying_key().to_bytes());
    let body = br#"{"type":1}"#;
    let time = nexus_rp::store::now().to_string();
    let mut msg = time.as_bytes().to_vec();
    msg.extend_from_slice(body);
    let sig = hex::encode(key.sign(&msg).to_bytes());
    assert!(nexus_rp::discord::verify(&public, &sig, &time, body).is_ok());
    assert!(nexus_rp::discord::verify(&public, &sig, &time, b"different").is_err());
    assert!(nexus_rp::discord::verify(&public, &sig, "1", body).is_err());
}

#[test]
fn discord_rejects_other_guilds_and_modal_cannot_edit_someone_elses_profile() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::new(d.path().join("db")).unwrap();
    s.identity(&Identity {
        id: "a".into(),
        name: "a".into(),
        moderator: false,
    })
    .unwrap();
    let cid = s
        .save_character(
            "a",
            &Character {
                name: "A".into(),
                server: "S".into(),
                ..Default::default()
            },
            None,
        )
        .unwrap();
    let state = state(s);
    let mut v = json!({"type":5,"guild_id":"other","member":{"user":{"id":"b","username":"b"},"roles":[]},"data":{"custom_id":format!("guild:character:{cid}"),"components":[{"components":[{"custom_id":"name","value":"A"},{"custom_id":"server","value":"S"},{"custom_id":"rp","value":"HACKED"}]}]}});
    assert!(nexus_rp::discord::handle(&state, &v).is_err());
    v["guild_id"] = json!("guild");
    assert!(nexus_rp::discord::handle(&state, &v).is_err());
    assert!(state.communities["guild"].store.characters("a").unwrap()[0]
        .rp
        .is_empty());
}
