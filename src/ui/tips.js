// The explanations behind the small buttons, on the node's pages and in the
// wallet. They work without this, which closes them and keeps them in sight.
const close = (but) => {
  for (const info of document.querySelectorAll("details.info[open]")) if (info !== but) info.open = false;
};
document.addEventListener("click", ({ target }) => close(target.closest?.("details.info")));
document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || !document.querySelector("details.info[open]")) return;
  close();
  event.preventDefault();
});

function place({ target }) {
  const tip = target.closest?.("details.info")?.querySelector(".tip");
  if (!tip || tip.contains(target)) return;
  tip.style.marginLeft = "";
  const over = tip.getBoundingClientRect().right + 12 - document.documentElement.clientWidth;
  if (over > 0) tip.style.marginLeft = `${-over}px`;
}
for (const what of ["pointerover", "toggle"]) document.addEventListener(what, place, true);
