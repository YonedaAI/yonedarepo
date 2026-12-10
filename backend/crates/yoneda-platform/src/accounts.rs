//! The account authority (one WorkspaceAuthority Durable Object per account, one per
//! device login code, SSH key fingerprint, OAuth sign-in attempt and identity claim): sign-in
//! sessions, provider identities, the account's picture, favorite repositories, personal access tokens, SSH keys and device login. Only trusted Worker adapters can call these commands.
use crate::storage::{SqlStore, bad, string};
use serde_json::{Value, json};
use yoneda_core::{Error, Result};
mod access;
#[cfg(test)]
mod access_tests;
#[cfg(test)]
mod agent_tokens_tests;
mod agents;
mod audit_details;
mod audit_log;
#[cfg(test)]
mod audit_log_tests;
mod audit_seal;
mod auth_events;
mod auth_limit;
#[cfg(test)]
mod auth_limit_tests;
mod avatars;
#[cfg(test)]
mod avatars_tests;
mod closure;
#[cfg(test)]
mod closure_tests;
mod deleted_repos;
#[cfg(test)]
mod deleted_repos_tests;
mod device;
mod email;
#[cfg(test)]
mod email_tests;
mod favorites;
#[cfg(test)]
mod favorites_tests;
mod github_installation;
#[cfg(test)]
mod github_installation_tests;
mod handles;
#[cfg(test)]
mod handles_tests;
mod holds;
#[cfg(test)]
mod holds_tests;
mod identities;
#[cfg(test)]
mod identities_tests;
mod member_notices;
mod names;
#[cfg(test)]
mod names_tests;
mod notification_retention;
mod notifications;
#[cfg(test)]
mod notifications_dismiss_tests;
#[cfg(test)]
mod notifications_tests;
mod oauth_flows;
mod op;
mod op_profile;
mod orgs;
#[cfg(test)]
mod orgs_tests;
mod password_reset;
#[cfg(test)]
mod password_reset_tests;
mod place;
#[cfg(test)]
mod place_tests;
mod repo_names;
mod search_directory;
#[cfg(test)]
mod search_directory_tests;
mod signin;
mod signup_protection;
#[cfg(test)]
mod signup_protection_tests;
#[cfg(test)]
mod ssh_key_token_tests;
mod ssh_key_tokens;
mod ssh_keys;
#[cfg(test)]
mod ssh_keys_tests;
mod teams;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod token_origin_tests;
mod tokens;
#[cfg(test)]
mod tokens_tests;
pub(crate) use tokens::{SCOPES, SSH_KEYS_SCOPE};
const TABLE: &str = "workspace_records";

/// Apply the account schema and execute a command in one synchronous transaction.
/// Passwords enter only the transient command; stored verifiers use Argon2id.
pub fn execute_workspace<S: SqlStore>(store: &S, command: Value) -> Result<Value> {
    migrate(store)?;
    let db = store.clone();
    store.transaction(Box::new(move || {
        let now = command["now"]
            .as_i64()
            .ok_or_else(|| bad("Trusted clock required"))?;
        match op::AccountOp::parse(&command)? {
            op::AccountOp::Notification(op) => notifications::handle(&db, &command, op, now),
            op::AccountOp::Signin(op) => signin::handle(&db, &command, op, now),
            op::AccountOp::Access(op) => access::handle(&db, &command, op, now),
            op::AccountOp::Email(op) => email::handle(&db, &command, op, now),
            op::AccountOp::Password(op) => password_reset::handle(&db, &command, op, now),
            op::AccountOp::Token(op) => tokens::handle(&db, &command, op, now),
            op::AccountOp::Ssh(op) => ssh_keys::handle(&db, &command, op, now),
            op::AccountOp::Device(op) => device::handle(&db, &command, op, now),
            op::AccountOp::Identity(op) => identities::handle(&db, &command, op, now),
            op::AccountOp::Avatar(op) => avatars::handle(&db, &command, op, now),
            op::AccountOp::Name(op) => names::handle(&db, &command, op, now),
            op::AccountOp::Favorite(op) => favorites::handle(&db, &command, op, now),
            op::AccountOp::GitHub(op) => github_installation::handle(&db, &command, op, now),
            op::AccountOp::Closure(op) => closure::handle(&db, &command, op, now),
            op::AccountOp::OAuth(op) => oauth_flows::handle(&db, &command, op, now),
            op::AccountOp::Org(op) => orgs::handle(&db, &command, op, now),
            op::AccountOp::OrgMember(op) => orgs::member(&db, &command, op, now),
            op::AccountOp::Hold(op) => holds::handle(&db, &command, op, now),
            op::AccountOp::DeletedRepo(op) => deleted_repos::handle(&db, &command, op),
            op::AccountOp::Audit(op) => audit_log::handle(&db, &command, op),
            op::AccountOp::Search(op) => search_directory::handle(&db, &command, op, now),
            op::AccountOp::Handle(op) => handles::handle(&db, &command, op, now),
        }
    }))
}
/// Digest-pinned, forward-only account migrations (version, SQL), applied in order.
pub(crate) const MIGRATIONS: [(i64, &str); 16] = [
    (1, include_str!("accounts/migrations/0001_accounts.sql")),
    (
        2,
        include_str!("accounts/migrations/0002_account_tokens.sql"),
    ),
    (3, include_str!("accounts/migrations/0003_orgs.sql")),
    (4, include_str!("accounts/migrations/0004_team_ids.sql")),
    (5, include_str!("accounts/migrations/0005_ssh_keys.sql")),
    (6, include_str!("accounts/migrations/0006_token_origin.sql")),
    (7, include_str!("accounts/migrations/0007_identities.sql")),
    (
        8,
        include_str!("accounts/migrations/0008_handles_repo_names.sql"),
    ),
    (9, include_str!("accounts/migrations/0009_avatars.sql")),
    (10, include_str!("accounts/migrations/0010_favorites.sql")),
    (
        11,
        include_str!("accounts/migrations/0011_github_installation.sql"),
    ),
    (
        12,
        include_str!("accounts/migrations/0012_display_name.sql"),
    ),
    (
        13,
        include_str!("accounts/migrations/0013_github_org_installations.sql"),
    ),
    (
        14,
        include_str!("accounts/migrations/0014_member_notifications.sql"),
    ),
    (
        15,
        include_str!("accounts/migrations/0015_notification_incarnation.sql"),
    ),
    (
        16,
        include_str!("accounts/migrations/0016_notification_dismissal.sql"),
    ),
];
fn migrate<S: SqlStore>(store: &S) -> Result<()> {
    store.query("CREATE TABLE IF NOT EXISTS workspace_migrations(version INTEGER PRIMARY KEY,digest TEXT NOT NULL)", &[])?;
    let db = store.clone();
    store.transaction(Box::new(move || {
        let applied = db.query(
            "SELECT version,digest FROM workspace_migrations ORDER BY version",
            &[],
        )?;
        let latest = MIGRATIONS.len() as i64;
        if applied
            .iter()
            .any(|r| r["version"].as_i64().is_none_or(|v| v > latest))
        {
            return Err(Error::new(
                "SCHEMA_TOO_NEW",
                "Workspace schema requires a newer binary",
            ));
        }
        for (version, sql) in MIGRATIONS {
            let digest = yoneda_core::digest(sql.as_bytes());
            if let Some(row) = applied.iter().find(|r| r["version"] == version) {
                if row["digest"] != digest {
                    return Err(Error::new(
                        "MIGRATION_DRIFT",
                        "Workspace schema version or digest mismatch",
                    ));
                }
                continue;
            }
            for statement in sql.split(';').filter(|s| !s.trim().is_empty()) {
                db.query(statement, &[])?;
            }
            db.query(
                "INSERT INTO workspace_migrations(version,digest) VALUES(?,?)",
                &[json!(version), json!(digest)],
            )?;
        }
        Ok(Value::Null)
    }))?;
    Ok(())
}
fn audit<S: SqlStore>(db: &S, kind: &str, now: i64, data: Value) -> Result<()> {
    db.query(
        "INSERT INTO workspace_events(kind,at,data) VALUES(?,?,?)",
        &[json!(kind), json!(now), json!(data.to_string())],
    )?;
    Ok(())
}
/// An optional short label (`key`): absent or null, or 1-64 printable characters.
fn label(c: &Value, key: &str) -> Result<Option<String>> {
    match &c[key] {
        Value::Null => Ok(None),
        Value::String(text)
            if !text.trim().is_empty()
                && text.chars().count() <= 64
                && !text.chars().any(char::is_control) =>
        {
            Ok(Some(text.clone()))
        }
        _ => Err(bad(&format!("{key} must be 1-64 printable characters"))),
    }
}
/// A stored record by id (`account`, `session:<digest>`, `login_rate`).
fn get<S: SqlStore>(db: &S, id: &str) -> Result<Value> {
    let rows = db.query(
        &format!("SELECT payload FROM {TABLE} WHERE id=?"),
        &[json!(id)],
    )?;
    let row = rows
        .first()
        .ok_or_else(|| Error::new("NOT_FOUND", format!("Unknown record {id}")))?;
    serde_json::from_str(
        row["payload"]
            .as_str()
            .ok_or_else(|| bad("Corrupt payload"))?,
    )
    .map_err(|e| Error::new("DATABASE", e.to_string()))
}
fn put<S: SqlStore>(db: &S, id: &str, value: &Value) -> Result<()> {
    db.query(
        &format!("INSERT INTO {TABLE}(id,payload) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload"),
        &[json!(id), json!(value.to_string())],
    )?;
    Ok(())
}
/// A hex digest field of one of the given lengths.
fn hash(v: &Value, key: &str, lengths: &[usize]) -> Result<String> {
    let s = string(v, key)?;
    if !lengths.contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad(&format!("Invalid {key} digest")));
    }
    Ok(s)
}
/// The person this authority holds (never an org: nobody signs in as one).
fn account<S: SqlStore>(db: &S) -> Result<Value> {
    get(db, "account").and_then(|a| {
        if a["kind"] == "org" {
            Err(Error::new("NOT_FOUND", "Unknown record account"))
        } else {
            Ok(a)
        }
    })
}
/// Puts a sign-up's region on the new account. A code this binary does not know stores
/// nothing: a region never fails a sign-up, and an account without one reads as `enam`.
fn set_region(account: &mut Value, c: &Value) {
    if let Some(region) = c["region"]
        .as_str()
        .filter(|r| yoneda_core::account::ACCOUNT_REGIONS.contains(r))
    {
        account["region"] = json!(region);
    }
}

fn public_account(account: &Value) -> Value {
    json!({"authenticated":true,"username":account["username"],"created_at":account["created_at"]})
}
