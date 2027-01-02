// Creates a meme with a picture on the node's page, signs it in the browser
// extension, replaces the picture, commits more YIN in the wallet, and takes it
// back once another meme has launched. It runs like tests/extension.mjs, on a node
// of its own that has short rounds:
//   yin run --dev --slot 1 --day 4
import path from "node:path";
import { check, browser, fill, keep, mined, node, play, popup, press, ready, rpc, shows, text, until, watch } from "./browser.mjs";

await play(async () => {
  const { p, me, rich } = await ready(25n);
  const word = (v) => BigInt(v).toString(16).padStart(64, "0");

  // One made on the node's page with a picture, and signed in the wallet
  const memes = "0x" + "94f".padStart(40, "0");
  const texts = (...list) => {
    const parts = list.map((s) => word(s.length) + (s ? Buffer.from(s).toString("hex").padEnd(64, "0") : ""));
    const heads = parts.map((_, i) => word(160 + parts.slice(0, i).join("").length / 2));
    return "0x539448e6" + heads.join("") + word(0) + parts.join("");
  };
  await mined(await rpc("eth_sendTransaction", { from: rich, to: memes, value: "0x" + (10n ** 20n).toString(16), data: texts("Rival", "RIV", "", "") }));
  const m = watch(await browser.newPage());
  await m.setViewport({ width: 1100, height: 900 });
  await m.goto(new URL("/meme/new", node).href);
  const says = (what) => until(() => m.$eval("button.main", (e, t) => e.textContent === t && !e.disabled, what), `the button "${what}"`);
  await says("Connect wallet");
  let [w] = await popup(() => m.click("button.main"));
  await press(w, "connect", me).catch(() => {});
  await m.bringToFront();
  await until(() => m.$eval("button.main", (e) => e.textContent === "Enter a name"), "the account on the page");
  const photo = path.join(import.meta.dirname, "vectors/photo.jpg");
  await (await m.$("input[type=file]")).uploadFile(photo);
  await until(() => m.$eval(".upload img", (e) => e.complete && e.naturalWidth > 0), "the picture on the page");
  const kept = await m.$eval('[name="image"]', (e) => e.value);
  const file2 = Buffer.from(await (await fetch(new URL(`/ipfs/${kept.replace("ipfs://", "")}`, node))).arrayBuffer());
  check(file2.length > 100 && !file2.includes("GPS-SECRET"), "a photo is made anew, so that it doesn't tell where it was taken");
  await m.type('[name="name"]', "Tortoise Bank");
  await m.type('[name="symbol"]', "SLOW");
  await m.type("#pay", "2");
  await says("Create the meme");
  await keep(m, "page-meme-new");
  [w] = await popup(() => m.click("button.main"));
  await shows(w, "Tortoise Bank (SLOW)");
  await shows(w, "Picture");
  await keep(w, "meme-ask");
  await press(w, "sign").catch(() => {});
  await m.bringToFront();
  await until(() => m.evaluate(() => /Tortoise Bank is in the battle/.test(document.querySelector(".news")?.innerText ?? "")), "the meme in the battle", 40);
  await keep(m, "page-meme-made");
  const mine = async () => (await rpc("yin_memes", "mine", me)).memes;
  const first = (await mine())[0];
  check(first.image === `ipfs://${kept.replace("ipfs://", "")}`, "its picture is in the registry");
  // Another picture, until the launch. Nobody has done that here yet, so the contract for it comes first.
  await m.goto(new URL(`/meme/picture?token=${first.token}`, node).href);
  await until(() => m.$eval("button.main", (e) => e.textContent === "Choose a picture"), "the page for another picture");
  await (await m.$("input[type=file]")).uploadFile(path.join(import.meta.dirname, "../wallet/extension/icons/128.png"));
  await says("Set the picture");
  await keep(m, "page-picture");
  [w] = await popup(() => m.click("button.main"));
  await shows(w, "the contract for new pictures of memes");
  await keep(w, "picture-contract");
  const contract = w;
  [w] = await popup(() => press(contract, "sign").catch(() => {}));
  await shows(w, "Tortoise Bank");
  await shows(w, "You can change the picture until the meme launches");
  await keep(w, "picture-ask");
  await press(w, "sign").catch(() => {});
  await until(async () => (await mine())[0].image !== first.image, "the other picture", 40);
  check((await rpc("yin_image", first.token)).isFinal === false, "its creator replaces the picture with the wallet, before the launch");
  await m.close();
  // Seen and backed in the wallet itself
  await p.bringToFront();
  await press(p, "go", "memes");
  await shows(p, "Tortoise Bank");
  await until(() => p.$eval("img[data-cid]", (e) => e.complete && e.naturalWidth > 0), "the picture in the wallet");
  await keep(p, "memes");
  const slow = Number((await mine())[0].id).toString();
  await press(p, "meme", slow);
  await fill(p, "commit", { amount: "1" });
  await shows(p, "may lose their value");
  await p.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
  await keep(p, "meme-commit");
  await press(p, "sign");
  await until(async () => BigInt((await mine())[0].committed) === 3n * 10n ** 18n, "the commitment");
  check(true, "the wallet commits YIN to a meme");
  // The rival has more, so this one's YIN can come back once the round is over.
  await until(async () => (await rpc("yin_memes")).isOpen, "the end of the round", 200);
  await press(p, "go", "memes");
  await press(p, "meme", slow);
  await press(p, "back");
  await shows(p, "+3 YIN");
  await p.waitForSelector('button[data-do="sign"]', { timeout: 10000 });
  await keep(p, "meme-back");
  await press(p, "sign");
  await until(async () => (await mine()).length === 0, "the YIN back");
  check((await rpc("yin_memes", "launched")).memes.some((x) => x.symbol === "RIV"), "the other one launched, and the YIN of this one came back");
  await press(p, "go", "home");
  await shows(p, "Took YIN back from a meme");
  await until(async () => !(await text(p)).includes("Waiting"), "the activity");
});
