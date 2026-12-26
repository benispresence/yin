// The wallet as websites see it: an EIP-1193 provider, announced as EIP-6963 has
// it. It runs in the page and holds nothing secret.
"use strict";
(() => {
  const open = new Map();
  const listeners = new Map();
  const start = crypto.getRandomValues(new Uint32Array(2)).join("");
  let count = 0;
  let accounts = null;
  let chain = null;

  function emit(name, value) {
    for (const f of [...(listeners.get(name) ?? [])]) {
      try {
        f(value);
      } catch (error) {
        setTimeout(() => { throw error; });
      }
    }
  }

  function learn(method, result) {
    if (method === "eth_accounts" || method === "eth_requestAccounts") {
      const changed = accounts !== null && accounts.join() !== result.join();
      const first = accounts === null;
      accounts = [...result];
      if (changed || (first && method === "eth_requestAccounts")) emit("accountsChanged", [...result]);
    }
    if (method === "eth_chainId") {
      const before = chain;
      chain = result;
      if (before === null) emit("connect", { chainId: result });
      else if (before !== result) emit("chainChanged", result);
    }
  }

  function ask(method, params) {
    return new Promise((resolve, reject) => {
      const id = `${start}-${++count}`;
      open.set(id, { method, resolve, reject });
      window.postMessage({ yinWallet: "ask", id, method, params }, location.origin);
    });
  }

  window.addEventListener("message", (event) => {
    const m = event.data;
    if (event.source !== window || m?.yinWallet !== "answer") return;
    if (m.changed) {
      if (accounts !== null) ask("eth_accounts").catch(() => {});
      if (chain !== null) ask("eth_chainId").catch(() => {});
      return;
    }
    const question = open.get(m.id);
    if (!question) return;
    open.delete(m.id);
    if (m.error) {
      const error = new Error(m.error.message);
      error.code = m.error.code;
      question.reject(error);
    } else {
      const result = m.result ?? null;
      learn(question.method, result);
      question.resolve(result);
    }
  });

  const provider = {
    isYin: true,
    get chainId() { return chain; },
    get selectedAddress() { return accounts?.[0] ?? null; },
    isConnected: () => true,
    request(question) {
      if (typeof question?.method !== "string") {
        const error = new Error("a request needs a method");
        error.code = -32600;
        return Promise.reject(error);
      }
      return ask(question.method, question.params);
    },
    on(name, f) {
      if (!listeners.has(name)) listeners.set(name, []);
      listeners.get(name).push(f);
      return provider;
    },
    removeListener(name, f) {
      const list = listeners.get(name) ?? [];
      if (list.includes(f)) list.splice(list.indexOf(f), 1);
      return provider;
    },
    // Old names that some websites still use.
    enable: () => provider.request({ method: "eth_requestAccounts" }),
    sendAsync(question, done) {
      provider.request(question).then(
        (result) => done(null, { id: question.id, jsonrpc: "2.0", result }),
        (error) => done(error),
      );
    },
  };
  provider.addListener = provider.on;
  provider.off = provider.removeListener;

  const icon = "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200"><circle cx="100" cy="100" r="100" fill="#050b14"/><circle cx="100" cy="100" r="89.3" fill="#fa298f"/><path fill="#050b14" d="M95.5 194.6C50.4 192.4 12.9 158.5 6.4 113.9C-1.2 62.1 34.5 13.9 86.1 6.4C137.9 -1.2 186.1 34.5 193.6 86.1C202.3 145.1 155 197.3 95.5 194.6zM103.2 189.3C129.4 188.1 152.5 176.6 169.2 156.6C173.8 151.1 179.8 141.3 179 140.5C178.9 140.4 178.2 140.7 177.9 141.1C177.6 141.4 173.7 144.8 172.5 145.8C151.5 162.7 119 166 96.7 153.3C79.6 143.6 71.7 125 79.6 113.1C80.9 111.3 81 110.8 80.1 109C73.9 96.8 54.4 101.2 44.8 117C35.8 131.9 35.9 151.4 45.1 166.7C48.4 172.2 49.3 173.2 52.6 175.3C66.6 184.1 80.1 188.5 95.7 189.3C99 189.4 99.8 189.4 103.2 189.3zM25.6 147.7C25.6 147.5 25.4 146.4 25.2 145.4C19.4 119.6 29 90.9 48.6 75.2C67.1 60.4 90.8 60.7 98.9 75.9C99.9 77.9 100.6 78.3 102.6 78.3C115.5 78.3 121.4 60.9 113.7 45.4C104.9 27.4 84.4 16.8 63.6 19.4C61.7 19.7 61.4 19.8 58.6 21.2C19.2 41.6 1.3 86.3 15.6 129.1C18.5 138 25.6 151.1 25.6 147.7zM147.7 139.1C165.7 137.2 181.5 125.1 188.2 108.2C189.4 105.2 189.3 93.7 188.1 85.5C181.7 43.8 144.7 11.5 102.4 10.8C94.3 10.6 93.7 11 99.2 12.9C123.3 20.8 142.5 42.4 146.9 66.3C151.2 89.9 139.6 110.9 122.1 111.1C118.7 111.1 118.4 111.2 117.1 113.9C110.8 127.3 127.7 141.3 147.7 139.1z"/><circle cx="100" cy="100" r="14.6" fill="#fa298f"/></svg>');
  const info = Object.freeze({ uuid: crypto.randomUUID(), name: "Yin Wallet", icon, rdns: "wallet.yin" });
  const detail = Object.freeze({ info, provider });
  const announce = () => window.dispatchEvent(new CustomEvent("eip6963:announceProvider", { detail }));
  window.addEventListener("eip6963:requestProvider", announce);
  announce();

  window.yin = provider;
  // Another wallet may be there already, and it keeps its place.
  if (!window.ethereum) {
    Object.defineProperty(window, "ethereum", { value: provider, configurable: true, writable: true });
    window.dispatchEvent(new Event("ethereum#initialized"));
  }
})();
