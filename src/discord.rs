//! Interactions HTTP Discord : signature Ed25519 vérifiée avant toute action.
use crate::{api::AppState, model::*, store::now};
use anyhow::{bail, ensure, Context, Result};
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn verify(public_key: &str, signature: &str, timestamp: &str, body: &[u8]) -> Result<()> {
    let t: i64 = timestamp.parse()?;
    ensure!(now().abs_diff(t) <= 300, "Interaction expirée");
    let bytes = hex::decode(public_key)?;
    let key = VerifyingKey::from_bytes(bytes.as_slice().try_into()?)?;
    let sig = Signature::from_slice(&hex::decode(signature)?)?;
    let mut message = timestamp.as_bytes().to_vec();
    message.extend_from_slice(body);
    key.verify(&message, &sig)?;
    Ok(())
}

pub async fn endpoint(State(s): State<Arc<AppState>>, h: HeaderMap, body: Bytes) -> Response {
    let header = |name| h.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    let Some(key) = &s.discord_key else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if verify(
        key,
        header("x-signature-ed25519"),
        header("x-signature-timestamp"),
        &body,
    )
    .is_err()
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(v) = serde_json::from_slice::<Value>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if v["type"] == 1 {
        return Json(json!({"type":1})).into_response();
    }
    let result = handle(&s, &v).unwrap_or_else(|e| {
        reply(&format!(
            "Action impossible : {}",
            crate::api::public_error(&e).1
        ))
    });
    Json(result).into_response()
}

fn trim(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!(
            "{}… [suite dans l’application]",
            s.chars().take(n).collect::<String>()
        )
    } else {
        s.into()
    }
}
fn reply(text: &str) -> Value {
    json!({"type":4,"data":{"content":trim(text,1900),"flags":64,"allowed_mentions":{"parse":[]}}})
}
fn opt<'a>(v: &'a Value, name: &str) -> &'a Value {
    v["data"]["options"]
        .as_array()
        .and_then(|a| a.iter().find(|o| o["name"] == name))
        .map(|o| &o["value"])
        .unwrap_or(&Value::Null)
}
fn text(v: &Value, name: &str) -> String {
    opt(v, name).as_str().unwrap_or_default().trim().into()
}
fn modal(title: &str, custom_id: &str, fields: &[(&str, &str, &str, bool)]) -> Value {
    let components:Vec<Value>=fields.iter().map(|(id,label,value,multi)|json!({"type":1,"components":[{"type":4,"custom_id":id,"label":label,"style":if *multi{2}else{1},"value":value,"required":!*multi,"max_length":if *multi{3500}else{80}}]})).collect();
    json!({"type":9,"data":{"title":title,"custom_id":custom_id,"components":components}})
}
fn field(v: &Value, id: &str) -> String {
    v["data"]["components"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|r| r["components"].as_array().into_iter().flatten())
        .find(|c| c["custom_id"] == id)
        .and_then(|c| c["value"].as_str())
        .unwrap_or_default()
        .into()
}
struct Interaction {
    store: crate::store::Store,
}
fn char_find(s: &Interaction, uid: &str, input: &str, server: &str) -> Result<Character> {
    s.store.character(uid, Some(input), input, server)
}
fn place_find(s: &Interaction, uid: &str, input: &str) -> Result<Place> {
    s.store.find_place(uid, input)
}

fn list_page(v: &Value) -> Result<u32> {
    let page = opt(v, "page").as_u64().unwrap_or(1);
    ensure!((1..=100001).contains(&page), UserMessage("Page invalide"));
    Ok((page - 1) as u32)
}

fn listing(page: u32, rows: Vec<String>) -> Value {
    let next = if rows.len() == PAGE_SIZE {
        " · Page suivante avec l’option page"
    } else {
        ""
    };
    reply(&format!("Page {}{}\n{}", page + 1, next, rows.join("\n")))
}

pub fn handle(s: &AppState, v: &Value) -> Result<Value> {
    let guild_id = v["guild_id"]
        .as_str()
        .context(UserMessage("Serveur requis"))?;
    let community = s
        .communities
        .get(guild_id)
        .context(UserMessage("Serveur non inscrit"))?;
    ensure!(
        !s.demo && (v["type"] == 2 || v["type"] == 5),
        UserMessage("Interaction invalide")
    );
    let member = &v["member"];
    let user = &member["user"];
    let uid = user["id"]
        .as_str()
        .context(UserMessage("Identité Discord absente"))?;
    let roles = member["roles"].as_array();
    let admin = member["permissions"]
        .as_str()
        .and_then(|p| p.parse::<u64>().ok())
        .unwrap_or(0)
        & 8
        != 0;
    let moderator = admin
        || roles.is_some_and(|a| {
            a.iter().any(|r| {
                r.as_str()
                    .is_some_and(|r| community.guild.roles.iter().any(|m| m == r))
            })
        });
    community.limit(format!("discord:{uid}"), 60)?;
    let s = &Interaction {
        store: community.store.for_interaction(moderator),
    };
    s.store.identity(&Identity {
        id: uid.into(),
        name: member["nick"]
            .as_str()
            .or(user["global_name"].as_str())
            .or(user["username"].as_str())
            .unwrap_or("Membre")
            .into(),
        moderator: false,
    })?;
    if v["type"] == 5 {
        let custom = v["data"]["custom_id"]
            .as_str()
            .unwrap_or_default()
            .strip_prefix(&format!("{guild_id}:"))
            .context(UserMessage("Formulaire hors communauté"))?;
        if custom.starts_with("character:") {
            let cid = custom.trim_start_matches("character:");
            let c = Character {
                name: field(v, "name"),
                server: field(v, "server"),
                rp: field(v, "rp"),
                hrp: field(v, "hrp"),
                ..Default::default()
            };
            s.store
                .save_character(uid, &c, if cid.is_empty() { None } else { Some(cid) })?;
            return Ok(reply(
                "Fiche enregistrée. Publication immédiate, sauf si la modération l’a masquée.",
            ));
        }
        if custom.starts_with("place:") {
            let pid = custom.trim_start_matches("place:");
            let p = Place {
                name: field(v, "name"),
                description: field(v, "description"),
                menu: field(v, "menu"),
                ..Default::default()
            };
            s.store
                .save_place(uid, &p, if pid.is_empty() { None } else { Some(pid) })?;
            return Ok(reply("Lieu enregistré."));
        }
        bail!(UserMessage("Formulaire inconnu"))
    }
    match v["data"]["name"].as_str().unwrap_or_default(){
        "lier"=>Ok(reply(&format!("Code privé à coller dans Paramètres → Lier Discord :\n`{}`\nUsage unique, valable 5 minutes. Session de 24 h. Ne le partage pas.",s.store.code(uid)?))),
        "fiche_creer"=>Ok(modal("Créer ma fiche",&format!("{guild_id}:character:"),&[("name","Nom exact en jeu","",false),("server","Serveur","The Leviathan",false),("rp","RP : informations observables","",true),("hrp","Hors RP : contexte et limites","",true)])),
        "fiche_modifier"=>{
            let c=char_find(s,uid,&text(v,"personnage"),&text(v,"serveur"))?;
            ensure!(c.owner==uid,UserMessage("Tu peux modifier uniquement tes propres fiches"));
            ensure!(c.rp.chars().count()<=3500&&c.hrp.chars().count()<=3500,UserMessage("Fiche longue : utilise l’application pour conserver son contenu"));
            Ok(modal("Modifier ma fiche",&format!("{guild_id}:character:{}",c.id),&[("name","Nom exact en jeu",&c.name,false),("server","Serveur",&c.server,false),("rp","RP : informations observables",&c.rp,true),("hrp","Hors RP : contexte et limites",&c.hrp,true)]))
        },
        "fiche"=>{
            let c=char_find(s,uid,&text(v,"personnage"),&text(v,"serveur"))?;
            Ok(json!({"type":4,"data":{"flags":64,"allowed_mentions":{"parse":[]},"embeds":[{"title":format!("{} · {}",c.name,c.server),"description":format!("Identifiant : `{}`",c.id),"color":15581048,"fields":[{"name":"RP observable","value":trim(if c.rp.is_empty(){"Non renseigné"}else{&c.rp},950)},{"name":"Hors RP","value":trim(if c.hrp.is_empty(){"Non renseigné"}else{&c.hrp},950)}]}]}}))
        },
        "scenes"=>{
            let page=list_page(v)?;
            Ok(listing(page,s.store.scenes_page(uid,page)?.iter().map(|c|format!("{} {:.24} · `{}`",if c.private{"🔒"}else{"○"},c.title,c.id)).collect()))
        },
        "scene_creer"=>{
            let place=text(v,"lieu");
            let pid=if place.is_empty(){None}else{Some(place_find(s,uid,&place)?.id)};
            let sid=s.store.create_scene(uid,&Scene{title:text(v,"titre"),private:opt(v,"privee").as_bool().unwrap_or(false),place_id:pid,..Default::default()})?;
            Ok(reply(&format!("Scène créée : `{sid}`. Déclare ta présence avec /rp_rejoindre.")))
        },
        "scene"=>{
            let c=s.store.scene(uid,&text(v,"scene"))?;
            let people=c.participants.iter().map(|c|c.name.clone()).collect::<Vec<_>>().join(", ");
            Ok(reply(&format!("{}\n{}\nParticipants : {}",c.title,c.description,if people.is_empty(){"Personne"}else{&people})))
        },
        "rp_rejoindre"=>{
            let c=char_find(s,uid,&text(v,"personnage"),&text(v,"serveur"))?;
            s.store.join(uid,&text(v,"scene"),&c.id)?;
            Ok(reply("Présence déclarée pour 4 heures. Relance la commande pour renouveler."))
        },
        "rp_quitter"=>{
            let c=char_find(s,uid,&text(v,"personnage"),&text(v,"serveur"))?;s.store.leave(uid,&c.id)?;Ok(reply("Présence retirée."))
        },
        "scene_inviter"=>{s.store.invite(uid,&text(v,"scene"),&text(v,"membre"))?;Ok(reply("Accès accordé. Le membre peut rejoindre la scène."))},
        "lieux"=>{
            let page=list_page(v)?;
            Ok(listing(page,s.store.places_page(uid,page)?.iter().map(|p|format!("{:.24} · `{}`",p.name,p.id)).collect()))
        },
        "lieu"=>{
            let p=place_find(s,uid,&text(v,"lieu"))?;
            Ok(json!({"type":4,"data":{"flags":64,"allowed_mentions":{"parse":[]},"embeds":[{"title":p.name,"description":trim(&p.description,1800),"fields":[{"name":"Menu / informations","value":trim(if p.menu.is_empty(){"Non renseigné"}else{&p.menu},950)}]}]}}))
        },
        "lieu_creer"=>{ensure!(moderator,UserMessage("Réservé à la modération"));Ok(modal("Créer un lieu",&format!("{guild_id}:place:"),&[("name","Nom du lieu","",false),("description","Description RP","",true),("menu","Menu et informations","",true)]))},
        "lieu_modifier"=>{
            let p=place_find(s,uid,&text(v,"lieu"))?;ensure!(p.can_edit,UserMessage("Réservé au responsable du lieu"));
            ensure!(p.description.chars().count()<=3500&&p.menu.chars().count()<=3500,UserMessage("Fiche longue : utilise l’application"));
            Ok(modal("Modifier un lieu",&format!("{guild_id}:place:{}",p.id),&[("name","Nom du lieu",&p.name,false),("description","Description RP",&p.description,true),("menu","Menu et informations",&p.menu,true)]))
        },
        "lieu_responsable"=>{let p=place_find(s,uid,&text(v,"lieu"))?;s.store.manager(uid,&p.id,&text(v,"membre"))?;Ok(reply("Responsable ajouté."))},
        "revoquer"=>{ensure!(moderator,UserMessage("Réservé à la modération"));s.store.revoke_user(&text(v,"membre"))?;Ok(reply("Codes et sessions révoqués ici."))},
        "moderer"=>{s.store.moderate(uid,&text(v,"personnage"),opt(v,"masquer").as_bool().unwrap_or(true),&text(v,"motif"))?;Ok(reply("Modération enregistrée. Utilise l’identifiant pour rétablir une fiche masquée."))},
        _=>bail!(UserMessage("Commande inconnue"))
    }
}

pub fn commands() -> Value {
    fn option(name: &str, description: &str, kind: u8, required: bool) -> Value {
        json!({"name":name,"description":description,"type":kind,"required":required})
    }
    let s = |n, d| option(n, d, 3, true);
    let optional_server = || {
        option(
            "serveur",
            "Serveur du personnage en cas d’homonymie",
            3,
            false,
        )
    };
    let c = |name, description, options: Vec<Value>| json!({"name":name,"description":description,"type":1,"options":options});
    json!([
        c(
            "revoquer",
            "Révoquer les sessions et codes dans ce Discord",
            vec![option("membre", "Membre concerné", 6, true)]
        ),
        c("lier", "Lier ton application Nexus à Discord", vec![]),
        c("fiche_creer", "Créer ta fiche de personnage", vec![]),
        c(
            "fiche_modifier",
            "Modifier ta fiche",
            vec![
                s("personnage", "Nom exact ou identifiant"),
                optional_server()
            ]
        ),
        c(
            "fiche",
            "Consulter une fiche",
            vec![
                s("personnage", "Nom exact ou identifiant"),
                optional_server()
            ]
        ),
        c(
            "scenes",
            "Lister les scènes RP",
            vec![option("page", "Numéro de page à partir de 1", 4, false)]
        ),
        c(
            "scene",
            "Voir une scène et ses participants",
            vec![s("scene", "Identifiant de la scène")]
        ),
        c(
            "scene_creer",
            "Créer une scène RP",
            vec![
                s("titre", "Titre de la scène"),
                option("privee", "Accès sur invitation", 5, false),
                option("lieu", "Nom exact ou identifiant du lieu", 3, false)
            ]
        ),
        c(
            "rp_rejoindre",
            "Déclarer ta présence en RP",
            vec![
                s("scene", "Identifiant de la scène"),
                s("personnage", "Nom exact ou identifiant"),
                optional_server()
            ]
        ),
        c(
            "rp_quitter",
            "Retirer ta présence RP",
            vec![
                s("personnage", "Nom exact ou identifiant"),
                optional_server()
            ]
        ),
        c(
            "scene_inviter",
            "Inviter un membre déjà inscrit au bot",
            vec![
                s("scene", "Identifiant de ta scène"),
                option("membre", "Membre à inviter", 6, true)
            ]
        ),
        c(
            "lieux",
            "Lister les lieux RP",
            vec![option("page", "Numéro de page à partir de 1", 4, false)]
        ),
        c(
            "lieu",
            "Consulter un lieu et son menu",
            vec![s("lieu", "Nom exact ou identifiant")]
        ),
        c("lieu_creer", "Modération : créer un lieu", vec![]),
        c(
            "lieu_modifier",
            "Modifier un lieu dont tu es responsable",
            vec![s("lieu", "Nom exact ou identifiant")]
        ),
        c(
            "lieu_responsable",
            "Modération : ajouter un responsable",
            vec![
                s("lieu", "Nom exact ou identifiant"),
                option("membre", "Membre déjà inscrit au bot", 6, true)
            ]
        ),
        c(
            "moderer",
            "Modération : masquer ou rétablir une fiche",
            vec![
                s("personnage", "Identifiant de la fiche"),
                option("masquer", "Masquer ou rétablir", 5, true),
                s("motif", "Motif de la décision")
            ]
        )
    ])
}
