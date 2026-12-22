//! The usage report: all accounts for admins, the accounts of a group for its
//! managers. Prices are the admins' to set.

use crate::gate::{act, blocking, failed, read, refuse, Caller};
use crate::people_api::{body, ok, Reply};
use crate::*;
use aiscouter_hub::people::ACCOUNT;
use aiscouter_hub::registry::Managed;
use aiscouter_hub::report::{self, Line, Price, Report};
use aiscouter_hub::{audit, settings, Did};
use axum::Extension;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub struct Ask {
    weeks: Option<i64>,
    format: Option<String>,
    /// Of the CSV file; without it the language of the installation.
    lang: Option<String>,
}

/// An account that is paid by use, as the report shows it. `spend` is what it
/// reported last (see `Spend` in core), or null as long as nothing did.
fn metered_line(conn: &Connection, m: &Managed) -> Did<Value> {
    let spend: Option<Option<String>> = conn.query_row("SELECT spend FROM accounts WHERE account_id = ?1", [&m.account_id], |r| r.get(0)).optional()?;
    let spend: Option<Value> = spend.flatten().and_then(|s| serde_json::from_str(&s).ok());
    Ok(json!({ "account_id": m.account_id, "provider": m.provider, "label": name(m), "spend": spend }))
}

fn name(m: &Managed) -> String {
    m.label.clone().unwrap_or_else(|| m.account_id.clone())
}

struct Plan {
    accounts: Vec<(Managed, Vec<String>)>,
    metered: Vec<Value>,
    groups: Vec<(String, String)>,
    owners: std::collections::HashMap<String, String>,
    prices: std::collections::BTreeMap<String, Price>,
    weeks: i64,
}

/// What belongs in the report: everything, or what one group sees.
fn plan(conn: &Connection, only: Option<&str>, this_week: i64, want: i64) -> Did<Plan> {
    let mut groups = people::groups(conn)?;
    if let Some(id) = only {
        groups.retain(|g| g.id == id);
        if groups.is_empty() {
            return Err("unknown_group".into());
        }
    }
    let seen_by = |m: &Managed| -> Vec<String> {
        groups.iter().filter(|g| m.owner.is_none() && (g.owned.contains(&m.account_id) || g.items.iter().any(|(k, i)| k == ACCOUNT && *i == m.account_id))).map(|g| g.id.clone()).collect()
    };
    let (mut accounts, mut metered) = (vec![], vec![]);
    for m in registry::living(conn)? {
        let by = seen_by(&m);
        if only.is_some() && by.is_empty() {
            continue;
        }
        if report::is_metered(&m.provider) {
            metered.push(metered_line(conn, &m)?);
        } else {
            accounts.push((m, by));
        }
    }
    Ok(Plan {
        accounts,
        metered,
        groups: groups.into_iter().map(|g| (g.id, g.name)).collect(),
        owners: people::all(conn)?.into_iter().map(|p| (p.id, p.name)).collect(),
        prices: report::prices(conn)?,
        weeks: report::weeks_kept(conn, this_week, want)?,
    })
}

fn day(t: i64, offset_min: i64) -> String {
    local_date(t + offset_min * 60)
}

async fn answer(st: AppState, only: Option<String>, q: Ask) -> Reply {
    let want = q.weeks.unwrap_or(report::SPANS[0]);
    if !report::SPANS.contains(&want) {
        return Err(refuse("invalid_weeks"));
    }
    let off = st.cfg.utc_offset_min;
    let this_week = week_start(now_ts(), off, 0);
    let (p, lang) = read(&st, move |c| Ok((plan(c, only.as_deref(), this_week, want)?, settings::load(c)?.lang))).await?;
    let db = st.db.clone();
    // Months of records: one account at a time, so that nobody else waits long.
    // Without the pause this thread would mostly get the lock back at once.
    let r = blocking(move || -> rusqlite::Result<Report> {
        let mut lines = vec![];
        for (m, groups) in p.accounts {
            let weeks = report::weeks(&db.lock().unwrap_or_else(|e| e.into_inner()), &m.account_id, this_week, p.weeks)?;
            std::thread::sleep(Duration::from_millis(1));
            lines.push(Line {
                label: name(&m),
                owner: m.owner.as_ref().map(|o| p.owners.get(o).cloned().unwrap_or_default()),
                groups,
                used: report::sum_up(&weeks),
                price: p.prices.get(&m.account_id).cloned(),
                id: m.account_id,
                provider: m.provider,
            });
        }
        Ok(Report { asked: want, weeks: p.weeks, from: day(this_week - p.weeks * report::WEEK, off), to: day(this_week - stats::DAY, off), day, offset: off, lines, groups: p.groups, metered: p.metered })
    })
    .await?
    .map_err(|e| failed(e.into()))?;
    if q.format.as_deref() != Some("csv") {
        return ok(r.json());
    }
    let ko = match q.lang.as_deref() {
        Some(l) => l == "ko",
        None => lang == settings::Lang::Ko,
    };
    let file = format!("attachment; filename=\"aiscouter-report-{}.csv\"", r.to);
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, file)], r.csv(ko)).into_response())
}

pub async fn all(State(st): State<AppState>, Query(q): Query<Ask>) -> Reply {
    answer(st, None, q).await
}

pub async fn group(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, Query(q): Query<Ask>) -> Reply {
    if !c.sight.manages_group(&id) {
        return Err(refuse("forbidden"));
    }
    answer(st, Some(id), q).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    /// null takes the price away.
    #[serde(deserialize_with = "Option::deserialize")]
    price: Option<Price>,
}

pub async fn set_price(State(st): State<AppState>, Extension(c): Extension<Caller>, Path(id): Path<String>, b: Bytes) -> Reply {
    let b: Change = body(&b)?;
    let p = b.price.map(Price::clean).transpose().map_err(failed)?;
    let by = c.actor();
    let p = act(&st, &c, move |c, now| {
        let m = registry::live(c, &id)?.filter(|m| !report::is_metered(&m.provider)).ok_or("unknown_account")?;
        if report::price(c, &id)? != p {
            report::set_price(c, &id, p.as_ref())?;
            match &p {
                Some(p) => audit::add(c, now, &by, "acct", "price_set", &[&name(&m), &p.amount.to_string(), &p.currency])?,
                None => audit::add(c, now, &by, "acct", "price_clear", &[&name(&m)])?,
            }
        }
        Ok(p)
    })
    .await?;
    ok(json!({ "price": p }))
}
