use crate::{
    community::AppState,
    rooms::{RoomAccess, RoomSnapshot, RoomStore, SharedRoll},
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

struct RoomError(StatusCode, String);
impl From<anyhow::Error> for RoomError {
    fn from(error: anyhow::Error) -> Self {
        let message = if error.downcast_ref::<rusqlite::Error>().is_some() {
            "Service de room indisponible.".into()
        } else {
            error.to_string()
        };
        Self(StatusCode::FORBIDDEN, message)
    }
}
impl IntoResponse for RoomError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
type Result<T> = std::result::Result<T, RoomError>;

fn service(state: &AppState) -> Result<&RoomStore> {
    state.rooms.as_ref().ok_or_else(|| {
        RoomError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Rooms indisponibles sur cette instance.".into(),
        )
    })
}
fn token(headers: &HeaderMap) -> Result<&str> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| RoomError(StatusCode::UNAUTHORIZED, "Session de room requise.".into()))
}
fn unauthorized(_: anyhow::Error) -> RoomError {
    RoomError(
        StatusCode::UNAUTHORIZED,
        "Session de room invalide ou expirée.".into(),
    )
}

pub(crate) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/dice/rooms", post(create))
        .route("/dice/rooms/join", post(join))
        .route("/dice/rooms/{id}", get(snapshot))
        .route("/dice/rooms/{id}/roll", post(roll))
        .route("/dice/rooms/{id}/leave", post(leave))
        .route("/dice/rooms/{id}/close", post(close))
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
    let member = store
        .authenticate(&id, token(&headers)?)
        .map_err(unauthorized)?;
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
    let member = store.authenticate(&id, secret).map_err(unauthorized)?;
    Ok(Json(store.roll(&id, secret, &member, input).await?))
}
async fn leave(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let store = service(&state)?;
    let member = store
        .authenticate(&id, token(&headers)?)
        .map_err(unauthorized)?;
    store.leave(&id, &member)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn close(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let store = service(&state)?;
    let member = store
        .authenticate(&id, token(&headers)?)
        .map_err(unauthorized)?;
    store.close(&id, &member)?;
    Ok(StatusCode::NO_CONTENT)
}
