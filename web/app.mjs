const status = document.querySelector("#status");
const samples = document.querySelectorAll("#storage, #counter");
const clockStatus = document.querySelector("#clock-status");
const delta = document.querySelector("#delta");
const advance = document.querySelector("#advance");
const save = document.querySelector("#save");
const restore = document.querySelector("#restore");
const file = document.querySelector("#file");
const probe = document.querySelector("#probe");
const launch = document.querySelector("#launch");
const details = document.querySelector("#package");
const views = document.querySelector("#views");
const trace = document.querySelector("#trace");

const maxFileBytes = 10 * 1024 * 1024;
let ready = false;
let busy = false;
let loaded = false;
let running = false;
let checkpoint = false;
let displayedName = "";

const worker = new Worker("./worker.mjs", { type: "module" });

function updateControls() {
  file.disabled = !ready || busy;
  for (const sample of samples) sample.disabled = file.disabled;
  probe.disabled = !loaded || busy;
  launch.disabled = !loaded || busy;
  delta.disabled = advance.disabled = save.disabled = !running || busy;
  restore.disabled = !checkpoint || busy;
  for (const button of views.querySelectorAll("button")) {
    button.disabled = !loaded || busy || button.dataset.clickable === "false";
  }
}

function dispatch(command, payload) {
  busy = true;
  updateControls();
  worker.postMessage({ command, payload }, payload instanceof ArrayBuffer ? [payload] : []);
}

function showViews(items, launched) {
  const focusedAppButton = views.contains(document.activeElement) && document.activeElement.tagName === "BUTTON";
  views.replaceChildren();
  if (!items.length) {
    const text = document.createElement("p");
    text.className = "placeholder";
    text.textContent = launched ? "This activity returned an empty view." : "The app view appears after launch.";
    views.append(text);
    return;
  }
  for (const item of items) {
    if (item.role === "button") {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = item.text;
      button.dataset.clickable = String(item.clickable);
      if (item.clickable) button.addEventListener("click", () => dispatch("tap"));
      views.append(button);
      if (focusedAppButton) button.focus();
    } else {
      const text = document.createElement("p");
      text.textContent = item.text;
      views.append(text);
    }
  }
}

function appendTrace(text) {
  const item = document.createElement("li");
  item.textContent = text;
  trace.append(item);
  if (trace.children.length > 40) trace.firstElementChild.remove();
}

async function loadApk(name, read) {
  busy = true;
  loaded = running = checkpoint = false;
  details.hidden = true;
  clockStatus.textContent = "Launch an activity to advance time.";
  launch.textContent = "Launch activity";
  document.querySelector("#result").textContent = "Waiting to run";
  trace.replaceChildren();
  showViews([], false);
  updateControls();
  status.textContent = "Reading the APK locally…";
  try {
    displayedName = name;
    dispatch("load", await read());
  } catch (error) {
    busy = false;
    status.textContent = error.message;
    updateControls();
  }
}

worker.addEventListener("error", () => {
  ready = loaded = running = checkpoint = busy = false;
  status.textContent = "The browser could not start the runtime worker.";
  updateControls();
});
worker.addEventListener("message", ({ data }) => {
  if (data.ready || data.fatal) {
    ready = !!data.ready;
    status.textContent = data.fatal ?? "Ready for an APK.";
    updateControls();
    return;
  }
  busy = false;
  const { command, snapshot } = data;
  if (!snapshot.ok) {
    status.textContent = snapshot.message;
    appendTrace(command + " · " + snapshot.kind + " · " + snapshot.message);
    updateControls();
    return;
  }

  loaded = true;
  status.textContent = displayedName;
  if (command === "load") {
    details.hidden = false;
    document.querySelector("#package-name").textContent = snapshot.package;
    document.querySelector("#activity").textContent = snapshot.activity;
    document.querySelector("#dex").textContent = snapshot.dexVersion;
    appendTrace("Loaded " + snapshot.package);
  } else if (command === "probe") {
    document.querySelector("#result").textContent = String(snapshot.probe);
    appendTrace("DEX probe returned " + snapshot.probe);
  } else {
    const actions = {
      launch: running ? "Restarted process" : "Launched",
      tap: "Tapped",
      advance: "Advanced clock",
      save: "Saved checkpoint",
      restore: "Restored checkpoint",
    };
    running = true;
    checkpoint = snapshot.checkpointSaved;
    const labels = snapshot.views.filter((view) => view.role === "text").map((view) => view.text);
    const suffix = labels.length ? " · " + labels.join(", ") : "";
    clockStatus.textContent = snapshot.nowMs.toLocaleString("en-ZA") + " ms · " + snapshot.pendingCallbacks + " pending";
    appendTrace(actions[command] + " · " + clockStatus.textContent + suffix);
    if (command !== "save") showViews(snapshot.views, true);
    launch.textContent = "Restart process";
  }
  updateControls();
});

for (const sample of samples) {
  sample.addEventListener("click", () => {
    file.value = "";
    const name = sample.id + ".apk";
    loadApk(name, async () => {
      const response = await fetch("./fixtures/" + name);
      if (!response.ok) throw new Error("The sample APK could not be loaded.");
      return response.arrayBuffer();
    });
  });
}
file.addEventListener("change", () => {
  const [apk] = file.files;
  if (!apk) return;
  if (apk.size > maxFileBytes) {
    status.textContent = "Choose an APK smaller than 10 MiB.";
    return;
  }
  loadApk(apk.name, () => apk.arrayBuffer());
});
probe.addEventListener("click", () => dispatch("probe"));
launch.addEventListener("click", () => dispatch("launch"));
document.querySelector("#advance-form").addEventListener("submit", (event) => {
  event.preventDefault();
  dispatch("advance", delta.valueAsNumber);
});
save.addEventListener("click", () => dispatch("save"));
restore.addEventListener("click", () => dispatch("restore"));
updateControls();
