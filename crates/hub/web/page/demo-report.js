/* ---------- 4c. demo: the usage report ----------
   Made-up weeks, the same on every visit; the sums follow report.rs. `accts`: {account_id, provider, label, owner, groups} */
const DEMO_PRICE = new Map([["claude-01", { amount: 200, currency: "USD" }], ["claude-02", { amount: 30, currency: "USD" }], ["claude-03", { amount: 200, currency: "USD" }], ["claude-04", { amount: 30, currency: "USD" }], ["codex-21", { amount: 300000, currency: "KRW" }], ["codex-22", { amount: 300000, currency: "KRW" }]]);
function demoReport(all, groups, want, csv) {
  const accts = all.filter(a => !isKeyProv(a.provider)), metered = all.filter(a => isKeyProv(a.provider)).map(a => ({ account_id: a.account_id, provider: a.provider, label: a.label, spend: a.spend || null }));
  const r1 = v => Math.round(v * 10) / 10, mean = L => (L.length ? r1(L.reduce((s, x) => s + x, 0) / L.length) : null);
  const mon = new Date(); mon.setHours(0, 0, 0, 0); mon.setDate(mon.getDate() - ((mon.getDay() + 6) % 7));
  const date = n => { const d = new Date(mon); d.setDate(d.getDate() + n); return d.getFullYear() + "-" + pad2(d.getMonth() + 1) + "-" + pad2(d.getDate()); };
  const weeks = Math.min(want, 9), accounts = accts.map((a, i) => {
    const base = [22, 64, 78, 97, 31, 55, 12, 88][i % 8], n = i % 11 === 6 ? 1 : weeks, peaks = Array.from({ length: n }, (_, k) => clamp(base + ((i * 7 + k * 13) % 17) - 8, 0, 100));
    const avg = mean(peaks), top = Math.max(...peaks), hits = base > 90 ? 2 + i % 5 : 0, price = DEMO_PRICE.get(a.account_id) || null;
    return Object.assign(a, { average_peak: avg, highest: { used: top, week: date(-7 * (n - peaks.indexOf(top))) }, limit_hits: hits, weeks: n, class: n < 2 ? "hold" : hits || avg >= 90 || top >= 100 ? "short" : avg < 40 ? "room" : "fit",
      price, unused: price && { amount: Math.round(price.amount * (100 - avg)) / 100, currency: price.currency } });
  });
  const sums = L => [...L.filter(Boolean).reduce((m, p) => m.set(p.currency, (m.get(p.currency) || 0) + p.amount), new Map())].sort().map(([currency, amount]) => ({ amount: Math.round(amount * 100) / 100, currency }));
  const total = L => ({ accounts: L.length, average_peak: mean(L.map(a => a.average_peak)), prices: sums(L.map(a => a.price)), unused: sums(L.map(a => a.unused)) });
  const d = { weeks_asked: want, weeks, from: date(-7 * weeks), to: date(-1), accounts, groups: groups.map(g => Object.assign({ id: g.id, name: g.name }, total(accounts.filter(a => a.groups.includes(g.id))))), total: total(accounts), metered };
  if (!csv) return d;
  const q = v => '"' + String(v == null ? "" : v).replace(/"/g, '""') + '"', rows = [["account", "service", "average_peak", "weeks", "result"]].concat(accounts.map(a => [a.label, a.provider, a.average_peak, a.weeks, a.class]));
  return { blob: new Blob(["\ufeff" + rows.map(x => x.map(q).join(",")).join("\r\n")], { type: "text/csv" }), name: "aiscouter-report-demo.csv" };
}
