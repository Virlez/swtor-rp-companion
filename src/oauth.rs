//! Discord authorization code + PKCE, with a separate native-client claim ticket.
use crate::{
    community::{snowflake, AppState, Community},
    model::Identity,
    store::{now, OAuthGrant},
};
use anyhow::{ensure, Context, Result};
use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{distributions::Alphanumeric, Rng};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const PENDING_SECONDS: i64 = 300;
const MAX_PENDING: usize = 128;
const SCOPE: &str = "identify guilds.members.read";
fn random() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(64)
        .map(char::from)
        .collect()
}
fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn valid_ticket(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[derive(Serialize, Deserialize)]
struct Credentials {
    access: String,
    refresh: String,
    expires: i64,
}
#[derive(Deserialize)]
struct DiscordToken {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
    scope: String,
    token_type: String,
}
impl DiscordToken {
    fn credential(self) -> Result<Credentials> {
        ensure!(
            self.token_type.eq_ignore_ascii_case("bearer")
                && self.expires_in > 0
                && self.expires_in <= 31 * 86400
                && !self.access_token.is_empty()
                && self.access_token.len() <= 4096
                && !self.refresh_token.is_empty()
                && self.refresh_token.len() <= 4096
                && SCOPE
                    .split_whitespace()
                    .all(|x| self.scope.split_whitespace().any(|s| s == x)),
            "Autorisation Discord incomplète"
        );
        Ok(Credentials {
            access: self.access_token,
            refresh: self.refresh_token,
            expires: now() + self.expires_in,
        })
    }
}
struct Ready {
    user: Identity,
    credentials: Credentials,
    guilds: Vec<String>,
}
enum Phase {
    Waiting { state: String, verifier: String },
    Exchange,
    Ready(Ready),
    Failed,
}
struct Pending {
    expires: i64,
    phase: Phase,
}
struct Limit {
    at: Instant,
    count: u32,
}
pub struct OAuthService {
    app: String,
    secret: String,
    redirect: String,
    key: aead::LessSafeKey,
    http: reqwest::Client,
    provider: String,
    pending: Mutex<HashMap<String, Pending>>,
    busy: Mutex<HashSet<String>>,
    starts: Mutex<Limit>,
}
impl OAuthService {
    pub fn new(app: &str, secret: &str, redirect: &str, storage_key: &str) -> Result<Self> {
        let uri = reqwest::Url::parse(redirect).context("Redirect URI OAuth invalide")?;
        ensure!(
            snowflake(app)
                && !secret.trim().is_empty()
                && secret.len() <= 512
                && uri.scheme() == "https"
                && uri.host_str().is_some()
                && uri.username().is_empty()
                && uri.password().is_none()
                && uri.path() == "/auth/oauth/callback"
                && uri.query().is_none()
                && uri.fragment().is_none(),
            "Configuration OAuth invalide"
        );
        let raw = hex::decode(storage_key).context("Clé de stockage OAuth invalide")?;
        let key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, &raw)
                .map_err(|_| anyhow::anyhow!("Clé OAuth : 32 octets hexadécimaux requis"))?,
        );
        Ok(Self {
            app: app.into(),
            secret: secret.into(),
            redirect: redirect.into(),
            key,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            provider: "https://discord.com/api/v10".into(),
            pending: Mutex::default(),
            busy: Mutex::default(),
            starts: Mutex::new(Limit {
                at: Instant::now(),
                count: 0,
            }),
        })
    }
    pub fn from_env() -> Result<Option<Self>> {
        let values = [
            "DISCORD_OAUTH_CLIENT_ID",
            "DISCORD_OAUTH_CLIENT_SECRET",
            "NEXUS_OAUTH_REDIRECT_URI",
            "NEXUS_OAUTH_STORAGE_KEY",
        ]
        .map(|n| std::env::var(n).ok());
        if values.iter().all(Option::is_none) {
            return Ok(None);
        }
        ensure!(
            values.iter().all(Option::is_some),
            "Configuration OAuth incomplète : quatre variables requises"
        );
        Ok(Some(Self::new(
            values[0].as_deref().unwrap(),
            values[1].as_deref().unwrap(),
            values[2].as_deref().unwrap(),
            values[3].as_deref().unwrap(),
        )?))
    }
    fn encrypt(&self, guild: &str, uid: &str, c: &Credentials) -> Result<String> {
        let mut nonce = [0u8; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("Aléatoire indisponible"))?;
        let mut data = serde_json::to_vec(c)?;
        let aad = format!("nexus-oauth:v1:{guild}:{uid}");
        self.key
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(aad.as_bytes()),
                &mut data,
            )
            .map_err(|_| anyhow::anyhow!("Chiffrement impossible"))?;
        let mut sealed = nonce.to_vec();
        sealed.extend(data);
        Ok(hex::encode(sealed))
    }
    fn decrypt(&self, guild: &str, uid: &str, value: &str) -> Result<Credentials> {
        let mut data = hex::decode(value)?;
        ensure!(data.len() > 28, "Identifiants OAuth invalides");
        let nonce: [u8; 12] = data.drain(..12).collect::<Vec<_>>().try_into().unwrap();
        let aad = format!("nexus-oauth:v1:{guild}:{uid}");
        let plain = self
            .key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(aad.as_bytes()),
                &mut data,
            )
            .map_err(|_| anyhow::anyhow!("Identifiants OAuth invalides"))?;
        Ok(serde_json::from_slice(plain)?)
    }
    fn start(&self) -> Result<Value> {
        let mut limit = self
            .starts
            .lock()
            .map_err(|_| anyhow::anyhow!("Service indisponible"))?;
        if limit.at.elapsed() >= Duration::from_secs(60) {
            *limit = Limit {
                at: Instant::now(),
                count: 0,
            };
        }
        ensure!(limit.count < 60, "Trop de tentatives de connexion");
        limit.count += 1;
        drop(limit);
        let ticket = random();
        let state = random();
        let verifier = random();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| anyhow::anyhow!("Service indisponible"))?;
        pending.retain(|_, p| p.expires > now());
        ensure!(
            pending.len() < MAX_PENDING,
            "Trop de connexions simultanées"
        );
        pending.insert(
            hash(&ticket),
            Pending {
                expires: now() + PENDING_SECONDS,
                phase: Phase::Waiting {
                    state: hash(&state),
                    verifier,
                },
            },
        );
        let mut u = reqwest::Url::parse("https://discord.com/oauth2/authorize")?;
        u.query_pairs_mut().extend_pairs([
            ("client_id", self.app.as_str()),
            ("response_type", "code"),
            ("redirect_uri", &self.redirect),
            ("scope", SCOPE),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        Ok(json!({"url":u.as_str(),"ticket":ticket,"expires":now()+PENDING_SECONDS}))
    }
    fn begin_callback(&self, state: &str) -> Option<(String, String)> {
        if !valid_ticket(state) {
            return None;
        }
        let sh = hash(state);
        let mut p = self.pending.lock().ok()?;
        p.retain(|_, x| x.expires > now());
        let (ticket, entry) = p
            .iter_mut()
            .find(|(_, x)| matches!(&x.phase,Phase::Waiting{state,..} if state==&sh))?;
        if let Phase::Waiting { verifier, .. } =
            std::mem::replace(&mut entry.phase, Phase::Exchange)
        {
            Some((ticket.clone(), verifier))
        } else {
            None
        }
    }
    fn finish_callback(&self, ticket: &str, result: Option<Ready>) {
        if let Ok(mut p) = self.pending.lock() {
            if let Some(entry) = p.get_mut(ticket) {
                if entry.expires > now() && matches!(entry.phase, Phase::Exchange) {
                    entry.phase = result.map(Phase::Ready).unwrap_or(Phase::Failed);
                }
            }
        }
    }
    async fn exchange(
        &self,
        pairs: &[(&str, &str)],
    ) -> std::result::Result<Credentials, ProviderError> {
        let r = self
            .http
            .post(format!("{}/oauth2/token", self.provider))
            .basic_auth(&self.app, Some(&self.secret))
            .form(pairs)
            .send()
            .await
            .map_err(|_| ProviderError::Temporary)?;
        let status = r.status();
        if status == reqwest::StatusCode::BAD_REQUEST || status == reqwest::StatusCode::UNAUTHORIZED
        {
            return Err(ProviderError::Denied);
        }
        if !status.is_success() {
            return Err(ProviderError::Temporary);
        }
        r.json::<DiscordToken>()
            .await
            .map_err(|_| ProviderError::Temporary)?
            .credential()
            .map_err(|_| ProviderError::Denied)
    }
    async fn identity(&self, c: &Credentials) -> std::result::Result<Identity, ProviderError> {
        #[derive(Deserialize)]
        struct User {
            id: String,
            username: String,
            global_name: Option<String>,
        }
        let r = self
            .http
            .get(format!("{}/users/@me", self.provider))
            .bearer_auth(&c.access)
            .send()
            .await
            .map_err(|_| ProviderError::Temporary)?;
        if r.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ProviderError::Denied);
        }
        if !r.status().is_success() {
            return Err(ProviderError::Temporary);
        }
        let u = r
            .json::<User>()
            .await
            .map_err(|_| ProviderError::Temporary)?;
        if !snowflake(&u.id) {
            return Err(ProviderError::Denied);
        }
        let name = u
            .global_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(u.username)
            .chars()
            .take(100)
            .collect();
        Ok(Identity {
            id: u.id,
            name,
            moderator: false,
        })
    }
    async fn member(
        &self,
        c: &Credentials,
        guild: &str,
    ) -> std::result::Result<bool, ProviderError> {
        if !snowflake(guild) {
            return Ok(false);
        }
        let r = self
            .http
            .get(format!("{}/users/@me/guilds/{guild}/member", self.provider))
            .bearer_auth(&c.access)
            .send()
            .await
            .map_err(|_| ProviderError::Temporary)?;
        match r.status().as_u16() {
            200 => Ok(true),
            403 | 404 => Ok(false),
            401 => Err(ProviderError::Denied),
            _ => Err(ProviderError::Temporary),
        }
    }
    async fn authorize(&self, code: &str, verifier: &str, s: &AppState) -> Option<Ready> {
        let c = self
            .exchange(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &self.redirect),
                ("code_verifier", verifier),
            ])
            .await
            .ok()?;
        let user = self.identity(&c).await.ok()?;
        let mut guilds = vec![];
        for id in s.communities.keys() {
            if self.member(&c, id).await.ok()? {
                guilds.push(id.clone());
            }
        }
        guilds.sort();
        if guilds.is_empty() {
            return None;
        }
        Some(Ready {
            user,
            credentials: c,
            guilds,
        })
    }
    fn acquire(&self, device: &str) -> Option<Lease<'_>> {
        let key = hash(device);
        let mut busy = self.busy.lock().ok()?;
        if busy.len() >= 128 || !busy.insert(key.clone()) {
            return None;
        }
        Some(Lease {
            key,
            mutex: &self.busy,
        })
    }
}
struct Lease<'a> {
    key: String,
    mutex: &'a Mutex<HashSet<String>>,
}
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        if let Ok(mut set) = self.mutex.lock() {
            set.remove(&self.key);
        }
    }
}
enum ProviderError {
    Denied,
    Temporary,
}
fn reject(code: StatusCode, text: &str) -> Response {
    (
        code,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"error":text})),
    )
        .into_response()
}
fn ok(v: Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(v)).into_response()
}
fn disabled() -> Response {
    reject(
        StatusCode::NOT_FOUND,
        "Connexion OAuth indisponible ; utilise /lier",
    )
}
fn unauthorized() -> Response {
    reject(
        StatusCode::UNAUTHORIZED,
        "Connexion Discord expirée ou révoquée",
    )
}
fn temporary() -> Response {
    reject(
        StatusCode::SERVICE_UNAVAILABLE,
        "Discord momentanément indisponible ; réessaie",
    )
}
fn callback_page(success: bool) -> Response {
    let (status, title, body) = if success {
        (
            StatusCode::OK,
            "Connexion autorisée",
            "Reviens dans Nexus RP pour choisir ta communauté. Tu peux fermer cet onglet.",
        )
    } else {
        (
            StatusCode::BAD_REQUEST,
            "Connexion non terminée",
            "Reviens dans Nexus RP et réessaie. Vérifie ton appartenance à une communauté.",
        )
    };
    (status,[(header::CONTENT_TYPE,"text/html; charset=utf-8"),(header::CACHE_CONTROL,"no-store"),(header::REFERRER_POLICY,"no-referrer"),(header::CONTENT_SECURITY_POLICY,"default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'")], format!("<!doctype html><html lang=fr><meta charset=utf-8><meta name=viewport content='width=device-width, initial-scale=1'><title>Nexus RP</title><style>body{{background:#0d1620;color:#ebf1f7;font:18px system-ui;margin:0;padding:48px;display:grid;place-items:center;min-height:75vh}}main{{max-width:520px}}h1{{color:#e7bf7c}}small{{color:#70d6c8}}</style><main><small>NEXUS RP · DISCORD</small><h1>{title}</h1><p>{body}</p></main></html>")).into_response()
}
fn session(c: &Community, g: OAuthGrant, uid: &str) -> Value {
    json!({"token":g.token,"device":g.device,"expires":g.expires,"guild":c.guild.id,"community":c.guild.name,"user_id":uid})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    ticket: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    ticket: String,
    guild: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    device: String,
}
#[derive(Deserialize)]
struct Callback {
    state: Option<String>,
    code: Option<String>,
    error: Option<String>,
    iss: Option<String>,
}
pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/auth/oauth/start", post(start))
        .route("/auth/oauth/callback", get(callback))
        .route("/auth/oauth/poll", post(poll))
        .route("/auth/oauth/claim", post(claim))
        .route("/auth/oauth/refresh", post(refresh))
        .route("/auth/oauth/logout", post(logout))
}
async fn start(State(s): State<Arc<AppState>>) -> Response {
    let Some(o) = s.oauth.as_ref() else {
        return disabled();
    };
    match o.start() {
        Ok(v) => ok(v),
        Err(_) => reject(
            StatusCode::TOO_MANY_REQUESTS,
            "Trop de connexions ; réessaie",
        ),
    }
}
async fn callback(State(s): State<Arc<AppState>>, Query(q): Query<Callback>) -> Response {
    let Some(o) = s.oauth.as_ref() else {
        return disabled();
    };
    let Some(state) = q.state else {
        return callback_page(false);
    };
    let Some((ticket, verifier)) = o.begin_callback(&state) else {
        return callback_page(false);
    };
    let ready = if q.error.is_none()
        && q.iss
            .as_deref()
            .is_none_or(|iss| iss == "https://discord.com")
    {
        if let Some(code) = q.code.filter(|c| !c.is_empty() && c.len() <= 2048) {
            o.authorize(&code, &verifier, &s).await
        } else {
            None
        }
    } else {
        None
    };
    let success = ready.is_some();
    o.finish_callback(&ticket, ready);
    callback_page(success)
}
async fn poll(State(s): State<Arc<AppState>>, Json(t): Json<Ticket>) -> Response {
    let Some(o) = s.oauth.as_ref() else {
        return disabled();
    };
    if !valid_ticket(&t.ticket) {
        return unauthorized();
    }
    let Ok(mut p) = o.pending.lock() else {
        return temporary();
    };
    p.retain(|_, p| p.expires > now());
    let Some(entry) = p.get(&hash(&t.ticket)) else {
        return unauthorized();
    };
    match &entry.phase {
        Phase::Waiting { .. } | Phase::Exchange => ok(json!({"status":"pending"})),
        Phase::Failed => ok(json!({"status":"failed"})),
        Phase::Ready(r) => ok(
            json!({"status":"ready","guilds":r.guilds.iter().filter_map(|id|s.communities.get(id)).map(|c|json!({"id":c.guild.id,"name":c.guild.name})).collect::<Vec<_>>()}),
        ),
    }
}
async fn claim(State(s): State<Arc<AppState>>, Json(t): Json<Claim>) -> Response {
    let Some(o) = s.oauth.as_ref() else {
        return disabled();
    };
    if !valid_ticket(&t.ticket) {
        return unauthorized();
    }
    let ready = {
        let Ok(mut p) = o.pending.lock() else {
            return temporary();
        };
        p.retain(|_, p| p.expires > now());
        let key = hash(&t.ticket);
        let Some(entry) = p.get(&key) else {
            return unauthorized();
        };
        if !matches!(&entry.phase,Phase::Ready(r) if r.guilds.contains(&t.guild)) {
            return reject(
                StatusCode::FORBIDDEN,
                "Communauté non autorisée ou connexion en attente",
            );
        }
        match p.remove(&key).unwrap().phase {
            Phase::Ready(r) => r,
            _ => unreachable!(),
        }
    };
    let Some(c) = s.communities.get(&t.guild) else {
        return unauthorized();
    };
    if c.limit("oauth-claim".into(), 60).is_err() {
        return reject(StatusCode::TOO_MANY_REQUESTS, "Trop de connexions");
    }
    // Recheck at claim; the membership may have changed since browser consent.
    if !matches!(o.member(&ready.credentials, &t.guild).await, Ok(true)) {
        return unauthorized();
    }
    let Ok(encrypted) = o.encrypt(&t.guild, &ready.user.id, &ready.credentials) else {
        return temporary();
    };
    match c.store.issue_oauth(&ready.user, &encrypted) {
        Ok(g) => ok(session(c, g, &ready.user.id)),
        Err(_) => reject(
            StatusCode::FORBIDDEN,
            "Connexion indisponible ; trop d'appareils ou erreur de stockage",
        ),
    }
}
async fn refresh(State(s): State<Arc<AppState>>, Json(t): Json<Device>) -> Response {
    let Some(o) = s.oauth.as_ref() else {
        return disabled();
    };
    let Ok(c) = s.resolve(&t.device) else {
        return unauthorized();
    };
    if c.limit("oauth-refresh".into(), 120).is_err() {
        return reject(StatusCode::TOO_MANY_REQUESTS, "Trop de renouvellements");
    }
    let Some(_lease) = o.acquire(&t.device) else {
        return temporary();
    };
    let Ok(record) = c.store.oauth_device(&t.device) else {
        return unauthorized();
    };
    let Ok(mut creds) = o.decrypt(&c.guild.id, &record.uid, &record.encrypted) else {
        let _ = c.store.logout_oauth(&t.device);
        return unauthorized();
    };
    let mut membership = None;
    if creds.expires > now() + 60 {
        match o.member(&creds, &c.guild.id).await {
            Ok(m) => membership = Some(m),
            Err(ProviderError::Temporary) => return temporary(),
            Err(ProviderError::Denied) => {}
        }
    }
    let mut encrypted = record.encrypted;
    if membership.is_none() {
        creds = match o
            .exchange(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &creds.refresh),
            ])
            .await
        {
            Ok(c) => c,
            Err(ProviderError::Denied) => {
                let _ = c.store.logout_oauth(&t.device);
                return unauthorized();
            }
            Err(ProviderError::Temporary) => return temporary(),
        };
        let Ok(next) = o.encrypt(&c.guild.id, &record.uid, &creds) else {
            return temporary();
        };
        encrypted = next;
        // Persist the rotated Discord refresh token even if the membership request fails transiently.
        if c.store
            .update_oauth_provider(&t.device, &record.uid, &encrypted)
            .is_err()
        {
            return unauthorized();
        }
        match o.member(&creds, &c.guild.id).await {
            Ok(m) => membership = Some(m),
            Err(ProviderError::Temporary) => return temporary(),
            Err(ProviderError::Denied) => {
                let _ = c.store.logout_oauth(&t.device);
                return unauthorized();
            }
        }
    }
    if membership != Some(true) {
        let _ = c.store.logout_oauth(&t.device);
        return unauthorized();
    }
    match c.store.renew_oauth(&t.device, &record.uid, &encrypted) {
        Ok(g) => ok(session(c, g, &record.uid)),
        Err(_) => unauthorized(),
    }
}
async fn logout(State(s): State<Arc<AppState>>, Json(t): Json<Device>) -> Response {
    let Ok(c) = s.resolve(&t.device) else {
        return unauthorized();
    };
    let _ = c.store.logout_oauth(&t.device);
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::router, community::Guild};
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use tower::ServiceExt;
    async fn request(r: &Router, method: &str, path: &str, data: Value) -> (StatusCode, Vec<u8>) {
        let response = r
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("content-type", "application/json")
                    .body(Body::from(data.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .map(|h| h.to_str().unwrap()),
            if response.status() == StatusCode::NO_CONTENT {
                None
            } else {
                Some("no-store")
            }
        );
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, bytes.to_vec())
    }
    fn json_body(bytes: &[u8]) -> Value {
        serde_json::from_slice(bytes).unwrap()
    }
    #[tokio::test]
    async fn consent_claim_once_refresh_checks_membership_and_removal_revokes_session() {
        let member = Arc::new(AtomicBool::new(true));
        let refresh_count = Arc::new(AtomicUsize::new(0));
        let mock=Router::new()
            .route("/oauth2/token",post({let count=refresh_count.clone();move |body:String|{let count=count.clone(); async move{
                assert!(body.contains("grant_type=authorization_code") || body.contains("grant_type=refresh_token"));
                if body.contains("grant_type=refresh_token"){count.fetch_add(1,Ordering::SeqCst);}
                Json(json!({"access_token":"provider-access-fake","refresh_token":"provider-refresh-fake","expires_in":1,"scope":SCOPE,"token_type":"Bearer"}))
            }}}))
            .route("/users/@me",get(||async{Json(json!({"id":"789","username":"Pilot","global_name":null}))}))
            .route("/users/@me/guilds/{id}/member",get({let member=member.clone();move |axum::extract::Path(id):axum::extract::Path<String>|{let member=member.clone();async move{if id=="123" && member.load(Ordering::SeqCst){StatusCode::OK}else{StatusCode::NOT_FOUND}}}}));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", l.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(l, mock).await.unwrap() });
        let dir = tempfile::tempdir().unwrap();
        let mut state = AppState::open(
            dir.path(),
            vec![
                Guild {
                    id: "123".into(),
                    name: "A".into(),
                    roles: vec![],
                },
                Guild {
                    id: "456".into(),
                    name: "B".into(),
                    roles: vec![],
                },
            ],
            "00".repeat(32),
            &dir.path().join("legacy.sqlite"),
            None,
        )
        .unwrap();
        let mut oauth = OAuthService::new(
            "123",
            "fake",
            "https://nexus.example/auth/oauth/callback",
            &"ab".repeat(32),
        )
        .unwrap();
        oauth.provider = origin;
        let c = Credentials {
            access: "provider-access-fake".into(),
            refresh: "provider-refresh-fake".into(),
            expires: now() + 1,
        };
        let encrypted = oauth.encrypt("123", "789", &c).unwrap();
        assert!(!encrypted.contains(&c.access));
        assert!(oauth.decrypt("456", "789", &encrypted).is_err());
        assert!(oauth.decrypt("123", "000", &encrypted).is_err());
        assert_eq!(
            oauth.decrypt("123", "789", &encrypted).unwrap().refresh,
            c.refresh
        );
        state.oauth = Some(oauth);
        let state = Arc::new(state);
        let app = router(state.clone());
        let (_, start) = request(&app, "POST", "/auth/oauth/start", json!({})).await;
        let data = json_body(&start);
        let ticket = data["ticket"].as_str().unwrap();
        let url = reqwest::Url::parse(data["url"].as_str().unwrap()).unwrap();
        let oauth_state = url.query_pairs().find(|(k, _)| k == "state").unwrap().1;
        let (bad, _) = request(
            &app,
            "GET",
            "/auth/oauth/callback?state=unknown&code=mock",
            Value::Null,
        )
        .await;
        assert_eq!(bad, StatusCode::BAD_REQUEST);
        let callback = format!(
            "/auth/oauth/callback?state={oauth_state}&code=mock&iss=https%3A%2F%2Fdiscord.com"
        );
        let (status, page) = request(&app, "GET", &callback, Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        let page = String::from_utf8(page).unwrap();
        assert!(!page.contains(ticket));
        assert!(!page.contains("provider-access-fake"));
        assert_eq!(
            request(&app, "GET", &callback, Value::Null).await.0,
            StatusCode::BAD_REQUEST
        );
        let (_, poll) = request(&app, "POST", "/auth/oauth/poll", json!({"ticket":ticket})).await;
        assert_eq!(json_body(&poll)["guilds"], json!([{"id":"123","name":"A"}]));
        assert_eq!(
            request(
                &app,
                "POST",
                "/auth/oauth/claim",
                json!({"ticket":ticket,"guild":"456"})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        let (status, grant) = request(
            &app,
            "POST",
            "/auth/oauth/claim",
            json!({"ticket":ticket,"guild":"123"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let grant = json_body(&grant);
        let token = grant["token"].as_str().unwrap();
        let device = grant["device"].as_str().unwrap();
        assert!(state.communities["123"].store.authenticate(token).is_ok());
        assert!(state.communities["456"].store.authenticate(token).is_err());
        assert!(!grant.to_string().contains("provider-refresh-fake"));
        assert_eq!(
            request(
                &app,
                "POST",
                "/auth/oauth/claim",
                json!({"ticket":ticket,"guild":"123"})
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
        let (status, renewed) = request(
            &app,
            "POST",
            "/auth/oauth/refresh",
            json!({"device":device}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let renewed = json_body(&renewed);
        let next = renewed["token"].as_str().unwrap();
        assert_ne!(token, next);
        assert!(state.communities["123"].store.authenticate(token).is_err());
        assert!(refresh_count.load(Ordering::SeqCst) > 0);
        member.store(false, Ordering::SeqCst);
        assert_eq!(
            request(
                &app,
                "POST",
                "/auth/oauth/refresh",
                json!({"device":device})
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
        assert!(state.communities["123"].store.authenticate(next).is_err());
        assert!(state.communities["123"].store.oauth_device(device).is_err());
        server.abort();
    }
}
