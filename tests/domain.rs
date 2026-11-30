use nexus_rp::{
    model::*,
    notebook::{EventNote, Notebook},
    store::Store,
};

fn setup() -> (tempfile::TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::new(d.path().join("community.sqlite")).unwrap();
    for (id, moderator) in [("alice", true), ("bob", false), ("eve", false)] {
        s.identity(&Identity {
            id: id.into(),
            name: id.into(),
            moderator,
        })
        .unwrap();
    }
    (d, s)
}
fn character(name: &str) -> Character {
    Character {
        name: name.into(),
        server: "The Leviathan".into(),
        rp: "Description observable".into(),
        hrp: "Informations hors RP".into(),
        ..Default::default()
    }
}

#[test]
fn refresh_clears_hidden_public_content_but_keeps_target_identity() {
    let original = character("Kael");
    let local = refreshed_target(&[], &original);
    assert_eq!(local.name, original.name);
    assert_eq!(local.server, original.server);
    assert!(local.rp.is_empty() && local.hrp.is_empty() && local.owner.is_empty());
    let updated = Character {
        rp: "Nouvelle description".into(),
        ..original.clone()
    };
    assert_eq!(
        refreshed_target(std::slice::from_ref(&updated), &original).rp,
        updated.rp
    );
}

#[test]
fn linking_is_single_use_and_tokens_can_be_revoked() {
    let (_d, s) = setup();
    let code = s.code("alice").unwrap();
    let token = s.redeem(&code).unwrap();
    assert!(s.redeem(&code).is_err());
    assert_eq!(s.authenticate(&token).unwrap(), "alice");
    s.logout(&token).unwrap();
    assert!(s.authenticate(&token).is_err());
}
#[test]
fn a_new_link_code_invalidates_the_old_one() {
    let (_d, s) = setup();
    let a = s.code("alice").unwrap();
    let b = s.code("alice").unwrap();
    assert!(s.redeem(&a).is_err());
    assert!(s.redeem(&b).is_ok());
}
#[test]
fn private_scene_does_not_leak_content_or_allow_join() {
    let (_d, s) = setup();
    let cid = s.save_character("bob", &character("Bob"), None).unwrap();
    let sid = s
        .create_scene(
            "alice",
            &Scene {
                title: "Réunion".into(),
                private: true,
                description: "SECRET".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let listed = s.scenes("bob").unwrap();
    assert!(listed[0].locked);
    assert!(listed[0].description.is_empty());
    assert!(listed[0].place_id.is_none());
    assert!(listed[0].owner.is_empty());
    assert!(s.scene("bob", &sid).is_err());
    assert!(s.join("bob", &sid, &cid).is_err());
    assert!(s.invite("bob", &sid, "eve").is_err());
    s.invite("alice", &sid, "bob").unwrap();
    s.join("bob", &sid, &cid).unwrap();
    assert_eq!(s.scene("bob", &sid).unwrap().participants.len(), 1);
    assert!(s.scene("eve", &sid).is_err());
}
#[test]
fn one_character_can_only_be_present_in_one_scene() {
    let (_d, s) = setup();
    let cid = s.save_character("bob", &character("Bob"), None).unwrap();
    let a = s
        .create_scene(
            "alice",
            &Scene {
                title: "A".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let b = s
        .create_scene(
            "alice",
            &Scene {
                title: "B".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(s.join("eve", &a, &cid).is_err());
    s.join("bob", &a, &cid).unwrap();
    s.join("bob", &b, &cid).unwrap();
    assert!(s.scene("bob", &a).unwrap().participants.is_empty());
    assert_eq!(s.scene("bob", &b).unwrap().participants.len(), 1);
    s.leave("eve", &cid).unwrap();
    assert_eq!(s.scene("bob", &b).unwrap().participants.len(), 1);
    s.leave("bob", &cid).unwrap();
    assert!(s.scene("bob", &b).unwrap().participants.is_empty());
}
#[test]
fn profiles_are_owned_and_moderation_cannot_be_bypassed_by_editing() {
    let (_d, s) = setup();
    let c = character("Kael");
    let id = s.save_character("bob", &c, None).unwrap();
    assert!(s.save_character("eve", &c, Some(&id)).is_err());
    assert!(s.moderate("bob", &id, true, "x").is_err());
    s.moderate("alice", &id, true, "Contenu à revoir").unwrap();
    assert!(s.characters("eve").unwrap().is_empty());
    assert!(s.characters("bob").unwrap()[0].hidden);
    s.save_character("bob", &c, Some(&id)).unwrap();
    assert!(s.characters("eve").unwrap().is_empty());
    s.moderate("alice", &id, false, "Corrigé").unwrap();
    assert_eq!(s.characters("eve").unwrap().len(), 1);
}
#[test]
fn exact_identity_preserves_accents_and_normalizes_unicode() {
    let (_d, s) = setup();
    s.save_character("alice", &character("Élan"), None).unwrap();
    assert!(s
        .save_character("bob", &character("E\u{301}LAN"), None)
        .is_err());
    assert!(s.save_character("bob", &character("Elan"), None).is_ok());
}
#[test]
fn place_managers_can_only_edit_their_assigned_place() {
    let (_d, s) = setup();
    let p = Place {
        name: "Cantina".into(),
        ..Default::default()
    };
    assert!(s.save_place("bob", &p, None).is_err());
    let pid = s.save_place("alice", &p, None).unwrap();
    assert!(s.save_place("bob", &p, Some(&pid)).is_err());
    s.manager("alice", &pid, "bob").unwrap();
    s.save_place("bob", &p, Some(&pid)).unwrap();
    assert!(s.save_place("eve", &p, Some(&pid)).is_err());
    assert!(s.manager("bob", &pid, "eve").is_err());
}
#[test]
fn private_entries_are_isolated_and_publication_does_not_overwrite_them() {
    let (d, s) = setup();
    let n = Notebook::new(d.path().join("private.sqlite")).unwrap();
    let a = PrivateEntry {
        observer: "my-smuggler".into(),
        name: "Kael".into(),
        server: "The Leviathan".into(),
        description: "Contact fiable".into(),
        notes: "Rencontré hier".into(),
    };
    n.save(&a).unwrap();
    assert!(n
        .get("my-sith", &a.server, &a.name)
        .unwrap()
        .notes
        .is_empty());
    assert!(n
        .get(&a.observer, "Darth Malgus", &a.name)
        .unwrap()
        .notes
        .is_empty());
    s.save_character("bob", &character("Kael"), None).unwrap();
    assert_eq!(
        n.get(&a.observer, &a.server, &a.name).unwrap().description,
        "Contact fiable"
    );
    assert!(!serde_json::to_string(&s.characters("alice").unwrap())
        .unwrap()
        .contains("Contact fiable"));
}

#[test]
fn event_notes_survive_reopening_an_existing_private_database() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("private.sqlite");
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch(
        "CREATE TABLE entries(observer TEXT NOT NULL, server TEXT NOT NULL, target TEXT NOT NULL,
             name TEXT NOT NULL, description TEXT NOT NULL, notes TEXT NOT NULL,
             PRIMARY KEY(observer,server,target));
         INSERT INTO entries VALUES('observer','leviathan','kael','Kael','','Carnet existant');",
    )
    .unwrap();
    drop(old);

    let notebook = Notebook::new(&path).unwrap();
    let first = notebook
        .save_event_note(&EventNote {
            title: " Rencontre au port ".into(),
            body: "Accueil\nÉchange de messages".into(),
            ..Default::default()
        })
        .unwrap();
    let second = notebook
        .save_event_note(&EventNote {
            title: first.title.clone(),
            body: "Un autre événement".into(),
            ..Default::default()
        })
        .unwrap();
    assert_ne!(first.id, second.id);
    let first = notebook
        .save_event_note(&EventNote {
            body: format!("{}\nRendez-vous demain", first.body),
            ..first
        })
        .unwrap();
    drop(notebook);

    let reopened = Notebook::new(&path).unwrap();
    let notes = reopened.event_notes().unwrap();
    assert_eq!(notes.len(), 2);
    assert!(notes.contains(&first));
    assert!(notes.contains(&second));
    assert_eq!(first.title, "Rencontre au port");
    assert_eq!(
        reopened.get("observer", "Leviathan", "Kael").unwrap().notes,
        "Carnet existant"
    );
}

#[test]
fn export_roundtrip_keeps_existing_notes_and_import_targets_active_observer() {
    let (d, _) = setup();
    let n = Notebook::new(d.path().join("private.sqlite")).unwrap();
    let a = PrivateEntry {
        observer: "a".into(),
        name: "Kael".into(),
        server: "Leviathan".into(),
        description: "Original".into(),
        notes: "Secret".into(),
    };
    n.save(&a).unwrap();
    let path = d.path().join("export.json");
    n.export(&path, "a").unwrap();
    assert_eq!(n.import(&path, "b").unwrap(), 1);
    assert_eq!(n.get("b", "Leviathan", "Kael").unwrap().notes, "Secret");
    n.save(&PrivateEntry {
        notes: "Nouvelle note".into(),
        ..a.clone()
    })
    .unwrap();
    assert_eq!(n.import(&path, "a").unwrap(), 0);
    assert_eq!(
        n.get("a", "Leviathan", "Kael").unwrap().notes,
        "Nouvelle note"
    );
}
#[test]
fn invalid_import_is_atomic() {
    let (d, _) = setup();
    let n = Notebook::new(d.path().join("private.sqlite")).unwrap();
    let p = d.path().join("bad.json");
    std::fs::write(&p,r#"{"format":"nexus-private-notebook","version":1,"observer":"a","entries":[{"observer":"a","name":"Valid","server":"S","description":"ok","notes":"ok"},{"observer":"a","name":"","server":"S","description":"bad","notes":"bad"}]}"#).unwrap();
    assert!(n.import(&p, "a").is_err());
    assert!(n.entries("a").unwrap().is_empty());
}
