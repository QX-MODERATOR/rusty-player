// The words of the song that is on, line by line, in the place of its waveform or its cover.
let sung = null,
  leafed = 0;
// A line comes a moment early, as one reads before one sings.
const early = 0.3;
function readLines(text) {
  const lines = [];
  for (const row of text.split(/\r?\n/)) {
    const words = row.replace(/\[[^\]]*\]/g, "").trim();
    for (const [, min, sec] of row.matchAll(/\[(\d+):(\d+(?:\.\d+)?)\]/g)) lines.push({ at: min * 60 + +sec, words });
  }
  return lines.sort((a, b) => a.at - b.at);
}
function clearLyrics() {
  sung = null;
  $("sing").replaceChildren();
  showSheet();
}
function lyricsCame(id, text) {
  if (id !== current?.id || !text || prefs.lyrics === "false") return;
  const lines = readLines(text);
  if (!lines.some((l) => l.words)) return;
  sung = { lines, on: -1 };
  $("sing").replaceChildren(
    ...lines.map((l) => {
      const b = document.createElement("button");
      b.dir = "auto";
      b.textContent = l.words || "♪";
      b.onclick = () => {
        leafed = 0;
        media.currentTime = l.at;
        singAlong();
      };
      return b;
    }),
  );
  showSheet();
}
function showSheet() {
  const open = !!sung && prefs.sheet === "true";
  $("singOpen").hidden = !sung;
  pressed("singOpen", open);
  $("sing").hidden = !open;
  body.toggleAttribute("data-sing", open);
  if (!open) return;
  leafed = 0;
  sung.on = -1;
  singAlong(true);
}
function singAlong(atOnce = false) {
  if (!sung || $("sing").hidden) return;
  const on = sung.lines.findLastIndex((l) => l.at <= media.currentTime + early);
  if (on === sung.on) return;
  const box = $("sing");
  box.children[sung.on]?.removeAttribute("aria-current");
  sung.on = on;
  const line = box.children[on];
  line?.setAttribute("aria-current", "true");
  // Not while somebody reads ahead.
  if (performance.now() - leafed < 4000) return;
  const top = line ? line.offsetTop - (box.clientHeight - line.offsetHeight) / 2 : 0;
  box.scrollTo({ top, behavior: atOnce === true || calm ? "instant" : "smooth" });
}
$("singOpen").onclick = () => {
  prefs.sheet = $("sing").hidden;
  showSheet();
  if (!$("sing").hidden) animateIn($("sing"), { opacity: 0, translate: "0 10px" });
};
for (const event of ["wheel", "pointerdown"]) $("sing").addEventListener(event, () => (leafed = performance.now()), { passive: true });
for (const event of ["timeupdate", "seeked"]) media.addEventListener(event, () => singAlong());

// Three songs of the queue that could come next, and why.
const because = {
  after: () => "Often next",
  artist: () => "Same artist",
  forgotten: (weeks) => weeks + " weeks ago",
  new: () => "Never played",
  queue: () => "In your queue",
};
function suggested(id, songs) {
  if (id !== null && (id !== current?.id || !mayCount())) return;
  const all = songs.map(([n, why]) => [tracks.find((t) => t.id === n), why]).filter(([t]) => t);
  $("ideas").hidden = !all.length;
  $("ideas").lastElementChild.replaceChildren(
    ...all.map(([item, why]) => {
      const b = document.createElement("button"),
        // Either a word or { forgotten: weeks }.
        [kind, weeks] = typeof why === "string" ? [why] : Object.entries(why)[0],
        [title, artist] = parts(item);
      b.innerHTML = '<span class="thumb"></span><b dir="auto"></b><small></small>';
      b.title = (artist === "Local file" ? "" : artist + " - ") + title;
      b.children[1].textContent = title;
      b.children[2].textContent = because[kind](weeks);
      b.onclick = () => select(item, true);
      setPicture(b.firstChild, coverOf(item));
      return b;
    }),
  );
  if (all.length) animateIn($("ideas"), { opacity: 0, translate: "0 8px" });
}
