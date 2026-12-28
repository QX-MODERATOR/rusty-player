// New versions: they are announced, and fetched only when somebody says yes.
let fresh = null,
  fetching = false,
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
  if (fresh) return announce();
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
  const before = fresh?.version;
  fresh = release;
  $("updateState").textContent = "Version " + release.version + " is here";
  // Once for each version while the player is open, and not over something else.
  if (asked || before !== release.version) announce();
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
  fetching = true;
  $("news").dataset.busy = "";
  $("newsText").textContent = "Getting the new version…";
  send("update:fetch");
};
$("news").oncancel = (e) => fetching && e.preventDefault();
function newsFailed(why) {
  fetching = false;
  delete $("news").dataset.busy;
  $("newsText").textContent = why + ". Nothing was changed.";
}
// The new one is in place. Where the song is goes first.
function newsReady() {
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
  is === null ? notice("Right-click Rusty Music in the taskbar and choose “Pin to taskbar”", 9000) : notice(is ? "Rusty Music stays in the taskbar" : "Not pinned");
