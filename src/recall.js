// Songs from the history of Chrome: first the question, then what was found. Those in the queue play here,
// the others open in the browser.
const recall = $("recall");
let memories = [],
  shelf = "songs";
$("recallGlass").innerHTML = icon("searchIcon");
function openRecall() {
  $("panel").hidePopover();
  if (!recall.matches(":popover-open")) recall.showPopover();
  recall.scrollTop = 0;
  if (prefs.chrome === "yes") readHistory("");
  else recall.dataset.state = "ask";
}
// There is a Chrome. It is never asked about by itself, only when one of these is clicked.
function offerRecall() {
  $("recallOpen").hidden = $("recallStart").hidden = false;
}
function readHistory(who) {
  recall.dataset.state = "search";
  $("recallCount").textContent = "…";
  $("recallWhere").textContent = "Reading your history";
  $("recallFind").value = "";
  shelf = "songs";
  send("recall:read:" + who);
}
$("recallYes").onclick = () => {
  prefs.chrome = "yes";
  readHistory("");
};
$("recallNo").onclick = () => {
  recall.hidePopover();
};
$("recallForget").onclick = () => {
  delete prefs.chrome;
  recall.hidePopover();
  notice("Rusty Music does not read your history any more");
};
$("recallOpen").onclick = $("recallStart").onclick = openRecall;
$("recallWho").onchange = () => readHistory($("recallWho").value);
function recallFailed(why) {
  recall.dataset.state = "none";
  $("recallCount").textContent = "0";
  $("recallWhere").textContent = why;
}
function recalled({ people, who, songs, videos, reels }) {
  if (prefs.chrome !== "yes" || !recall.matches(":popover-open")) return send("recall:forget");
  memories = songs;
  $("recallWho").hidden = people.length < 2;
  $("recallWho").replaceChildren(...people.map(([dir, name]) => new Option(name, dir, false, dir === who)));
  recall.dataset.state = songs.length ? "found" : "none";
  const many = (n, one) => n.toLocaleString() + " " + one + (n === 1 ? "" : "s");
  const left = [videos && many(videos, "other video"), reels && many(reels, "reel")].filter(Boolean).join(" and ");
  $("recallWhere").textContent = "songs you played" + (left ? " · " + left + " left out" : "");
  if (!memories.some((m) => m.sure)) shelf = "perhaps";
  drawMemories(true);
}
const onShelf = (name) => memories.filter((m) => !m.other && m.sure === (name === "songs"));
function countShelves() {
  $("recallCount").textContent = onShelf("songs").length.toLocaleString();
  for (const b of $("recallTabs").children) {
    b.textContent = (b.dataset.tab === "songs" ? "Songs " : "Not sure ") + onShelf(b.dataset.tab).length.toLocaleString();
    b.setAttribute("aria-pressed", String(b.dataset.tab === shelf));
  }
}
// The cover of a song is only fetched when it comes into view.
const covering = new IntersectionObserver((seen) => {
  for (const { isIntersecting, target } of seen) {
    if (!isIntersecting) continue;
    covering.unobserve(target);
    const item = tracks.find((t) => t.id === target.song);
    if (item) setPicture(target, coverOf(item));
  }
}, { root: recall });
function drawMemories(rise) {
  const find = $("recallFind").value.trim().toLowerCase(),
    some = onShelf(shelf).filter((m) => (m.title + " " + m.artist).toLowerCase().includes(find));
  countShelves();
  covering.disconnect();
  $("recallList").replaceChildren(...some.map(memoryRow));
  $("recallList").hidden = !some.length;
  $("recallNote").textContent = !some.length ? (find ? "Nothing has that name." : "Nothing here.") : "Songs in your queue play here. The others open in your browser.";
  if (rise) [...$("recallList").children].slice(0, 9).forEach((p, i) => animateIn(p, { opacity: 0, translate: "0 14px" }, i * 35));
}
$("recallFind").oninput = () => drawMemories();
for (const b of $("recallTabs").children)
  b.onclick = () => {
    if (shelf === b.dataset.tab) return;
    shelf = b.dataset.tab;
    drawMemories();
    animateIn($("recallList"), { opacity: 0, translate: (shelf === "songs" ? "-" : "") + "36px 0" });
  };
// The same colours for the same name, every time.
const tint = (name) => [...name].reduce((n, c) => (n * 31 + c.codePointAt(0)) % 360, 7);
function memoryRow(m) {
  const site = m.from === "spotify" ? "Spotify" : "YouTube",
    here = m.have !== null,
    row = document.createElement("button");
  row.className = "cell";
  row.innerHTML = '<i class="art">' + icon("music") + '</i><span class="title"><b dir="auto"></b><small dir="auto"></small></span><em></em><i class="hearIt">' + icon(here ? "play" : "openWith") + "</i>";
  const art = row.querySelector(".art"),
    count = row.querySelector("em");
  row.memory = m;
  row.classList.toggle("here", here);
  row.querySelector("b").textContent = m.title;
  row.querySelector("small").textContent = [m.artist, here ? "In your queue" : site].filter(Boolean).join(" · ");
  count.textContent = m.plays + "×";
  count.title = "Opened " + m.plays + (m.plays === 1 ? " time" : " times");
  art.style.setProperty("--h", tint(m.artist || m.title));
  if (here) {
    art.song = m.have;
    covering.observe(art);
  }
  row.title = here ? "Play it here" : "Open on " + site;
  row.onclick = () => {
    send("recall:play:" + memories.indexOf(m));
    // The list stays for the next one, unless the song is heard here.
    if (here) recall.hidePopover();
  };
  return row;
}
// Nothing of it stays when the window is closed.
recall.addEventListener("toggle", (e) => {
  if (e.newState !== "closed") return;
  memories = [];
  covering.disconnect();
  $("recallList").replaceChildren();
  send("recall:forget");
});
