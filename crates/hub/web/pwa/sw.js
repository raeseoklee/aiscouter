/* aiscouter: the service worker of the installed monitor app. Browsers offer to install a page only with one.
   It keeps nothing: the wall must always show live data. Page loads go to the network as they are; requests of the
   page itself (the API) are left alone. */
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", e => e.waitUntil(self.clients.claim()));
self.addEventListener("fetch", e => {
  if (e.request.mode === "navigate") e.respondWith(fetch(e.request));
});
