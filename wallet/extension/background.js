// Stands between websites and the wallet. ../src/provider.rs decides what a
// website may do; this file passes messages and opens the window that asks.
import { askNode, loadCore } from "./core.js";

chrome.storage.local.setAccessLevel({ accessLevel: "TRUSTED_CONTEXTS" });

const ready = loadCore().then((core) => {
  core({ type: "start", role: "background", store: null });
  return core;
});
const load = async () => (await chrome.storage.local.get("store")).store ?? null;

const ports = new Set();
const waiting = new Map(); // question → the page that asked
const asks = new Map(); // question → what the owner has to decide, and its window
let count = 0;
let awake = null;

function reply({ id, result, error }) {
  const page = waiting.get(id);
  waiting.delete(id);
  asks.delete(id);
  if (!asks.size) {
    clearInterval(awake);
    awake = null;
  }
  try {
    page?.port.postMessage({ id: page.id, result, error });
  } catch {
    // The page is gone.
  }
}

async function askOwner(ask) {
  const refuse = (code, message) => reply({ id: ask.id, error: { code, message } });
  for (const other of asks.values()) {
    if (other.ask.origin === ask.origin) return refuse(-32002, "another request already waits for the owner's answer");
  }
  const entry = { ask, window: null };
  asks.set(ask.id, entry);
  // The browser stops a background script that does nothing for 30 seconds.
  awake ??= setInterval(() => chrome.runtime.getPlatformInfo(), 20000);
  try {
    const url = chrome.runtime.getURL(`app.html#ask=${ask.id}`);
    const made = await chrome.windows.create({ url, type: "popup", width: 420, height: 720, focused: true });
    entry.window = made.id;
  } catch {
    refuse(-32603, "the wallet's window did not open");
  }
}

const acts = {
  answer: reply,
  ask: askOwner,
  save: (store) => chrome.storage.local.set({ store }),
  session: (session) => session || chrome.storage.session.remove("session"),
  rpc: async ({ id, url, body }) => tell({ type: "http", id, body: await askNode(url, body) }),
};

async function tell(event) {
  const core = await ready;
  for (const [name, value] of core(event)) await acts[name](value);
}

chrome.runtime.onConnect.addListener((port) => {
  const origin = port.sender?.origin;
  if (port.name !== "page" || !origin || port.sender.id !== chrome.runtime.id) return port.disconnect();
  ports.add(port);
  port.onMessage.addListener(async ({ id, method, params }) => {
    // Random, so that no page can guess the name of a question.
    const key = `${++count}-${crypto.randomUUID()}`;
    waiting.set(key, { port, id });
    try {
      await tell({ type: "provider", id: key, origin, method: String(method), params: params ?? [], store: await load() });
    } catch (error) {
      console.error(error);
      reply({ id: key, error: { code: -32603, message: "the wallet failed" } });
    }
  });
  port.onDisconnect.addListener(() => {
    ports.delete(port);
    // Nobody waits for these any more.
    for (const [key, page] of waiting) {
      if (page.port !== port) continue;
      const window = asks.get(key)?.window;
      if (window) chrome.windows.remove(window).catch(() => {});
      reply({ id: key });
    }
  });
});

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  // Only the wallet's own windows may ask and answer here, not websites.
  if (sender.id !== chrome.runtime.id || !sender.url?.startsWith(chrome.runtime.getURL("app.html"))) return;
  if (message.type === "ask") respond(asks.get(message.id)?.ask ?? null);
  if (message.type === "answer") {
    reply(message);
    respond(true);
  }
});

chrome.windows.onRemoved.addListener((id) => {
  for (const [key, entry] of asks) {
    if (entry.window === id) reply({ id: key, error: { code: 4001, message: "the owner of the wallet closed the window" } });
  }
});

chrome.storage.onChanged.addListener((changes, area) => {
  if (area === "local" && changes.store) for (const port of ports) port.postMessage({ changed: true });
});

chrome.alarms.create("lock", { periodInMinutes: 1 });
chrome.alarms.onAlarm.addListener(async () => {
  const { session } = await chrome.storage.session.get("session");
  if (session) await tell({ type: "alarm", session });
});

chrome.runtime.onInstalled.addListener(({ reason }) => {
  if (reason === "install") chrome.tabs.create({ url: chrome.runtime.getURL("app.html#tab") });
});
