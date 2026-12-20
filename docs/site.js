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
