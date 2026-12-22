/* ---------- 15c. the usage report (/admin, and /team for the managers of a group) ----------
   Which subscriptions are hardly used and which are too small, over whole weeks. The hub works everything out
   (report.rs); this only draws it. */
const REP = { weeks: 4, f: "all", q: {}, key: "", at: 0, d: null };
const REP_CLS = ["short", "room", "fit", "hold"], REP_CUR = ["KRW", "USD", "EUR", "JPY", "GBP"];
/* months of records: asked again only after a while, a change of the span or of a price */
async function repLoad(path, force) {
  const key = path + "?weeks=" + REP.weeks;
  if (!force && REP.d && REP.key === key && Date.now() - REP.at < 5 * MIN) return;
  const d = await apiCall("GET", "/api/v1/" + key, undefined, 60000);
  if (key === path + "?weeks=" + REP.weeks) Object.assign(REP, { d, key, at: Date.now() });
}
const repRedraw = () => (UI.screen === "admin" ? admRender() : teamRender());
const repReload = () => (UI.screen === "admin" ? admLoad() : teamLoad());
function priceText(p) {
  try { return new Intl.NumberFormat(locale(), { style: "currency", currency: p.currency, currencyDisplay: "narrowSymbol", maximumFractionDigits: p.amount % 1 ? 2 : 0, minimumFractionDigits: 0 }).format(p.amount); } catch (e) { return fmtNum(p.amount, 2) + " " + p.currency; }
}
/* sums of different currencies stand one under the other */
const monies = L => (L.length ? L.map(p => h("div", { class: "num" }, priceText(p))) : h("span", { class: "quiet" }, "–"));
function repBar(v) {
  if (v == null) return h("span", { class: "quiet" }, t("rp_norec"));
  return h("div", { class: "a-bar" }, h("div", { class: "a-bl" }, h("div", { class: "gauge" + (v >= 90 ? " near" : ""), "aria-hidden": "true" }, h("i", { style: { width: clamp(v, 0, 100) + "%" } })), h("span", { class: "a-pct" + (v >= 90 ? " near" : "") }, pct(v))));
}
const repTag = c => h("span", { class: "tag rp-" + c }, t("rp_" + c));
async function priceDialog(a) {
  const name = a.label, cur = a.price ? a.price.currency : REP.cur || (lang === "ko" ? "KRW" : "USD"), list = [...new Set(REP_CUR.concat(cur))];
  const f = field("rpA", t("rp_price"), t("rp_price_ph"), { inputmode: "decimal", autocomplete: "off", value: a.price ? String(a.price.amount) : "" });
  const s = h("select", { class: "sel", id: "rpC", "aria-label": t("rp_cur"), "data-f": "rpc" }, list.map(c => h("option", { value: c, selected: c === cur }, c)));
  const ok = await ask(t("rp_price_h", name), t("rp_price_p"), [f.row[0], h("div", { class: "rp-pr" }, f.i, s)], t("ac_save"), async () => {
    const raw = f.i.value.replace(/[,\s]/g, ""), v = Number(raw);
    if (raw && !(v >= 0 && Number.isFinite(v))) { f.i.focus(); return t("er_invalid_price"); }
    await api("PUT", "report/prices/" + enc(a.account_id), { price: raw ? { amount: v, currency: s.value } : null }); REP.cur = s.value;
  });
  if (ok) { REP.at = 0; repReload(); }
}
async function repCsv(path) {
  try {
    const r = await apiCall("GET", "/api/v1/" + path + "?weeks=" + REP.weeks + "&format=csv&lang=" + lang, undefined, 60000), url = URL.createObjectURL(r.blob), a = h("a", { href: url, download: r.name || "aiscouter-report.csv" });
    document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url), 1000);
  } catch (e) { tell(errText(e)); }
}
/* the whole page: `path` is where the report comes from, `prices` whether they can be changed here */
function reportView(path, title, prices) {
  const seg = segBox("rpW", t("rp_span"), [4, 8, 12].map(n => [n, t("rp_weeks", n)]), REP.weeks, v => { REP.weeks = v; repRedraw(); repReload(); });
  const top = head(title, t("rp_p"), seg, acBtn("", t("rp_csv"), () => repCsv(path), { "data-f": "rpcsv" }));
  const D = REP.key === path + "?weeks=" + REP.weeks ? REP.d : null; if (!D) return [top, h("p", { class: "quiet" }, t("loading"))];
  const by = c => D.accounts.filter(a => a.class === c), gname = id => (D.groups.find(g => g.id === id) || {}).name, day = s => dayLabel(s).md;
  const q = (REP.q.rep || "").trim().toLowerCase(), hit = a => !q || (a.label + " " + a.provider + " " + (a.owner || "") + " " + a.groups.map(gname).join(" ")).toLowerCase().includes(q);
  const up = (x, y) => (x.average_peak || 0) - (y.average_peak || 0), list = REP_CLS.flatMap(c => by(c).sort(c === "room" ? up : (x, y) => up(y, x))).filter(a => (REP.f === "all" || a.class === REP.f) && hit(a));
  const span = !D.weeks ? t("rp_none") : t("rp_from", day(D.from), day(D.to), D.weeks) + (D.weeks < D.weeks_asked ? " " + t("rp_less", D.weeks) : "");
  const L = k => t("rp_c_" + k), one = a => h("tr", null,
    acctCell(a), cell(L("who"), a.owner != null ? h("span", { class: "own-n" }, t("k_user", a.owner)) : a.groups.length ? a.groups.map(gname).join(", ") : h("span", { class: "quiet" }, t("rp_nogroup"))),
    cell(L("class"), repTag(a.class)), cell(L("avg"), repBar(a.average_peak)),
    cell(L("high"), a.highest ? h("span", { class: "num" }, pct(a.highest.used), h("small", null, t("rp_week", day(a.highest.week)))) : h("span", { class: "quiet" }, "–")),
    cell(L("hits"), h("span", { class: "num" }, t("rp_times", a.limit_hits))), cell(L("n"), h("span", { class: "num" }, t("rp_weeks", a.weeks))),
    cell(L("price"), a.price ? h("span", { class: "num" }, priceText(a.price)) : prices ? null : h("span", { class: "quiet" }, "–"), prices ? h("button", { type: "button", class: "link rp-e", "data-f": "rpp:" + a.account_id, "aria-label": a.label + ": " + t(a.price ? "rp_edit" : "rp_add"), on: { click: () => priceDialog(a) } }, t(a.price ? "rp_edit" : "rp_add")) : null),
    cell(L("unused"), a.unused ? h("span", { class: "num" }, priceText(a.unused)) : h("span", { class: "quiet" }, "–")));
  const sum = (name, g, cls) => h("tr", { class: cls || null }, h("td", null, h("b", null, name)), cell(L("cnt"), h("span", { class: "num" }, t("cnt", g.accounts))), cell(L("avg"), repBar(g.average_peak)), cell(L("sum"), monies(g.prices)), cell(L("unused"), monies(g.unused)));
  const spend = (s, k) => (s && s[k] != null ? h("span", { class: "num" }, money(s[k], s.currency)) : h("span", { class: "quiet" }, "–"));
  return [top, h("p", { class: "quiet rp-span" }, span),
    sumStrip(REP_CLS.map(c => [t("rp_" + c), t("cnt", by(c).length)])),
    D.groups.length ? h("div", { class: "a-blk" }, h("h2", { class: "a-h2" }, t("rp_groups")), h("p", { class: "quiet" }, t(D.groups.length > 1 ? "rp_groups_p" : "rp_unused_p")),
      table([[L("group"), null, "26%"], [L("cnt"), null, "12%"], [L("avg"), null, "26%"], [L("sum"), null, "18%"], [L("unused"), null, "18%"]], D.groups.map(g => sum(g.name, g)).concat(D.groups.length > 1 ? sum(t("rp_all"), D.total, "rp-tot") : []), "a-repg", "", 640)) : null,
    h("div", { class: "a-blk" }, h("h2", { class: "a-h2" }, t("rp_accts")), h("p", { class: "quiet" }, t("rp_accts_p")),
      h("div", { class: "a-tb" }, segBox("rpF", L("class"), [["all", t("all")]].concat(REP_CLS.map(c => [c, t("rp_" + c)])), REP.f, v => { REP.f = v; repRedraw(); }), searchBox(REP.q, "rep", t("ac_search"), t("ac_search"), repRedraw)),
      table([[L("acct"), null, "17%"], [L("who"), null, "13%"], [L("class"), null, "9%"], [L("avg"), null, "16%"], [L("high"), null, "10%"], [L("hits"), null, "8%"], [L("n"), null, "7%"], [L("price"), null, "10%"], [L("unused"), null, "10%"]], list.map(one), "a-rep", t("none_"), 1080)),
    D.metered.length ? h("div", { class: "a-blk" }, h("h2", { class: "a-h2" }, t("rp_met")), h("p", { class: "quiet" }, t("rp_met_p")),
      table([[L("acct")], [t("rp_m_day")], [t("rp_m_week")], [t("rp_m_month")], [t("rp_m_total")], [t("rp_m_period")]], D.metered.map(m => h("tr", null, acctCell(m), ["day", "week", "month", "total", "period"].map(k => cell(t("rp_m_" + k), spend(m.spend, k))))), "a-repm", "", 640)) : null];
}
