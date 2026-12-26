// For the node's pages and for the wallet.

// Makes an element like another one, and keeps what somebody does with it: the
// field that they type in, and what they opened.
export function morph(old, next) {
  if (old.nodeName !== next.nodeName || old.id !== next.id) return old.replaceWith(document.adoptNode(next));
  if (old.nodeType === Node.TEXT_NODE) {
    if (old.data !== next.data) old.data = next.data;
    return;
  }
  const keep = ["open", "style"];
  for (const name of old.getAttributeNames()) if (!keep.includes(name) && !next.hasAttribute(name)) old.removeAttribute(name);
  for (const { name, value } of next.attributes) if (old.getAttribute(name) !== value) old.setAttribute(name, value);
  if (old.matches("[data-preview] :is(input:not([data-find]), select)") && old !== document.activeElement) {
    old.value = next.value;
    old.checked = next.checked;
  }
  const [had, has] = [[...old.childNodes], [...next.childNodes]];
  has.forEach((node, i) => (had[i] ? morph(had[i], node) : old.append(document.adoptNode(node))));
  had.slice(has.length).forEach((node) => node.remove());
}
