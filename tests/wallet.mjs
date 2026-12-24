// Plays a fixed session to the wallet, with fixed random numbers and invented
// answers of a node, and compares the wallet's WebAssembly with the wallet as a
// program, byte for byte:
//   wallet/build.sh
//   (cd wallet && cargo build --release --target-dir ../target/wallet)
//   node tests/wallet.mjs [PROGRAM]
// PROGRAM can also be the one that Rattle made and proved. With RECORD=FOLDER
// it runs no program, and writes the session there to be played elsewhere.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
const root = path.resolve(import.meta.dirname, "..");
const program = process.argv[2] ?? path.join(root, "target/wallet/release/yin-wallet");
const file = fs.readFileSync(path.join(root, "target/wallet/wasm32-unknown-unknown/release/yin_wallet.wasm"));
const { instance: { exports: core } } = await WebAssembly.instantiate(file, {});
const events = [];
const answers = [];
let now = 1800000000;
function tell(event) {
  const line = JSON.stringify({ ...event, now: ++now });
  events.push(line);
  const bytes = new TextEncoder().encode(line);
  const at = core.room(bytes.length);
  new Uint8Array(core.memory.buffer, at, bytes.length).set(bytes);
  const length = core.handle(at, bytes.length);
  const answer = new TextDecoder().decode(new Uint8Array(core.memory.buffer, core.effects(), length));
  answers.push(answer);
  const all = {};
  for (const effect of JSON.parse(answer)) Object.assign(all, effect);
  return all;
}
const press = (name, value = "", fields = {}) => tell({ type: "do", name, value, fields, random: "0x" + "5a".repeat(32) });
const hex = (v) => "0x" + BigInt(v).toString(16);
const reply = (rpc, ...results) =>
  tell({ type: "http", id: rpc.id, body: JSON.stringify(JSON.parse(rpc.body).map((q, i) => ({ jsonrpc: "2.0", id: q.id, result: results[i] ?? null }))) });
const check = (good, what) => {
  if (!good) throw new Error(`failed: ${what}`);
};

const password = "correct horse";
const other = "0x1acd9961bdcdea00e59a81eb7116a11403b32d4a";
tell({ type: "start", role: "tab", store: null });
press("go", "create");
const words = [...press("create", "", { password, again: password }).view.html.matchAll(/<li>(\w+)<\/li>/g)].map((m) => m[1]);
check(words.length === 24, "24 words");
const asked = [...press("wrote").view.html.matchAll(/name="word(\d+)"/g)].map((m) => m[1]);
check(press("check", "", Object.fromEntries(asked.map((n) => [`word${n}`, words[n]]))).later === "first", "the words are right");
const secret = tell({ type: "later", name: "first" }).seal.text;
let out = tell({ type: "sealed", blob: { kind: "a test" } });
let store = out.save;
const me = store.accounts[0].address;
const session = out.session;
const history = { transactions: [{ hash: "0x" + "11".repeat(32), blockNumber: "0x5", timestamp: hex(now - 50), from: other, to: me, value: hex(3e18), nonce: "0x0", status: "0x1", hasData: false, transfers: [] }], next: null };
check(reply(out.rpc, "0x3b2", "0x7", hex(3e18), history).view.html.includes("+3 YIN"), "the balance and the history");
press("go", "send");
out = press("send", "", { to: other, amount: "1.25" });
out = reply(out.rpc, "0x3b2", "0x5208", "0x1", "0x3b9aca00", "0x0", hex(3e18), "0x0", "0x");
check(out.view.html.includes('data-do="sign"'), "the review");
check(press("sign").locked === "sign", "signing waits for its turn");
out = tell({ type: "locked", store });
store = out.save;
check(store.accounts[0].used === "0x1", "the signature is counted");
const raw = JSON.parse(out.rpc.body)[0].params[0];
check(raw.startsWith("0x06") && raw.length > 5000, "a signed transaction");
check(reply(out.rpc, store.sent[0].hash).view.html.includes("Waiting"), "it is on its way");
// Time stakes: the list, starting one and ending one
const stake = { id: "0x7", owner: me, amount: hex(5e18), days: "0x16c", shares: hex(6e18), firstDay: "0x1", endDay: "0x16d", endTime: hex(1831507200), state: "active", payout: hex(1e16), penalty: hex(6e18), value: "0x0" };
out = press("go", "stakes");
check(reply(out.rpc, "0x3b2", "0x8", hex(2e18), history, [stake]).view.html.includes("Until 2028-01-15"), "the stake is in the list");
press("go", "stake");
check(press("stake", "", { amount: "1", days: "5556" }).view.html.includes("1 to 5555"), "no stake is longer than 5555 days");
out = press("stake", "", { amount: "1", days: "5555" });
check(JSON.parse(out.rpc.body).at(-1).method === "yin_quoteTimeStake", "the node says what a stake gets");
const terms = { shares: hex(3e18), bonusBps: "0x4e20", firstDay: "0x1", endDay: "0x15b4", endTime: hex(2278713600), dayPayout: hex(1e15), penaltyDays: "0xada" };
out = reply(out.rpc, "0x3b2", "0x30000", "0x1", "0x3b9aca00", "0x1", hex(2e18), "0x1", "0x6001", terms);
check(["200% extra", "2042-03-18", "0.001 YIN a day", 'data-do="sign"'].every((t) => out.view.html.includes(t)), "what a new stake means");
press("go", "stakes");
out = press("unstake", "7");
out = reply(out.rpc, "0x3b2", "0x30000", "0x1", "0x3b9aca00", "0x1", hex(2e18), "0x1", "0x6001", [stake]);
check(out.view.html.includes("5 YIN less than you staked") && out.view.html.includes('data-do="sign"'), "ending early warns");
press("go", "home");
press("account");
check(tell({ type: "later", name: "account" }).save.accounts.length === 2, "a second account");
press("lock");
press("unlock", "", { password });
check(tell({ type: "opened", for: "unlock", text: null }).view.html.includes("not the password"), "a wrong password");
press("unlock", "", { password });
tell({ type: "opened", for: "unlock", text: secret });
for (const screen of ["receive", "accounts", "tokens", "token", "settings", "networks", "sites", "show", "import"]) press("go", screen);
tell({ type: "tick" });

// The part that answers websites
tell({ type: "start", role: "background", store: null });
const origin = "https://shop.example";
const ask = (method, params = [], more = {}) => tell({ type: "provider", id: "q", origin, method, params, store, ...more });
check(ask("eth_accounts").answer.result.length === 0, "no account without permission");
check(ask("eth_requestAccounts").ask.origin === origin, "the owner is asked");
check(ask("personal_sign", ["0x00", me]).answer.error.code === 4200, "no signed messages");
check(ask("eth_chainId", [], { origin: "null" }).answer.error.code === 4100, "only websites");
store = { ...store, sites: [{ origin, account: me }] };
check(ask("eth_accounts").answer.result[0] === me, "the account after permission");
check(ask("eth_sendTransaction", [{ from: other, to: me }]).answer.error.code === 4100, "no other account");
const wish = ask("eth_sendTransaction", [{ from: me, to: other, value: "0x5", data: "0xa9059cbb" + "00".repeat(64) }]).ask;
out = tell({ type: "start", role: "ask", store, session, ask: wish });
out = reply(out.rpc, "0x3b2", "0x5208", "0x1", "0x3b9aca00", "0x1", hex(3e18), "0x1", "0x6001", "0x" + "20".padStart(64, "0") + "4".padStart(64, "0") + "4a414445".padEnd(64, "0"), hex(6).slice(2).padStart(66, "0x" + "0".repeat(64)));
check(out.view.html.includes(origin), "the window names the website");
press("sign");
out = tell({ type: "locked", store });
check(out.save.accounts[0].used === "0x2", "the second signature is counted");
check(reply(out.rpc, "0x" + "22".repeat(32)).answer.result.startsWith("0x"), "the website gets the hash");
// A website that wants a time stake: the owner sees what it means.
out = tell({ type: "start", role: "ask", store, session, ask: { ...wish, params: [{ from: me, to: "0x" + "947".padStart(40, "0"), value: hex(1e18), data: "0x675592ba" + "15b3".padStart(64, "0") }] } });
out = reply(out.rpc, "0x3b2", "0x30000", "0x1", "0x3b9aca00", "0x1", hex(3e18), "0x1", "0x6001", null, null, terms);
check(out.view.html.includes("Locked for") && out.view.html.includes("take part of your coins"), "a website's time stake is explained");
// What nobody should send must not stop the wallet.
for (const junk of [{}, { type: "http", id: 99, body: "[" }, { type: "do", name: "sign" }, { type: "provider" }, { type: "later", name: "first" }]) tell(junk);

const [input, want] = [events, answers].map((l) => l.join("\n") + "\n");
if (process.env.RECORD) {
  fs.writeFileSync(path.join(process.env.RECORD, "events.txt"), input);
  fs.writeFileSync(path.join(process.env.RECORD, "answers.txt"), want);
  console.log(`recorded ${events.length} events`);
} else {
  const got = execFileSync(program, { input, maxBuffer: 1 << 28 }).toString();
  check(got === want, "the program gives the same answers as the WebAssembly");
  console.log(`ok: ${events.length} events get the same ${Buffer.byteLength(want)} bytes from the WebAssembly and from ${path.basename(program)}`);
}
