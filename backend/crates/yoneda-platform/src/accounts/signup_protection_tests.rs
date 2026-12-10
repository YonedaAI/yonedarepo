use super::execute_workspace;
use crate::native::NativeStore;
use serde_json::{Value, json};

fn call(db: &NativeStore, now: i64, mut c: Value) -> yoneda_core::Result<Value> {
    c["now"] = json!(now);
    execute_workspace(db, c)
}

fn signup(db: &NativeStore, protected: bool) {
    call(
        db,
        1000,
        json!({"op":"signup","username":"new_owner","email":"new@example.com",
        "password":"a long test password","salt":"01".repeat(16),"session_hash":"a".repeat(64),
        "recovery_hash":"b".repeat(64),"require_verified_email":protected}),
    )
    .unwrap();
}

#[test]
fn signup_protection_requires_verified_email_before_new_resources() {
    let db = NativeStore::memory().unwrap();
    signup(&db, true);
    let activity = json!({"op":"account_activity_admit"});
    let token = json!({"op":"pat_create","id":"pat_0123456789abcdef","name":"cli",
        "token_hash":"c".repeat(64),"scopes":["repo:read"],"expires_days":30});
    for c in [activity.clone(), token.clone()] {
        assert_eq!(call(&db, 1100, c).unwrap_err().code, "EMAIL_UNVERIFIED");
    }
    assert_eq!(
        call(
            &db,
            1200,
            json!({"op":"session","session_hash":"a".repeat(64)})
        )
        .unwrap()["authenticated"],
        true
    );
    call(
        &db,
        1300,
        json!({"op":"email_token","token_hash":"d".repeat(64),"purpose":"welcome"}),
    )
    .unwrap();
    assert_eq!(
        call(
            &db,
            1400,
            json!({"op":"email_verify","token_hash":"d".repeat(64)})
        )
        .unwrap()["verified"],
        true
    );
    assert_eq!(call(&db, 1500, activity).unwrap()["allowed"], true);
    assert!(call(&db, 1500, token).is_ok());
}

#[test]
fn signup_protection_preserves_legacy_accounts() {
    let db = NativeStore::memory().unwrap();
    signup(&db, false);
    assert_eq!(
        call(&db, 2000, json!({"op":"account_activity_admit"})).unwrap()["allowed"],
        true
    );
}

#[test]
fn signup_protection_limits_bursts_and_hourly_creation_without_charging_retries() {
    let db = NativeStore::memory().unwrap();
    let admit = |now, n: u32| {
        call(
            &db,
            now,
            json!({"op":"signup_rate_limit","mode":"ip","request":format!("{n:032x}")}),
        )
        .unwrap()["success"]
            .clone()
    };
    for n in 0..3 {
        assert_eq!(admit(1000, n), true);
    }
    assert_eq!(admit(1000, 2), true);
    assert_eq!(admit(1001, 3), false);
    for n in 3..10 {
        assert_eq!(admit(61000 + i64::from(n / 3) * 60000, n), true);
    }
    assert_eq!(admit(600000, 10), false);
    assert_eq!(admit(3601000, 10), true);
    assert!(
        call(
            &db,
            1000,
            json!({"op":"signup_rate_limit","mode":"arbitrary","request":"a".repeat(32)})
        )
        .is_err()
    );
}

#[test]
fn signup_protection_spends_a_challenge_once_even_after_restart() {
    let db = NativeStore::memory().unwrap();
    let c = json!({"op":"signup_proof_spend","request":"a".repeat(32)});
    assert_eq!(call(&db, 1000, c.clone()).unwrap()["allowed"], true);
    assert_eq!(call(&db.clone(), 1001, c).unwrap()["allowed"], true);
    assert_eq!(
        call(
            &db.clone(),
            1001,
            json!({"op":"signup_proof_spend","request":"b".repeat(32)})
        )
        .unwrap()["allowed"],
        false
    );
}

#[test]
fn signup_protection_oauth_proof_is_bound_to_the_single_use_attempt() {
    let db = NativeStore::memory().unwrap();
    let put = json!({"op":"oauth_flow_put","state_hash":"a".repeat(64),"provider":"github",
        "binding_hash":"b".repeat(64),"verifier":"v".repeat(43),"nonce":"c".repeat(32),
        "intent":"signin","return_to":"/","signup_verified":true});
    call(&db, 1000, put).unwrap();
    let take = json!({"op":"oauth_flow_take","state_hash":"a".repeat(64),
        "binding_hash":"b".repeat(64),"provider":"github"});
    let taken = call(&db, 1100, take.clone()).unwrap();
    assert_eq!(taken["status"], "ok");
    assert_eq!(taken["signup_verified"], true);
    assert_eq!(call(&db.clone(), 1200, take).unwrap()["status"], "unknown");
}
