// The search at the top: write the name of a song, and play it at once. Songs of the queue come first, then those
// of YouTube Music, which the program asks.
const tune = $("tune"),
  tunes = $("tunes");
let tuneTurn = 0,
  tuneLater = 0,
  tuneAsks = false,
  tuneFirst = false,
  tuneAt = -1;
$("tuneGlass").innerHTML = icon("searchIcon");
$("tuneClear").innerHTML = icon("remove");
const lengthOf = (s) => (s > 0 ? Math.floor(s / 60) + ":" + String(Math.floor(s % 60)).padStart(2, "0") : "");
const plain = (s) => s.toLowerCase().normalize("NFKD").replace(/[\u0300-\u036f\u064b-\u065f]/g, "");
function tuneRow(title, about, cover, play) {
  const row = document.createElement("button");
  row.type = "button";
  row.className = "tune-row";
  row.setAttribute("role", "option");
  row.innerHTML = '<span class="art">' + icon("music") + '<img alt="" hidden></span><span class="title"><b dir="auto"></b><small dir="auto"></small></span><i>' + icon("play") + "</i>";
  row.querySelector("b").textContent = title;
  row.querySelector("small").textContent = about;
  const img = row.querySelector("img");
  img.onload = () => {
    if (img.hidden) animateIn(img, { opacity: 0 });
    img.hidden = false;
  };
  if (cover) img.src = cover;
  row.onclick = () => {
    closeTunes(true);
    play();
  };
  return row;
}
function playFound(k) {
  const here = tracks.find((t) => t.web === k.id);
  if (here) return playTrack(here.id);
  notice("Getting " + k.title + "…");
  send("tune:" + k.id + ":" + (k.artist ? k.artist + " - " + k.title : k.title));
}
function showTunes() {
  const r = $("tuneBox").getBoundingClientRect(),
    wide = Math.min(Math.max(r.width, 340), innerWidth - 24);
  tunes.style.width = wide + "px";
  tunes.style.left = Math.max(12, Math.min(innerWidth - 12 - wide, r.left + r.width / 2 - wide / 2)) + "px";
  tunes.style.top = r.bottom + 8 + "px";
  if (tunes.matches(":popover-open")) return;
  tunes.showPopover();
  animateIn(tunes, { opacity: 0, translate: "0 -8px", scale: 0.98 });
}
function closeTunes(done) {
  clearTimeout(tuneLater);
  if (tunes.matches(":popover-open")) tunes.hidePopover();
  if (!done) return;
  tuneTurn++;
  tuneFirst = tuneAsks = false;
  tune.value = "";
  tuneFace();
  tune.blur();
}
const tuneFace = () => {
  $("tuneBox").classList.toggle("full", !!tune.value);
  $("tuneBox").classList.toggle("asks", tuneAsks);
};
// Every group has a head; what is not there yet is a shimmer of rows.
function group(name, rows) {
  if (!rows.length) return [];
  const h = document.createElement("h3");
  h.textContent = name;
  const box = document.createElement("div");
  box.append(...rows);
  return [h, box];
}
function here(words) {
  const all = plain(words).split(/\s+/).filter(Boolean);
  return tracks.filter((t) => all.every((w) => plain(t.name).includes(w))).slice(0, 3);
}
let foundRows = [];
function drawTunes(found) {
  const own = here(tune.value),
    known = new Set(own.map((t) => t.web).filter(Boolean));
  const mine = own.map((t) => tuneRow(parts(t)[0], t.artist || "In your queue", coverOf(t), () => playTrack(t.id)));
  foundRows = (found || []).map((k) => (known.has(k.id) ? null : tuneRow(k.title, [k.artist || "YouTube", lengthOf(k.long)].filter(Boolean).join(" · "), "", () => playFound(k))));
  const rows = found
    ? foundRows.filter(Boolean)
    : [1, 2, 3, 4].map(() => {
        const ghost = document.createElement("div");
        ghost.className = "tune-row ghost";
        ghost.innerHTML = '<span class="art"></span><span class="title"><b></b><small></small></span>';
        return ghost;
      });
  const note = document.createElement("p");
  note.textContent = "Nothing was found for “" + tune.value.trim() + "”";
  tunes.replaceChildren(...group("In your queue", mine), ...group("Songs", rows), ...(found && !rows.length && !mine.length ? [note] : []));
  tunes.scrollTop = 0;
  tuneAt = -1;
  showTunes();
  if (found) foundRows.filter(Boolean).forEach((r, i) => animateIn(r, { opacity: 0, translate: "0 8px" }, i * 30));
}
function askTunes() {
  const words = tune.value.trim();
  clearTimeout(tuneLater);
  tuneTurn++;
  tuneFirst = false;
  tuneAsks = words.length > 1;
  tuneFace();
  if (!tuneAsks) return closeTunes();
  if (/^https:\/\//.test(words)) {
    tuneAsks = false;
    if (followLink(words)) closeTunes(true);
    return tuneFace();
  }
  if (!tunes.matches(":popover-open") || !foundRows.length) drawTunes(null);
  tuneLater = setTimeout(() => send("find-tune:" + tuneTurn + ":" + words), 280);
}
function tunesCame(turn, found) {
  if (turn !== tuneTurn || !tuneAsks) return;
  tuneAsks = false;
  tuneFace();
  drawTunes(found);
  if (tuneFirst) tunes.querySelector("button")?.click();
}
function tuneArt(turn, i, data) {
  const img = turn === tuneTurn && foundRows[i]?.querySelector("img");
  if (img) img.src = "data:image/jpeg;base64," + data;
}
function chooseTune(by) {
  const all = [...tunes.querySelectorAll("button")];
  if (!all.length) return;
  tuneAt = (tuneAt + by + all.length + (tuneAt < 0 && by < 0 ? 1 : 0)) % all.length;
  all.forEach((r, i) => r.setAttribute("aria-selected", String(i === tuneAt)));
  all[tuneAt].scrollIntoView({ block: "nearest" });
}
tune.oninput = askTunes;
// What was found last is still there when somebody comes back.
tune.onfocus = () => tune.value.trim().length > 1 && tunes.childElementCount && showTunes();
tune.onkeydown = (e) => {
  // The keys of the player are not for here.
  if (!e.ctrlKey) e.stopPropagation();
  if (e.key === "ArrowDown" || e.key === "ArrowUp") chooseTune(e.key === "ArrowDown" ? 1 : -1);
  else if (e.key === "Escape") closeTunes(true);
  else if (e.key === "Enter") {
    const all = tunes.querySelectorAll("button");
    if (tuneAt >= 0) all[tuneAt].click();
    else if (tuneAsks) tuneFirst = true;
    else all[0]?.click();
  } else return;
  e.preventDefault();
};
$("tuneClear").onclick = () => {
  closeTunes(true);
  tune.focus();
};
$("tuneBox").onmousedown = (e) => {
  if (e.target === tune || e.target.closest("button")) return;
  e.preventDefault();
  tune.focus();
};
document.addEventListener("mousedown", (e) => {
  if (!e.target.closest("#tuneBox, #tunes")) closeTunes();
});
tunes.onmousedown = (e) => e.preventDefault();
// The list gets wider together with the bar.
new ResizeObserver(() => tunes.matches(":popover-open") && showTunes()).observe($("tuneBox"));
addEventListener("resize", () => tunes.matches(":popover-open") && showTunes());
