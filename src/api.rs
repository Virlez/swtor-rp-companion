use crate::{model::*, store::Store};
use axum::{
    extract::{DefaultBodyLimit, FromRequestParts, Path, Query, State},
    http::{request::Parts, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub use crate::community::AppState;
pub(crate) struct ApiError(pub(crate) anyhow::Error);

pub(crate) fn public_error(error: &anyhow::Error) -> (StatusCode, String) {
    if let Some(msg) = error.downcast_ref::<UserMessage>() {
        return (StatusCode::FORBIDDEN, msg.to_string());
    }
    if let Some(limit) = error.downcast_ref::<crate::community::RateLimited>() {
        return (StatusCode::TOO_MANY_REQUESTS, limit.to_string());
    }
    if let Some(invalid) = error.downcast_ref::<crate::rooms::InvalidSession>() {
        return (StatusCode::UNAUTHORIZED, invalid.to_string());
    }
    let reference = uuid::Uuid::new_v4();
    let category = if error.is::<rusqlite::Error>() {
        "sqlite"
    } else {
        "internal"
    };
    eprintln!("nexus error {reference} {category}");
    (
        StatusCode::SERVICE_UNAVAILABLE,
        format!("Service indisponible. Référence {reference}"),
    )
}
impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        Self(e)
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (code, message) = public_error(&self.0);
        let mut response = (code, Json(json!({"error":message}))).into_response();
        if code == StatusCode::TOO_MANY_REQUESTS {
            response.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from_static("60"),
            );
        }
        response
    }
}
type Result<T> = std::result::Result<T, ApiError>;

struct Session {
    store: Store,
    uid: String,
    token: String,
    guild: String,
    name: String,
}
impl FromRequestParts<Arc<AppState>> for Session {
    type Rejection = StatusCode;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> std::result::Result<Self, StatusCode> {
        let token = parts
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let c = state.resolve(token).map_err(|_| StatusCode::UNAUTHORIZED)?;
        if parts.uri.query().is_some()
            && !(parts.method == axum::http::Method::GET
                && matches!(
                    parts.uri.path(),
                    "/characters" | "/characters/exact" | "/places" | "/scenes"
                ))
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        if parts
            .headers
            .get("x-guild-id")
            .is_some_and(|id| id != c.guild.id.as_str())
        {
            return Err(StatusCode::FORBIDDEN);
        }
        let uid = c.store.authenticate(token).map_err(|e| {
            if e.is::<UserMessage>() {
                StatusCode::UNAUTHORIZED
            } else {
                public_error(&e).0
            }
        })?;
        if parts.method == axum::http::Method::GET {
            c.limit(format!("read:{uid}"), 180)
                .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
        } else if parts.uri.path() != "/auth/logout" {
            c.limit(format!("write:{uid}"), 60)
                .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
        }
        Ok(Self {
            store: c.store.clone(),
            uid,
            token: token.into(),
            guild: c.guild.id.clone(),
            name: c.guild.name.clone(),
        })
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    let mut r = Router::new()
        .route("/health", get(health))
        .route("/auth/redeem", post(redeem))
        .route("/auth/logout", post(logout))
        .route("/me", get(me))
        .route("/characters", get(characters).post(save_character))
        .route("/characters/mine", get(mine))
        .route("/characters/exact", get(exact))
        .route("/characters/{id}", get(detail).put(update_character))
        .route("/places", get(places))
        .route("/places/{id}", get(place).put(update_place))
        .route("/scenes", get(scenes).post(create_scene))
        .route("/scenes/{id}", get(scene))
        .route("/scenes/{id}/invite", post(invite))
        .route("/scenes/{id}/join", post(join))
        .route("/presence/leave", post(leave))
        .route("/discord/interactions", post(crate::discord::endpoint));
    if state.demo {
        r = r.route("/auth/demo", post(demo));
    }
    r = r
        .merge(crate::rooms_api::routes())
        .merge(crate::oauth::routes());
    r.layer(DefaultBodyLimit::max(64 * 1024)).with_state(state)
}
async fn health(State(s): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({"status":"ok","demo":s.demo}))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Code {
    code: String,
}
async fn redeem(State(s): State<Arc<AppState>>, Json(c): Json<Code>) -> Result<Json<Value>> {
    let community = s.resolve(&c.code)?;
    community.limit("login".into(), 60)?;
    let token = community.store.redeem(&c.code)?;
    Ok(Json(
        json!({"token":token,"guild":community.guild.id,"community":community.guild.name,"expires":crate::store::now()+86400}),
    ))
}
async fn demo(State(s): State<Arc<AppState>>) -> Result<Json<Value>> {
    Ok(Json(
        json!({"token":s.communities["demo"].store.redeem(&s.communities["demo"].store.code("demo")?)?}),
    ))
}
async fn logout(s: Session) -> Result<StatusCode> {
    s.store.logout(&s.token)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn me(s: Session) -> Result<Json<Value>> {
    let mut result = json!(s.store.user(&s.uid)?);
    result["guild"] = json!(s.guild);
    result["community"] = json!(s.name);
    Ok(Json(result))
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Search {
    q: String,
    page: u32,
}
async fn characters(s: Session, Query(search): Query<Search>) -> Result<Json<Vec<Character>>> {
    Ok(Json(s.store.directory(
        &s.uid,
        &search.q,
        search.page,
        false,
    )?))
}
async fn mine(s: Session) -> Result<Json<Vec<Character>>> {
    Ok(Json(s.store.directory(&s.uid, "", 0, true)?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exact {
    name: String,
    server: String,
}
async fn exact(s: Session, Query(q): Query<Exact>) -> Result<Json<Character>> {
    if q.server.trim().is_empty() {
        return Err(anyhow::anyhow!(UserMessage("Serveur requis")).into());
    }
    Ok(Json(s.store.character(&s.uid, None, &q.name, &q.server)?))
}
async fn detail(s: Session, Path(id): Path<String>) -> Result<Json<Character>> {
    Ok(Json(s.store.character(&s.uid, Some(&id), "", "")?))
}
async fn save_character(s: Session, Json(c): Json<Character>) -> Result<Json<Value>> {
    Ok(Json(json!({"id":s.store.save_character(&s.uid,&c,None)?})))
}
async fn update_character(
    s: Session,
    Path(id): Path<String>,
    Json(c): Json<Character>,
) -> Result<Json<Value>> {
    Ok(Json(
        json!({"id":s.store.save_character(&s.uid,&c,Some(&id))?}),
    ))
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Page {
    page: u32,
}

async fn place(s: Session, Path(id): Path<String>) -> Result<Json<Place>> {
    Ok(Json(s.store.place(&s.uid, &id)?))
}
async fn places(s: Session, Query(p): Query<Page>) -> Result<Json<Vec<Value>>> {
    // Older clients must not open the editor with empty descriptions from a summary.
    Ok(Json(
        s.store
            .places_page(&s.uid, p.page)?
            .into_iter()
            .map(|p| json!({"id":p.id,"name":p.name}))
            .collect(),
    ))
}
async fn update_place(
    s: Session,
    Path(id): Path<String>,
    Json(p): Json<Place>,
) -> Result<Json<Value>> {
    Ok(Json(json!({"id":s.store.save_place(&s.uid,&p,Some(&id))?})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Guest {
    user_id: String,
}
async fn scenes(s: Session, Query(p): Query<Page>) -> Result<Json<Vec<Value>>> {
    Ok(Json(
        s.store
            .scenes_page(&s.uid, p.page)?
            .into_iter()
            .map(|s| json!({"id":s.id,"title":s.title,"private":s.private,"locked":s.locked}))
            .collect(),
    ))
}
async fn scene(s: Session, Path(id): Path<String>) -> Result<Json<Scene>> {
    Ok(Json(s.store.scene(&s.uid, &id)?))
}
async fn create_scene(s: Session, Json(c): Json<Scene>) -> Result<Json<Value>> {
    Ok(Json(json!({"id":s.store.create_scene(&s.uid,&c)?})))
}
async fn invite(s: Session, Path(id): Path<String>, Json(g): Json<Guest>) -> Result<StatusCode> {
    s.store.invite(&s.uid, &id, &g.user_id)?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Presence {
    character_id: String,
}
async fn join(s: Session, Path(id): Path<String>, Json(p): Json<Presence>) -> Result<StatusCode> {
    s.store.join(&s.uid, &id, &p.character_id)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn leave(s: Session, Json(p): Json<Presence>) -> Result<StatusCode> {
    s.store.leave(&s.uid, &p.character_id)?;
    Ok(StatusCode::NO_CONTENT)
}
