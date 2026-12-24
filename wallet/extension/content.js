// Carries a page's questions (from inpage.js) to the wallet and the answers back.
"use strict";
(() => {
  let port = null;
  const open = new Set();
  const say = (message) => window.postMessage({ yinWallet: "answer", ...message }, location.origin);

  function connect() {
    port = chrome.runtime.connect({ name: "page" });
    port.onMessage.addListener((message) => {
      open.delete(message.id);
      say(message);
    });
    port.onDisconnect.addListener(() => {
      port = null;
      for (const id of open) say({ id, error: { code: 4900, message: "the wallet has stopped, so ask again" } });
      open.clear();
    });
  }

  window.addEventListener("message", (event) => {
    const m = event.data;
    if (event.source !== window || m?.yinWallet !== "ask" || typeof m.id !== "string") return;
    try {
      if (!port) connect();
      open.add(m.id);
      port.postMessage({ id: m.id, method: m.method, params: m.params });
    } catch {
      open.delete(m.id);
      say({ id: m.id, error: { code: 4900, message: "the wallet was updated, so load the page again" } });
    }
  });
})();
