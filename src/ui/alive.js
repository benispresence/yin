// Yin's logo is alive: it turns once when it is pressed, and for as long as
// something loads. The other scripts say so with the event "work", which has 1
// for what begins and -1 for what is done. base.css has the movement.
(() => {
  const root = document.documentElement;
  const TURN = 2600; // as in base.css
  const PATIENCE = 250; // What is quicker needs no sign.
  let working = 0;
  let soon = 0;

  const turn = () => (root.dataset.turning = "");
  const rest = () => {
    delete root.dataset.turning;
    root.style.removeProperty("--turned");
  };

  function work(more) {
    working = Math.max(0, working + more);
    clearTimeout(soon);
    if (working) soon = setTimeout(turn, PATIENCE);
  }
  document.addEventListener("work", ({ detail }) => work(detail));

  // It always ends a whole turn, so it never stops askew.
  document.addEventListener("animationiteration", ({ animationName, target }) => {
    if (animationName === "swell" && !working && !target.closest(".wait")) rest();
  });

  document.addEventListener("click", ({ target }) => target.closest?.(".brand, .mark") && turn());

  // Another page takes a while to come, and goes on with the turn of this one.
  addEventListener("beforeunload", () => work(1));
  addEventListener("pagehide", () => {
    if (!("turning" in root.dataset)) return;
    const now = document.getAnimations().find((a) => a.animationName === "swell")?.currentTime ?? 0;
    try {
      sessionStorage.setItem("turned", `${Date.now()} ${now % TURN}`);
    } catch {
      // Then the next page begins with the logo at rest.
    }
  });
  addEventListener("pageshow", ({ persisted }) => {
    if (!persisted) return;
    working = 0;
    clearTimeout(soon);
  });
  try {
    const [then, at] = (sessionStorage.getItem("turned") ?? "0 0").split(" ").map(Number);
    sessionStorage.removeItem("turned");
    const since = Date.now() - then;
    if (since >= 0 && since < 10000) {
      root.style.setProperty("--turned", `${-((at + since) % TURN)}ms`);
      turn();
    }
  } catch {
    // This browser keeps nothing for the page.
  }
})();
