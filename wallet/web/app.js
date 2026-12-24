// Draws what the wallet says and does what it asks for. Every decision is made
// in ../src. The same page runs in the browser extension and in the Android app.
import { askNode, loadCore } from "./core.js";

const phone = window.YinPhone; // the Android app's side, see android/
const place = document.getElementById("app");
const hash = location.hash.slice(1);
const role = phone ? "phone" : hash === "tab" ? "tab" : hash.startsWith("ask=") ? "ask" : "popup";
document.documentElement.dataset.role = role;

const hex = (bytes) => "0x" + [...new Uint8Array(bytes)].map((b) => b.toString(16).padStart(2, "0")).join("");
const unhex = (text) => Uint8Array.from(text.slice(2).match(/../g) ?? [], (b) => parseInt(b, 16));
const pause = (ms) => new Promise((done) => setTimeout(done, ms));

// Where things are kept, and how to reach a node

const answers = new Map();
window.yinAnswer = (id, body) => {
  answers.get(id)?.(body);
  answers.delete(id);
};
let calls = 0;
let lastSaved = "";
const device = phone
  ? {
      load: async () => JSON.parse(phone.load() || "null"),
      save: async (store) => {
        if (!phone.save(JSON.stringify(store))) throw new Error("could not save");
      },
      loadSession: async () => null,
      saveSession: async () => {},
      ask: (url, body) =>
        new Promise((done) => {
          answers.set(++calls, done);
          phone.ask(calls, url, body);
        }),
      copy: async (text) => phone.copy(text),
    }
  : {
      load: async () => (await chrome.storage.local.get("store")).store ?? null,
      save: async (store) => {
        lastSaved = JSON.stringify(store);
        await chrome.storage.local.set({ store });
      },
      loadSession: async () => (await chrome.storage.session.get("session")).session ?? null,
      saveSession: (session) =>
        session ? chrome.storage.session.set({ session }) : chrome.storage.session.remove("session"),
      ask: askNode,
      copy: (text) => navigator.clipboard.writeText(text),
    };

// The vault: AES-256 with a key that takes long to guess from the password

const ROUNDS = 600000;
async function vaultKey(password, salt, rounds, use) {
  const base = await crypto.subtle.importKey("raw", new TextEncoder().encode(password), "PBKDF2", false, ["deriveKey"]);
  const how = { name: "PBKDF2", hash: "SHA-256", salt, iterations: rounds };
  return crypto.subtle.deriveKey(how, base, { name: "AES-GCM", length: 256 }, false, [use]);
}

async function seal(password, text) {
  const salt = crypto.getRandomValues(new Uint8Array(32));
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const key = await vaultKey(password, salt, ROUNDS, "encrypt");
  const data = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, key, new TextEncoder().encode(text));
  return { kind: "PBKDF2-SHA256 AES-256-GCM", rounds: ROUNDS, salt: hex(salt), iv: hex(iv), data: hex(data) };
}

async function open(password, blob) {
  try {
    const key = await vaultKey(password, unhex(blob.salt), blob.rounds, "decrypt");
    const text = await crypto.subtle.decrypt({ name: "AES-GCM", iv: unhex(blob.iv) }, key, unhex(blob.data));
    return new TextDecoder().decode(text);
  } catch {
    return null; // a wrong password
  }
}

// The screen

let shown = "";
let pressed = false;
let held = null;

function draw(view) {
  const { html, new: fresh, secret } = view;
  held = null;
  if (html === shown) return;
  // A button that is being pressed must not disappear under the finger.
  if (pressed && !fresh) {
    held = view;
    return;
  }
  shown = html;
  phone?.secret(secret);
  const old = place.querySelector("main");
  const active = document.activeElement?.id;
  // The same screen again keeps what was typed and chosen.
  const typed = fresh ? [] : [...place.querySelectorAll("main [name]")].map((f) => [f.id, f.name, f.value, f.checked]);
  const open = !fresh && place.querySelector("details")?.open;
  const at = fresh ? 0 : window.scrollY;
  place.innerHTML = html; // the wallet escapes everything that it didn't write itself
  for (const [id, name, value, checked] of typed) {
    const field = [...place.querySelectorAll("main [name]")].find((f) => f.id === id && f.name === name);
    if (!field) continue;
    field.value = value;
    field.checked = checked;
  }
  if (open && place.querySelector("details")) place.querySelector("details").open = true;
  window.scrollTo(0, at);
  if (fresh || !old) (place.querySelector("[autofocus]") ?? place.querySelector("h1"))?.focus?.({ preventScroll: true });
  else if (active) document.getElementById(active)?.focus({ preventScroll: true });
}

// What the wallet can ask for

let core;
const later = async (event) => {
  // Lets the screen that says "please wait" appear first.
  await pause(60);
  await tell(event);
};
const acts = {
  view: draw,
  save: device.save,
  session: device.saveSession,
  rpc: ({ id, url, body }) => {
    device.ask(url, body).then((text) => tell({ type: "http", id, body: text }));
  },
  seal: ({ password, text }) => {
    seal(password, text).then((blob) => tell({ type: "sealed", blob }));
  },
  open: ({ password, blob, for: purpose }) => {
    open(password, blob).then((text) => tell({ type: "opened", text, for: purpose }));
  },
  later: (name) => {
    later({ type: "later", name });
  },
  // Only one window signs at a time, and it saves the count of signatures
  // before it lets go.
  locked: () => {
    navigator.locks.request("sign", async () => later({ type: "locked", store: await device.load() }));
  },
  copy: device.copy,
  tab: async () => {
    await chrome.tabs.create({ url: chrome.runtime.getURL("app.html#tab") });
    window.close();
  },
  answer: (answer) => chrome.runtime.sendMessage({ type: "answer", ...answer }),
  close: () => window.close(),
};

async function tell(event) {
  try {
    for (const [name, value] of core(event)) await acts[name](value);
  } catch (error) {
    console.error(error);
    place.textContent = "Something went wrong in the wallet. Close it and open it again. Your keys are safe.";
  }
}

addEventListener("pointerdown", () => (pressed = true), true);
for (const end of ["pointerup", "pointercancel", "blur"]) {
  addEventListener(end, () => setTimeout(() => {
    pressed = false;
    if (held) draw(held);
  }), true);
}

const random = () => hex(crypto.getRandomValues(new Uint8Array(32)));
document.addEventListener("click", (e) => {
  const button = e.target.closest("button[data-do]");
  if (button) tell({ type: "do", name: button.dataset.do, value: button.dataset.value ?? "", fields: {}, random: random() });
});
document.addEventListener("submit", async (e) => {
  e.preventDefault();
  const form = e.target;
  const fields = Object.fromEntries(new FormData(form));
  if (form.dataset.do === "node" && !phone) {
    // The browser lets an extension reach a node only with its owner's yes.
    try {
      const url = new URL(fields.url);
      await chrome.permissions.request({ origins: [`${url.protocol}//${url.hostname}/*`] });
    } catch {
      // Not an address: the wallet says so.
    }
  }
  tell({ type: "do", name: form.dataset.do, value: "", fields, random: random() });
});

// Android's back button. Returns false if there is nothing to go back to.
window.yinBack = () => {
  const back = place.querySelector("button.back");
  back?.click();
  return Boolean(back);
};

async function start() {
  core = await loadCore();
  const ask = role === "ask" ? await chrome.runtime.sendMessage({ type: "ask", id: hash.slice(4) }) : null;
  if (role === "ask" && !ask) return window.close();
  await tell({ type: "start", role, store: await device.load(), session: await device.loadSession(), ask });
  setInterval(() => document.hidden || tell({ type: "tick" }), 1000);
  document.addEventListener("visibilitychange", () => tell({ type: "tick" }));
  if (!phone) {
    chrome.storage.onChanged.addListener((changes, area) => {
      if (area === "local" && changes.store && JSON.stringify(changes.store.newValue) !== lastSaved) {
        tell({ type: "store", store: changes.store.newValue });
      }
      if (area === "session" && changes.session) tell({ type: "session", session: changes.session.newValue ?? null });
    });
  }
}
start();
