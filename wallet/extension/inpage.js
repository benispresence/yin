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

  const icon = "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="7" fill="#dfae55"/><circle cx="16" cy="16" r="11" fill="#fbfaf6"/><path d="M16 5a11 11 0 0 0 0 22z" fill="#15150f"/></svg>');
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
