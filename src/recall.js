// Songs from the history of Chrome: first the question, then what was found, to choose from.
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
// Once, by itself: when there is a Chrome and nobody has said yes or no.
function offerRecall(quiet) {
  $("recallOpen").hidden = $("recallStart").hidden = false;
  if (!quiet || prefs.chrome !== undefined) return;
  setTimeout(() => {
    if (media.paused && !document.querySelector(":popover-open")) openRecall();
  }, 1500);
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
  prefs.chrome = "no";
  notice("Your history stays unread · You can change this in the settings");
  recall.hidePopover();
};
$("recallForget").onclick = () => {
  prefs.chrome = "no";
  memories = [];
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
  if (prefs.chrome !== "yes") return;
  memories = songs.map((m) => ({ ...m, chosen: m.sure && m.have === null }));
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
  $("recallNote").textContent = !some.length ? (find ? "Nothing has that name." : "Nothing here.") : "Choose what to add to your queue, or play a song at once.";
  $("recallCheck").hidden = !!checking || shelf === "songs" || !onShelf("perhaps").some((m) => !m.asked && m.from === "youtube");
  countChosen();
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
    row = document.createElement("div");
  row.className = "cell";
  row.innerHTML = '<button class="choose" role="checkbox"><i class="tick">' + icon("tick") + '</i><i class="art">' + icon("music") + '</i><span class="title"><b dir="auto"></b><small dir="auto"></small></span></button><em></em><button class="hearIt">' + icon("play") + "</button>";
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
  const choose = row.firstChild,
    hear = row.lastChild;
  const show = () => choose.setAttribute("aria-checked", String(here || m.chosen));
  choose.disabled = here;
  choose.onclick = () => {
    m.chosen = !m.chosen;
    show();
    countChosen();
  };
  show();
  hear.title = "Play it now";
  hear.setAttribute("aria-label", "Play " + m.title);
  hear.onclick = () => {
    recall.hidePopover();
    if (here) playTrack(m.have);
    else send("recall:play:" + memories.indexOf(m));
  };
  return row;
}
const chosenOnes = () => memories.flatMap((m, i) => (m.chosen && m.have === null && !m.other ? [i] : []));
function countChosen() {
  const n = chosenOnes().length;
  $("recallTake").disabled = !n;
  $("recallTake").textContent = n ? "Add " + n.toLocaleString() + (n === 1 ? " song" : " songs") : "Choose songs";
}
$("recallTake").onclick = () => {
  send("recall:take:" + JSON.stringify(chosenOnes()));
  notice($("recallTake").textContent.replace("Add", "Added"));
  recall.hidePopover();
};
// YouTube knows which of its videos are music. It is asked only when this is clicked.
let checking = 0;
const checkWords = (words) => ($("recallCheck").querySelector("span").textContent = words);
$("recallCheck").onclick = () => {
  checking = 1;
  $("recallCheck").disabled = true;
  checkWords("Asking YouTube…");
  send("recall:check");
};
function recallChecked(i, music) {
  const m = memories[i];
  if (!m || !checking) return;
  m.asked = true;
  checkWords("Asking YouTube… " + checking++);
  if (music === null) return;
  m.sure = m.chosen = music;
  m.other = !music;
  countShelves();
  countChosen();
  // It goes to the songs, or away.
  const row = shelf === "perhaps" && [...$("recallList").children].find((r) => r.memory === m);
  if (!row) return;
  if (calm) return row.remove();
  row.animate({ opacity: 0, translate: music ? "-60px 0" : "60px 0" }, { duration: 260, easing: "ease-in", fill: "forwards" }).onfinish = () => row.remove();
}
function recallCheckedAll() {
  resetCheck();
  drawMemories();
}
function resetCheck() {
  checking = 0;
  $("recallCheck").disabled = false;
  checkWords("Let YouTube sort these");
}
recall.addEventListener("toggle", (e) => {
  if (e.newState !== "closed") return;
  send("recall:stop");
  resetCheck();
});
$("recallLink").onsubmit = (e) => {
  e.preventDefault();
  const input = $("recallLink").querySelector("input");
  if (!followLink(input.value)) return notice("That is no link to YouTube or Spotify");
  input.value = "";
  recall.hidePopover();
};
