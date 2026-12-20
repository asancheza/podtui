"use strict";
const themeButton = document.getElementById("theme-toggle");
const status = document.getElementById("status");
let toastTimer;

function setTheme(theme) {
  document.documentElement.dataset.theme = theme;
  themeButton.setAttribute("aria-label", `Switch to ${theme === "dark" ? "light" : "dark"} theme`);
}
try { setTheme(localStorage.getItem("podtui-site-theme") || "dark"); }
catch { setTheme("dark"); }

function notify(message) {
  status.textContent = message;
  status.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { status.hidden = true; }, 3500);
}

themeButton.addEventListener("click", () => {
  const theme = document.documentElement.dataset.theme === "light" ? "dark" : "light";
  setTheme(theme);
  try { localStorage.setItem("podtui-site-theme", theme); }
  catch { notify("Theme changed for this page; browser storage is unavailable."); }
});

for (const button of document.querySelectorAll("[data-copy]")) {
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(document.getElementById(button.dataset.copy).textContent);
      notify("Command copied.");
    } catch {
      notify("Clipboard is unavailable. Select and copy the command manually.");
    }
  });
}

const previewTabs = [...document.querySelectorAll("[data-preview]")];
const modes = {
  web: {
    title: "Web / local browser workspace",
    description: "Search, filter and inspect containers from a browser served by your local Rust backend.",
    command: "podtui --web",
  },
  tui: {
    title: "TUI / keyboard-first terminal workspace",
    description: "Navigate containers, read logs and run explicit actions without leaving your terminal.",
    command: "podtui",
  },
};

function selectPreview(mode) {
  if (!Object.hasOwn(modes, mode)) return;
  for (const tab of previewTabs) {
    const selected = tab.dataset.preview === mode;
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
    document.getElementById(tab.getAttribute("aria-controls")).hidden = !selected;
  }
  document.getElementById("preview-mode-title").textContent = modes[mode].title;
  document.getElementById("preview-mode-description").textContent = modes[mode].description;
  document.getElementById("preview-command").textContent = modes[mode].command;
}

for (const [index, tab] of previewTabs.entries()) {
  tab.addEventListener("click", () => {
    selectPreview(tab.dataset.preview);
    history.replaceState(null, "", `#${tab.dataset.preview}`);
  });
  tab.addEventListener("keydown", (event) => {
    const next = {
      ArrowRight: (index + 1) % previewTabs.length,
      ArrowLeft: (index + previewTabs.length - 1) % previewTabs.length,
      Home: 0,
      End: previewTabs.length - 1,
    }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    previewTabs[next].click();
    previewTabs[next].focus();
  });
}

function followPreviewLink() {
  const mode = location.hash.slice(1);
  if (!Object.hasOwn(modes, mode)) return;
  selectPreview(mode);
  document.getElementById("preview").scrollIntoView({ block: "start" });
}

document.getElementById("preview-tabs").hidden = false;
document.getElementById("preview-launch").hidden = false;
selectPreview(Object.hasOwn(modes, location.hash.slice(1)) ? location.hash.slice(1) : "web");
window.addEventListener("hashchange", followPreviewLink);
if (Object.hasOwn(modes, location.hash.slice(1))) followPreviewLink();
