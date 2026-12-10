use super::op::SigninOp;
use super::*;
use argon2::{Algorithm, Argon2, Params, Version};
use subtle::ConstantTimeEq;
const LIFETIME: i64 = 7 * 24 * 60 * 60 * 1000;

pub(super) fn handle<S: SqlStore>(db: &S, c: &Value, op: SigninOp, now: i64) -> Result<Value> {
    match op {
        SigninOp::RateLimit => super::auth_limit::admit(db, c, now),
        SigninOp::SignupRate => super::signup_protection::admit(db, c, now),
        SigninOp::SignupProof => super::signup_protection::spend(db, c, now),
        SigninOp::Signup => {
            let username =
                yoneda_core::account::normalize_account_identifier(&string(c, "username")?)?;
            super::handles::name_free(db, &username)?;
            // A name that is an address is the contact email, unconfirmed like any other.
            let email =
                contact_email(c)?.or_else(|| username.contains('@').then(|| username.clone()));
            let verifier = verifier(c)?;
            let mut a = json!({"username":username,"verifier":verifier,"recovery_hash":hash(c,"recovery_hash",&[64])?,"created_at":now});
            if c["require_verified_email"] == true {
                a["require_verified_email"] = json!(true);
            }
            // Forward-only: accounts made before the field have none.
            if let Some(email) = email {
                a["email"] = json!(email);
            }
            set_region(&mut a, c);
            put(db, "account", &a)?;
            session(db, c, now)?;
            audit(db, "account.created", now, json!({"username":username}))?;
            Ok(public_account(&a))
        }
        SigninOp::Session => {
            let key = format!("session:{}", hash(c, "session_hash", &[64])?);
            let valid = super::access::valid(db, now)?
                && get(db, &key).is_ok_and(|s| s["expires"].as_i64().is_some_and(|at| at > now));
            if valid {
                let mut public = public_account(&account(db)?);
                public["orgs"] = json!(super::orgs::hints(db)?);
                super::place::add(db, &mut public)?;
                Ok(public)
            } else if super::access::suspended_at(db)?.is_some() {
                Ok(json!({"authenticated":false,"suspended":true}))
            } else {
                Ok(json!({"authenticated":false}))
            }
        }
        // Whether this account was signed up (the platform invites members by account).
        SigninOp::AccountExists => Ok(json!({"exists": account(db).is_ok()})),
        // The welcome email's sent marker and the contact email it goes to (none on an
        // account made without one); the send itself happens outside, from a queue job.
        SigninOp::WelcomeState => Ok(json!({
            "sent": get(db, "welcome_email").is_ok(),
            "email": account(db).ok().as_ref().and_then(super::email::contact),
        })),
        SigninOp::WelcomeSent => {
            account(db)?;
            if get(db, "welcome_email").is_err() {
                put(db, "welcome_email", &json!({"at":now}))?;
                audit(db, "account.welcome_sent", now, json!({}))?;
            }
            Ok(json!({"sent":true}))
        }
        SigninOp::DeviceNoted => super::auth_events::device_noted(db, c, now),
        SigninOp::Logout => {
            let key = format!("session:{}", hash(c, "session_hash", &[64])?);
            // A cookie for no session logged nobody out, and leaves no row.
            let held = get(db, &key).is_ok();
            db.query("DELETE FROM workspace_records WHERE id=?", &[json!(key)])?;
            if held {
                super::auth_events::note(db, c, "auth.logout", now, json!({}))?;
            }
            Ok(json!({"authenticated":false}))
        }
        SigninOp::Login | SigninOp::Recover => {
            let Ok(mut a) = account(db) else {
                return Ok(json!({"authenticated":false}));
            };
            if super::access::suspended_at(db)?.is_some() {
                return Ok(json!({"authenticated":false,"suspended":true}));
            }
            if !super::access::valid(db, now)? || !allow_attempt(db, now)? {
                return Ok(json!({"authenticated":false,"limited":true}));
            }
            let recovery = op == SigninOp::Recover;
            // An account made by a sign-in provider has no password (nor a recovery code).
            let valid = if recovery {
                equal(
                    &hash(c, "recovery_hash", &[64])?,
                    a["recovery_hash"].as_str().unwrap_or_default(),
                )
            } else if !a["verifier"].is_object() {
                false
            } else {
                let supplied =
                    password_hash(&string(c, "password")?, &string(&a["verifier"], "salt")?)?;
                equal(
                    &supplied,
                    a["verifier"]["hash"].as_str().unwrap_or_default(),
                )
            };
            if !valid {
                super::auth_events::login_failed(db, c, now)?;
                return Ok(json!({"authenticated":false}));
            }
            if recovery {
                a["verifier"] = verifier(c)?;
                a["recovery_hash"] = json!(hash(c, "new_recovery_hash", &[64])?);
                put(db, "account", &a)?;
                end_sessions(db)?;
                super::password_reset::drop_tokens(db)?;
                let tokens = super::tokens::revoke_all(db, now)?;
                let ssh_keys = super::ssh_keys::remove_all(db, now)?;
                super::identities::remove_all(db)?;
                let orgs = super::orgs::hints(db)?;
                audit(
                    db,
                    "account.recovered",
                    now,
                    json!({"tokens":tokens,"ssh_keys":ssh_keys,"orgs":orgs}),
                )?;
            } else {
                session(db, c, now)?;
                super::auth_events::note(db, c, "auth.login", now, json!({"method":"password"}))?;
            }
            let mut public = public_account(&a);
            // For the adapter's routing cookie; the browser's answer stays what it was.
            if c["place"] == true {
                super::place::add(db, &mut public)?;
            }
            Ok(public)
        }
    }
}
/// The contact email a sign-up gives (the welcome email's address), if any: normalized, and
/// refused unless it is an email address. Stored only; never part of the public account.
pub(super) fn contact_email(c: &Value) -> Result<Option<String>> {
    match &c["email"] {
        Value::Null => Ok(None),
        Value::String(text) => yoneda_core::account::normalize_account_identifier(text)
            .ok()
            .filter(|email| email.contains('@'))
            .map(Some)
            .ok_or_else(|| bad("Enter a valid email address")),
        _ => Err(bad("Enter a valid email address")),
    }
}
pub(super) fn session<S: SqlStore>(db: &S, c: &Value, now: i64) -> Result<()> {
    db.query("DELETE FROM workspace_records WHERE id LIKE 'session:%' AND json_extract(payload,'$.expires')<=?", &[json!(now)])?;
    let count = db.query(
        "SELECT COUNT(*) AS n FROM workspace_records WHERE id LIKE 'session:%'",
        &[],
    )?;
    if count[0]["n"].as_i64().unwrap_or_default() >= 10 {
        db.query("DELETE FROM workspace_records WHERE id=(SELECT id FROM workspace_records WHERE id LIKE 'session:%' ORDER BY json_extract(payload,'$.expires'),id LIMIT 1)", &[])?;
    }
    put(
        db,
        &format!("session:{}", hash(c, "session_hash", &[64])?),
        &json!({"expires":now+LIFETIME}),
    )
}
/// Ends every browser session of the account.
pub(super) fn end_sessions<S: SqlStore>(db: &S) -> Result<()> {
    db.query(
        "DELETE FROM workspace_records WHERE id LIKE 'session:%' OR id LIKE 'grant:%'",
        &[],
    )?;
    Ok(())
}
fn allow_attempt<S: SqlStore>(db: &S, now: i64) -> Result<bool> {
    let mut rate = get(db, "login_rate").unwrap_or(json!({"start":now,"count":0}));
    if rate["start"].as_i64().unwrap_or_default() + 60_000 <= now {
        rate = json!({"start":now,"count":0});
    }
    let n = rate["count"].as_i64().unwrap_or_default();
    rate["count"] = json!(n.saturating_add(1));
    put(db, "login_rate", &rate)?;
    Ok(n < 10)
}
pub(super) fn verifier(c: &Value) -> Result<Value> {
    let password = string(c, "password")?;
    if !(12..=128).contains(&password.len()) {
        return Err(bad("Use a password of 12–128 bytes"));
    }
    let salt = hash(c, "salt", &[32])?;
    Ok(
        json!({"algorithm":"argon2id-v19-m19456-t2-p1","salt":salt,"hash":password_hash(&password,&salt)?}),
    )
}
fn password_hash(password: &str, salt: &str) -> Result<String> {
    if password.len() > 128 || salt.len() != 32 {
        return Err(bad("Invalid password or salt"));
    }
    let bytes: Vec<u8> = salt
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| {
            std::str::from_utf8(v)
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .ok_or_else(|| bad("Invalid salt"))
        })
        .collect::<Result<_>>()?;
    let params = Params::new(19456, 2, 1, Some(32)).map_err(|e| bad(&e.to_string()))?;
    let mut output = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), &bytes, &mut output)
        .map_err(|e| bad(&e.to_string()))?;
    Ok(output.iter().map(|b| format!("{b:02x}")).collect())
}
fn equal(a: &str, b: &str) -> bool {
    bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}
