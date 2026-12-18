/* ---------- 14. help: the manual for the person's role, with a table of contents ----------
   Admins get the admin manual (and can switch to the user manual), group managers the user manual with the group
   chapter, everybody else the user manual. Never in monitor mode, never for a monitor link. Text: help-ko.js, help-en.js. */
const HLP = { book: "", q: "", sec: "", spy: false, raf: 0 };
function helpSpy() {
  let cur = null; const lim = 60;
  for (const s of document.querySelectorAll("#hlp .hl-s")) { if (s.getBoundingClientRect().top <= lim) cur = s; else break; }
  if (cur) helpMark(cur.getAttribute("data-id"));
}
const helpData = () => (lang === "ko" ? HELP_KO : HELP_EN);
const canHelp = () => (isPerson() || previewing()) && !BD.on && !isMon();
/* the books this person may read; the first is theirs */
const helpBooks = () => (isAdmin() ? ["admin", "user"] : (ME.d.manages || []).length ? ["user_mgr"] : ["user"]);
function helpSections(book) { const D = helpData(); return book === "admin" ? D.admin : book === "user_mgr" ? D.user.concat(D.manager) : D.user; }
function openHelp(sec) {
  if (!canHelp()) return;
  HLP.sec = sec || ""; HLP.q = "";
  show("help", true);
}
/* the address: /help#<section> */
function readHelpHash(hash) { HLP.sec = (hash || "").replace(/[^a-z0-9-]/g, ""); }
const helpText = blocks => blocks.map(b => (b[0] === "term" ? b[1].flat().join(" ") : b[0] === "see" || b[0] === "img" ? b[2] : Array.isArray(b[1]) ? b[1].join(" ") : b[1])).join(" ");
const helpHit = (s, q) => !q || (s.title + " " + helpText(s.blocks || [])).toLowerCase().includes(q) || (s.sub || []).some(x => helpHit(x, q));

/* screenshots (demo data): shown size in css px, per language; the files carry more pixels for sharp text */
const HELP_IMG = {"ask.en":[620,279],"ask.ko":[620,279],"auto.en":[640,749],"auto.ko":[640,730],"inuse.en":[900,210],"inuse.ko":[900,210],"invite.en":[480,369],"invite.ko":[480,369],"limits.en":[900,211],"limits.ko":[900,211],"main.en":[1000,466],"main.ko":[1000,466],"ranges.en":[713,370],"ranges.ko":[713,356],"share.en":[720,506],"share.ko":[720,506],"watch.en":[900,128],"watch.ko":[900,128]};
function helpImg(name, cap) {
  const k = name + "." + (lang === "en" ? "en" : "ko"), d = HELP_IMG[k]; if (!d) return null;
  return h("figure", { class: "hl-fig" }, h("img", { src: "/help/img/" + k + ".webp", width: d[0], height: d[1], alt: cap, loading: "lazy", decoding: "async", style: "max-width:min(100%," + d[0] + "px)" }), h("figcaption", null, cap));
}
function helpBlock(b) {
  const [k, v] = b;
  if (k === "p") return h("p", null, v);
  if (k === "ul" || k === "ol") return h(k, null, v.map(x => h("li", null, x)));
  if (k === "note" || k === "warn") return h("div", { class: "hl-" + k }, icon(k === "warn" ? "alert" : "check"), h("p", null, v));
  if (k === "term") return h("dl", { class: "hl-term" }, v.map(([a, e]) => h("div", null, h("dt", null, a), h("dd", null, e))));
  if (k === "img") return helpImg(v, b[2]);
  if (k === "see" && !helpBooks().some(x => helpHas(helpSections(x), b[1]))) return null; /* a chapter this person does not get */
  if (k === "see") return h("p", { class: "hl-see" }, h("a", { href: "#" + b[1], "data-f": "hps:" + b[1], on: { click: e => { e.preventDefault(); helpGo(b[1]); } } }, b[2] + " →"));
  return null;
}
function helpSection(s, lvl, q) {
  return h("section", { class: "hl-s l" + lvl, id: "h-" + s.id, "data-id": s.id },
    h(lvl ? "h3" : "h2", { tabindex: "-1" }, s.title, h("a", { class: "hl-a", href: "#" + s.id, "aria-label": t("hp_link", s.title), on: { click: e => { e.preventDefault(); helpGo(s.id); } } }, "#")),
    (s.blocks || []).map(helpBlock), (s.sub || []).filter(x => helpHit(x, q)).map(x => helpSection(x, 1, q)));
}
/* a link into the other book (the admin manual points at the user manual) switches the book first */
const helpHas = (list, id) => list.some(s => s.id === id || helpHas(s.sub || [], id));
function helpGo(id) {
  if (!document.getElementById("h-" + id)) { const b = helpBooks().find(x => helpHas(helpSections(x), id)); if (!b) return; HLP.book = b; HLP.q = ""; HLP.sec = id; helpRender(); }
  const e = document.getElementById("h-" + id); if (!e) return;
  HLP.sec = id; setUrl();
  const d = $("#hlp .hl-toc details"); if (d && narrow()) d.open = false;
  e.scrollIntoView({ block: "start" }); helpMark(id); e.querySelector("h2,h3").focus({ preventScroll: true });
}
function helpMark(id) {
  for (const a of document.querySelectorAll("#hlp .hl-toc a")) { const on = a.getAttribute("data-id") === id; a.classList.toggle("on", on); if (on) a.setAttribute("aria-current", "location"); else a.removeAttribute("aria-current"); }
}
function helpRender() {
  const box = clear($("#hlp")); if (!canHelp()) { show("dash"); return; }
  const books = helpBooks(); if (!books.includes(HLP.book)) HLP.book = books[0];
  const q = HLP.q.trim().toLowerCase(), secs = helpSections(HLP.book).filter(s => helpHit(s, q));
  const tocItem = (s, lvl) => h("li", null, h("a", { href: "#" + s.id, class: "l" + lvl, "data-id": s.id, "data-f": "hpt:" + s.id, on: { click: e => { e.preventDefault(); helpGo(s.id); } } }, s.title),
    !lvl && s.sub && s.sub.length ? h("ol", null, s.sub.filter(x => helpHit(x, q)).map(x => tocItem(x, 1))) : null);
  const search = h("label", { class: "search hl-q" }, h("span", { class: "sr" }, t("hp_search")), icon("search"), h("input", { type: "search", id: "hpQ", "data-f": "hpq", placeholder: t("hp_search"), autocomplete: "off", value: HLP.q,
    on: { input: e => { HLP.q = e.target.value; helpRender(); const n = $("#hpQ"); n.focus(); n.setSelectionRange(n.value.length, n.value.length); } } }));
  const tabs = books.length > 1 ? h("div", { class: "seg hl-books", role: "group", "aria-label": t("hp_books") }, books.map(b => h("button", { type: "button", "aria-pressed": String(b === HLP.book), "data-f": "hpb:" + b, on: { click: () => { HLP.book = b; HLP.sec = ""; setUrl(); helpRender(); scrollTo(0, 0); focusF("hpb:" + b); } } }, t("hp_b_" + b)))) : null;
  const toc = h("nav", { class: "hl-toc", "aria-label": t("hp_toc") }, h("details", narrow() ? null : { open: "" }, h("summary", null, t("hp_toc")), h("ol", null, secs.map(s => tocItem(s, 0)))));
  box.append(conHeader(t("hp_h"), "hp"),
    h("div", { class: "hl" },
      h("aside", { class: "hl-side" }, search, toc),
      h("main", { class: "hl-main", id: "hlMain" }, h("div", { class: "hl-top" }, h("h1", null, t("hp_t_" + HLP.book)), tabs),
        secs.length ? secs.map(s => helpSection(s, 0, q)) : h("p", { class: "quiet" }, t("hp_none")))));
  meMenus();
  /* the part in view (the last heading above the upper fifth of the window) is marked in the table of contents */
  if (!HLP.spy) { HLP.spy = true; addEventListener("scroll", () => { if (UI.screen !== "help" || HLP.raf) return; HLP.raf = requestAnimationFrame(() => { HLP.raf = 0; helpSpy(); }); }, { passive: true }); }
  if (HLP.sec) requestAnimationFrame(() => { const e = document.getElementById("h-" + HLP.sec); if (e) { e.scrollIntoView({ block: "start" }); helpMark(HLP.sec); } });
}
$("#btnHelp").addEventListener("click", () => openHelp());
