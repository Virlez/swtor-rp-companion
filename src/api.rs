use crate::{
    model::*,
    rooms::{
        RoomAccess, RoomStore, SceneAccessInfo, SceneGuest, SceneGuestAccess, SceneGuestPlace,
        SceneGuestView, SceneInviteCode,
    },
    store::Store,
};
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
    if let Some(invalid) = error.downcast_ref::<crate::rooms::InvalidSceneGuest>() {
        return (StatusCode::UNAUTHORIZED, invalid.to_string());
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
        .route("/scenes/with-room", post(create_scene_with_room))
        .route(
            "/scenes/{id}/room",
            get(scene_room)
                .put(attach_scene_room)
                .delete(unlink_scene_room),
        )
        .route("/scenes/{id}/room/join", post(join_scene_room))
        .route(
            "/scenes/{id}/invite-code",
            post(issue_scene_code).delete(revoke_scene_code),
        )
        .route("/scene-invitations/join", post(join_guest_scene))
        .route(
            "/scene-guests/{id}",
            get(guest_scene).delete(leave_guest_scene),
        )
        .route("/scene-guests/{id}/room", post(join_guest_room))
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

fn room_service(state: &AppState) -> Result<&RoomStore> {
    state
        .rooms
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Rooms indisponibles").into())
}
fn organizer(s: &Session, id: &str) -> Result<()> {
    let scene = s.store.scene(&s.uid, id)?;
    if scene.owner != s.uid {
        return Err(anyhow::anyhow!(UserMessage("Réservé à l’organisateur.")).into());
    }
    Ok(())
}
fn scene_info(rooms: &RoomStore, guild: &str, id: &str) -> Result<SceneAccessInfo> {
    Ok(SceneAccessInfo {
        room: rooms.scene_link(guild, id)?,
        guests: rooms.scene_guest_names(guild, id)?,
    })
}
async fn scene_room(
    s: Session,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<SceneAccessInfo>> {
    s.store.scene(&s.uid, &id)?;
    Ok(Json(scene_info(room_service(&state)?, &s.guild, &id)?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneRoomLink {
    room_id: String,
    room_token: String,
}
async fn attach_scene_room(
    s: Session,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(link): Json<SceneRoomLink>,
) -> Result<Json<SceneAccessInfo>> {
    organizer(&s, &id)?;
    let rooms = room_service(&state)?;
    rooms.attach_scene(&s.guild, &id, &link.room_id, &link.room_token)?;
    Ok(Json(scene_info(rooms, &s.guild, &id)?))
}
async fn unlink_scene_room(
    s: Session,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<SceneAccessInfo>> {
    organizer(&s, &id)?;
    let rooms = room_service(&state)?;
    rooms.unlink_scene(&s.guild, &id)?;
    Ok(Json(scene_info(rooms, &s.guild, &id)?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomNickname {
    nickname: String,
}
async fn join_scene_room(
    s: Session,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(n): Json<RoomNickname>,
) -> Result<Json<RoomAccess>> {
    s.store.scene(&s.uid, &id)?;
    Ok(Json(room_service(&state)?.join_linked_scene(
        &s.guild,
        &id,
        &n.nickname,
    )?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneWithRoom {
    scene: Scene,
    nickname: String,
}
async fn create_scene_with_room(
    s: Session,
    State(state): State<Arc<AppState>>,
    Json(input): Json<SceneWithRoom>,
) -> Result<Json<Value>> {
    let rooms = room_service(&state)?;
    let name = input
        .scene
        .title
        .trim()
        .chars()
        .take(80)
        .collect::<String>();
    let access = rooms.create(&name, &input.nickname)?;
    let sid = match s.store.create_scene(&s.uid, &input.scene) {
        Ok(id) => id,
        Err(e) => {
            if let Ok(host) = rooms.authenticate(&access.room.id, &access.token) {
                let _ = rooms.close(&access.room.id, &host);
            }
            return Err(e.into());
        }
    };
    if let Err(e) = rooms.attach_scene(&s.guild, &sid, &access.room.id, &access.token) {
        if let Ok(host) = rooms.authenticate(&access.room.id, &access.token) {
            let _ = rooms.close(&access.room.id, &host);
        }
        s.store.rollback_new_scene(&s.uid, &sid)?;
        return Err(e.into());
    }
    Ok(Json(json!({"id":sid,"room":access})))
}

async fn issue_scene_code(
    s: Session,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<SceneInviteCode>> {
    organizer(&s, &id)?;
    Ok(Json(
        room_service(&state)?.create_scene_code(&s.guild, &id)?,
    ))
}
async fn revoke_scene_code(
    s: Session,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    organizer(&s, &id)?;
    room_service(&state)?.revoke_scene_code(&s.guild, &id)?;
    Ok(StatusCode::NO_CONTENT)
}
fn guest_token(headers: &axum::http::HeaderMap) -> Result<&str> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| anyhow::anyhow!(crate::rooms::InvalidSceneGuest).into())
}
fn guest_view(state: &AppState, guest: &SceneGuest) -> Result<SceneGuestView> {
    let community = state
        .communities
        .get(&guest.guild)
        .ok_or_else(|| anyhow::anyhow!(crate::rooms::InvalidSceneGuest))?;
    let scene = community.store.scene_for_guest(&guest.sid)?;
    let place = if let Some(pid) = &scene.place_id {
        let p = community.store.place(&scene.owner, pid)?;
        Some(SceneGuestPlace {
            name: p.name,
            description: p.description,
            menu: p.menu,
        })
    } else {
        None
    };
    let info = scene_info(room_service(state)?, &guest.guild, &guest.sid)?;
    Ok(SceneGuestView {
        title: scene.title,
        description: scene.description,
        place,
        participants: scene.participants.iter().map(|p| p.name.clone()).collect(),
        guests: info.guests,
        room: info.room,
    })
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneGuestJoin {
    code: String,
    nickname: String,
}
async fn join_guest_scene(
    State(state): State<Arc<AppState>>,
    Json(input): Json<SceneGuestJoin>,
) -> Result<Json<SceneGuestAccess>> {
    let rooms = room_service(&state)?;
    let (guest, token) = rooms.join_scene_guest(&input.code, &input.nickname)?;
    let scene = match guest_view(&state, &guest) {
        Ok(v) => v,
        Err(e) => {
            let _ = rooms.leave_scene_guest(&guest.id);
            return Err(e);
        }
    };
    Ok(Json(SceneGuestAccess {
        id: guest.id,
        token,
        expires: guest.expires,
        scene,
    }))
}
async fn guest_scene(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Json<SceneGuestView>> {
    let guest = room_service(&state)?.authenticate_scene_guest(&id, guest_token(&headers)?)?;
    Ok(Json(guest_view(&state, &guest)?))
}
async fn leave_guest_scene(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<StatusCode> {
    let rooms = room_service(&state)?;
    let guest = rooms.authenticate_scene_guest(&id, guest_token(&headers)?)?;
    rooms.leave_scene_guest(&guest.id)?;
    Ok(StatusCode::NO_CONTENT)
}
async fn join_guest_room(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Json<RoomAccess>> {
    let rooms = room_service(&state)?;
    let secret = guest_token(&headers)?;
    let guest = rooms.authenticate_scene_guest(&id, secret)?;
    guest_view(&state, &guest)?;
    Ok(Json(rooms.join_linked_scene_guest(&guest, secret)?))
}
