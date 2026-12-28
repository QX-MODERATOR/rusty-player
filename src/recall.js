// Songs from the history of Chrome: first the question, then what was found. Those in the queue play here,
// the others open in the browser.
const recall = $("recall");
function openRecall() {
  $("panel").hidePopover();
  if (!recall.matches(":popover-open")) recall.showPopover();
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
  $("recallList").replaceChildren();
  send("recall:read:" + who);
}
$("recallYes").onclick = () => {
  prefs.chrome = "yes";
  readHistory("");
};
$("recallNo").onclick = () => recall.hidePopover();
$("recallForget").onclick = () => {
  delete prefs.chrome;
  recall.hidePopover();
  notice("Rusty Music does not read your history any more");
};
$("recallOpen").onclick = $("recallStart").onclick = openRecall;
$("recallWho").onchange = () => readHistory($("recallWho").value);
// Nothing of it stays when the window is closed.
recall.addEventListener("toggle", (e) => {
  if (e.newState !== "closed") return;
  $("recallList").replaceChildren();
  send("recall:forget");
});
function recallFailed(why) {
  recall.dataset.state = "none";
  $("recallCount").textContent = "0";
  $("recallWhere").textContent = why;
}
function recalled({ people, who, songs, videos, reels }) {
  if (prefs.chrome !== "yes" || !recall.matches(":popover-open")) return send("recall:forget");
  $("recallWho").hidden = people.length < 2;
  $("recallWho").replaceChildren(...people.map(([dir, name]) => new Option(name, dir, false, dir === who)));
  recall.dataset.state = songs.length ? "found" : "none";
  const many = (n, one) => n.toLocaleString() + " " + one + (n === 1 ? "" : "s");
  const left = [videos && many(videos, "other video"), reels && many(reels, "reel")].filter(Boolean).join(" and ");
  $("recallCount").textContent = songs.filter((m) => m.sure).length.toLocaleString();
  $("recallWhere").textContent = "songs you played" + (left ? " · " + left + " left out" : "");
  const parts = [];
  for (const [sure, name] of [[true, "Songs"], [false, "Perhaps songs"]]) {
    const some = songs.map((m, i) => [m, i]).filter(([m]) => m.sure === sure);
    if (!some.length) continue;
    const head = document.createElement("h3");
    head.textContent = name + " · " + some.length;
    parts.push(head, ...some.map(([m, i]) => memoryRow(m, i)));
  }
  $("recallList").replaceChildren(...parts);
  parts.slice(0, 9).forEach((p, i) => animateIn(p, { opacity: 0, translate: "0 10px" }, i * 40));
}
function memoryRow(m, i) {
  const row = document.createElement("button"),
    site = m.from === "spotify" ? "Spotify" : "YouTube";
  row.className = "place";
  row.innerHTML = '<span class="title"><b dir="auto"></b><small dir="auto"></small></span><i></i>' + icon(m.have ? "play" : "web");
  const [words, count] = row.children;
  words.children[0].textContent = m.title;
  words.children[1].textContent = [m.artist, m.have ? "In your queue" : site].filter(Boolean).join(" · ");
  count.textContent = m.plays + "×";
  row.title = (m.have ? "Play it here" : "Open on " + site) + " · opened " + m.plays + (m.plays === 1 ? " time" : " times");
  row.classList.toggle("have", m.have);
  row.onclick = () => {
    send("recall:play:" + i);
    // The list stays for the next one, unless the song is heard here.
    if (m.have) recall.hidePopover();
  };
  return row;
}
