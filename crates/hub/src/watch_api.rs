//! "Tell me when it opens" ([`aiscouter_hub::watches`]): the API of one's own
//! watches. Signed-in people only; the round fires them.

use crate::gate::{act, read, refuse, Caller};
use crate::people_api::{done, myself, ok, Reply};
use crate::*;
use aiscouter_hub::{watches, Fail};
use serde_json::json;

/// Changes of one person's watches in an hour.
const CHANGES_PER_HOUR: usize = 120;

fn paced(st: &AppState, person: &str) -> Result<(), Response> {
    if st.sends.allow(&format!("watch:{person}"), CHANGES_PER_HOUR, Instant::now()) { Ok(()) } else { Err(refuse("too_many_requests")) }
}

pub async fn list(State(st): State<AppState>, Extension(c): Extension<Caller>) -> Reply {
    let p = myself(&c)?;
    ok(json!({ "watches": read(&st, move |c| Ok(watches::of(c, &p)?)).await? }))
}

pub async fn put_one(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    let p = myself(&c)?;
    paced(&st, &p.id)?;
    let stale = st.cfg.stale_secs;
    let r = act(&st, &c, move |c, now| match watches::add(c, &p, &id, now, stale) {
        Err(Fail::Code("watch_limit")) => Ok(None),
        r => r.map(Some),
    })
    .await?;
    match r {
        Some(w) => ok(json!(w)),
        None => Err(json_code(StatusCode::TOO_MANY_REQUESTS, "too_many", &format!("at most {} accounts can be watched at a time", watches::MAX_PER_PERSON))),
    }
}

pub async fn delete_one(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>) -> Reply {
    let p = myself(&c)?;
    paced(&st, &p.id)?;
    act(&st, &c, move |c, _| Ok(watches::remove(c, &p.id, &id)?)).await?;
    done()
}
