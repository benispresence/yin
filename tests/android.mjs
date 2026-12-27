// Drives the Android app on an emulator or a phone, against a dev node: makes a
// wallet, receives, sends, goes back, and comes back after Android stopped it.
//   android/build.sh --debug
//   ANDROID_HOME=/path/to/sdk NODE_URL=http://127.0.0.1:8545 node tests/android.mjs
// It installs the app anew, so a wallet in a debug build on that device is lost.
// PHONE_NODE_URL is the node as the phone sees it (default: an emulator's name
// for this computer). SHOTS=FOLDER keeps pictures.
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
const adbPath = path.join(process.env.ANDROID_HOME, "platform-tools/adb");
const adb = (...a) => execFileSync(adbPath, a, { maxBuffer: 1 << 26, stdio: ["ignore", "pipe", "pipe"] });
const shell = (...a) => adb("shell", ...a).toString().trim();
const node = process.env.NODE_URL ?? "http://127.0.0.1:8545";
const phoneNode = process.env.PHONE_NODE_URL ?? node.replace("127.0.0.1", "10.0.2.2");
const password = "correct horse";
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
let checks = 0;
const check = (good, what) => {
  if (!good) throw new Error(`failed: ${what}`);
  checks++;
  console.log("ok:", what);
};
async function until(f, what, seconds = 25) {
  for (let i = 0; i < seconds * 4; i++) {
    const value = await f().catch(() => null);
    if (value) return value;
    await sleep(250);
  }
  throw new Error(`timed out: ${what}`);
}
async function rpc(method, ...params) {
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method, params });
  const answer = await (await fetch(node, { method: "POST", headers: { "Content-Type": "application/json" }, body })).json();
  if (answer.error) throw new Error(`${method}: ${answer.error.message}`);
  return answer.result;
}

let shot = 0;
const picture = () => adb("exec-out", "screencap", "-p");
const keep = async (name) => {
  if (!process.env.SHOTS) return;
  fs.mkdirSync(process.env.SHOTS, { recursive: true });
  await sleep(700);
  fs.writeFileSync(path.join(process.env.SHOTS, `${String(++shot).padStart(2, "0")}-${name}.png`), picture());
};

// Runs a script in the app's page, over the debugger of its WebView.
let socket;
let calls = 0;
let lost = null;
async function attach() {
  if (socket) socket.onclose = null;
  socket?.close();
  const pid = await until(async () => shell("pidof", "yin.wallet"), "the app");
  adb("forward", "tcp:9377", `localabstract:webview_devtools_remote_${pid}`);
  const page = await until(async () => (await (await fetch("http://127.0.0.1:9377/json")).json()).find((p) => p.url.includes("wallet.yin.invalid")), "the page", 60);
  socket = new WebSocket(page.webSocketDebuggerUrl.replace(/^ws:\/\/[^/]*/, "ws://127.0.0.1:9377"));
  await new Promise((done, fail) => Object.assign(socket, { onopen: done, onerror: fail }));
  socket.onclose = () => lost?.(new Error("the page is gone"));
}
const run = (f, ...args) =>
  new Promise((done, fail) => {
    const id = ++calls;
    lost = fail;
    const listen = (e) => {
      const m = JSON.parse(e.data);
      if (m.id !== id) return;
      socket.removeEventListener("message", listen);
      if (m.result?.exceptionDetails) fail(new Error(m.result.exceptionDetails.exception?.description));
      else done(m.result?.result?.value);
    };
    socket.addEventListener("message", listen);
    const expression = `(${f})(...${JSON.stringify(args)})`;
    socket.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } }));
  });
const text = () => run(() => document.getElementById("app").innerText);
// Some labels are in capitals on the screen only.
const shows = (what, seconds) => until(async () => (await text()).toLowerCase().includes(what.toLowerCase()), `"${what}" on the screen`, seconds);
const press = async (name, value) => {
  const button = `button[data-do="${name}"]${value === undefined ? "" : `[data-value="${value}"]`}`;
  await until(() => run((b) => Boolean(document.querySelector(b)), button), button);
  await run((b) => document.querySelector(b).click(), button);
};
const fill = async (form, fields) => {
  await until(() => run((n) => Boolean(document.querySelector(`form[data-do="${n}"]`)), form), form);
  await run((n, values) => {
    const f = document.querySelector(`form[data-do="${n}"]`);
    for (const [field, value] of Object.entries(values)) f.elements[field].value = value;
    f.querySelector("button:not([type=button])").click();
  }, form, fields);
};
const open = () => shell("am", "start", "-W", "-n", "yin.wallet/.MainActivity");

try {
  try {
    adb("uninstall", "yin.wallet");
  } catch {
    // It wasn't there.
  }
  adb("install", path.resolve(import.meta.dirname, "../build/yin-wallet-debug.apk"));
  shell("logcat", "-c");
  open();
  await attach();
  await shows("Make a new wallet", 60);
  // A slow device shows nothing yet, and a picture of nothing is small.
  const before = await until(async () => ((n) => n > 60000 && n)(picture().length), "a drawn screen", 60);
  await keep("welcome");
  await press("go", "create");
  await fill("create", { password, again: password });
  await shows("Write down these 24 words");
  await sleep(1000);
  let secret = 0;
  try {
    secret = picture().length;
  } catch {
    // Some versions refuse to take the picture at all.
  }
  check(secret < before / 2, "Android takes no picture of the phrase");
  // Dark mode makes Android build the window anew.
  shell("cmd", "uimode", "night", "yes");
  await sleep(3000);
  check((await text()).includes("Write down these 24 words"), "the phrase stays when dark mode begins");
  check(await run(() => matchMedia("(prefers-color-scheme: dark)").matches), "and the page turns dark");
  shell("cmd", "uimode", "night", "no");
  await sleep(2000);
  const words = await run(() => [...document.querySelectorAll(".words li")].map((e) => e.textContent));
  await press("wrote");
  const asked = await until(async () => {
    const names = await run(() => [...document.querySelectorAll('form[data-do="check"] input')].map((e) => e.name));
    return names.length === 3 && names;
  }, "the questions");
  await fill("check", Object.fromEntries(asked.map((n) => [n, words[Number(n.slice(4))]])));
  const start = Date.now();
  await shows("Receive", 90);
  check(true, `the phone makes a key, in ${((Date.now() - start) / 1000).toFixed(1)} s`);
  await press("go", "networks");
  await fill("node", { url: phoneNode });
  await shows("Connected to Yin dev, chain ID 94646");
  check(true, "the phone reaches the node");

  await press("go", "receive");
  const me = await until(() => run(() => document.querySelector(".card code")?.textContent), "the address");
  await keep("receive");
  const [rich] = await rpc("eth_accounts");
  await rpc("eth_sendTransaction", { from: rich, to: me, value: "0x" + (25n * 10n ** 18n).toString(16) });
  // Android's own back button
  shell("input", "keyevent", "BACK");
  await shows("Activity");
  check(true, "the back button goes back in the wallet");
  await shows("+25 YIN");
  await press("go", "wiki");
  await press("go", "wiki:pictures");
  await shows("The registries");
  check(await run(() => document.documentElement.scrollWidth <= innerWidth), "a topic of the wiki fits onto the phone");
  await keep("wiki");
  for (const there of ["Look up", "Activity"]) {
    shell("input", "keyevent", "BACK");
    await shows(there);
  }
  check(true, "from the wiki, the back button goes back one step at a time");

  const other = "0x1acd9961bdcdea00e59a81eb7116a11403b32d4a";
  const had = BigInt(await rpc("eth_getBalance", other, "latest"));
  await press("go", "send");
  await until(() => run(() => Boolean(document.querySelector("#to"))), "the form");
  await keep("send");
  await fill("send", { to: other, amount: "1.5" });
  await until(() => run(() => Boolean(document.querySelector('button[data-do="sign"]'))), "the fee");
  await keep("review");
  await press("sign");
  await until(async () => BigInt(await rpc("eth_getBalance", other, "latest")) - had === 15n * 10n ** 17n, "the transfer");
  check(true, "the phone signs, and 1.5 YIN arrive");
  await shows("−1.5 YIN");
  await until(async () => !(await text()).includes("Waiting"), "the activity");
  await keep("home");

  await press("go", "stakes");
  await press("go", "stake");
  await until(() => run(() => Boolean(document.querySelector("#days"))), "the form of a stake");
  await fill("stake", { amount: "2", days: "3641" });
  await shows("with 200% extra for the time");
  await keep("stake");
  await press("sign");
  await until(async () => (await rpc("yin_stakes", me))[0]?.days === "0xe39", "the stake");
  await press("go", "stakes");
  await until(async () => /2 YIN for 3.641 days/.test(await text()), "the stake in the list");
  await keep("stakes");
  check(true, "the phone starts a stake");
  await press("one");
  await press("lend");
  await fill("join", { validator: "2", bond: "" });
  await shows("all of it is burned");
  await keep("lend");
  await press("sign");
  await until(async () => (await rpc("yin_bonds", me))[0]?.validator === "0x2", "the bond");
  await press("go", "stakes");
  await until(async () => /validator 2/.test(await text()), "the validator in the list");
  await press("one");
  await shows("Bond");
  await keep("one");
  check(true, "and lends it to a validator");

  // A swap on Yin's own exchange: a token, a pool of 1000 YIN and 500 of it, and 1 YIN for it
  const mined = (hash) => until(() => rpc("eth_getTransactionReceipt", hash), "a receipt");
  const word = (v) => BigInt(v).toString(16).padStart(64, "0");
  const code = "0x" + fs.readFileSync(path.join(import.meta.dirname, "vectors/Token.hex"), "utf8").trim();
  const token = (await mined(await rpc("eth_sendTransaction", { from: rich, data: code }))).contractAddress;
  const router = "0x" + "94c".padStart(40, "0");
  await mined(await rpc("eth_sendTransaction", { from: rich, to: token, data: "0x095ea7b3" + word(router) + word(500e6) }));
  const both = "0x23790216" + [word(0), word(token), word(10n ** 21n), word(500e6), word(0), word(0), word(rich), word(2n ** 60n)].join("");
  await mined(await rpc("eth_sendTransaction", { from: rich, to: router, value: "0x" + (10n ** 21n).toString(16), data: both }));
  await press("go", "stakes");
  await press("go", "home");
  await press("go", "swap");
  await shows("First add the token");
  await press("go", "token");
  await fill("token", { address: token });
  await shows("Added JADE");
  await press("go", "home");
  await press("go", "swap");
  // The list of tokens opens over the page, and the price appears for what is typed.
  await until(() => run(() => Boolean(document.querySelector("#amount"))), "the form of a swap");
  check(await run(() => getComputedStyle(document.querySelector("#pick-get")).display === "none"), "the list of tokens is closed at first");
  await run(() => document.querySelector("#pick-get").showPopover());
  await keep("swap-tokens");
  await press("pick", `get:${token}`);
  await run(() => {
    const field = document.querySelector("#amount");
    field.value = "1";
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await until(() => run(() => document.querySelector("output.amount").textContent.startsWith("0.49")), "the price while typing");
  await keep("swap");
  await fill("swap", { amount: "1" });
  await shows("and at least 0.49");
  await until(() => run(() => Boolean(document.querySelector('button[data-do="sign"]'))), "the fee");
  await keep("swap-review");
  await press("sign");
  await until(async () => BigInt(await rpc("eth_call", { to: token, data: "0x70a08231" + word(me) }, "latest")) > 495000n, "the swapped tokens");
  check(BigInt((await rpc("yin_exchange")).burned) > 0n, "the phone swaps, and that burns YIN");

  // A meme with a picture, and YIN for it from the phone
  const memes = "0x" + "94f".padStart(40, "0");
  const png = zlib.deflateSync(Buffer.concat(Array.from({ length: 64 }, (_, y) => Buffer.from([0, ...Array.from({ length: 64 }, (_, x) => ((x - 32) ** 2 + (y - 32) ** 2 < 600 ? [240, 150, 40] : [40, 90, 120])).flat()]))));
  const chunk = (name, data) => {
    const body = Buffer.concat([Buffer.from(name), data]);
    const [size, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    size.writeUInt32BE(data.length);
    sum.writeUInt32BE(zlib.crc32(body));
    return Buffer.concat([size, body, sum]);
  };
  const head = Buffer.from([0, 0, 0, 64, 0, 0, 0, 64, 8, 2, 0, 0, 0]);
  const file = Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), chunk("IHDR", head), chunk("IDAT", png), chunk("IEND", Buffer.alloc(0))]);
  await rpc("yin_addImage", "0x" + file.toString("hex"));
  const texts = ["Orange Moon", "MOON", "", ""].map((s) => word(s.length) + (s ? Buffer.from(s).toString("hex").padEnd(64, "0") : ""));
  const heads = texts.map((_, i) => word(160 + texts.slice(0, i).join("").length / 2));
  const image = crypto.createHash("sha256").update(file).digest("hex");
  await mined(await rpc("eth_sendTransaction", { from: rich, to: memes, value: "0xde0b6b3a7640000", data: "0x539448e6" + heads.join("") + image + texts.join("") }));
  await press("go", "home");
  await press("go", "memes");
  await shows("Orange Moon");
  await until(() => run(() => document.querySelector("img[data-cid]")?.naturalWidth === 64), "the picture of a meme");
  await keep("memes");
  await press("meme");
  await until(() => run(() => Boolean(document.querySelector('form[data-do="commit"]'))), "the form for committing");
  await keep("meme");
  await fill("commit", { amount: "1.5" });
  await shows("may lose their value");
  await until(() => run(() => Boolean(document.querySelector('button[data-do="sign"]'))), "the fee");
  await keep("meme-commit");
  await press("sign");
  await until(async () => BigInt((await rpc("yin_memes", "mine", me)).memes[0]?.committed ?? 0) === 15n * 10n ** 17n, "the commitment");
  check(true, "the phone shows a meme's picture, and commits YIN to it");

  await press("go", "home");
  await press("go", "nfts");
  await press("go", "name");
  await fill("look-up", { name: "Newt" });
  await shows("25 YIN a year");
  await fill("look-up", { name: "Salamander" });
  await shows("Free, for 1 YIN a year");
  await press("register", "1");
  await shows("salamander.yin");
  await until(() => run(() => Boolean(document.querySelector('button[data-do="sign"]'))), "the fee");
  await keep("name");
  await press("sign");
  await until(async () => (await rpc("yin_resolveName", "salamander")).address === me, "the name");
  await press("go", "home");
  await shows("salamander.yin");
  check(true, "the phone registers a name, and goes by it");

  // Android may stop an app at any time.
  shell("am", "force-stop", "yin.wallet");
  open();
  await attach();
  await shows("Unlock your wallet", 60);
  await keep("unlock");
  check(true, "a wallet that Android stopped is locked");
  await fill("unlock", { password });
  await shows("Lent a stake", 40);
  check(true, "the password opens it, and nothing is lost");
  const fonts = () => run(() => [...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family.replaceAll('"', "")));
  await until(async () => ((has) => ["Yin Wide", "Yin Mono", "Yin Tech"].every((f) => has.includes(f)))(await fonts()), "Yin's fonts");
  check(true, "the screens are in Yin's fonts");
  const fits = await run(() => document.documentElement.scrollWidth <= innerWidth);
  check(fits, "nothing scrolls sideways");
  const errors = shell("logcat", "-d", "-s", "chromium:E", "AndroidRuntime:E").split("\n").filter((l) => !l.startsWith("-----"));
  check(!errors.some((l) => /wallet\.yin\.invalid|FATAL|Uncaught/.test(l)), "no errors in the log");
  console.log(`all ${checks} checks passed`);
} catch (error) {
  if (process.env.SHOTS) fs.writeFileSync(path.join(process.env.SHOTS, "failed.png"), picture());
  console.error(error);
  if (socket) console.error(await text().catch(() => ""));
  process.exitCode = 1;
} finally {
  socket?.close();
}
