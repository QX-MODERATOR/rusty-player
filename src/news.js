// New versions: they are fetched and opened by themselves, but never in the middle of a song or of a click. With
// the switch off they come only when somebody looks for them and says yes.
let fresh = null,
  fetching = false,
  ready = false,
  used = performance.now(),
  askedNews = false;
$("updates").checked = prefs.updates !== "false";
$("updates").onchange = () => {
  prefs.updates = $("updates").checked;
  lookForNews();
};
function lookForNews() {
  if (prefs.updates !== "false" && !smoke && !fetching) send("update:look");
}
$("updateNow").onclick = () => {
  if (ready) return openNew();
  if (fetching) return;
  if (fresh && prefs.updates === "false") return announce();
  askedNews = true;
  $("updateState").textContent = "Looking…";
  send("update:look");
};
// `null`: this is the newest one. `why`: nobody could be asked.
function newsCame(release, why) {
  const asked = askedNews;
  askedNews = false;
  if (fetching) return;
  if (!release) {
    if (!fresh) $("updateState").textContent = why ? "GitHub did not answer" : "Up to date";
    return;
  }
  fresh = release;
  $("updateState").textContent = "Version " + release.version + " is here";
  if (prefs.updates !== "false") getNew();
  else if (asked) announce();
}
function getNew() {
  fetching = true;
  $("updateState").textContent = "Getting " + fresh.version + "…";
  send("update:fetch");
}
// Nothing plays, nothing is open, and nobody has touched the player for a moment.
for (const e of ["pointermove", "pointerdown", "keydown", "wheel"]) addEventListener(e, () => (used = performance.now()), { capture: true, passive: true });
let still = performance.now();
function maybeOpen() {
  const now = performance.now();
  if (!media.paused || document.querySelector("dialog[open], [popover]:popover-open")) still = now;
  if (now - Math.max(still, used) > 5000) openNew();
}
function announce() {
  const box = $("news");
  if (box.open) return;
  if (document.querySelector("dialog[open]")) return setTimeout(announce, 5000);
  $("newsTitle").textContent = "Rusty Music " + fresh.version;
  $("newsText").textContent = "A new version is here. The player closes for a moment and opens on the same song.";
  $("newsList").replaceChildren(
    ...fresh.notes.map((n) => {
      const li = document.createElement("li");
      li.textContent = n;
      return li;
    }),
  );
  $("newsList").hidden = !fresh.notes.length;
  delete box.dataset.busy;
  for (const p of document.querySelectorAll("[popover]:popover-open")) p.hidePopover();
  box.showModal();
  $("newsLater").focus({ focusVisible: false });
}
$("newsLater").onclick = () => $("news").close();
$("newsYes").onclick = () => {
  $("news").dataset.busy = "";
  $("newsText").textContent = "Getting the new version…";
  getNew();
};
$("news").oncancel = (e) => fetching && e.preventDefault();
function newsFailed(why) {
  fetching = ready = false;
  clearInterval(opener);
  $("updateState").textContent = "Not updated";
  if (!$("news").open) return console.info(why);
  delete $("news").dataset.busy;
  $("newsText").textContent = why + ". Nothing was changed.";
}
// The new one is in place, and opens the next time in any case.
let opener;
function newsReady() {
  if ($("news").open) return openNew();
  ready = true;
  still = performance.now();
  $("updateState").textContent = "Open " + fresh.version + " now";
  if (!media.paused) notice("Version " + fresh.version + " opens when the music pauses");
  opener = setInterval(maybeOpen, 1000);
}
// Where the song is goes first.
function openNew() {
  clearInterval(opener);
  keepPlace();
  send("update:restart");
}
window.youAre = (version) => {
  if (prefs.version && prefs.version !== version) notice("Updated to version " + version);
  prefs.version = version;
  $("updateState").textContent = "Version " + version;
};
if (!smoke) {
  setTimeout(lookForNews, 4000);
  setInterval(lookForNews, 6 * 3600 * 1000);
}
// The button in the taskbar.
$("pin").onclick = () => {
  $("panel").hidePopover();
  send("pin");
};
window.pinned = (is) =>
  is === null ? notice("Windows does not allow it right now. Please try again", 6000) : notice(is ? "Rusty Music stays in the taskbar" : "Not pinned");
