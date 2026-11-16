use crate::{model::*, store::Store};
use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub struct AppState {
    pub store: Store,
    pub demo: bool,
    pub discord_key: Option<String>,
    pub guild_id: String,
    pub mod_roles: Vec<String>,
}
pub struct ApiError(anyhow::Error);
impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        Self(e)
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            StatusCode::FORBIDDEN,
            Json(json!({"error":self.0.to_string()})),
        )
            .into_response()
    }
}
type Result<T> = std::result::Result<T, ApiError>;

fn uid(s: &AppState, h: &HeaderMap) -> Result<String> {
    let token = h
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| anyhow::anyhow!("Connexion nécessaire"))?;
    Ok(s.store.authenticate(token)?)
}

pub fn router(state: Arc<AppState>) -> Router {
    let mut r = Router::new()
        .route("/health", get(health))
        .route("/auth/redeem", post(redeem))
        .route("/auth/logout", post(logout))
        .route("/me", get(me))
        .route("/characters", get(characters).post(save_character))
        .route("/characters/{id}", put(update_character))
        .route("/characters/{id}/moderate", post(moderate))
        .route("/places", get(places).post(save_place))
        .route("/places/{id}", put(update_place))
        .route("/places/{id}/managers", post(manager))
        .route("/scenes", get(scenes).post(create_scene))
        .route("/scenes/{id}", get(scene))
        .route("/scenes/{id}/invite", post(invite))
        .route("/scenes/{id}/join", post(join))
        .route("/presence/leave", post(leave))
        .route("/discord/interactions", post(crate::discord::endpoint));
    if state.demo {
        r = r.route("/auth/demo", post(demo));
    }
    r.layer(DefaultBodyLimit::max(64 * 1024)).with_state(state)
}
async fn health(State(s): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({"status":"ok","demo":s.demo}))
}
#[derive(Deserialize)]
struct Code {
    code: String,
}
async fn redeem(State(s): State<Arc<AppState>>, Json(c): Json<Code>) -> Result<Json<Value>> {
    Ok(Json(json!({"token":s.store.redeem(&c.code)?})))
}
async fn demo(State(s): State<Arc<AppState>>) -> Result<Json<Value>> {
    Ok(Json(
        json!({"token":s.store.redeem(&s.store.code("demo")?)?}),
    ))
}
async fn logout(State(s): State<Arc<AppState>>, h: HeaderMap) -> Result<StatusCode> {
    uid(&s, &h)?;
    s.store.logout(
        h["authorization"]
            .to_str()
            .unwrap_or_default()
            .trim_start_matches("Bearer "),
    )?;
    Ok(StatusCode::NO_CONTENT)
}
async fn me(State(s): State<Arc<AppState>>, h: HeaderMap) -> Result<Json<Identity>> {
    Ok(Json(s.store.user(&uid(&s, &h)?)?))
}
async fn characters(State(s): State<Arc<AppState>>, h: HeaderMap) -> Result<Json<Vec<Character>>> {
    Ok(Json(s.store.characters(&uid(&s, &h)?)?))
}
async fn save_character(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Json(c): Json<Character>,
) -> Result<Json<Value>> {
    Ok(Json(
        json!({"id":s.store.save_character(&uid(&s,&h)?,&c,None)?}),
    ))
}
async fn update_character(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(c): Json<Character>,
) -> Result<Json<Value>> {
    Ok(Json(
        json!({"id":s.store.save_character(&uid(&s,&h)?,&c,Some(&id))?}),
    ))
}
#[derive(Deserialize)]
struct Moderation {
    hidden: bool,
    reason: String,
}
async fn moderate(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(m): Json<Moderation>,
) -> Result<StatusCode> {
    s.store.moderate(&uid(&s, &h)?, &id, m.hidden, &m.reason)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn places(State(s): State<Arc<AppState>>, h: HeaderMap) -> Result<Json<Vec<Place>>> {
    Ok(Json(s.store.places(&uid(&s, &h)?)?))
}
async fn save_place(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Json(p): Json<Place>,
) -> Result<Json<Value>> {
    Ok(Json(
        json!({"id":s.store.save_place(&uid(&s,&h)?,&p,None)?}),
    ))
}
async fn update_place(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(p): Json<Place>,
) -> Result<Json<Value>> {
    Ok(Json(
        json!({"id":s.store.save_place(&uid(&s,&h)?,&p,Some(&id))?}),
    ))
}
#[derive(Deserialize)]
struct Guest {
    user_id: String,
}
async fn manager(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(g): Json<Guest>,
) -> Result<StatusCode> {
    s.store.manager(&uid(&s, &h)?, &id, &g.user_id)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn scenes(State(s): State<Arc<AppState>>, h: HeaderMap) -> Result<Json<Vec<Scene>>> {
    Ok(Json(s.store.scenes(&uid(&s, &h)?)?))
}
async fn scene(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Scene>> {
    Ok(Json(s.store.scene(&uid(&s, &h)?, &id)?))
}
async fn create_scene(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Json(c): Json<Scene>,
) -> Result<Json<Value>> {
    Ok(Json(json!({"id":s.store.create_scene(&uid(&s,&h)?,&c)?})))
}
async fn invite(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(g): Json<Guest>,
) -> Result<StatusCode> {
    s.store.invite(&uid(&s, &h)?, &id, &g.user_id)?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
struct Presence {
    character_id: String,
}
async fn join(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(p): Json<Presence>,
) -> Result<StatusCode> {
    s.store.join(&uid(&s, &h)?, &id, &p.character_id)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn leave(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Json(p): Json<Presence>,
) -> Result<StatusCode> {
    s.store.leave(&uid(&s, &h)?, &p.character_id)?;
    Ok(StatusCode::NO_CONTENT)
}
