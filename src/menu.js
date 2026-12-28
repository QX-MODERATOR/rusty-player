// The menu of a song: a right click on it in the queue, or on what is playing.
const menu = $("menu");
let menuFrom = null;
function menuButton(look, label, act, bad = false) {
  const b = document.createElement("button");
  b.setAttribute("role", "menuitem");
  b.innerHTML = icon(look) + "<span></span>";
  b.lastChild.textContent = label;
  b.classList.toggle("bad", bad);
  b.onclick = () => {
    // An action that wants to stay open says so.
    if (act(b) !== true) menu.hidePopover();
  };
  return b;
}
function openMenu(x, y, parts) {
  menuFrom = document.activeElement;
  menu.replaceChildren(...parts);
  menu.style.left = menu.style.top = "0";
  if (!menu.matches(":popover-open")) menu.showPopover();
  // Within the window, and growing from the pointer.
  const w = menu.offsetWidth,
    h = menu.offsetHeight,
    left = Math.max(8, x + w + 8 > innerWidth ? Math.min(x - w, innerWidth - w - 8) : x),
    top = Math.max(8, Math.min(y, innerHeight - h - 8));
  menu.style.left = left + "px";
  menu.style.top = top + "px";
  menu.style.transformOrigin = Math.max(0, Math.min(w, x - left)) + "px " + Math.max(0, y - top) + "px";
  menu.scrollTop = 0;
  menu.focus();
}
const line = () => document.createElement("hr");
const ask = (what, item) => send("song:" + what + ":" + item.id);
function songMenu(item, x, y) {
  const [title, artist] = parts(item),
    named = !!item.artist,
    at = tracks.indexOf(item),
    on = item.id === current?.id;
  const head = document.createElement("div");
  head.className = "tune";
  head.innerHTML = '<img alt=""><div><b dir="auto"></b><small dir="auto"></small></div>';
  head.firstChild.src = coverOf(item);
  head.querySelector("b").textContent = title;
  head.querySelector("small").textContent = named ? artist : called(item);
  const quick = document.createElement("div");
  quick.className = "quick";
  for (const [look, label, act, off] of [
    [on && !media.paused ? "pause" : "play", on && !media.paused ? "Pause" : "Play", () => (on ? $("play").click() : select(item, true))],
    ["playNext", "Play next", () => playNext(item), on],
    ["toTop", "Move to the top", () => ask("first", item), at === 0],
    ["toEnd", "Move to the end", () => ask("last", item), at === tracks.length - 1],
    ["remove", "Remove from the queue", () => removeSong(item)],
  ]) {
    const b = menuButton(look, label, act);
    b.title = label;
    b.setAttribute("aria-label", label);
    b.lastChild.remove();
    b.disabled = !!off;
    quick.append(b);
  }
  let sure = false;
  openMenu(x, y, [
    head,
    quick,
    ...(item.web ? [menuButton("web", "Open on " + called(item), () => ask("web", item))] : [
      menuButton("folder", "Show in folder", () => ask("reveal", item)),
      menuButton("openWith", "Open with…", () => ask("open", item)),
    ]),
    line(),
    ...(item.web ? [] : [menuButton("copy", "Copy the file", () => ask("copyfile", item))]),
    menuButton("path", item.web ? "Copy the link" : "Copy the path", () => ask("copypath", item)),
    menuButton("music", "Copy the name", () => ask("copyname", item)),
    line(),
    ...(named ? [menuButton("person", "More from " + artist, () => moreFrom(artist))] : []),
    ...(canListen && !item.web ? [menuButton("ear", "Listen and identify", () => {
      notice("Listening…");
      send("listen:" + item.id);
    })] : []),
    ...(item.web ? [] : [menuButton("web", "Find on YouTube", () => ask("web", item))]),
    menuButton("image", "Save the cover…", () => ask("cover", item)),
    ...(item.found ? [menuButton("remove", "Wrong cover", () => ask("wrong", item))] : []),
    ...(item.web ? [] : [menuButton("info", "Details", () => ask("details", item))]),
    line(),
    menuButton("rename", item.web ? "Rename…" : "Rename the file…", () => renameSong(item)),
    ...(item.web ? [] : [menuButton("trash", "Move to the recycle bin", (b) => {
      if (sure) return ask("recycle", item);
      sure = true;
      b.querySelector("span:not(.ripple)").textContent = "Click again to be sure";
      return true;
    }, true)]),
  ]);
}
function removeSong(item) {
  const i = tracks.findIndex((t) => t.id === item.id);
  if (i >= 0) send("remove:" + i);
}
function moreFrom(artist) {
  queue(true);
  $("search").value = artist;
  render();
}
// Only with a key for AcoustID.
let canListen = false;
function heard(id, title, artist) {
  const item = tracks.find((t) => t.id === id);
  if (!item) return;
  if (item.title === title && item.artist === artist) return notice("It is " + artist + " - " + title);
  document.querySelectorAll(":popover-open").forEach((p) => p.hidePopover());
  renameSong(item, { title, artist });
}
// The song whose file gets another name; its cover is looked for again.
let renamed = null;
function renameSong(item, known) {
  const { title, artist } = known || item;
  $("heardNote").hidden = !known;
  $("newTitle").value = title;
  $("newArtist").value = artist;
  $("renamer").onsubmit = (e) => {
    e.preventDefault();
    const name = [$("newArtist").value.trim(), $("newTitle").value.trim()];
    if (!name[1]) return;
    renamed = item.id;
    send("rename:" + item.id + ":" + name.filter(Boolean).join(" - "));
    $("renamer").hidePopover();
  };
  $("renamer").showPopover();
  $("newTitle").select();
}
function showDetails(id, rows) {
  const item = tracks.find((t) => t.id === id);
  if (!item) return;
  $("detailCover").src = coverOf(item);
  $("detailName").textContent = (item.artist ? item.artist + " - " : "") + item.title;
  $("facts").replaceChildren(
    ...rows.flatMap(([name, value]) => {
      const a = document.createElement("dt"),
        b = document.createElement("dd");
      a.textContent = name;
      b.textContent = value;
      b.dir = "auto";
      return [a, b];
    }),
  );
  $("detailFolder").onclick = () => ask("reveal", item);
  $("detailPath").onclick = () => ask("copypath", item);
  $("details").showPopover();
}
document.addEventListener("contextmenu", (e) => {
  // Text fields keep the menu of Windows, with paste.
  if (e.target.closest("input:not([type=range]):not([type=checkbox])")) return;
  e.preventDefault();
  if (e.target.closest("[popover]")) return;
  const row = e.target.closest(".row"),
    item = row ? tracks.find((t) => t.id === +row.dataset.track) : e.target.closest(".metadata, #now, #media") && current;
  if (item) return songMenu(item, e.clientX, e.clientY);
  if (!e.target.closest("aside")) return;
  openMenu(e.clientX, e.clientY, [
    menuButton("openTop", "Add files…", () => send("open")),
    menuButton("folder", "Add a folder…", () => send("folder")),
    ...(tracks.length ? [line(), menuButton("remove", "Clear the queue…", () => $("clear").click(), true)] : []),
  ]);
});
menu.addEventListener("keydown", (e) => {
  const all = [...menu.querySelectorAll("button:enabled")],
    i = all.indexOf(document.activeElement);
  const to = { ArrowDown: i + 1, ArrowRight: i + 1, ArrowUp: i < 0 ? -1 : i - 1, ArrowLeft: i < 0 ? -1 : i - 1, Home: 0, End: -1 }[e.key];
  if (to === undefined) return;
  e.preventDefault();
  all.at(to % all.length)?.focus();
});
menu.addEventListener("toggle", (e) => {
  // Back to the song, unless something else was opened.
  if (e.newState === "closed" && document.activeElement === body) menuFrom?.focus?.({ preventScroll: true });
});
// Shift+F10 or the menu key, for the song that has the focus or the one that is on.
document.addEventListener("keydown", (e) => {
  if (e.key !== "ContextMenu" && !(e.shiftKey && e.key === "F10")) return;
  if (document.querySelector(":popover-open") || e.target.matches("input[type=search]")) return;
  const row = e.target.closest?.(".row"),
    item = row ? tracks.find((t) => t.id === +row.dataset.track) : current;
  if (!item) return;
  e.preventDefault();
  const r = (row || $("record")).getBoundingClientRect();
  songMenu(item, r.x + 40, r.y + r.height / 2);
});
