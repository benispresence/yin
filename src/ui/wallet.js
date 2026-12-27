// Lets a visitor swap, commit and trade with the Yin wallet in their browser. The node has already
// made the calls, and the wallet shows what each of them does before it signs.
import { change, work } from "./live.js";

let wallet = null;
let chain = "";
let doing = "";

const main = () => document.querySelector("button[data-wallet]");

// What the button says, and whether it can do that.
function label() {
  const button = main();
  if (!button) return;
  const { wallet: connected, chain: here, text } = button.dataset;
  const [words, on] = doing
    ? [doing, false]
    : !wallet
      ? ["No Yin wallet in this browser", false]
      : !connected
        ? ["Connect wallet", true]
        : BigInt(chain || 0) !== BigInt(here)
          ? ["Your wallet is on another network", false]
          : [text, button.dataset.calls !== "[]"];
  if (button.textContent !== words) button.textContent = words;
  button.disabled = !on;
  document.querySelector(".no-wallet").hidden = Boolean(wallet);
}

function use(account) {
  const field = main().form.elements.from;
  if (field.value === (account ?? "")) return;
  field.value = account ?? "";
  change(main().form);
}

async function mined(hash) {
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_getTransactionReceipt", params: [hash] });
  for (;;) {
    const answer = await fetch("/", { method: "POST", headers: { "content-type": "application/json" }, body });
    const { result } = await answer.json();
    if (result) return result.status === "0x1";
    await new Promise((later) => setTimeout(later, 1500));
  }
}

async function press() {
  const { form, dataset } = main();
  if (!dataset.wallet) return use((await wallet.request({ method: "eth_requestAccounts" }))[0]);
  const [from, calls] = [form.elements.from.value, JSON.parse(dataset.calls)];
  for (const [i, call] of calls.entries()) {
    const last = i === calls.length - 1;
    doing = last ? "Confirm in your wallet" : "Allow it in your wallet";
    label();
    const hash = await wallet.request({ method: "eth_sendTransaction", params: [{ from, ...call }] });
    if (last) {
      form.elements.sent.value = hash;
      for (const name of ["pay", "receive", "name", "symbol", "about", "link", "image", "to", "ids", "folder", "q"]) {
        if (form.elements[name]) form.elements[name].value = "";
      }
    } else {
      doing = "Waiting for a block";
      label();
      if (!(await mined(hash))) throw new Error("the approval failed");
    }
  }
  doing = "";
  change(form);
}

document.addEventListener("submit", (event) => {
  if (!event.submitter?.matches("[data-wallet]")) return;
  event.preventDefault();
  work(1);
  press().catch((error) => {
    // The owner said no, or the wallet did and has told them why.
    console.log(error.message);
    doing = "";
    label();
  }).finally(() => work(-1));
});
document.addEventListener("settled", label);

addEventListener("eip6963:announceProvider", async ({ detail }) => {
  if (wallet || detail.info.rdns !== "wallet.yin") return;
  wallet = detail.provider;
  wallet.on("accountsChanged", ([account]) => use(account));
  wallet.on("chainChanged", (id) => {
    chain = id;
    label();
  });
  label();
  const known = await wallet.request({ method: "eth_accounts" });
  chain = await wallet.request({ method: "eth_chainId" });
  if (known[0]) use(known[0]);
  label();
});
dispatchEvent(new Event("eip6963:requestProvider"));
label();
