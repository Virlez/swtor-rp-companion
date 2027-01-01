#![cfg(feature = "dice")]

use nexus_rp::dice::{DiceBook, DiceFavorite, LocalSource, RollRequest, RollWorker};
use rollz_core::{AdvantageMode, RandomSource, RollMode, TotalKind};
use std::time::Duration;

#[test]
fn favorites_are_scoped_by_actor_and_persist_without_rolling() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.sqlite");
    let book = DiceBook::new(&path).unwrap();
    let favorite = DiceFavorite {
        name: "Perception".into(),
        formula: "2d1+3".into(),
        mode: RollMode {
            advantage_mode: AdvantageMode::Advantage,
            success_mode: false,
        },
    };
    book.save_favorite("guild-a|actor-1", &favorite).unwrap();
    assert!(book.history("guild-a|actor-1").unwrap().is_empty());
    assert!(book.favorites("guild-b|actor-1").unwrap().is_empty());
    assert!(book.favorites("guild-a|actor-2").unwrap().is_empty());
    let reopened = DiceBook::new(&path).unwrap();
    assert_eq!(
        reopened.favorites("guild-a|actor-1").unwrap(),
        vec![favorite]
    );
    assert!(!reopened
        .delete_favorite("guild-b|actor-1", "Perception")
        .unwrap());
    assert!(reopened
        .delete_favorite("guild-a|actor-1", "perception")
        .unwrap());
}

#[test]
fn worker_records_actual_core_result_for_original_actor_and_never_uses_network_in_local_mode() {
    let dir = tempfile::tempdir().unwrap();
    let book = DiceBook::new(dir.path().join("private.sqlite")).unwrap();
    let worker = RollWorker::start(book.clone(), None, || {}).unwrap();
    worker
        .submit(RollRequest {
            observer: "alice".into(),
            formula: "2x 1d1+2;3d1>=1".into(),
            mode: RollMode::default(),
            source: LocalSource::Crypto,
        })
        .unwrap();
    let complete = worker.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(complete.observer, "alice");
    let batch = complete.result.unwrap();
    assert_eq!(
        batch
            .executions
            .iter()
            .map(|e| e.result.total)
            .collect::<Vec<_>>(),
        vec![3, 3, 3, 3]
    );
    assert_eq!(batch.executions[1].result.total_kind, TotalKind::Successes);
    assert!(batch
        .executions
        .iter()
        .all(|e| e.result.random_source == Some(RandomSource::Crypto)));
    assert_eq!(book.history("alice").unwrap()[0].batch, batch);
    assert!(book.history("bob").unwrap().is_empty());
}

#[test]
fn strict_random_fails_closed_without_operator_configuration_and_no_history_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let book = DiceBook::new(dir.path().join("private.sqlite")).unwrap();
    let worker = RollWorker::start(book.clone(), None, || {}).unwrap();
    worker
        .submit(RollRequest {
            observer: "alice".into(),
            formula: "1d1".into(),
            mode: RollMode::default(),
            source: LocalSource::TrueRandomOnly,
        })
        .unwrap_err();
    assert!(book.history("alice").unwrap().is_empty());
}

#[test]
fn invalid_mode_syntax_and_empty_actor_cannot_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let book = DiceBook::new(dir.path().join("private.sqlite")).unwrap();
    let invalid = DiceFavorite {
        name: "bad".into(),
        formula: "1d6R1".into(),
        mode: RollMode {
            advantage_mode: AdvantageMode::Advantage,
            success_mode: false,
        },
    };
    assert!(book.save_favorite("alice", &invalid).is_err());
    let valid = DiceFavorite {
        name: "Valid".into(),
        formula: "1d6".into(),
        mode: RollMode::default(),
    };
    assert!(book.save_favorite("", &valid).is_err());
    assert!(book.favorites("alice").unwrap().is_empty());
}

#[test]
fn one_unconsumed_roll_blocks_a_second_submission() {
    let dir = tempfile::tempdir().unwrap();
    let book = DiceBook::new(dir.path().join("private.sqlite")).unwrap();
    let worker = RollWorker::start(book.clone(), None, || {}).unwrap();
    let job = || RollRequest {
        observer: "alice".into(),
        formula: "1d1".into(),
        mode: RollMode::default(),
        source: LocalSource::Crypto,
    };
    worker.submit(job()).unwrap();
    // Wait until the worker has consumed the channel slot and persisted the roll,
    // but do not collect the response. A bounded queue alone is not sufficient.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while book.history("alice").unwrap().is_empty() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(worker.submit(job()).is_err());
    worker
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .result
        .unwrap();
    worker.submit(job()).unwrap();
    worker
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .result
        .unwrap();
    assert_eq!(book.history("alice").unwrap().len(), 2);
}
