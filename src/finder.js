// All songs on this computer: a search, then the folders they are in, to choose from.
let searching = false;
function findSongs() {
  $("panel").hidePopover();
  searching = true;
  $("finder").dataset.state = "search";
  $("foundCount").textContent = "0";
  $("foundWhere").textContent = "Looking through your folders";
  $("foundList").replaceChildren();
  if (!$("finder").matches(":popover-open")) $("finder").showPopover();
  send("search");
}
function searchAt(folders, songs) {
  if (!searching) return;
  $("foundCount").textContent = songs.toLocaleString();
  $("foundWhere").textContent = folders.toLocaleString() + " folders looked through";
}
// Every group is a folder: its path, its number of songs, and a few of them.
function searchDone(groups, known, seconds) {
  if (!searching) return;
  searching = false;
  const all = groups.reduce((n, g) => n + g.count, 0);
  $("finder").dataset.state = all ? "found" : "none";
  $("foundCount").textContent = all.toLocaleString();
  $("foundWhere").textContent =
    (all === 1 ? "new song" : "new songs") +
    " in " + seconds.toFixed(1) + " seconds" +
    (known ? " · " + known.toLocaleString() + " already in your queue" : "");
  $("foundList").replaceChildren(
    ...groups.map((g, i) => {
      const row = document.createElement("label");
      row.className = "place";
      row.innerHTML = '<input type="checkbox" checked><span class="title"><b dir="auto"></b><small dir="auto"></small></span><i></i>';
      const at = g.path.replace(/\\$/, "").lastIndexOf("\\");
      row.title = g.path;
      row.querySelector("b").textContent = g.path.slice(at + 1) || g.path;
      row.querySelector("small").textContent = g.some.join(" · ");
      row.querySelector("i").textContent = g.count;
      row.firstChild.value = i;
      row.firstChild.onchange = countFound;
      if (i < 8) animateIn(row, { opacity: 0, translate: "0 10px" }, i * 40);
      return row;
    }),
  );
  countFound();
}
const chosen = () => [...$("foundList").querySelectorAll("input:checked")];
function countFound() {
  const n = chosen().reduce((n, box) => n + +box.parentElement.querySelector("i").textContent, 0);
  $("take").disabled = !n;
  $("take").textContent = n ? "Add " + n.toLocaleString() + (n === 1 ? " song" : " songs") : "Choose a folder";
}
$("take").onclick = () => {
  send("take:" + JSON.stringify(chosen().map((box) => +box.value)));
  notice($("take").textContent.replace("Add", "Added"));
  $("finder").hidePopover();
};
$("finder").addEventListener("toggle", (e) => {
  if (e.newState !== "closed" || !searching) return;
  searching = false;
  send("search:stop");
});
$("findSongs").onclick = $("searchPc").onclick = findSongs;
