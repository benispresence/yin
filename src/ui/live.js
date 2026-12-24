// Keeps the numbers of the node's pages fresh. The pages work without it.
"use strict";
const parts = () => [...document.querySelectorAll("[data-live]")];
let busy = false;

// A part in use, such as an open field, stays as it is.
const inUse = (part) => part.contains(document.activeElement) || part.querySelector("details[open]") || part.matches(":hover");

async function refresh() {
  if (busy || document.hidden || parts().every((p) => p.dataset.live === "none")) return;
  busy = true;
  try {
    const answer = await fetch(location.href.replace(/([?&])(done|problem)=[^&]*/g, "$1"));
    if (!answer.ok) return;
    const fresh = new DOMParser().parseFromString(await answer.text(), "text/html");
    for (const part of parts()) {
      const next = fresh.querySelector(`[data-live="${CSS.escape(part.dataset.live)}"]`);
      // What waited for a block has one now.
      if (!next && part.dataset.live === "wait") return location.reload();
      if (next && !inUse(part) && part.innerHTML !== next.innerHTML) part.replaceWith(document.adoptNode(next));
    }
  } catch {
    // The node is away. The next try may find it.
  } finally {
    busy = false;
  }
}

if (parts().length) setInterval(refresh, 3000);
// A message is for once: a reload should not show it again.
if (/[?&](done|problem)=/.test(location.search)) history.replaceState(null, "", location.pathname);
