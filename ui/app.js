const form = document.querySelector("#settings-form");
const saveButton = document.querySelector("#save-button");
const saveMessage = document.querySelector("#save-message");
const connection = document.querySelector("#connection");
const runtimeError = document.querySelector("#runtime-error");
let currentConfig;

const invoke = window.__TAURI__?.core?.invoke;
const listen = window.__TAURI__?.event?.listen;

function showSaveMessage(message, isError = false) {
  saveMessage.textContent = message;
  saveMessage.classList.toggle("error", isError);
}

function setField(name, value) {
  const field = form.elements.namedItem(name);
  if (field.type === "checkbox") {
    field.checked = Boolean(value);
  } else if (field.type === "textarea") {
    field.value = Array.isArray(value) ? value.join("\n") : "";
  } else {
    field.value = value;
  }
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

function populateSettings(config) {
  currentConfig = config;
  for (const [section, values] of Object.entries(config)) {
    for (const [key, value] of Object.entries(values)) {
      const field = form.elements.namedItem(`${section}.${key}`);
      if (field) setField(`${section}.${key}`, value);
    }
  }
}

function readSettings() {
  const config = structuredClone(currentConfig);
  for (const [section, values] of Object.entries(config)) {
    for (const key of Object.keys(values)) {
      const field = form.elements.namedItem(`${section}.${key}`);
      if (!field) continue;
      if (field.type === "checkbox") {
        values[key] = field.checked;
      } else if (field.type === "textarea") {
        values[key] = field.value.split(/\r?\n/).map((name) => name.trim()).filter(Boolean);
      } else if (field.type === "select-one") {
        values[key] = field.value;
      } else {
        values[key] = Number(field.value);
      }
    }
  }
  return config;
}

function humanizeExecutable(executable) {
  return executable
    .replace(/\.exe$/i, "")
    .replace(/[-_]+/g, " ")
    .replace(/\b\w/g, (letter) => letter.toUpperCase());
}

function setMeter(name, value) {
  const level = Math.max(0, Math.min(1, value ?? 0));
  document.querySelector(`#${name}-meter`).value = level;
  document.querySelector(`#${name}-level`).textContent = `${Math.round(level * 100)}%`;
}

function renderStatus(status) {
  const text = (id, value) => (document.querySelector(id).textContent = value);
  setMeter("game", status.gamePeak);
  setMeter("music", status.musicPeak);
  setMeter("chat", status.chatPeak);
  text("#game-name", status.game ? humanizeExecutable(status.game) : "No game detected");
  text("#music-detail", status.spotifySessions
    ? `Spotify at ${Math.round(status.musicVolume * 100)}% volume`
    : "Spotify not playing");
  text("#chat-detail", status.chatPeak > 0.01 ? "Discord active" : "Discord silent");
  text("#mix-state", !status.game ? "Waiting for a game"
    : status.state === "low" ? "Cutscene: music low"
    : status.state === "mid" ? "Talking: music lowered"
    : "Gameplay: music normal");

  runtimeError.hidden = !status.error;
  runtimeError.textContent = status.error ?? "";
  connection.textContent = status.running ? "Engine running" : "Engine stopped";
}

function showPage() {
  const page = location.hash === "#settings" ? "settings" : "dashboard";
  for (const section of document.querySelectorAll("main section")) {
    section.hidden = section.id !== page;
  }
  for (const link of document.querySelectorAll(".sidebar a")) {
    link.toggleAttribute("aria-current", link.hash === `#${page}`);
  }
}

addEventListener("hashchange", showPage);
showPage();

for (const name of ["max", "mid", "low"]) {
  const slider = form.elements.namedItem(`volume.${name}`);
  const output = document.querySelector(`#${name}-output`);
  slider.addEventListener("input", () => {
    output.value = `${slider.value}%`;
    output.textContent = `${slider.value}%`;
  });
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  saveButton.disabled = true;
  showSaveMessage("Saving settings…");
  try {
    const config = readSettings();
    await invoke("save_settings", { config });
    currentConfig = config;
    showSaveMessage("Saved · changes applied immediately");
  } catch (error) {
    showSaveMessage(`Could not apply settings: ${error}`, true);
  } finally {
    saveButton.disabled = false;
  }
});

async function initialize() {
  if (!invoke || !listen) {
    connection.textContent = "Desktop runtime unavailable";
    showSaveMessage("zsMixer must be launched as a Tauri desktop app.", true);
    return;
  }

  try {
    await listen("runtime-status", (event) => renderStatus(event.payload));
    const [config, status] = await Promise.all([
      invoke("get_settings"),
      invoke("get_runtime_status"),
    ]);
    populateSettings(config);
    renderStatus(status);
    showSaveMessage("");
  } catch (error) {
    showSaveMessage(`Could not load zsMixer: ${error}`, true);
    runtimeError.hidden = false;
    runtimeError.textContent = String(error);
  }
}

initialize();
