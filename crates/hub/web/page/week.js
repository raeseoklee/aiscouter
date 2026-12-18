/* ---------- 9. week ---------- */
const niceMax = v => { const p = Math.pow(10, Math.floor(Math.log10(Math.max(v, 1)))); for (const m of [1, 2, 2.5, 5, 10]) if (m * p >= v) return m * p; return 10 * p; };
const noFive = r => { const a = acctById(r.account_id); return !!a && !a.five; };
const sum = a => a.reduce((s, v) => s + (Number(v) || 0), 0);
/* design: Main "한 주 사용 기록": week buttons, a summary line, use per day and the per-account table */
const RANK_N = 8;
function renderStats() {
  const S = state.stats, f = document.activeElement && document.activeElement.getAttribute("data-f"), box = clear($("#week")), d = S.data, dl = d ? d.days.map(dayLabel) : null;
  const nav = (off, text, cur, dis) => h("button", { type: "button", class: "btn wkb" + (cur ? " dark" : ""), "aria-pressed": cur ? "true" : null, disabled: dis, "data-f": "wk" + text, on: { click: () => setWeek(off) } }, text);
  box.append(h("div", { class: "week-h" }, h("h2", null, t("sec_stats")), dl ? h("span", { class: "num rng" }, dl[0].md + " ~ " + dl[6].md + (S.err ? ", " + t("stats_fail") : "")) : null, h("span", { class: "sp" }),
    h("div", { class: "nav" }, nav(S.offset - 1, t("prev_w")), nav(0, t("this_w"), S.offset === 0), nav(S.offset + 1, t("next_w"), false, S.offset === 0))));
  if (state.data) renderSide(Date.now());
  if (!d) { box.append(h("p", { class: "sum" }, S.err ? t("stats_fail") : t("loading"))); return; }
  if (!d.accounts.length || (!sum(d.fleet.five_hour_consumed) && !sum(d.fleet.weekly_consumed))) { box.append(h("p", { class: "sum" }, t("stats_empty"))); return; }
  const F = d.fleet, hits = F.five_hour_limit_hits, best = F.five_hour_consumed.indexOf(Math.max(...F.five_hour_consumed));
  const hours = Array.from({ length: 24 }, (_, i) => ({ i, v: sum(F.hourly_five_hour_consumed.map(r => r[i])) })).sort((a, b) => b.v - a.v).slice(0, 3).map(x => x.i).sort((a, b) => a - b);
  /* a phone shows the summary; the charts and the table open with "자세히 보기" */
  box.classList.toggle("wk-open", !!S.open);
  box.append(h("p", { class: "sum" }, tn("st_sum", h("b", null, fmtNum(sum(hits))), h("b", null, dl[best].full), h("b", null, hours.map(x => t("hour_h", x)).join(", ")))));
  const key = S.metric === "five" ? "five_hour_consumed" : "weekly_consumed", vals = F[key] || dl.map((_, i) => sum(d.accounts.map(a => a[key][i]))), seg = h("div", { class: "seg", id: "mSeg", role: "group" });
  segBtns(seg, [["five", t("m5")], ["weekly", t("mw")]], S.metric, v => { S.metric = v; renderStats(); });
  const today = new Date(), todayKey = today.getFullYear() + "-" + pad2(today.getMonth() + 1) + "-" + pad2(today.getDate()), mx = Math.max(1, ...vals);
  const chart = h("div", { class: "days", role: "img", "aria-label": t("wk_daily") + ". " + dl.map((x, i) => x.full + " " + fmtNum(vals[i] || 0)).join(", ") },
    dl.map((day, i) => { const v = vals[i] || 0, future = S.offset === 0 && d.days[i] > todayKey;
      return h("div", { class: "day" }, h("span", { class: "hb" }, hits[i] ? h("span", { class: "tag warn" }, t("hit_badge", hits[i])) : null), h("span", { class: "dv num" + (future ? " quiet" : "") }, future ? "–" : fmtNum(v)),
        h("div", { class: "dbw" }, h("div", { class: "db" + (future ? " fut" : !v ? " zero" : ""), style: { height: future ? "100%" : v ? Math.max(2, (v / mx) * 100) + "%" : "1.5%" } })), h("span", { class: "dw" }, day.wd), h("span", { class: "dm num" }, day.md)); }));
  const rows = d.accounts.map(a => ({ a, peak: a.weekly_peak, total: sum(a.five_hour_consumed), hits: sum(a.five_hour_limit_hits) })).sort((x, y) => y[S.rank] - x[S.rank] || byName(x.a, y.a)), lim = S.all ? rows.length : S.n || RANK_N, shown = rows.slice(0, lim);
  const th = (k, text, n) => h("th", { class: n ? "n" : null, "aria-sort": S.rank === k ? "descending" : null }, h("button", { type: "button", class: "hs" + (S.rank === k ? " on" : ""), "data-f": "rk" + k, on: { click: () => { S.rank = k; renderStats(); } } }, text, S.rank === k ? " ↓" : null));
  const bar = v => h("div", { class: "pk" }, h("div", { class: "gauge sm " + (v >= 100 ? "warn" : v >= 90 ? "near" : ""), "aria-hidden": "true" }, h("i", { style: { width: clamp(v, 0, 100) + "%" } })), h("span", { class: "num" }, pct(v)));
  const rest = rows.length - shown.length;
  const tr = r => h("tr", null, h("td", { title: fullName(r.a) }, h("span", { class: "an" }, provIcon(r.a.provider), acctName(r.a), r.a.removed ? h("span", { class: "quiet" }, " " + t("removed")) : null)), h("td", null, bar(r.peak)),
    h("td", { class: "n" }, noFive(r.a) ? h("span", { class: "quiet" }, t("na")) : fmtNum(r.total)), h("td", { class: "n" + (r.hits ? " hit" : " quiet") }, noFive(r.a) ? "" : t("hits_n", r.hits)));
  const table = h("div", { class: "tw" }, h("table", { class: "t rank" }, h("thead", null, h("tr", null, h("th", { class: "c1" }, t("c_acct")), th("peak", t("r_peak")), th("total", t("r_total"), true), th("hits", t("r_hits"), true))), h("tbody", null, shown.map(tr))));
  const more = rest > 0 ? [h("button", { type: "button", class: "btn", "data-f": "rkmore", on: { click: () => { S.n = lim + Math.min(rest, 10); renderStats(); } } }, t("n_more", Math.min(rest, 10))), h("button", { type: "button", class: "btn strong", "data-f": "rkall", on: { click: () => { S.all = true; renderStats(); } } }, t("n_all_show"))]
    : S.all || S.n ? h("button", { type: "button", class: "btn", "data-f": "rkless", on: { click: () => { S.all = false; S.n = 0; renderStats(); } } }, t("n_less")) : null;
  box.append(h("button", { type: "button", class: "btn wk-tg", "data-f": "wktg", "aria-expanded": String(!!S.open), on: { click: () => { S.open = !S.open; renderStats(); focusF("wktg"); } } }, t(S.open ? "n_less" : "wk_more")));
  box.append(h("div", { class: "wk2" },
    h("div", { class: "wd" }, h("div", { class: "wh" }, h("h3", null, t("wk_daily")), seg), chart, h("span", { class: "quiet note" }, t("wk_note"))),
    h("div", { class: "wr" }, h("h3", null, t("wk_by")), table, more ? h("div", { class: "more-b end" }, more) : null)));
  if (f) focusF(f);
}
async function loadStats() {
  const S = state.stats, off = S.offset, who = meKey();
  try { const d = await apiGet("/api/v1/stats/week?offset=" + off); if (off !== S.offset || who !== meKey()) return; S.data = d; S.err = false; }
  catch (e) { if (off !== S.offset || who !== meKey()) return; S.err = true; }
  renderStats(); $("#week").style.minHeight = "";
}
function setWeek(off) {
  const S = state.stats; S.offset = Math.min(0, off); S.data = null; S.err = false;
  $("#week").style.minHeight = $("#week").offsetHeight + "px"; /* keep the scroll position while loading */
  renderStats(); loadStats();
}

