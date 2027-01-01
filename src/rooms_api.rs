use crate::{
    community::AppState,
    rooms::{RoomAccess, RoomCommand, RoomEventsPage, RoomSnapshot, RoomStore, SharedRoll},
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use std::sync::Arc;

type Result<T> = std::result::Result<T, crate::api::ApiError>;

fn service(state: &AppState) -> Result<&RoomStore> {
    state
        .rooms
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Rooms indisponibles").into())
}
fn token(headers: &HeaderMap) -> Result<&str> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| anyhow::anyhow!(crate::rooms::InvalidSession).into())
}

pub(crate) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/dice/rooms", post(create))
        .route("/dice/rooms/join", post(join))
        .route("/dice/rooms/{id}", get(snapshot))
        .route("/dice/rooms/{id}/roll", post(roll))
        .route("/dice/rooms/{id}/leave", post(leave))
        .route("/dice/rooms/{id}/close", post(close))
        .route("/rooms", post(create))
        .route("/rooms/join", post(join))
        .route("/rooms/{id}", get(snapshot))
        .route("/rooms/{id}/leave", post(leave))
        .route("/rooms/{id}/close", post(close))
        .route("/rooms/{id}/events", get(events).post(event_command))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    name: String,
    nickname: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    code: String,
    nickname: String,
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct After {
    after: Option<i64>,
}

async fn create(
    State(state): State<Arc<AppState>>,
    Json(input): Json<Create>,
) -> Result<Json<RoomAccess>> {
    Ok(Json(service(&state)?.create(&input.name, &input.nickname)?))
}
async fn join(
    State(state): State<Arc<AppState>>,
    Json(input): Json<Join>,
) -> Result<Json<RoomAccess>> {
    Ok(Json(service(&state)?.join(&input.code, &input.nickname)?))
}
async fn snapshot(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(after): Query<After>,
) -> Result<Json<RoomSnapshot>> {
    let store = service(&state)?;
    let member = store.authenticate(&id, token(&headers)?)?;
    // Snapshot polling is independent from write limits. One client polls every four seconds.
    store.limit_snapshot(&member)?;
    Ok(Json(store.snapshot(&id, &member, after.after)?))
}
async fn roll(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(input): Json<SharedRoll>,
) -> Result<Json<RoomSnapshot>> {
    let store = service(&state)?;
    let secret = token(&headers)?;
    let member = store.authenticate(&id, secret)?;
    Ok(Json(store.roll(&id, secret, &member, input).await?))
}
async fn leave(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let store = service(&state)?;
    let member = store.authenticate(&id, token(&headers)?)?;
    store.leave(&id, &member)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn close(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let store = service(&state)?;
    let member = store.authenticate(&id, token(&headers)?)?;
    store.close(&id, &member)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn events(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(after): Query<After>,
) -> Result<Json<RoomEventsPage>> {
    let store = service(&state)?;
    let member = store.authenticate(&id, token(&headers)?)?;
    store.limit_snapshot(&member)?;
    Ok(Json(store.events(&id, &member, after.after)?))
}
async fn event_command(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(command): Json<RoomCommand>,
) -> Result<Json<RoomEventsPage>> {
    let store = service(&state)?;
    let secret = token(&headers)?;
    let member = store.authenticate(&id, secret)?;
    match command {
        RoomCommand::DiceRoll(roll) => {
            store.roll(&id, secret, &member, roll).await?;
        }
    }
    Ok(Json(store.events(&id, &member, None)?))
}
