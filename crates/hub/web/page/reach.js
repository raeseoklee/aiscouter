/* ---------- 14b. settings: from which addresses the page can be reached ----------
   ADM.d.ranges is the hub's word: the list, whether addresses tell clients apart, and who was seen or refused. */
const rgLine = r => r.range + (r.note ? "  # " + r.note : "");
/* one line is one address or network, with an optional note after # */
const rgRead = text => text.split("\n").map((l, i) => { const [a, ...n] = l.split("#"); return { n: i + 1, range: a.trim(), note: n.join("#").trim() }; }).filter(r => r.range || r.note);
function rgWhy(d) {
  const one = (d.seen.find(s => !s.shared) || {}).address || d.own_address;
  if (d.told_apart === "unknown") return [t("rg_first", one)];
  if (d.told_apart === "no") return [t(d.reason === "gateway" ? "rg_gateway" : "rg_one", d.reason === "gateway" ? d.own_address : one), t(d.front_configured ? "rg_do_front" : "rg_do")];
  return d.seen.length === 1 && d.seen[0].browsers > 1 ? [t("rg_nat", d.seen[0].address)] : [];
}
const rgList = L => h("ul", { class: "rg-l" }, L.map(([a, ...x]) => h("li", null, h("span", null, a), x.map(y => h("span", { class: "quiet" }, y)))));
function rangesForm() {
  const d = ADM.d.ranges, ok = d.told_apart === "yes", on = ok || d.ranges.length > 0, why = rgWhy(d), say = h("div", { class: "err", role: "alert" }), done = h("span", { role: "status", class: "quiet" }, ADM.saidAt === "ranges" ? ADM.said : "");
  const text = h("textarea", { class: "in rg", id: "rgT", rows: Math.min(10, Math.max(4, d.ranges.length + 1)), disabled: !on, spellcheck: "false", autocomplete: "off", placeholder: "192.0.2.0/24  # " + t("rg_eg"), "data-f": "ranges", "aria-describedby": "rgH" }); text.value = text.defaultValue = d.ranges.map(rgLine).join("\n");
  text.addEventListener("input", () => { ADM.dirty = true; done.textContent = ""; });
  const mine = () => { text.value = text.value.replace(/\s*$/, "") + (text.value.trim() ? "\n" : "") + d.own_address + "  # " + t("rg_me"); ADM.dirty = true; clear(say); text.focus(); };
  const save = acBtn("primary", t("ac_save"), async () => {
    const L = rgRead(text.value); clear(say); save.disabled = true;
    try { ADM.d.ranges = await api("PUT", "settings/ranges", { ranges: L.map(r => ({ range: r.range, note: r.note })) }); saved("ranges"); admRender(); admLoad(); return; } catch (e) {
      const b = e.body || {};
      if (b.code === "invalid_ranges") addKids(say, b.lines.map(x => h("div", null, x.code === "too_many" ? t("rg_too_many") : t("rg_line", L[x.index].n, t("rg_" + x.code, L[x.index].range)))));
      else if (b.code === "own_address_outside") addKids(say, [h("div", null, t("rg_out", b.address)), acBtn("", t("rg_add"), mine, { "data-f": "rgadd" })]);
      else say.append(errText(e));
    }
    save.disabled = false;
  }, { "data-f": "rgsave", disabled: !on });
  const again = acBtn("", t("rg_again"), () => { admLoad(); }, { "data-f": "rgagain" }), x = d.refused, n = k => t("rg_times", k);
  return h("section", { "aria-labelledby": "rgh" }, h("h3", { id: "rgh", style: { marginTop: "36px" } }, t("rg_h")), h("p", { class: "adm-s" }, t("rg_p")),
    d.direct ? h("div", { class: "notice bad rg-w" }, icon("alert"), h("div", null, t("rg_direct", d.direct.count, fmtAgo(Date.now() - ts(d.direct.last_at))))) : null,
    why.length ? h("div", { class: "box rg-w" }, why.map(w => h("p", null, w)), ok ? null : h("div", { class: "acts-r" }, again)) : null,
    h("label", { class: "fld", for: "rgT" }, t("rg_lab")), text, h("p", { class: "hintp", id: "rgH" }, t("rg_hint"), " ", t("rg_own", d.own_address)), say,
    h("div", { class: "addr" }, save, done),
    nfFold("rgseen", t("rg_seen", d.seen.length), rgList(d.seen.map(s => [s.address, fmtAgo(Date.now() - ts(s.last_at)), s.browsers ? t("rg_browsers", s.browsers) : "", s.shared ? t("rg_inner") : ""])), ok ? again : null),
    x.total ? nfFold("rgref", t("rg_ref", x.total, fmtStamp(ts(x.since))), rgList(x.last.map(s => [s.address, n(s.count), fmtAgo(Date.now() - ts(s.last_at))]))) : null,
    h("p", { class: "hintp" }, t("rg_lost")));
}
