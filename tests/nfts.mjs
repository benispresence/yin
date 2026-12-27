// Names and NFTs in the browser extension: a visitor of a node's public pages
// registers a name and buys a picture, and the wallet shows them, uses one as
// profile picture, sells it, accepts an offer, and sends to a name. It runs like
// tests/extension.mjs, on a node of its own:
//   yin run --dev --slot 1 --day 20
// OWN_URL is the address with which that node's owner controls it.
import fs from "node:fs";
import path from "node:path";
import { check, browser, fill, keep, mined, node, play, popup, press, ready, rpc, shows, text, until, watch } from "./browser.mjs";

const own = process.env.OWN_URL;
const vectors = path.join(import.meta.dirname, "vectors");

// Answers a question of the owner's pages with yes.
async function owner(where, fields) {
  const post = (f) => fetch(`${own}/${where}`, { method: "POST", body: new URLSearchParams(f), redirect: "manual", headers: { accept: "text/html" } });
  const page = await (await post(fields)).text();
  const hidden = [...page.matchAll(/<input type="hidden" name="([^"]*)" value="([^"]*)"/g)].map(([, n, v]) => [n, v]);
  if (!hidden.length) throw new Error(`${where} asked nothing`);
  await mined((await post(hidden)).headers.get("location").match(/sent=(0x[0-9a-f]{64})/)[1]);
}

await play(async () => {
  const photo = fs.readFileSync(path.join(vectors, "photo.jpg"));
  const upload = async (body) => (await fetch(`${own}/nfts/upload`, { method: "POST", body })).text();
  const pictures = [await upload(photo), await upload(Buffer.concat([photo, Buffer.from("two")]))];
  const about = [[["Fur", "Gold"]], [["Fur", "Grey"]]];
  const folder = await (await fetch(`${own}/nfts/pack`, { method: "POST", body: JSON.stringify({ pictures, about }) })).text();
  const { p, me, rich } = await ready(60n);
  await owner("nfts/new", { from: rich, folder, name: "Idle", symbol: "IDLE", about: "", pay: "5", royalty: "5", open: "yes" });
  const [{ address: at }] = await rpc("yin_collections");
  await owner("names", { from: rich, q: "turtle", years: "1" });

  // On the public pages, with the wallet
  const m = watch(await browser.newPage());
  await m.setViewport({ width: 1100, height: 900 });
  const says = (what) => until(() => m.$eval("button.main", (e, t) => e.textContent === t && !e.disabled, what), `the button "${what}"`);
  const news = (what) => until(() => m.evaluate((t) => document.querySelector(".news")?.innerText.includes(t), what), `the news "${what}"`, 30);
  await m.goto(new URL("/names?q=tortoise", node).href);
  await says("Connect wallet");
  let [w] = await popup(() => m.click("button.main"));
  await press(w, "connect", me).catch(() => {});
  await m.bringToFront();
  await says("Register the name");
  [w] = await popup(() => m.click("button.main"));
  await shows(w, "tortoise.yin");
  await shows(w, "Burns");
  await w.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
  await keep(w, "name-ask");
  await press(w, "sign").catch(() => {});
  await m.bringToFront();
  await news("tortoise.yin is yours");
  check((await rpc("yin_resolveName", "tortoise")).address === me, "a visitor registers a name with the wallet");
  await m.goto(new URL(`/nfts/${at}/1`, node).href);
  await says("Buy");
  await keep(m, "page-nft");
  [w] = await popup(() => m.click("button.main"));
  await shows(w, "Idle #1");
  await w.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
  await until(() => w.$eval("main", (e) => !/doesn.t know/.test(e.innerText)), "a known NFT");
  await keep(w, "nft-ask");
  await press(w, "sign").catch(() => {});
  await m.bringToFront();
  await news("Idle #1 is yours");
  check((await rpc("yin_nft", at, "0x1")).owner === me, "a visitor buys a picture with the wallet");
  await m.close();

  // In the wallet
  const has = (selector) => until(() => p.$eval(selector, (e) => e.complete && e.naturalWidth > 0), selector);
  const sign = async (name) => {
    await p.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
    await keep(p, name);
    await press(p, "sign");
  };
  await p.bringToFront();
  await press(p, "go", "nfts");
  await shows(p, "Idle #1");
  await shows(p, "tortoise.yin");
  await has(`button[data-value="${at}/1"] img`);
  await keep(p, "nfts");
  check((await text(p)).includes("Idle #2"), "the wallet shows the owner's NFTs, and new ones");
  await press(p, "thing", `${at}/1`);
  await shows(p, "Gold");
  await keep(p, "nft-one");
  await press(p, "show-picture");
  await shows(p, "as your profile picture");
  await sign("nft-profile");
  await until(async () => (await rpc("yin_profile", me)).picture?.id === "0x1", "the profile picture");
  await press(p, "go", "home");
  await shows(p, "tortoise.yin");
  await has("img.face");
  await keep(p, "home-face");
  check(true, "a picture and a name stand for the account");

  await press(p, "go", "nfts");
  await press(p, "thing", `${at}/1`);
  await fill(p, "offer-for-sale", { amount: "20" });
  await shows(p, "18.8 YIN");
  await sign("nft-sell");
  await until(async () => BigInt((await rpc("yin_nft", at, "0x1")).price ?? 0) === 20n * 10n ** 18n, "the sale");
  check((await rpc("yin_getTransactions", me)).transactions.length === 5, "a sale and its permission are one transaction");
  await owner(`nfts/${at}/1`, { from: (await rpc("eth_accounts"))[1], act: "offer", pay: "12", days: "3" });
  await press(p, "go", "nfts");
  await press(p, "thing", `${at}/1`);
  await shows(p, "Accept 12 YIN");
  await press(p, "accept");
  await shows(p, "+12 YIN");
  await shows(p, "Idle #1");
  await sign("nft-accept");
  await until(async () => (await rpc("yin_nft", at, "0x1")).owner !== me, "the sale for an offer");
  check((await rpc("yin_profile", me)).picture === null, "a picture that is sold is no profile picture any more");

  await press(p, "go", "send");
  await fill(p, "send", { to: "turtle.yin", amount: "1" });
  await shows(p, "turtle.yin");
  await shows(p, rich);
  await sign("send-name");
  await until(async () => (await rpc("yin_getTransactions", me)).transactions[0].to === rich, "the transfer");
  check(true, "the wallet sends to a name, and shows its address");
  await press(p, "go", "send");
  await fill(p, "send", { to: "nobody-has-it", amount: "1" });
  await shows(p, "stands for no address");
  check(true, "a name that nobody has gets nothing");

  await press(p, "go", "home");
  await press(p, "go", "nfts");
  await press(p, "go", "name");
  await fill(p, "look-up", { name: "Snail" });
  await shows(p, "Free, for 1 YIN a year");
  await press(p, "register", "2");
  await shows(p, "snail.yin");
  await shows(p, "2 years");
  await sign("name-register");
  await until(async () => (await rpc("yin_names", me)).names.length === 2, "the second name");
  check(true, "the wallet registers a name");
});
