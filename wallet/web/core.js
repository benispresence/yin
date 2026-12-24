// Loads the wallet itself, which is WebAssembly made from ../src. It takes an
// event and gives back what to do, and can do nothing else.
export async function loadCore() {
  const file = await fetch("yin_wallet.wasm");
  const { instance } = await WebAssembly.instantiate(await file.arrayBuffer(), {});
  const core = instance.exports;
  return (event) => {
    const now = Math.floor(Date.now() / 1000);
    const bytes = new TextEncoder().encode(JSON.stringify({ ...event, now }));
    const at = core.room(bytes.length);
    new Uint8Array(core.memory.buffer, at, bytes.length).set(bytes);
    const length = core.handle(at, bytes.length);
    const answer = new Uint8Array(core.memory.buffer, core.effects(), length);
    return JSON.parse(new TextDecoder().decode(answer)).map((effect) => Object.entries(effect)[0]);
  };
}

export async function askNode(url, body) {
  try {
    const headers = { "Content-Type": "application/json" };
    const signal = AbortSignal.timeout(15000);
    return await (await fetch(url, { method: "POST", headers, body, signal, credentials: "omit" })).text();
  } catch {
    return null;
  }
}
