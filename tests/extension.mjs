// Drives the browser extension in a real Chrome against a dev node: makes a
// wallet, receives, sends, and lets a website connect, send and try what it may
// not. Run wallet/build.sh first, then:
//   npm install --prefix build/npm puppeteer-core
//   PUPPETEER=$PWD/build/npm/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js \
//   CHROME=/path/to/chrome-for-testing NODE_URL=http://127.0.0.1:8545 node tests/extension.mjs
// SHOTS=FOLDER keeps pictures of every screen.
import http from "node:http";
import path from "node:path";
import fs from "node:fs";
const puppeteer = (await import(process.env.PUPPETEER ?? "puppeteer-core")).default;
const extension = path.resolve(import.meta.dirname, "../build/extension");
const node = process.env.NODE_URL ?? "http://127.0.0.1:8545";
const password = "correct horse";
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
let checks = 0;
const check = (good, what) => {
  if (!good) throw new Error(`failed: ${what}`);
  checks++;
  console.log("ok:", what);
};
async function until(f, what, seconds = 15) {
  for (let i = 0; i < seconds * 5; i++) {
    const value = await f().catch(() => null);
    if (value) return value;
    await sleep(200);
  }
  throw new Error(`timed out: ${what}`);
}
async function rpc(method, ...params) {
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method, params });
  const answer = await (await fetch(node, { method: "POST", headers: { "Content-Type": "application/json" }, body })).json();
  if (answer.error) throw new Error(`${method}: ${answer.error.message}`);
  return answer.result;
}
const mined = (hash) => until(() => rpc("eth_getTransactionReceipt", hash), `receipt of ${hash}`);

const site = http.createServer((_, answer) => answer.setHeader("Content-Type", "text/html").end("<!doctype html><title>Shop</title><h1>Shop</h1>"));
await new Promise((done) => site.listen(0, "127.0.0.1", done));
const shop = `http://127.0.0.1:${site.address().port}/`;

const browser = await puppeteer.launch({
  executablePath: process.env.CHROME,
  headless: process.env.HEADFUL ? false : true,
  pipe: true,
  enableExtensions: [extension],
  args: ["--no-first-run"],
  protocolTimeout: 40000,
});
let shot = 0;
const watch = (p) => p.on("pageerror", (e) => console.log("page error:", e.message)).on("console", (m) => m.type() === "error" && console.log("console:", m.text()));
const keep = async (p, name) => {
  if (!process.env.SHOTS) return;
  fs.mkdirSync(process.env.SHOTS, { recursive: true });
  await p.screenshot({ path: path.join(process.env.SHOTS, `${String(++shot).padStart(2, "0")}-${name}.png`) });
};
const text = (p) => p.$eval("#app", (e) => e.innerText);
const shows = (p, what, seconds) => until(async () => (await text(p)).includes(what), `"${what}" on the screen`, seconds);
const press = async (p, name, value) => {
  const button = `button[data-do="${name}"]${value === undefined ? "" : `[data-value="${value}"]`}`;
  await p.waitForSelector(button, { timeout: 10000 });
  await p.evaluate((b) => document.querySelector(b).click(), button);
};
const fill = async (p, form, fields) => {
  await p.waitForSelector(`form[data-do="${form}"]`, { timeout: 10000 });
  // All at once, because the screen may be drawn again at any time.
  await p.evaluate((name, values) => {
    const f = document.querySelector(`form[data-do="${name}"]`);
    for (const [field, value] of Object.entries(values)) f.elements[field].value = value;
    f.querySelector("button:not([type=button])").click();
  }, form, fields);
};

try {
  // The wallet opens by itself after it is installed.
  const target = await browser.waitForTarget((t) => t.url().endsWith("app.html#tab"), { timeout: 10000 });
  const app = target.url().split("#")[0];
  const p = watch(await target.page());
  await p.setViewport({ width: 460, height: 760 });
  await shows(p, "Make a new wallet");
  await keep(p, "welcome");
  await press(p, "go", "create");
  await fill(p, "create", { password, again: "something else" });
  await shows(p, "not the same");
  await fill(p, "create", { password, again: password });
  await shows(p, "Write down these 24 words");
  await keep(p, "words");
  const words = await p.$$eval(".words li", (l) => l.map((e) => e.textContent));
  check(words.length === 24, "a new wallet has 24 words");
  await press(p, "wrote");
  await p.waitForSelector('form[data-do="check"]');
  const asked = await p.$$eval('form[data-do="check"] input', (l) => l.map((e) => e.name));
  await fill(p, "check", Object.fromEntries(asked.map((n) => [n, "wrong"])));
  await shows(p, "not the right words");
  await fill(p, "check", Object.fromEntries(asked.map((n) => [n, words[Number(n.slice(4))]])));
  await shows(p, "Account 1", 60);
  check(true, "the wallet makes its first key");

  await press(p, "go", "networks");
  await fill(p, "node", { url: node });
  await shows(p, "Connected to Yin dev, chain ID 94646");
  await keep(p, "empty");
  await press(p, "go", "receive");
  await p.waitForSelector(".card code");
  await keep(p, "receive");
  const me = await p.$eval(".card code", (e) => e.textContent);
  check(/^0x[0-9a-f]{40}$/.test(me), `its address is ${me}`);
  const [rich] = await rpc("eth_accounts");
  await mined(await rpc("eth_sendTransaction", { from: rich, to: me, value: "0x" + (25n * 10n ** 18n).toString(16) }));
  await press(p, "go", "home");
  await shows(p, "+25 YIN");
  await until(async () => (await p.$eval(".balance", (e) => e.textContent)).startsWith("25 "), "the balance");
  check(true, "25 YIN arrive");

  // Sending
  const other = "0x1acd9961bdcdea00e59a81eb7116a11403b32d4a";
  await press(p, "go", "send");
  await fill(p, "send", { to: "0x123", amount: "1" });
  await shows(p, "40 hexadecimal digits");
  await fill(p, "send", { to: other, amount: "1000" });
  await shows(p, "too little YIN");
  check(await p.$("main button:disabled"), "nobody can sign for more than there is");
  await press(p, "go", "send");
  await fill(p, "send", { to: other, amount: "1.5" });
  await shows(p, "never sent anything");
  await keep(p, "review");
  const before = BigInt(await rpc("eth_getBalance", other, "latest"));
  await press(p, "sign");
  await shows(p, "On its way");
  await keep(p, "sent");
  await until(async () => BigInt(await rpc("eth_getBalance", other, "latest")) - before === 15n * 10n ** 17n, "the transfer");
  check(true, "1.5 YIN reach the other account");
  await shows(p, "−1.5 YIN");
  await until(async () => !(await text(p)).includes("Waiting"), "the activity");
  await keep(p, "home");

  // A stake: started, listed and ended again
  await press(p, "go", "stakes");
  await shows(p, "Lock YIN for 1 to 5555 days");
  await press(p, "go", "stake");
  await fill(p, "stake", { amount: "2", days: "0" });
  await shows(p, "1 to 5555");
  await fill(p, "stake", { amount: "2", days: "3641" });
  await shows(p, "with 200% extra for the time");
  await keep(p, "stake");
  await press(p, "sign");
  await shows(p, "On its way");
  const stakes = () => rpc("yin_stakes", me);
  await until(async () => (await stakes())[0]?.days === "0xe39", "the stake of 3641 days");
  await press(p, "go", "stakes");
  await until(async () => /2 YIN for 3.641 days/.test(await text(p)), "the stake in the list");
  await keep(p, "stakes");
  check(true, "the wallet starts a stake");
  await press(p, "unstake");
  await shows(p, "Penalty");
  await p.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
  await keep(p, "unstake");
  await press(p, "sign");
  await until(async () => (await stakes()).length === 0, "the end of the stake");
  check(true, "the wallet ends it again");
  // Another one is lent to a validator, and a third one given away.
  const start = async (amount, days, count) => {
    await press(p, "go", "stakes");
    await press(p, "go", "stake");
    await fill(p, "stake", { amount, days });
    await press(p, "sign");
    await until(async () => (await stakes()).length === count, `${count} stakes`);
    await press(p, "go", "stakes");
    await until(async () => (await p.$$('button[data-do="one"]')).length === count, "the stakes in the list");
  };
  await start("4", "400", 1);
  await start("0.5", "10", 2);
  const [lent, gift] = (await stakes()).map((s) => String(Number(s.id)));
  await press(p, "one", gift);
  await shows(p, "Only a stake of 364 days or more can validate");
  check(!(await p.$('button[data-do="lend"]')), "a short stake can't be lent");
  await press(p, "give", gift);
  await fill(p, "hand", { to: other });
  await shows(p, "owns the coins");
  await keep(p, "give");
  await press(p, "sign");
  await until(async () => (await rpc("yin_stakes", other)).some((s) => Number(s.id) === Number(gift)), "the other account's new stake");
  check(true, "a stake changes hands");
  await press(p, "go", "stakes");
  await until(async () => (await p.$$('button[data-do="one"]')).length === 1, "one stake in the list");
  await press(p, "one", lent);
  await p.waitForSelector('button[data-do="lend"]');
  await keep(p, "one");
  await press(p, "lend", lent);
  await fill(p, "join", { validator: "1", bond: "0.9" });
  await shows(p, "at least 1 YIN");
  await fill(p, "join", { validator: "1", bond: "" });
  await shows(p, "all of it is burned");
  await p.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
  await keep(p, "lend");
  await press(p, "sign");
  const bonds = () => rpc("yin_bonds", me);
  await until(async () => (await bonds())[0]?.validator === "0x1", "the bond");
  await press(p, "go", "stakes");
  await until(async () => /validator 1/.test(await text(p)), "the validator in the list");
  check(!(await p.$('button[data-do="unstake"]')), "a stake is lent, and can't end early any more");
  await keep(p, "lent");
  // With days of a few seconds, there is time to see it earn.
  if (Number((await rpc("yin_staking")).daySeconds) <= 10) {
    await until(async () => { const [b] = await bonds(); return b.state === "active" && BigInt(b.earned) > 0n; }, "pay from blocks", 120);
    await press(p, "go", "home");
    await press(p, "go", "stakes");
    await until(async () => /YIN from blocks/.test(await text(p)), "what it earned");
    await press(p, "one", lent);
    await p.waitForSelector('button[data-do="claim"]');
    await keep(p, "earning");
    await press(p, "claim", lent);
    await p.waitForSelector('button[data-do="sign"]:not(:disabled)', { timeout: 10000 });
    await press(p, "sign");
    await until(async () => BigInt((await bonds())[0].earned) < 10n ** 17n, "collecting");
    await press(p, "go", "stakes");
    await press(p, "one", lent);
    await press(p, "leave", lent);
    await shows(p, "stops in two days");
    await keep(p, "leave");
    await press(p, "sign");
    await until(async () => (await bonds())[0].state === "closing", "the end of validating", 40);
    check(true, "it earns from blocks, and leaves");
  }
  await press(p, "go", "home");
  await shows(p, "Lent a stake");
  await shows(p, "Ended a stake");
  await until(async () => !(await text(p)).includes("Waiting"), "the activity");

  // A second account, and the first one's name
  await press(p, "go", "accounts");
  await press(p, "account");
  await shows(p, "Account 2", 60);
  await press(p, "go", "accounts");
  await keep(p, "accounts");
  await press(p, "select", "0");
  await shows(p, "Account 1");

  // A website
  const s = watch(await browser.newPage());
  await s.goto(shop);
  const ask = (method, params) =>
    s.evaluate((m, q) => window.yin.request({ method: m, params: q }).then((ok) => ({ ok }), (e) => ({ code: e.code, message: e.message })), method, params);
  check(await s.evaluate(() => new Promise((done) => {
    window.addEventListener("eip6963:announceProvider", (e) => done(e.detail.info.name === "Yin Wallet" && e.detail.provider === window.yin));
    window.dispatchEvent(new Event("eip6963:requestProvider"));
  })), "the page finds the wallet (EIP-6963)");
  check((await ask("eth_chainId")).ok === "0x171b6", "the page learns the chain ID");
  check((await ask("eth_accounts")).ok.length === 0, "the page sees no account at first");
  check(BigInt((await ask("eth_getBalance", [me, "latest"])).ok) > 0n, "the page can read the chain");
  check((await ask("eth_sendTransaction", [{ to: other, value: "0x1" }])).code === 4100, "it can't send without permission");
  check((await ask("personal_sign", ["0x00", me])).code === 4200, "signed messages are refused");
  check((await ask("eth_signTypedData_v4", [me, "{}"])).code === 4200, "signed typed data is refused");
  check((await ask("yin_shutdown", [])).code === 4200, "unknown methods are refused");
  await s.evaluate(() => { window.seen = []; for (const n of ["accountsChanged", "chainChanged"]) window.yin.on(n, (v) => window.seen.push([n, v])); });

  const popup = async (f) => {
    const old = new Set(browser.targets());
    const answer = f();
    const made = await browser.waitForTarget((t) => !old.has(t) && t.url().includes("#ask="), { timeout: 10000 });
    const w = watch(await made.asPage());
    await w.setViewport({ width: 420, height: 700 });
    return [w, answer];
  };
  let [w, answer] = await popup(() => ask("eth_requestAccounts"));
  await shows(w, "wants to see an account");
  check((await text(w)).includes(shop.slice(0, -1)), "the window names the website");
  check((await ask("eth_requestAccounts")).code === -32002, "a website can't open a second window");
  await keep(w, "connect");
  await press(w, "refuse").catch(() => {});
  check((await answer).code === 4001, "refusing tells the website so");
  [w, answer] = await popup(() => ask("eth_requestAccounts"));
  await press(w, "connect", me).catch(() => {});
  check((await answer).ok?.[0] === me, "the website gets the account that was chosen");

  [w, answer] = await popup(() => ask("eth_sendTransaction", [{ from: me, to: other, value: "0x" + (10n ** 17n).toString(16) }]));
  await shows(w, "never sent anything");
  await keep(w, "ask");
  await press(w, "sign").catch(() => {});
  const hash = (await answer).ok;
  check((await mined(hash)).status === "0x1", "a website's transaction is signed and gets into a block");

  // approve(other, everything) must come with a warning.
  const unlimited = "0x095ea7b3" + other.slice(2).padStart(64, "0") + "f".repeat(64);
  [w, answer] = await popup(() => ask("eth_sendTransaction", [{ from: me, to: "0x" + "77".repeat(20), data: unlimited }]));
  await shows(w, "all of these tokens");
  await keep(w, "approve");
  await w.close();
  check((await answer).code === 4001, "an unlimited approval warns, and closing the window refuses it");
  const lock = "0x675592ba" + (5555).toString(16).padStart(64, "0");
  [w, answer] = await popup(() => ask("eth_sendTransaction", [{ from: me, to: "0x" + "947".padStart(40, "0"), value: "0xde0b6b3a7640000", data: lock }]));
  await shows(w, "Locked for");
  await keep(w, "ask-stake");
  await press(w, "refuse").catch(() => {});
  check((await answer).code === 4001, "a website's stake is explained, and can be refused");
  check((await ask("eth_sendTransaction", [{ from: other, to: me, value: "0x1" }])).code === 4100, "a website can't use another account");
  check((await ask("eth_sendTransaction", [{ from: me, to: other, chainId: "0x1" }])).code === 4901, "a transaction for another chain is refused");
  check((await ask("wallet_switchEthereumChain", [{ chainId: "0x1" }])).code === 4902, "a website can't change the network");

  // Taking the permission back
  await p.bringToFront();
  await press(p, "go", "settings");
  await press(p, "go", "sites");
  await keep(p, "sites");
  await press(p, "disconnect");
  await until(async () => (await s.evaluate(() => window.seen)).some(([n, v]) => n === "accountsChanged" && !v.length), "accountsChanged");
  check((await ask("eth_accounts")).ok.length === 0, "a disconnected website sees no account");

  // Locking
  const session = () => p.evaluate(async () => Boolean((await chrome.storage.session.get("session")).session));
  check(await session(), "the wallet is open");
  await press(p, "lock");
  await shows(p, "Unlock your wallet");
  check(!(await session()), "locking forgets the secret");
  await fill(p, "unlock", { password: "wrong password" });
  await shows(p, "not the password");
  await keep(p, "unlock");
  await fill(p, "unlock", { password });
  await shows(p, "Account 1");
  const saved = await p.evaluate(async () => JSON.stringify(await chrome.storage.local.get()));
  check(!saved.includes(words.slice(0, 3).join(" ")) && !/seed|entropy/.test(saved), "nothing secret is stored openly");
  const count = JSON.parse(saved).store.accounts[0].used;
  const signed = Number(await rpc("eth_getTransactionCount", me, "latest"));
  check(signed >= 8 && Number(count) === signed, `all ${signed} signatures are counted`);

  // The phrase and the key file
  await press(p, "go", "settings");
  await press(p, "go", "show");
  await fill(p, "reveal", { what: "phrase", password });
  await until(async () => (await text(p)).includes(words.join(" ")), "the phrase");
  check(true, "the wallet shows the phrase again, with the password");
  await press(p, "go", "settings");
  await press(p, "go", "show");
  await fill(p, "reveal", { what: "key", password });
  await p.waitForSelector(".secret");
  await until(async () => (await text(p)).includes('"seed"'), "the key file");
  const file = JSON.parse(await p.$eval(".secret", (e) => e.textContent));
  if (process.env.SECRETS) fs.writeFileSync(process.env.SECRETS, JSON.stringify({ words: words.join(" "), address: me, file }));
  check(file.account === me, "the key file is for the same account");

  // Libraries: npm install --prefix build/npm ethers viem esbuild, then LIBRARIES=build/npm
  if (process.env.LIBRARIES) {
    const folder = path.resolve(process.env.LIBRARIES);
    const { build } = await import(path.join(folder, "node_modules/esbuild/lib/main.js"));
    const contents = `
      import { BrowserProvider, parseEther } from "ethers";
      import { createPublicClient, createWalletClient, custom, defineChain, parseEther as wei } from "viem";
      window.withEthers = async (to) => {
        const provider = new BrowserProvider(window.yin);
        const signer = await provider.getSigner();
        const sent = await signer.sendTransaction({ to, value: parseEther("0.001") });
        return (await sent.wait()).status;
      };
      window.withViem = async (to) => {
        const chain = defineChain({ id: 94646, name: "Yin dev", nativeCurrency: { name: "Yin", symbol: "YIN", decimals: 18 }, rpcUrls: { default: { http: [] } } });
        const wallet = createWalletClient({ chain, transport: custom(window.yin) });
        const [allowed] = await wallet.requestPermissions({ eth_accounts: {} });
        const hash = await wallet.sendTransaction({ account: allowed.caveats[0].value[0], to, value: wei("0.001") });
        return (await createPublicClient({ chain, transport: custom(window.yin) }).waitForTransactionReceipt({ hash })).status;
      };`;
    const made = await build({ stdin: { contents, resolveDir: folder }, bundle: true, write: false, format: "iife", logLevel: "error" });
    await s.evaluate(made.outputFiles[0].text);
    for (const [name, good] of [["withViem", "success"], ["withEthers", 1]]) {
      [w, answer] = await popup(() => s.evaluate((n, to) => window[n](to).catch((e) => String(e)), name, other));
      if (name === "withViem") {
        const first = w.url();
        const next = browser.waitForTarget((t) => t.url().includes("#ask=") && t.url() !== first, { timeout: 10000 });
        await press(w, "connect", me).catch(() => {});
        w = watch(await (await next).asPage());
      }
      await press(w, "sign").catch(() => {});
      const got = await answer;
      check(got === good, `a website sends ${name.replace("with", "with ")}${got === good ? "" : `: ${got}`}`);
    }
    await ask("wallet_revokePermissions", [{ eth_accounts: {} }]);
    check((await ask("eth_accounts")).ok.length === 0, "a website can give its permission back");
  }

  // A token: added by a website, sent, and shown in the activity
  await press(p, "go", "settings");
  await press(p, "go", "home");
  const code = "0x" + fs.readFileSync(path.join(import.meta.dirname, "vectors/Token.hex"), "utf8").trim();
  const token = (await mined(await rpc("eth_sendTransaction", { from: rich, data: code }))).contractAddress;
  const word = (v) => BigInt(v).toString(16).padStart(64, "0");
  await mined(await rpc("eth_sendTransaction", { from: rich, to: token, data: "0xa9059cbb" + word(me) + word(1500e6) }));
  [w, answer] = await popup(() => ask("eth_requestAccounts"));
  await press(w, "connect", me).catch(() => {});
  await answer;
  [w, answer] = await popup(() => ask("wallet_watchAsset", { type: "ERC20", options: { address: token, symbol: "FAKE", decimals: 0 } }));
  await shows(w, "JADE");
  check(!(await text(w)).includes("FAKE"), "a token's name comes from its contract, not from the website");
  await keep(w, "watch");
  await press(w, "watch").catch(() => {});
  check((await answer).ok === true, "a website can offer a token");
  await p.bringToFront();
  await press(p, "go", "tokens");
  await until(async () => (await text(p)).replaceAll("\u202f", "").includes("1500"), "the token's balance");
  await keep(p, "tokens");
  await press(p, "go", "send");
  await fill(p, "send", { to: other, amount: "12.345678", token });
  await shows(p, "12.345678 JADE");
  await p.waitForSelector('button[data-do="sign"]');
  await press(p, "sign");
  await until(async () => BigInt(await rpc("eth_call", { to: token, data: "0x70a08231" + word(other) }, "latest")) === 12345678n, "the tokens");
  await shows(p, "−12.34567 JADE").catch(() => shows(p, "12.34567 JADE"));
  check(true, "12.345678 tokens reach the other account");

  // A swap on Yin's own exchange, there and back
  const router = "0x" + "94c".padStart(40, "0");
  const amount = (n) => word(BigInt(n) * 10n ** 18n);
  await mined(await rpc("eth_sendTransaction", { from: rich, to: token, data: "0x095ea7b3" + word(router) + word(1000e6) }));
  // addLiquidity: 1000 YIN and 500 JADE
  const both = "0x23790216" + [word(0), word(token), amount(1000), word(500e6), word(0), word(0), word(rich), word(2n ** 60n)].join("");
  await mined(await rpc("eth_sendTransaction", { from: rich, to: router, value: "0x" + (10n ** 21n).toString(16), data: both }));
  const jade = async () => BigInt(await rpc("eth_call", { to: token, data: "0x70a08231" + word(me) }, "latest"));
  const [had, burned] = [await jade(), BigInt((await rpc("yin_exchange")).burned)];
  await press(p, "go", "home");
  await press(p, "go", "swap");
  await p.waitForSelector('form[data-do="swap"]');
  // As the owner does it: a token from the list, an amount, and the price appears.
  await p.click('[popovertarget="pick-get"]');
  await keep(p, "swap-tokens");
  await p.click(`#pick-get button[data-value="get:${token}"]`);
  await p.type("#amount", "2");
  await until(() => p.$eval("output.amount", (e) => e.textContent.startsWith("0.99")), "the price while typing");
  check((await p.$eval("#amount", (e) => e.value)) === "2" && (await text(p)).includes("Burns"), "the price of a swap appears while typing");
  await keep(p, "swap");
  await p.click('[data-do="flip"]');
  await until(() => p.$eval("output.amount", (e) => /^3\.9/.test(e.textContent)), "the price the other way round");
  await p.click('[data-do="flip"]');
  await p.keyboard.press("Tab");
  await p.focus("#amount");
  await p.keyboard.press("Enter");
  await shows(p, "at least 0.99");
  await p.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
  await keep(p, "swap-review");
  await press(p, "sign");
  await until(async () => (await jade()) > had + 990000n, "the swapped tokens");
  check(BigInt((await rpc("yin_exchange")).burned) > burned, "a swap brings tokens, and burns YIN");
  await press(p, "go", "swap");
  await fill(p, "swap", { give: token, get: "0x" + "0".repeat(40), amount: "3" });
  await shows(p, "YIN, and at least 5.9");
  await p.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
  const rest = await jade();
  await press(p, "sign");
  await until(async () => (await jade()) === rest - 3000000n, "the swap back");
  check(true, "one signature approves the token and swaps it back");

  // The same on the node's own page, which finds the wallet in the browser
  const d = watch(await browser.newPage());
  await d.setViewport({ width: 1100, height: 900 });
  await d.goto(new URL("/swap", node).href);
  const button = (what) => until(() => d.$eval("button.main", (e, t) => e.textContent === t && !e.disabled, what), `the button "${what}"`);
  await button("Connect wallet");
  [w, answer] = await popup(() => d.click("button.main"));
  await press(w, "connect", me).catch(() => {});
  await d.bringToFront();
  await until(() => d.$eval("button.main", (e) => e.textContent === "Enter an amount"), "the account on the page");
  await d.click('[popovertarget="pick-get"]');
  await d.click(`#pick-get button[value="get:${token}"]`);
  await d.type("#pay", "2");
  await button("Swap");
  if (process.env.SHOTS) await keep(d, "page-swap");
  const news = (what) => until(() => d.evaluate((t) => new RegExp(t).test(document.querySelector(".news")?.innerText ?? ""), what), what, 40);
  const held = await jade();
  [w] = await popup(() => d.click("button.main"));
  await shows(w, "at least");
  await press(w, "sign").catch(() => {});
  await d.bringToFront();
  await news(/You received [01]\.\d+ JADE/.source);
  check((await jade()) > held + 990000n, "the node's page swaps with the wallet");
  await keep(d, "page-swapped");
  // The other way, the page first asks for the approval.
  await d.click("button.flip");
  await d.type("#pay", "1.5");
  await button("Swap");
  [w] = await popup(() => d.click("button.main"));
  await shows(w, "1.5 JADE");
  [w] = await popup(() => press(w, "sign").catch(() => {}));
  await shows(w, "at least");
  await press(w, "sign").catch(() => {});
  await d.bringToFront();
  await news(/You received [23]\.\d+ YIN/.source);
  check(true, "and back, with an approval first");
  await d.close();
  await p.bringToFront();
  await press(p, "go", "home");
  await shows(p, "Swapped");
  await until(async () => !(await text(p)).includes("Waiting"), "the activity");
  await keep(p, "swapped");

  // Everything, to the second account
  await press(p, "go", "accounts");
  const second = await p.$$eval('button[data-do="select"]', (l) => l.length);
  check(second === 2, "there are two accounts");
  await press(p, "select", "1");
  await press(p, "go", "receive");
  await until(async () => (await p.$eval(".card code", (e) => e.textContent)) !== me, "the second address");
  const mine2 = await p.$eval(".card code", (e) => e.textContent);
  await press(p, "go", "home");
  await press(p, "go", "accounts");
  await press(p, "select", "0");
  const left = BigInt(await rpc("eth_getBalance", me, "latest"));
  const whole = String(left / 10n ** 18n);
  check(left > 10n ** 19n, `the first account still has more than ${whole} YIN`);
  await until(async () => (await p.$eval(".balance", (e) => e.textContent)).replace("~", "").startsWith(`${whole}.`), "the first account");
  await press(p, "go", "send");
  await p.waitForSelector("#to");
  await p.evaluate(() => { document.querySelector('[name="all"]').checked = true; });
  await fill(p, "send", { to: mine2 });
  await p.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
  await keep(p, "everything");
  check(!(await text(p)).includes("never sent anything"), "no warning for one's own account");
  await press(p, "sign");
  await until(async () => BigInt(await rpc("eth_getBalance", mine2, "latest")) > left - 10n ** 17n, "everything");
  check(BigInt(await rpc("eth_getBalance", me, "latest")) < 10n ** 15n, "sending everything leaves only what the fee kept back");

  // The small window behind the button
  const small = watch(await browser.newPage());
  await small.setViewport({ width: 372, height: 600 });
  await small.goto(app);
  await shows(small, "Account 1");
  check(await small.evaluate(() => document.documentElement.scrollWidth <= 372), "the small window doesn't scroll sideways");
  await keep(small, "popup");
  await press(small, "go", "swap");
  await small.waitForSelector("#amount");
  await small.type("#amount", "12345.678901");
  await until(() => small.$eval(".desk .main", (e) => e.textContent === "Not enough YIN"), "the state of the swap");
  check(await small.evaluate(() => document.documentElement.scrollWidth <= 372), "a swap fits into the small window too");
  await keep(small, "popup-swap");

  // Another computer: the phrase brings back the first account, and a key file
  // adds one more.
  const clear = () => p.evaluate(async () => { await chrome.storage.session.clear(); await chrome.storage.local.clear(); });
  await clear();
  await p.reload();
  await press(p, "go", "restore");
  await fill(p, "restore", { words: words.slice().reverse().join(" "), password, again: password });
  await shows(p, "can't be right");
  await fill(p, "restore", { words: ` ${words.join("\n").toUpperCase()} `, password, again: password });
  await shows(p, "Account 1", 60);
  await press(p, "go", "receive");
  await p.waitForSelector(".card code");
  check((await p.$eval(".card code", (e) => e.textContent)) === me, "the phrase brings the account back");
  await clear();
  await p.reload();
  await press(p, "go", "import");
  await fill(p, "import", { file: "{}", password, again: password });
  await shows(p, "not a Yin key file");
  await fill(p, "import", { file: JSON.stringify(file), password, again: password });
  await shows(p, "From a key file", 60);
  await press(p, "go", "receive");
  await p.waitForSelector(".card code");
  check((await p.$eval(".card code", (e) => e.textContent)) === me, "a key file brings the account back");
  await press(p, "lock");
  await fill(p, "unlock", { password });
  await shows(p, "From a key file");
  check(true, "and the vault keeps it");
  console.log(`all ${checks} checks passed`);
} catch (error) {
  for (const [i, p] of (await browser.pages()).entries()) await p.screenshot({ path: path.join(process.env.SHOTS ?? ".", `failed-${i}.png`) }).catch(() => {});
  console.error(error);
  process.exitCode = 1;
} finally {
  await browser.close();
  site.close();
}
