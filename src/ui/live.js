// Keeps the numbers of the node's pages fresh. The pages work without it.
"use strict";
const parts = () => [...document.querySelectorAll("[data-live]")];
let busy = false;
let again = false;

// A part in use, such as an open field, stays as it is.
const inUse = (part) => {
  if ("quick" in part.dataset) return false;
  return part.contains(document.activeElement) || part.querySelector("details[open]") || part.matches(":hover");
};

async function refresh() {
  if (document.hidden || parts().every((p) => p.dataset.live === "none")) return;
  if (busy) return;
  busy = true;
  try {
    const here = location.href.replace(/([?&])(done|problem)=[^&#]*/g, "$1");
    // Programs that don't ask for a page get something else at "/".
    const answer = await fetch(here, { headers: { accept: "text/html" } });
    if (!answer.ok) return;
    const fresh = new DOMParser().parseFromString(await answer.text(), "text/html");
    for (const part of parts()) {
      const next = fresh.querySelector(`[data-live="${CSS.escape(part.dataset.live)}"]`);
      // What waited for a block has one now.
      if (!next && part.dataset.live === "wait") return location.reload();
      if (next && !inUse(part) && part.innerHTML !== next.innerHTML) part.replaceWith(document.adoptNode(next));
      else if (next && inUse(part)) renew(part, next);
    }
    tick();
  } catch {
    // The node is away. The next try may find it.
  } finally {
    busy = false;
    if (again) {
      again = false;
      refresh();
    }
  }
}

// A form with a preview keeps its fields in the page's address, so that the node
// can show what they come to.
let typing;
document.addEventListener("input", (event) => {
  const form = event.target.closest("form[data-preview]");
  if (!form) return;
  clearTimeout(typing);
  typing = setTimeout(() => {
    history.replaceState(null, "", `${location.pathname}?${new URLSearchParams(new FormData(form))}`);
    if (busy) again = true;
    else refresh();
  }, 250);
});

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

if (parts().length) setInterval(refresh, 3000);
tick();
setInterval(tick, 200);
// A message is for once: a reload should not show it again.
if (/[?&](done|problem)=/.test(location.search)) {
  const rest = new URLSearchParams(location.search);
  rest.delete("done");
  rest.delete("problem");
  history.replaceState(null, "", location.pathname + (rest.size ? `?${rest}` : ""));
}
