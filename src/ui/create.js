// Makes the pictures of a new collection ready: as JPEG files that are small
// enough, and with what each of them shows. The node keeps them and makes their
// folder, and the form then has its path.
import { change, work } from "./live.js";

const LARGEST = 256 * 1024;
const MOST = 10000;
// How many can be described by hand, and how many are shown
const BY_HAND = 100;
const SHOWN = 24;

// Each picture: how to get it, and pairs of an element and its value
let drafts = [];
let layers = [];
let busy = false;

const form = () => document.querySelector("form[data-create]");
const part = (name) => form().querySelector(`[data-${name}]`);
const says = (text) => (part("says").textContent = text);
const natural = new Intl.Collator("en", { numeric: true }).compare;
const stem = (path) => path.split("/").pop().replace(/\.[^.]*$/, "");

async function jpeg(canvas) {
  for (const [side, quality] of [[1024, 0.9], [1024, 0.8], [800, 0.8], [640, 0.8], [480, 0.8], [320, 0.7]]) {
    const scale = Math.min(1, side / Math.max(canvas.width, canvas.height));
    const small = new OffscreenCanvas(Math.max(1, Math.round(canvas.width * scale)), Math.max(1, Math.round(canvas.height * scale)));
    const pen = small.getContext("2d");
    pen.fillStyle = "#fff";
    pen.fillRect(0, 0, small.width, small.height);
    pen.imageSmoothingQuality = "high";
    pen.drawImage(canvas, 0, 0, small.width, small.height);
    const file = await small.convertToBlob({ type: "image/jpeg", quality });
    if (file.size <= LARGEST) return file;
  }
  throw new Error("a picture is too large");
}

// Drawn anew, a photo no longer says where it was taken.
const redrawn = async (file) => {
  const bitmap = await createImageBitmap(file).catch(() => {
    throw new Error(`${file.name} is no picture`);
  });
  const done = await jpeg(bitmap);
  bitmap.close();
  return done;
};

// What the pictures show

const pairs = (text) =>
  text.split(",").map((p) => p.split(/:(.*)/s).map((t) => t?.trim())).filter(([element, value]) => element && value).map(([e, v]) => [e, v]);

// A line of a table, whose cells can be in quotes
function cells(line, by) {
  const out = [];
  for (const [, quoted, plain] of line.matchAll(new RegExp(`(?:^|${by})(?:"((?:[^"]|"")*)"|([^${by}]*))`, "g"))) {
    out.push((quoted?.replaceAll('""', '"') ?? plain).trim());
  }
  return out;
}

// Reads tables and the files that programs for NFTs make. By the name of a
// picture without its ending, or by its number, it has its elements.
async function described(files) {
  const known = new Map();
  const listed = (item, name) => {
    const list = (item.attributes ?? item.traits ?? []).map((a) => [String(a.trait_type ?? a.name ?? ""), String(a.value ?? "")]);
    const names = [name, item.image && stem(item.image), item.edition ?? item.id ?? item.tokenId];
    for (const n of names) if (n !== undefined && n !== "") known.set(String(n).toLowerCase(), list);
  };
  for (const file of files) {
    const text = await file.text();
    if (/\.json$/i.test(file.name)) {
      const data = JSON.parse(text);
      const many = Array.isArray(data) ? data : (data.collection ?? data.items);
      if (Array.isArray(many)) for (const item of many) listed(item);
      else listed(data, stem(file.name));
    } else {
      const lines = text.split(/\r?\n/).filter((line) => line.trim());
      const by = lines[0].includes(";") ? ";" : ",";
      const [, ...elements] = cells(lines[0], by);
      for (const line of lines.slice(1)) {
        const [name, ...values] = cells(line, by);
        known.set(stem(name).toLowerCase(), elements.map((e, i) => [e, values[i] ?? ""]).filter(([, value]) => value));
      }
    }
  }
  return known;
}

async function choose(files) {
  const all = [...files].sort((a, b) => natural(a.name, b.name));
  const pictures = all.filter((f) => f.type.startsWith("image/"));
  const known = await described(all.filter((f) => /\.(json|csv)$/i.test(f.name)));
  if (pictures.length > MOST) throw new Error("a collection has at most 10,000 pictures");
  if (pictures.length) drafts = pictures.map((file) => ({ draw: () => redrawn(file), look: file, name: stem(file.name).toLowerCase(), about: [] }));
  if (!drafts.length) throw new Error("add the pictures too");
  let missing = 0;
  drafts.forEach((d, i) => {
    const about = known.get(d.name) ?? known.get(String(i + 1));
    if (about) d.about = about;
    else missing += 1;
  });
  show();
  if (known.size && missing) says(`${missing} of the pictures aren't in the file with the elements`);
}

// Layers

function read(files) {
  const found = new Map();
  for (const file of files) {
    const path = file.webkitRelativePath.split("/");
    if (path.length < 3 || !/\.(png|webp|gif|jpe?g)$/i.test(file.name)) continue;
    const folder = path[path.length - 2];
    const [value, weight] = stem(file.name).split("#");
    const values = found.get(folder) ?? found.set(folder, []).get(folder);
    values.push({ file, value: value.trim(), weight: Math.max(0, Number(weight ?? 10)) || 0 });
  }
  layers = [...found].sort(([a], [b]) => natural(a, b)).map(([folder, values]) => ({
    element: folder.replace(/^\d+[\s_.-]*/, "") || folder,
    values: values.sort((a, b) => natural(a.value, b.value)),
  }));
  if (!layers.length) throw new Error("the folder needs one folder with pictures for each element");
  says(layers.map((l) => `${l.element}: ${l.values.length}`).join(", "));
}

const random = () => crypto.getRandomValues(new Uint32Array(1))[0] / 2 ** 32;

function pick({ values }) {
  let left = random() * values.reduce((sum, v) => sum + v.weight, 0);
  return values.find((v) => (left -= v.weight) < 0) ?? values.at(-1);
}

const bitmaps = new Map();
const bitmap = (file) => bitmaps.get(file) ?? bitmaps.set(file, createImageBitmap(file)).get(file);

async function painted(chosen) {
  const images = await Promise.all(chosen.map((v) => bitmap(v.file)));
  const scale = Math.min(1, 1024 / Math.max(images[0].width, images[0].height));
  const canvas = new OffscreenCanvas(Math.round(images[0].width * scale), Math.round(images[0].height * scale));
  const pen = canvas.getContext("2d");
  // Small pixels stay sharp.
  pen.imageSmoothingEnabled = scale < 1;
  for (const image of images) pen.drawImage(image, 0, 0, canvas.width, canvas.height);
  return jpeg(canvas);
}

// No two pictures are the same.
function mix(many) {
  if (!layers.length) throw new Error("choose the folder with the layers first");
  const could = layers.reduce((n, l) => n * l.values.filter((v) => v.weight > 0).length, 1);
  if (!(many >= 1 && many <= MOST)) throw new Error("a collection has 1 to 10,000 pictures");
  if (many > could) throw new Error(`these layers make only ${could} different pictures`);
  const seen = new Set();
  drafts = [];
  for (let tries = 0; drafts.length < many; tries += 1) {
    if (tries > 200 * many) throw new Error(`the rare values leave only ${drafts.length} different pictures`);
    const chosen = layers.map(pick);
    const key = chosen.map((v) => v.value).join("\n");
    if (seen.has(key)) continue;
    seen.add(key);
    const about = chosen.map((v, i) => [layers[i].element, v.value]).filter(([, value]) => value.toLowerCase() !== "none");
    drafts.push({ draw: () => painted(chosen), about, name: "" });
  }
  show();
}

// The list

async function show() {
  const list = part("drafts");
  const byHand = drafts.length <= BY_HAND && drafts[0]?.look;
  const rows = drafts.slice(0, byHand ? BY_HAND : SHOWN).map((d, i) => {
    const row = document.createElement("li");
    const picture = Object.assign(document.createElement("canvas"), { width: 144, height: 144 });
    const holder = Object.assign(document.createElement("span"), { className: "art" });
    holder.append(picture);
    row.append(holder);
    if (byHand) {
      const field = Object.assign(document.createElement("input"), {
        value: d.about.map((p) => p.join(": ")).join(", "),
        placeholder: "Fur: Gold, Hat: Crown",
        ariaLabel: `Elements of picture ${i + 1}`,
      });
      field.addEventListener("input", (event) => {
        event.stopPropagation();
        d.about = pairs(field.value);
      });
      row.append(field);
    } else {
      row.title = d.about.map((p) => p.join(": ")).join("\n");
    }
    return [row, picture, d];
  });
  list.classList.toggle("by-hand", Boolean(byHand));
  list.replaceChildren(...rows.map(([row]) => row));
  part("pack").hidden = !drafts.length;
  part("pack").textContent = drafts.length === 1 ? "Use this picture" : `Use these ${drafts.length} pictures`;
  says(drafts.length > rows.length ? `The first ${rows.length} of ${drafts.length}` : "");
  // Drawn here, because the page only loads pictures from the node.
  for (const [, picture, d] of rows) {
    const image = await createImageBitmap(d.look ?? (await d.draw())).catch(() => null);
    if (!image) continue;
    const scale = Math.max(144 / image.width, 144 / image.height);
    const [w, h] = [image.width * scale, image.height * scale];
    picture.getContext("2d").drawImage(image, (144 - w) / 2, (144 - h) / 2, w, h);
    picture.dataset.drawn = "";
    image.close();
  }
}

async function send(what, body) {
  const answer = await fetch(`${form().dataset.create}/${what}`, { method: "POST", body });
  const text = await answer.text();
  if (!answer.ok) throw new Error(text);
  return text;
}

async function pack() {
  const [bar, all] = [part("progress"), drafts];
  const files = new Array(all.length);
  let [next, done] = [0, 0];
  bar.hidden = false;
  const some = async () => {
    while (next < all.length) {
      const i = next++;
      files[i] = await send("upload", await all[i].draw());
      bar.value = ++done / all.length;
      says(`${done} of ${all.length} are on your node`);
    }
  };
  await Promise.all([some(), some(), some(), some()]);
  const folder = await send("pack", JSON.stringify({ pictures: files, about: all.map((d) => d.about) }));
  const field = form().elements.folder;
  field.value = folder;
  drafts = [];
  change(form());
}

// Does one thing at a time, and says what went wrong.
async function doing(what) {
  if (busy) return;
  busy = true;
  work(1);
  part("pack").disabled = true;
  try {
    await what();
  } catch (error) {
    says(`That doesn't work: ${error.message}`);
  } finally {
    busy = false;
    work(-1);
    const [button, bar] = [part("pack"), part("progress")];
    if (button) button.disabled = false;
    if (bar) bar.hidden = true;
  }
}

document.addEventListener("change", (event) => {
  const { target } = event;
  if (!target.closest("[data-uploader]")) return;
  if (target.name === "way") {
    for (const way of form().querySelectorAll("[data-way]")) way.hidden = way.dataset.way !== target.value;
    drafts = [];
    show();
  }
  if (target.type !== "file" || !target.files.length) return;
  const files = [...target.files];
  target.value = "";
  doing(async () => (target.matches("[data-layers]") ? read(files) : choose(files)));
});

// Nothing in here changes the form until the folder is there.
document.addEventListener("input", (event) => {
  if (event.target.closest("[data-uploader]")) event.stopImmediatePropagation();
}, true);

document.addEventListener("click", ({ target }) => {
  if (target.closest("[data-mix]")) doing(async () => mix(Number(part("many").value)));
  if (target.closest("[data-pack]")) doing(pack);
});
