// Makes a chosen picture small enough, hands it to the node, and puts its path
// into the form. Without this script, the form brings the file along.
import { change, work } from "./live.js";

const LARGEST = 256 * 1024;
let latest = 0;

const drawn = (bitmap, side, type) => {
  const scale = Math.min(1, side / Math.max(bitmap.width, bitmap.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bitmap.width * scale));
  canvas.height = Math.max(1, Math.round(bitmap.height * scale));
  canvas.getContext("2d").drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  return new Promise((done) => canvas.toBlob(done, type, 0.88));
};

// A photo is always drawn anew, because its file can say where it was taken.
async function fit(file) {
  if (/^image\/(png|gif|webp)$/.test(file.type) && file.size <= LARGEST) return file;
  const bitmap = await createImageBitmap(file);
  for (const side of [640, 512, 384, 256, 128]) {
    const small = await drawn(bitmap, side, "image/webp");
    if (small.size <= LARGEST) return small;
  }
  throw new Error("The picture is too large");
}

const hex = (bytes) => "0x" + [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");

async function upload(field, file) {
  const turn = ++latest;
  const { form } = field;
  const says = (text) => (form.querySelector("[data-upload-says]").textContent = text);
  says("Loading the picture");
  work(1);
  try {
    const small = await fit(file);
    const data = hex(new Uint8Array(await small.arrayBuffer()));
    const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "yin_addImage", params: [data] });
    const answer = await fetch("/", { method: "POST", headers: { "content-type": "application/json" }, body });
    const { result, error } = await answer.json();
    if (error) throw new Error(error.message);
    if (turn !== latest) return;
    form.elements.image.value = result.cid;
    change(form);
  } catch (error) {
    if (turn === latest) says(`This file doesn't work: ${error.message}`);
  } finally {
    work(-1);
  }
}

document.addEventListener("change", ({ target }) => {
  if (!target.matches(".upload input[type=file]") || !target.files.length) return;
  const file = target.files[0];
  // The form has its path from now on.
  target.value = "";
  upload(target, file);
});
