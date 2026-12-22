/* ---------- the forecast: when a limit runs out at the pace of the last hour or day ----------
   The hub works the moment out (runs_out_at); every view shows it through these functions, so no two of them disagree. */
/* an estimate, so never to the minute: ten minutes, or the hour when it is more than a day away */
function outClock(ms, now) {
  const d = new Date(ms); d.setMinutes(ms - now > DAY_MS ? 0 : d.getMinutes() - d.getMinutes() % 10, 0, 0);
  return fmtClock(d.getTime());
}
const outAt = (w, now) => (w && w.out != null && w.used < 100 && futureReset(w, now) ? w.out : null);
function outText(w, now) {
  const at = outAt(w, now); if (at == null) return null;
  return at - now < 10 * MIN ? t("run_soon") : t("run_at", outClock(at, now));
}
function outEl(w, now, old) { const s = old ? null : outText(w, now); return s ? h("span", { class: "runs", title: t("run_t") }, s) : null; }
/* a phone row has one line for both windows: the main one, and the 5-hour one by name */
function outPair(w, f5, now, old) {
  const a = outEl(w, now, old), b = outEl(f5, now, old); if (b) b.prepend(t("w5") + " ");
  return a || b ? h("div", { class: "runs2" }, a, b) : null;
}
/* the sentence under the chart of an opened account */
function projection(a, w, pts, now) {
  if (state.forecast === false || problemOf(a) || isPaused(a) || !futureReset(w, now)) return null;
  if (w.used >= 100) return t("proj_full");
  const at = outAt(w, now);
  if (at != null) return at - now < 10 * MIN ? t("proj_soon") : t("proj_hit", outClock(at, now));
  /* too little to go by: say nothing rather than "it lasts" */
  let i = pts.length - 1; while (i > 0 && pts[i].u >= pts[i - 1].u - 1) i--;
  return i < 0 || pts.length - i < 3 || pts[i].t > now - (w.kind === "five_hour" ? HOUR / 2 : DAY_MS) ? null : t("proj_none");
}
