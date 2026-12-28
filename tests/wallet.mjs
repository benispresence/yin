// Plays a fixed session to the wallet, with fixed random numbers and invented
// answers of a node, and compares the wallet's WebAssembly with the wallet as a
// program, byte for byte:
//   wallet/build.sh
//   (cd wallet && cargo build --release --target-dir ../target/wallet)
//   node tests/wallet.mjs [PROGRAM]
// PROGRAM can also be the one that Rattle made and proved. With RECORD=FOLDER
// it runs no program, and writes the session there to be played elsewhere.
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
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
  const all = { rpcs: [] };
  for (const effect of JSON.parse(answer)) {
    if (effect.rpc) all.rpcs.push(effect.rpc);
    Object.assign(all, effect);
  }
  // The account's own state comes first, before memes and pictures.
  if (all.rpcs.length) all.rpc = all.rpcs[0];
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
check(press("go", "wiki").view.html.includes(words[23]), "the wiki doesn't open over a phrase, which would stay in memory");
const asked = [...press("wrote").view.html.matchAll(/name="word(\d+)"/g)].map((m) => m[1]);
check(press("check", "", Object.fromEntries(asked.map((n) => [`word${n}`, words[n]]))).later === "first", "the words are right");
const secret = tell({ type: "later", name: "first" }).seal.text;
let out = tell({ type: "sealed", blob: { kind: "a test" } });
let store = out.save;
const me = store.accounts[0].address;
const session = out.session;
const history = { transactions: [{ hash: "0x" + "11".repeat(32), blockNumber: "0x5", timestamp: hex(now - 50), from: other, to: me, value: hex(3e18), nonce: "0x0", status: "0x1", hasData: false, transfers: [] }], next: null };
check(reply(out.rpc, "0x1f0", "0x7", hex(3e18), history).view.html.includes("+3 YIN"), "the balance and the history");
press("go", "send");
out = press("send", "", { to: other, amount: "1.25" });
out = reply(out.rpc, "0x1f0", "0x5208", "0x1", "0x3b9aca00", "0x0", hex(3e18), "0x0", "0x");
check(out.view.html.includes('data-do="sign"'), "the review");
check(press("sign").locked === "sign", "signing waits for its turn");
out = tell({ type: "locked", store });
store = out.save;
check(store.accounts[0].used === "0x1", "the signature is counted");
const raw = JSON.parse(out.rpc.body)[0].params[0];
check(raw.startsWith("0x06") && raw.length > 5000, "a signed transaction");
check(reply(out.rpc, store.sent[0].hash).view.html.includes("Waiting"), "it is on its way");
// Stakes: the list, starting one and ending one
const stake = { id: "0x7", owner: me, amount: hex(5e18), days: "0x16c", shares: hex(6e18), firstDay: "0x1", endDay: "0x16d", endTime: hex(1831507200), state: "active", payout: hex(1e16), penalty: hex(6e18), value: "0x0" };
out = press("go", "stakes");
check(reply(out.rpc, "0x1f0", "0x8", hex(2e18), history, [stake]).view.html.includes("Until 2028-01-15"), "the stake is in the list");
// The wiki opens over the stakes, and goes back to them in as many steps
check(press("go", "wiki:stake").view.html.includes("Why longer always wins"), "the wiki explains stakes");
check(press("go", "wiki:lend").view.html.includes('data-value="wiki:stake"'), "a topic leads to others");
check(press("go", "wiki:<b>").view.html.includes("Lend your stake"), "a topic that isn't there changes nothing");
check(press("go", "back").view.html.includes("Why longer always wins"), "one step back");
check(press("go", "back").view.html.includes("Until 2028-01-15"), "back at the stakes");
press("go", "back");
press("go", "stake");
check(press("stake", "", { amount: "1", days: "5556" }).view.html.includes("1 to 5555"), "no stake is longer than 5555 days");
out = press("stake", "", { amount: "1", days: "5555" });
check(JSON.parse(out.rpc.body).at(-1).method === "yin_quoteStake", "the node says what a stake gets");
const terms = { shares: hex(3e18), bonusBps: "0x4e20", firstDay: "0x1", endDay: "0x15b4", endTime: hex(2278713600), dayPayout: hex(1e15), penaltyDays: "0xada" };
out = reply(out.rpc, "0x1f0", "0x30000", "0x1", "0x3b9aca00", "0x1", hex(2e18), "0x1", "0x6001", terms);
check(["200% extra", "2042-03-18", "0.001 YIN a day", 'data-do="sign"'].every((t) => out.view.html.includes(t)), "what a new stake means");
press("go", "stakes");
out = press("unstake", "7");
out = reply(out.rpc, "0x1f0", "0x30000", "0x1", "0x3b9aca00", "0x1", hex(2e18), "0x1", "0x6001", [stake]);
check(out.view.html.includes("5 YIN less than you staked") && out.view.html.includes('data-do="sign"'), "ending early warns");
// Validating with a stake: lending it, what it earns, leaving, and the bond
const quote = (rpc, ...more) => reply(rpc, "0x1f0", "0x30000", "0x1", "0x3b9aca00", "0x1", hex(9e18), "0x1", "0x6001", ...more);
const staking = "0x" + "946".padStart(40, "0");
const own = (bonds, more = {}) => {
  out = press("go", "stakes");
  return reply(out.rpc, "0x1f0", "0x8", hex(9e18), history, [{ ...stake, ...more }], bonds).view.html;
};
const called = () => JSON.parse(out.rpc.body)[1].params[0];
own([]);
check(press("one", "7").view.html.includes('data-do="lend"'), "a long stake can be lent");
press("lend", "7");
check(press("join", "", { validator: "3", bond: "1.2" }).view.html.includes("at least 1.25 YIN"), "the bond is a quarter");
out = press("join", "", { validator: "3", bond: "" });
check(called().to === staking && called().value === hex(125e16) && called().data === "0x79e66b46" + "3".padStart(64, "0") + "7".padStart(64, "0"), "the call that lends it");
const validator = { index: "0x3", operator: other, keyHash: "0x" + "33".repeat(32), feeBps: "0x1f4", bond: hex(1e21), shares: hex(3e21), untilDay: "0xffffffffff", slashedDay: null, active: true };
out = quote(out.rpc, [stake], [validator]);
check(["Number 3 of", "active", "5% of what", "all of it is burned", 'data-do="sign"'].every((t) => out.view.html.includes(t)), "what lending means");
const bond = { id: "0x7", validator: "0x3", operator: other, own: false, feeBps: "0x1f4", bond: hex(125e16), shares: hex(6e18), earned: hex(25e15), firstDay: "0x3", lastDay: "0x16d", lastTime: hex(1831507200), freeDay: "0x174", freeTime: hex(1832112000), state: "active" };
let html = own([bond], { lockedUntilDay: "0x174" });
check(html.includes("Validates with validator 3. +0.025 YIN") && !html.includes('data-do="unstake"'), "a stake that validates can't end early");
html = press("one", "7").view.html;
check(html.includes('data-do="claim"') && html.includes('data-do="leave"') && !html.includes('data-do="give"') && !html.includes('data-do="lend"'), "what it can do");
for (const [name, state, selector, shown] of [
  ["claim", "active", "0x379607f5", "+0.025 YIN"],
  ["leave", "active", "0x67dfd4c9", "Earns for two more days"],
  ["withdraw", "free", "0x2e1a7d4d", "+1.275 YIN"],
  ["withdraw", "burned", "0x2e1a7d4d", "burned"],
]) {
  own([{ ...bond, state }], { lockedUntilDay: "0x174" });
  check(press("one", "7").view.html.includes(`data-do="${name}"`), `the button to ${name}`);
  out = press(name, "7");
  check(called().to === staking && called().data === selector + "7".padStart(64, "0"), `the call to ${name}`);
  out = quote(out.rpc, [{ ...bond, state }]);
  check(out.view.html.includes(shown) && out.view.html.includes('data-do="sign"'), `what it means to ${name}`);
}
own([]);
press("give", "7");
check(press("hand", "", { to: me }).view.html.includes("your own address"), "nobody gives a stake to themselves");
out = press("hand", "", { to: other });
check(called().data === "0x23b872dd" + [me, other, "7"].map((x) => x.replace("0x", "").padStart(64, "0")).join(""), "the call that gives it away");
out = reply(out.rpc, "0x1f0", "0x30000", "0x1", "0x3b9aca00", "0x1", hex(9e18), "0x0", "0x", [stake]);
check(["owns the coins", other, "never sent anything"].every((t) => out.view.html.includes(t)), "giving it away warns, and names who gets it");
out = press("go", "home");
const did = (to, name) => ({ hash: "0x" + "44".repeat(32), blockNumber: "0x6", timestamp: hex(now - 9), from: me, to, value: "0x0", nonce: "0x3", status: "0x1", hasData: true, function: name, transfers: [] });
html = reply(out.rpc, "0x1f0", "0x9", hex(3e18), { transactions: [did(staking, "0x379607f5"), did(staking.replace("946", "947"), "0x23b872dd")], next: null }).view.html;
check(html.includes("Collected from blocks") && html.includes("Gave a stake away"), "the history names them");
// Swaps: the wallet makes the calls itself, and checks what the node says
const w32 = (x) => x.replace("0x", "").padStart(64, "0");
const gold = "0x" + "60".repeat(20);
const exchange = "0x" + "94c".padStart(40, "0");
check(press("go", "swap").view.html.includes("First add the token"), "there is nothing to swap yet");
press("go", "token");
const symbol = (s) => "0x" + w32("20") + w32(hex(s.length)) + Buffer.from(s).toString("hex").padEnd(64, "0");
out = press("token", "", { address: gold });
check(reply(out.rpc, "0x1f0", symbol("W-YIN"), "0x" + w32("12")).view.html.includes("Added not-YIN"), "a token can't pass for YIN");
press("hide", gold);
press("go", "token");
out = press("token", "", { address: gold });
store = reply(out.rpc, "0x1f0", symbol("GOLD"), "0x" + w32("6")).save;
const zero = "0x" + "0".repeat(40);
// The price shows while the owner types
html = press("go", "swap").view.html;
check(html.includes(">Enter an amount<") && html.includes(`value="pick`) === false && html.includes(`value="${gold}"`), "it begins with YIN and the first token");
check(html.includes('data-value="get:' + gold), "tokens to choose from");
out = press("swapping", "", { give: zero, get: gold, amount: "1.5" });
let asks = JSON.parse(out.rpc.body);
check(asks[1].method === "yin_quoteSwap" && asks[1].params[2] === hex(15e17) && asks[1].params.length === 3, "asking for a price tells the node nothing about the account");
html = reply(out.rpc, "0x1f0", { got: hex(3e6), impactBps: "0x190", burned: [{ token: "0x" + "949".padStart(40, "0"), amount: hex(1e15) }] }).view.html;
check([">3</output>", "1 GOLD = 0.5 YIN", "Burns 0.001 YIN", "4% worse", ">Review swap<"].every((t) => html.includes(t)), "the price of a swap");
out = press("flip");
asks = JSON.parse(out.rpc.body)[1].params;
check(asks[0] === gold && asks[1] === "YIN" && asks[2] === hex(15e5), "the other way round, the amount stays");
check(reply(out.rpc, "0x1f0", null).view.html.includes("not complete"), "an answer without a price");
check(press("swapping", "", { give: gold, get: zero, amount: "x" }).view.html.includes(">Enter an amount<"), "no price for what isn't a number");
check(press("pick", "give:" + zero).view.html.includes(`name="get" value="${gold}"`), "choosing the other side's token turns them around");
out = press("part", "50");
check(out.view.html.includes('value="1.5"') && JSON.parse(out.rpc.body)[1].params[2] === hex(15e17), "a half of the balance");
check(press("part", "100").view.html.includes('value="2.99"'), "all of it, but for the fee");
check(press("swapping", "", { give: zero, get: gold, amount: "50" }).view.html.includes(">Not enough YIN<"), "more than there is");
for (const junk of ["", "get", "get:0x12", "give:" + other]) press("pick", junk);
press("go", "swap");
check(press("swap", "", { give: gold, get: gold, amount: "1" }).view.html.includes("two different tokens"), "a token isn't swapped for itself");
const way = (from, to, fee) => "0x" + [from, fee.toString(16).padStart(6, "0"), to].map((x) => x.replace("0x", "")).join("");
const wrapped = "0x" + "949".padStart(40, "0");
const swapped = (give, get, amount, answer) => {
  press("go", "swap");
  out = press("swap", "", { give, get, amount });
  const asked = JSON.parse(out.rpc.body)[1];
  check(asked.method === "yin_quoteSwap" && asked.params[4] === me, "the node finds the way");
  out = reply(out.rpc, "0x1f0", answer, "0x1", "0x3b9aca00", "0x4", hex(9e18), "0x1", "0x6001");
  return out.view.html;
};
const route = { got: hex(2e6), impactBps: "0x15e", parts: [{ amount: hex(1e18), path: way(wrapped, gold, 0) }, { amount: hex(5e17), path: way(wrapped, gold, 3000) }], allowance: null, gas: ["0x60000"], problem: null };
html = swapped(zero, gold, "1.5", route);
check([">1.5</b>", ">~2</b>", "about 2 GOLD, and at least 1.99 GOLD", "3.5% worse", gold, 'data-do="sign"'].every((t) => html.includes(t)), "what a swap means");
check(html.includes("large for the pools"), "a large swap warns");
check(press("go", "swap").view.html.includes('value="1.5"'), "going back keeps the form");
swapped(zero, gold, "1.5", route);
press("sign");
out = tell({ type: "locked", store });
const swap = JSON.parse(out.rpc.body)[0].params[0];
check(swap.includes("1928da04") && swap.includes(exchange.slice(2)) && !swap.includes("095ea7b3"), "one call to the exchange");
store = out.save;
check(reply(out.rpc, store.sent.at(-1).hash).view.html.includes("1.5 YIN for GOLD"), "it is on its way");
// The other way needs an approval, for exactly this much and in the same transaction.
const back = { got: hex(7e17), impactBps: "0x0", parts: [{ amount: hex(15e5), path: way(gold, wrapped, 0) }], allowance: "0x5", gas: ["0x10000", "0x10000", "0x60000"], problem: null };
check(swapped(gold, zero, "1.5", { ...back, impactBps: null }).includes("too few digits"), "a price change that nobody can tell");
html = swapped(gold, zero, "1.5", back);
check(html.includes("at least 0.6965 YIN") && html.includes('data-do="sign"'), "what the swap back means");
press("sign");
out = tell({ type: "locked", store });
const approve = (amount) => "095ea7b3" + w32(exchange) + w32(hex(amount));
const twice = JSON.parse(out.rpc.body)[0].params[0];
check(twice.indexOf(approve(0)) > 0 && twice.indexOf(approve(0)) < twice.indexOf(approve(15e5)) && twice.indexOf(approve(15e5)) < twice.indexOf("1928da04"), "approvals come before the swap");
store = out.save;
// A node that lies about the amount gets no signature, and neither does a swap that would fail.
for (const [lie, why] of [
  [{ ...back, parts: [{ ...back.parts[0], amount: hex(16e5) }] }, "not complete"],
  [{ ...back, parts: [{ ...back.parts[0], amount: "0x1" + "0".repeat(63) }, { ...back.parts[0], amount: hex(15e5) }] }, "not complete"],
  [{ ...back, gas: ["0x60000"] }, "not complete"],
  [{ ...back, gas: null, problem: "there is too little" }, "would fail: there is too little"],
  [null, "not complete"],
  [{ ...back, parts: [] }, "not complete"],
]) check(((h) => h.includes(why) && !h.includes('data-do="sign"'))(swapped(gold, zero, "1.5", lie)), `no signature: ${why}`);
out = press("go", "home");
const trade = { ...did(exchange, "0x1928da04"), value: hex(1e18), transfers: [{ token: gold, from: exchange, to: me, amount: hex(3e6), unique: false }] };
html = reply(out.rpc, "0x1f0", "0x9", hex(3e18), { transactions: [trade], next: null }, "0x" + w32("0")).view.html;
check(html.includes("Swapped") && html.includes("+3 GOLD"), "the history names a swap");
// Memes: the battle, their pictures, committing YIN and taking it back
const memes = "0x" + "94f".padStart(40, "0");
const registry = "0x" + "950".padStart(40, "0");
const asks4 = (list, method) => list.find((r) => JSON.parse(r.body).some((q) => q.method === method));
const png = Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), Buffer.alloc(60, 7)]);
const digest = crypto.createHash("sha256").update(png).digest();
const cidOf = (d) => {
  const bits = [1, 0x55, 0x12, 0x20, ...d].map((b) => b.toString(2).padStart(8, "0")).join("");
  return "b" + bits.match(/.{1,5}/g).map((x) => "abcdefghijklmnopqrstuvwxyz234567"[parseInt(x.padEnd(5, "0"), 2)]).join("");
};
const cid = cidOf(digest);
const honk = { id: "0x3", name: "Harbour <b>Goose", symbol: "HONK", about: "Loud & proud", link: "", image: `ipfs://${cid}`, creator: other, created: "0x1", total: hex(3e18), backers: "0x2", token: "0x" + "ab".repeat(20), round: null, launched: null, committed: hex(1e18), tokens: "0x0" };
const battle = (list, open = 0) => ({ round: "0x4", roundEnd: hex(now + 90000), openUntil: hex(open), memes: list });
out = press("go", "memes");
const asked2 = asks4(out.rpcs, "yin_memes");
check(JSON.parse(asked2.body).filter((q) => q.method === "yin_memes").map((q) => q.params[0]).join() === "battle,mine", "the wallet asks for the battle and for the owner's memes");
out = reply(asked2, "0x1f0", battle([honk, { ...honk, id: "0x4", image: null, total: "junk" }]), battle([honk]));
html = out.view.html;
check(["Round 4", "Launches in 1 d", "Harbour &lt;b&gt;Goose", ">3 YIN<", ">1 YIN<", "Yours"].every((t) => html.includes(t)), "the battle, with every name escaped");
check(!html.includes("<img"), "no picture before it came");
const wants = asks4(out.rpcs, "yin_getImage");
check(JSON.parse(wants.body)[1].params[0] === cid, "the picture is asked for by its hash");
check(!reply(wants, "0x1f0", "0x" + Buffer.concat([png, Buffer.from("x")]).toString("hex")).picture, "a file with another hash is not shown");
now += 61;
out = press("go", "memes");
const second = asks4(out.rpcs, "yin_getImage");
reply(asks4(out.rpcs, "yin_memes"), "0x1f0", battle([honk]), battle([honk], now + 100));
out = reply(second, "0x1f0", "0x" + png.toString("hex"));
check(out.picture.cid === cid && out.picture.kind === "image/png", "the right file is shown, with its own kind");
check(press("go", "memes").view.html.includes(`data-cid="${cid}"`), "the picture is in the list");
const open = (until) => {
  out = press("meme", "3");
  return reply(asks4(out.rpcs, "yin_memes"), "0x1f0", battle([honk], until), battle([honk], until), { ...honk, roundEnd: "0x1", openUntil: "0x0" }).view.html;
};
html = open(0);
check(/166.?666.?666/.test(html), "what the owner would get");
check(html.includes("Your YIN stays in until the round ends") && !html.includes('data-do="back"'), "nothing to take back during the round");
check(press("commit", "", { amount: "0" }).view.html.includes("must be a number"), "nobody commits nothing");
out = press("commit", "", { amount: "3" });
check(called().to === memes && called().value === hex(3e18) && called().data.endsWith("3".padStart(64, "0")) && called().data.length === 74, "the call that commits");
const commitCall = called().data;
const told = { ...honk, roundEnd: hex(1831507200), openUntil: "0x0" };
out = quote(out.rpc, told);
check(["HONK", "333", "until 2028-01-15", "may lose their value", 'data-do="sign"'].every((t) => out.view.html.includes(t)), "what committing means");
press("sign");
out = tell({ type: "locked", store });
store = out.save;
check(reply(out.rpc, store.sent.at(-1).hash).view.html.includes("3 YIN"), "it is on its way");
check(open(now + 1000).includes('data-do="back"'), "the button that takes it back, while that is possible");
out = press("back");
check(called().to === memes && called().value === "0x0" && called().data.endsWith("3".padStart(64, "0") + w32(hex(1e18))), "the call that takes it back");
const backCall = called().data.slice(0, 10);
out = quote(out.rpc, told);
check(out.view.html.includes("+1 YIN") && out.view.html.includes("number 3"), "what taking back means");
html = (() => {
  out = press("meme", "3");
  const done = { ...honk, launched: "0x5", round: "0x3" };
  return reply(asks4(out.rpcs, "yin_memes"), "0x1f0", battle([]), battle([done]), done).view.html;
})();
check(html.includes('data-do="keep"') && !html.includes('data-do="commit"'), "a launched meme takes no YIN");
out = press("keep");
check(out.save.tokens.some((t) => t.symbol === "HONK" && t.address === honk.token), "its token joins the owner's tokens");
store = out.save;
for (const junk of ["", "-1", "99999999999999999999999"]) press("meme", junk);
out = press("go", "home");
html = reply(out.rpc, "0x1f0", "0x9", hex(3e18), { transactions: [did(memes, backCall), did(registry, "0xaa054240")], next: null }).view.html;
check(html.includes("Took YIN back from a meme") && html.includes("picture"), "the history names both");
press("hide", honk.token);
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
out = reply(out.rpc, "0x1f0", "0x5208", "0x1", "0x3b9aca00", "0x1", hex(3e18), "0x1", "0x6001", "0x" + "20".padStart(64, "0") + "4".padStart(64, "0") + "4a414445".padEnd(64, "0"), hex(6).slice(2).padStart(66, "0x" + "0".repeat(64)));
check(out.view.html.includes(origin), "the window names the website");
press("sign");
out = tell({ type: "locked", store });
check(Number(out.save.accounts[0].used) === Number(store.accounts[0].used) + 1, "the signature for the website is counted");
check(reply(out.rpc, "0x" + "22".repeat(32)).answer.result.startsWith("0x"), "the website gets the hash");
// A website that wants a stake: the owner sees what it means.
out = tell({ type: "start", role: "ask", store, session, ask: { ...wish, params: [{ from: me, to: "0x" + "947".padStart(40, "0"), value: hex(1e18), data: "0x675592ba" + "15b3".padStart(64, "0") }] } });
out = reply(out.rpc, "0x1f0", "0x30000", "0x1", "0x3b9aca00", "0x1", hex(3e18), "0x1", "0x6001", null, null, terms);
check(out.view.html.includes("Locked for") && out.view.html.includes("take part of your coins"), "a website's stake is explained");
// Websites can also want to lend it, take it, or begin a validator with it.
const want2 = (to, data, value = "0x0") => tell({ type: "start", role: "ask", store, session, ask: { ...wish, params: [{ from: me, to, value, data }] } });
const time = staking.replace("946", "947");
out = quote(want2(staking, "0x79e66b46" + w32("3") + w32("7"), hex(125e16)).rpc, null, null, [stake], [validator]);
check(out.view.html.includes("all of it is burned"), "a website's lending is explained");
out = quote(want2(time, "0xb88d4fde" + w32(me) + w32(other) + w32("7") + w32("80") + w32("0")).rpc, null, null, [stake]);
check(out.view.html.includes("owns the coins") && out.view.html.includes(other), "a website that takes a stake is explained");
out = quote(want2(time, "0x095ea7b3" + w32(other) + w32("7")).rpc, null, null);
check(out.view.html.includes("stake number 7"), "a website that may take a stake later is explained");
out = quote(want2(staking, "0xc2d6b020" + "33".repeat(32) + w32("0") + w32("7"), hex(32e18)).rpc, null, null);
check(out.view.html.includes("Only sign this if the key is yours"), "a website's validator is explained");
// Its swap is explained from the call alone, and who gets the tokens too.
const wanted = (to, extra = "") => "0x1928da04" + [w32("20"), w32(zero), w32(gold), w32("c0"), w32(hex(5e6)), w32(to), w32(hex(now + 900)), w32("1"), w32("20"), w32(hex(1e18)), w32("40"), w32("2b")].join("") + way(wrapped, gold, 0).slice(2).padEnd(128, "0") + extra;
out = quote(want2(exchange, wanted(me), hex(1e18)).rpc, null, null);
check(out.view.html.includes("Gives") && out.view.html.includes("at least 5 GOLD") && !out.view.html.includes("go to you"), "a website's swap is explained");
out = quote(want2(exchange, wanted(other), hex(1e18)).rpc, null, null);
check(out.view.html.includes("go to you, but to"), "a swap for somebody else warns");
out = quote(want2(exchange, wanted(me, "00".repeat(32)), hex(1e18)).rpc, null, null);
check(!out.view.html.includes("at least 5 GOLD"), "a swap with more in it isn't explained as one");
// And what it wants with memes and pictures
out = quote(want2(memes, commitCall, hex(2e18)).rpc, null, null, told);
check(out.view.html.includes("HONK") && out.view.html.includes("may lose their value"), "a website's commitment is explained");
out = quote(want2(memes, commitCall + "00", hex(2e18)).rpc, null, null, told);
check(!out.view.html.includes("may lose their value"), "one with more in it isn't explained as one");
out = quote(want2(registry, "0xaa054240" + w32(gold) + digest.toString("hex"), hex(1e18)).rpc, null, null);
check(out.view.html.includes(cid) && out.view.html.includes("1 YIN burns"), "a website's picture for a token is explained");
// Numbers that don't fit must not stop it either.
for (const [to, data] of [[time, "0x23b872dd" + "ff".repeat(96)], [staking, "0x79e66b46" + "ff".repeat(64)], [time, "0x675592ba" + "ff".repeat(32)], [time, "0x23b872dd" + "00".repeat(33)]]) quote(want2(to, data).rpc, null, null);
// What nobody should send must not stop the wallet.
// A wallet from before the main network got its ID, which was 946 until then
const former = { ...store, networks: [{ name: "Yin", chain: "0x3b2", url: "http://127.0.0.1:8545" }], network: "0x0" };
tell({ type: "start", role: "tab", store: former });
press("unlock", "", { password });
tell({ type: "opened", for: "unlock", text: secret });
html = press("go", "networks").view.html;
check(html.includes("Chain ID 496,") && !html.includes("946"), "an older wallet finds the main network");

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
