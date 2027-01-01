#![cfg(feature = "server")]
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use nexus_rp::{
    api::router,
    community::{AppState, Guild},
    oauth::OAuthService,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

async fn call(r: &axum::Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let response = r
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
#[tokio::test]
async fn oauth_start_has_separate_state_ticket_and_pkce_and_disabled_is_closed() {
    let dir = tempfile::tempdir().unwrap();
    let key = "00".repeat(32);
    let mut state = AppState::open(
        dir.path(),
        vec![Guild {
            id: "123".into(),
            name: "Test".into(),
            roles: vec![],
        }],
        key,
        &dir.path().join("legacy.sqlite"),
        None,
    )
    .unwrap();
    let disabled = router(Arc::new(
        AppState::open(
            dir.path(),
            vec![Guild {
                id: "123".into(),
                name: "Test".into(),
                roles: vec![],
            }],
            "00".repeat(32),
            &dir.path().join("legacy.sqlite"),
            None,
        )
        .unwrap(),
    ));
    assert_eq!(
        call(&disabled, "POST", "/auth/oauth/start", json!({}))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    state.oauth = Some(
        OAuthService::new(
            "123",
            "secret",
            "https://nexus.example/auth/oauth/callback",
            &"01".repeat(32),
        )
        .unwrap(),
    );
    let app = router(Arc::new(state));
    let (status, data) = call(&app, "POST", "/auth/oauth/start", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let ticket = data["ticket"].as_str().unwrap();
    let u = reqwest::Url::parse(data["url"].as_str().unwrap()).unwrap();
    let q: std::collections::HashMap<_, _> = u.query_pairs().collect();
    assert_eq!(u.host_str(), Some("discord.com"));
    assert_eq!(q["code_challenge_method"], "S256");
    assert_ne!(q["state"], ticket);
    assert!(!u.as_str().contains(ticket));
    assert_eq!(q["scope"], "identify guilds.members.read");
    assert_eq!(
        call(&app, "POST", "/auth/oauth/poll", json!({"ticket":ticket}))
            .await
            .1["status"],
        "pending"
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/auth/oauth/poll",
            json!({"ticket":q["state"]})
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_ne!(
        call(
            &app,
            "POST",
            "/auth/oauth/claim",
            json!({"ticket":ticket,"guild":"123"})
        )
        .await
        .0,
        StatusCode::OK
    );
    // Regression from the Chromium cancellation/replay tour: a refusal is final for this ticket.
    let callback = format!(
        "/auth/oauth/callback?state={}&error=access_denied&iss=https%3A%2F%2Fdiscord.com",
        q["state"]
    );
    assert_eq!(
        call(&app, "GET", &callback, Value::Null).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, "POST", "/auth/oauth/poll", json!({"ticket":ticket}))
            .await
            .1["status"],
        "failed"
    );
    assert_eq!(
        call(&app, "GET", &callback, Value::Null).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/auth/oauth/claim",
            json!({"ticket":ticket,"guild":"123"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}
