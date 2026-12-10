//! Account-creation allowances and activation. Adapters verify browser challenges; this
//! authority spends each proof once and owns the email-verification requirement.
use super::*;

pub(super) fn require_verified<S: SqlStore>(db: &S) -> Result<()> {
    let a = account(db)?;
    if a["require_verified_email"] == true && !super::email::verified(&a) {
        return Err(Error::new(
            "EMAIL_UNVERIFIED",
            "Settings → Email: confirm your address before creating repositories or API tokens.",
        ));
    }
    Ok(())
}

pub(super) fn spend<S: SqlStore>(db: &S, c: &Value, now: i64) -> Result<Value> {
    let request = hash(c, "request", &[32])?;
    match get(db, "signup_proof") {
        Ok(held) => return Ok(json!({"allowed":held["request"] == request})),
        Err(e) if e.code == "NOT_FOUND" => {}
        Err(e) => return Err(e),
    }
    put(db, "signup_proof", &json!({"at":now,"request":request}))?;
    Ok(json!({"allowed":true}))
}

/// Retry IDs are adapter-generated, scoped to this allowance, and bounded by its limits.
pub(super) fn admit<S: SqlStore>(db: &S, c: &Value, now: i64) -> Result<Value> {
    if now < 0 {
        return Err(bad("Invalid trusted clock"));
    }
    let windows = match c["mode"].as_str() {
        Some("ip") => vec![(60_000_i64, 3_usize), (3_600_000, 10)],
        Some("email") => vec![(3_600_000_i64, 3_usize)],
        _ => return Err(bad("Unknown signup allowance")),
    };
    let request = hash(c, "request", &[32])?;
    let mut updates = Vec::new();
    for (window, limit) in windows {
        let key = format!("signup_rate:{window}");
        let mut state = match get(db, &key) {
            Ok(state) => state,
            Err(e) if e.code == "NOT_FOUND" => json!({"start":now,"seen":[]}),
            Err(e) => return Err(e),
        };
        let start = state["start"]
            .as_i64()
            .ok_or_else(|| bad("Invalid rate state"))?;
        if now >= start.saturating_add(window) {
            state = json!({"start":now,"seen":[]});
        }
        let seen = state["seen"]
            .as_array_mut()
            .ok_or_else(|| bad("Invalid rate state"))?;
        if !seen.iter().any(|id| id == &request) {
            if seen.len() >= limit {
                return Ok(json!({"success":false}));
            }
            seen.push(json!(request));
        }
        updates.push((key, state));
    }
    for (key, state) in updates {
        put(db, &key, &state)?;
    }
    Ok(json!({"success":true}))
}
