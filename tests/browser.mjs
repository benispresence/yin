// What the tests of the browser extension share: a real Chrome with the extension
// in it, a website, and the ways to press, fill in and read the wallet's screens.
import http from "node:http";
import path from "node:path";
import fs from "node:fs";
const puppeteer = (await import(process.env.PUPPETEER ?? "puppeteer-core")).default;
const extension = path.resolve(import.meta.dirname, "../build/extension");
export const node = process.env.NODE_URL ?? "http://127.0.0.1:8545";
export const password = "correct horse";
export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
export let checks = 0;
export const check = (good, what) => {
  if (!good) throw new Error(`failed: ${what}`);
  checks++;
  console.log("ok:", what);
};
export async function until(f, what, seconds = 15) {
  for (let i = 0; i < seconds * 5; i++) {
    const value = await f().catch(() => null);
    if (value) return value;
    await sleep(200);
  }
  throw new Error(`timed out: ${what}`);
}
export async function rpc(method, ...params) {
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method, params });
  const answer = await (await fetch(node, { method: "POST", headers: { "Content-Type": "application/json" }, body })).json();
  if (answer.error) throw new Error(`${method}: ${answer.error.message}`);
  return answer.result;
}
export const mined = (hash) => until(() => rpc("eth_getTransactionReceipt", hash), `receipt of ${hash}`);

export const site = http.createServer((_, answer) => answer.setHeader("Content-Type", "text/html").end("<!doctype html><title>Shop</title><h1>Shop</h1>"));
await new Promise((done) => site.listen(0, "127.0.0.1", done));
export const shop = `http://127.0.0.1:${site.address().port}/`;

export const browser = await puppeteer.launch({
  executablePath: process.env.CHROME,
  headless: process.env.HEADFUL ? false : true,
  pipe: true,
  enableExtensions: [extension],
  args: ["--no-first-run"],
  protocolTimeout: 40000,
});
let shot = 0;
export const watch = (p) => p.on("pageerror", (e) => console.log("page error:", e.message)).on("console", (m) => m.type() === "error" && console.log("console:", m.text()));
export const keep = async (p, name) => {
  if (!process.env.SHOTS) return;
  fs.mkdirSync(process.env.SHOTS, { recursive: true });
  await p.screenshot({ path: path.join(process.env.SHOTS, `${String(++shot).padStart(2, "0")}-${name}.png`) });
};
export const text = (p) => p.$eval("#app", (e) => e.innerText);
// Some labels are in capitals on the screen only.
export const shows = (p, what, seconds) => until(async () => (await text(p)).toLowerCase().includes(what.toLowerCase()), `"${what}" on the screen`, seconds);
export const press = async (p, name, value) => {
  const button = `button[data-do="${name}"]${value === undefined ? "" : `[data-value="${value}"]`}`;
  await p.waitForSelector(button, { timeout: 10000 });
  await p.evaluate((b) => document.querySelector(b).click(), button);
};
export const fill = async (p, form, fields) => {
  await p.waitForSelector(`form[data-do="${form}"]`, { timeout: 10000 });
  // All at once, because the screen may be drawn again at any time.
  await p.evaluate((name, values) => {
    const f = document.querySelector(`form[data-do="${name}"]`);
    for (const [field, value] of Object.entries(values)) f.elements[field].value = value;
    f.querySelector("button:not([type=button])").click();
  }, form, fields);
};

// The window that opens for `f`, and what `f` gives in the end
export const popup = async (f) => {
  const old = new Set(browser.targets());
  const answer = f();
  const made = await browser.waitForTarget((t) => !old.has(t) && t.url().includes("#ask="), { timeout: 10000 });
  const w = watch(await made.asPage());
  await w.setViewport({ width: 420, height: 700 });
  return [w, answer];
};

// Makes a wallet that uses the node and has some YIN, without looking at every step.
export async function ready(yin) {
  const target = await browser.waitForTarget((t) => t.url().endsWith("app.html#tab"), { timeout: 10000 });
  const p = watch(await target.page());
  await p.setViewport({ width: 460, height: 760 });
  await press(p, "go", "create");
  await fill(p, "create", { password, again: password });
  await p.waitForSelector(".words li");
  const words = await p.$$eval(".words li", (l) => l.map((e) => e.textContent));
  await press(p, "wrote");
  await p.waitForSelector('form[data-do="check"]');
  const asked = await p.$$eval('form[data-do="check"] input', (l) => l.map((e) => e.name));
  await fill(p, "check", Object.fromEntries(asked.map((n) => [n, words[Number(n.slice(4))]])));
  await shows(p, "Account 1", 60);
  await press(p, "go", "networks");
  await fill(p, "node", { url: node });
  await shows(p, "Connected to Yin dev");
  await press(p, "go", "receive");
  await p.waitForSelector(".card code");
  const me = await p.$eval(".card code", (e) => e.textContent);
  const [rich] = await rpc("eth_accounts");
  await mined(await rpc("eth_sendTransaction", { from: rich, to: me, value: "0x" + (yin * 10n ** 18n).toString(16) }));
  await press(p, "go", "home");
  return { p, me, rich };
}

// Runs a test, says how it went, and closes everything.
export async function play(test) {
  try {
    await test();
    console.log(`all ${checks} checks passed`);
  } catch (error) {
    for (const [i, p] of (await browser.pages()).entries()) await p.screenshot({ path: path.join(process.env.SHOTS ?? ".", `failed-${i}.png`) }).catch(() => {});
    console.error(error);
    process.exitCode = 1;
  } finally {
    await browser.close();
    site.close();
  }
}
