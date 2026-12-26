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

  const icon = "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200"><linearGradient id="yin-pink" x1=".2" y1="0" x2=".7" y2="1"><stop offset="0" stop-color="#fd3cae"/><stop offset=".45" stop-color="#fa298f"/><stop offset="1" stop-color="#a01a7e"/></linearGradient><circle cx="100" cy="100" r="100" fill="#050b14"/><path fill="url(#yin-pink)" d="M27.9 150.4C27.2 144.8 27.4 138.9 28.6 133.4C30.4 125.8 34.2 118.8 39 112.6C43.9 106.5 49.7 101.1 55.8 96.2C62 91.4 68.3 87.2 75 82.8C81.6 78.5 88.4 74 92.8 67.7C97.1 61.3 98.9 53.1 98.2 45.3C97.6 37.4 94.5 30 90.5 23.3C88.5 19.9 86.1 16.6 83.5 13.6A88 88 0 0 0 27.9 150.4zM92.4 12.3C97.6 14.6 102.6 17.6 106.7 21.5C112.5 26.8 116.6 33.6 119.5 40.9C122.5 48.2 124.2 55.9 125.3 63.6C126.5 71.4 127 79 127.4 86.9C127.9 94.8 128.3 103 131.6 109.9C134.9 116.8 141.2 122.5 148.3 125.8C155.4 129.2 163.3 130.3 171.2 130.1C175.2 130.1 179.2 129.7 183.1 128.9A88 88 0 0 0 92.4 12.3zM179.7 137.2C175.2 140.6 170 143.4 164.6 145.1C157.2 147.4 149.2 147.6 141.4 146.5C133.7 145.4 126.1 143 118.8 140.1C111.6 137.2 104.7 133.8 97.6 130.3C90.6 126.7 83.3 123 75.6 122.4C68 121.9 59.9 124.5 53.5 128.9C47 133.4 42.1 139.7 38.3 146.6C36.4 150.1 34.7 153.7 33.4 157.5A88 88 0 0 0 179.7 137.2zM87.5 100a12.5 12.5 0 1 0 25 0a12.5 12.5 0 1 0 -25 0z"/></svg>');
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
