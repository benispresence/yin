// Keeps the numbers of the node's pages fresh. The pages work without it.
import { morph } from "./morph.js";

// Yin's logo turns while there is work: see alive.js.
export const work = (more) => document.dispatchEvent(new CustomEvent("work", { detail: more }));

let typing = 0;
let entered = false;
const parts = () => [...document.querySelectorAll("[data-live]")];
let busy = false;
let again = false;
// Whether somebody waits for the answer, and not only the clock.
let wanted = false;
// A button of the form waits for its answer. What is typed until then comes after it.
let pressing = false;
let waiting = null;

// A part in use, such as an open field, stays as it is. A quick one changes only
// where something is new, so it can always change.
const quick = (part) => "quick" in part.dataset;
const inUse = (part) =>
  part.contains(document.activeElement) || part.querySelector("details[open]") || part.matches(":hover");

async function refresh() {
  if (document.hidden || parts().every((p) => p.dataset.live === "none")) return;
  if (busy) return;
  busy = true;
  const loud = wanted;
  wanted = false;
  if (loud) work(1);
  try {
    const here = location.href.replace(/([?&])(done|problem)=[^&#]*/g, "$1");
    // Programs that don't ask for a page get something else at "/".
    const answer = await fetch(here, { headers: { accept: "text/html" } });
    if (!answer.ok) return;
    const fresh = new DOMParser().parseFromString(await answer.text(), "text/html");
    // Something else was asked for in the meantime, so this answer is old.
    if ((typing && !pressing) || again) return;
    for (const part of parts()) {
      const next = fresh.querySelector(`[data-live="${CSS.escape(part.dataset.live)}"]`);
      // What waited for a block has one now.
      if (!next && part.dataset.live === "wait") return location.reload();
      if (next && quick(part)) morph(part, next);
      else if (next && !inUse(part) && part.innerHTML !== next.innerHTML) part.replaceWith(document.adoptNode(next));
      else if (next && inUse(part)) renew(part, next);
    }
    settle();
    tick();
  } catch {
    // The node is away. The next try may find it.
  } finally {
    busy = false;
    if (loud) work(-1);
    if (again) {
      again = false;
      refresh();
    } else {
      const next = waiting;
      pressing = false;
      waiting = null;
      next?.();
    }
  }
}

// A form with a preview keeps its fields in the page's address, so that the node
// can show what they come to.
export function change(form, by) {
  if (pressing) {
    waiting = () => change(form, by);
    return;
  }
  pressing = Boolean(by);
  const fields = [...new FormData(form, by)].filter(([, value]) => value && typeof value === "string");
  history.replaceState(null, "", `${location.pathname}?${new URLSearchParams(fields)}`);
  clearTimeout(typing);
  typing = 0;
  wanted = true;
  if (busy) again = true;
  else refresh();
}

document.addEventListener("input", ({ target }) => {
  if (target.matches("[data-find]")) return find(target);
  const form = target.closest("form[data-preview]");
  if (!form) return;
  alone(target);
  clearTimeout(typing);
  typing = setTimeout(() => typed(target), 250);
});

// Of two fields that follow from each other, only one is filled in.
function alone(field) {
  const other = field.value && field.form.elements[field.dataset.or];
  if (other) other.value = "";
}

function typed(field) {
  clearTimeout(typing);
  typing = 0;
  if (pressing) {
    waiting = () => typed(field);
    return;
  }
  alone(field);
  change(field.form);
}

// A button that only changes the form does so without leaving the page.
document.addEventListener("submit", (event) => {
  const [form, by] = [event.target, event.submitter];
  const stays = by?.formMethod === "get" || (form.method === "get" && !by?.matches("[data-wallet]"));
  if (!form.matches("form[data-preview]") || !stays) return;
  event.preventDefault();
  for (const open of form.querySelectorAll(":popover-open")) {
    const search = open.querySelector("[data-find]");
    if (search && !by?.value.startsWith("other:")) search.value = "";
    open.hidePopover();
  }
  change(form, by?.name ? by : undefined);
});

// Searching in a list of tokens
function find(field) {
  const sheet = field.closest("[popover]");
  const wanted = field.value.trim().toLowerCase();
  const rows = [...sheet.querySelectorAll("[data-name]")];
  for (const row of rows) row.hidden = !row.dataset.name.toLowerCase().includes(wanted);
  const unknown = /^0x[0-9a-f]{40}$/.test(wanted) && rows.every((row) => row.hidden);
  sheet.querySelector(".other").hidden = !unknown;
}

document.addEventListener("keydown", (event) => {
  if (event.key !== "Enter") return;
  const form = event.target.closest("form[data-preview]");
  if (form && (typing || busy) && !event.target.matches("button, summary, [data-find]")) {
    // What was typed counts first.
    event.preventDefault();
    entered = true;
    if (event.target.matches("input")) typed(event.target);
    else change(form);
  }
  if (!event.target.matches("[data-find]")) return;
  event.preventDefault();
  event.target.closest("[popover]").querySelector("[data-name]:not([hidden]) button, .other:not([hidden])")?.click();
});

document.addEventListener("toggle", ({ target, newState }) => {
  const field = newState === "open" && target.querySelector?.("[popover] [data-find]");
  if (!field) return;
  field.value = "";
  find(field);
  // On a phone, the keyboard would cover the list.
  if (matchMedia("(hover: hover)").matches) field.focus();
}, true);

// What the script adds to a card that the node drew
function settle() {
  for (const button of document.querySelectorAll("form button.main, form button.enter")) button.disabled = "off" in button.dataset;
  for (const field of document.querySelectorAll("[data-find]")) find(field);
  const form = document.querySelector("form[data-preview]");
  if (form && /[?&]press=/.test(location.search)) {
    // The button did its work, and now the fields say it.
    const fields = [...new FormData(form)].filter(([, value]) => value && typeof value === "string");
    history.replaceState(null, "", `${location.pathname}?${new URLSearchParams(fields)}`);
  }
  document.dispatchEvent(new Event("settled"));
  if (waiting) return;
  const go = entered && form?.querySelector("button.enter:enabled");
  entered = false;
  if (go) form.requestSubmit(go);
}

// How long it is until something, in the units that matter.
function spell(ms) {
  const s = Math.ceil(ms / 1000);
  const all = [[Math.floor(s / 86400), "d"], [Math.floor(s / 3600) % 24, "h"], [Math.floor(s / 60) % 60, "min"], [s % 60, "s"]];
  const first = all.findIndex(([n]) => n > 0);
  return all.slice(first < 0 ? 3 : first).map(([n, unit]) => `${n} ${unit}`).join(" ");
}

// When each countdown came to the page. The node says how much was left then, so
// the clock of this computer doesn't matter.
const since = new WeakMap();
let asked = 0;
const clocks = (part) => [...part.querySelectorAll("[data-left]")];

function tick() {
  for (const clock of clocks(document)) {
    if (!since.has(clock)) since.set(clock, performance.now());
    let left = Number(clock.dataset.left) - (performance.now() - since.get(clock));
    // What is due should be there soon.
    if (left <= 0 && left > -10000 && performance.now() - asked > 1000) {
      asked = performance.now();
      refresh();
    }
    // If it doesn't come, somebody else's turn begins.
    const again = Number(clock.dataset.again);
    const missed = -left % again;
    if (left <= 0 && again && missed > Math.min(3000, again / 2)) left = again - missed;
    const text = left > 0 ? (clock.dataset.before ?? "") + spell(left) : clock.dataset.late;
    if (clock.textContent !== text) clock.textContent = text;
  }
}

// The countdown goes on in a part that stays as it is because it is in use.
function renew(part, next) {
  const fresh = clocks(next);
  clocks(part).forEach((clock, i) => {
    if (!fresh[i]) return;
    for (const name of clock.getAttributeNames()) if (name.startsWith("data-")) clock.removeAttribute(name);
    for (const { name, value } of fresh[i].attributes) clock.setAttribute(name, value);
    since.set(clock, performance.now());
  });
}

// A picture that isn't here may come, because the node asks others for it.
const tries = new WeakMap();
function later(picture) {
  const n = (tries.get(picture) ?? 0) + 1;
  // Nobody has it.
  if (n > 9) return picture.closest(".art")?.querySelector(".wait")?.remove();
  tries.set(picture, n);
  sign(picture);
  setTimeout(() => {
    if (picture.isConnected) picture.src = `${picture.getAttribute("src").split("?")[0]}?try=${n}`;
  }, Math.min(500 * 2 ** n, 20000));
}

// Until then the logo turns in its place, once in a frame that has room for it.
function sign(picture) {
  const frame = picture.closest(".art:not(.small)");
  if (!frame || frame.querySelector(".wait")) return;
  const wait = Object.assign(document.createElement("span"), { className: "wait" });
  wait.append(document.querySelector(".brand .mark").cloneNode(true));
  frame.append(wait);
}
document.addEventListener("load", ({ target }) => target.matches?.("img[data-art]") && target.closest(".art")?.querySelector(".wait")?.remove(), true);
document.addEventListener("error", ({ target }) => target.matches?.("img[data-art]") && later(target), true);
for (const picture of document.querySelectorAll("img[data-art]")) if (picture.complete && !picture.naturalWidth) later(picture);

if (parts().length) setInterval(refresh, 3000);
settle();
tick();
setInterval(tick, 200);
// A message is for once: a reload should not show it again.
if (/[?&](done|problem)=/.test(location.search)) {
  const rest = new URLSearchParams(location.search);
  rest.delete("done");
  rest.delete("problem");
  history.replaceState(null, "", location.pathname + (rest.size ? `?${rest}` : ""));
}
