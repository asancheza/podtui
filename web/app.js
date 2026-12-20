"use strict";

const $ = (id) => document.getElementById(id);
const token = document.querySelector('meta[name="podtui-token"]').content;
let containers = [];
let selectedId = null;
let deleteTarget = null;
let filter = "all";
let connected = false;
let busy = false;
let activityView = false;
let loading = false;
let requestSerial = 0;
const history = [];

function nameOf(container) {
  return container.Names[0] || container.Id;
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

async function api(path, body) {
  const response = await fetch(path, {
    method: body === undefined ? "GET" : "POST",
    headers: { "x-podtui-token": token, ...(body === undefined ? {} : { "content-type": "application/json" }) },
    body: body === undefined ? undefined : JSON.stringify(body),
    cache: "no-store",
  });
  const text = await response.text();
  let data;
  try { data = JSON.parse(text); }
  catch { throw new Error(`Server returned an invalid response (${response.status}). Reload this page or restart podtui --web.`); }
  if (!response.ok) throw new Error(data.error || `Request failed (${response.status}): ${text.slice(0, 300)}`);
  return data;
}

function showError(error) {
  $("error-message").textContent = error.message;
  $("error").hidden = false;
}

function record(message) {
  history.unshift(`${new Date().toLocaleTimeString()} · ${message}`);
  history.length = Math.min(history.length, 100);
  $("activity-list").replaceChildren(...history.map((line) => element("li", "", line)));
  $("activity-empty").hidden = history.length > 0;
}

function setBusy(value) {
  busy = value;
  for (const button of document.querySelectorAll("[data-operation], #create-open, #create-submit, #delete-submit, #refresh, #logs, #inspect")) {
    button.disabled = value || (!connected && button.id === "create-open");
  }
}

function setConnection(value) {
  connected = value;
  $("runtime-dot").className = `dot ${value ? "green" : "amber"}`;
  $("runtime-label").textContent = value ? "Podman connected" : "Podman unavailable";
  setBusy(busy);
}

function select(container) {
  selectedId = container.Id;
  requestSerial++;
  $("selection-empty").hidden = true;
  $("selection").hidden = false;
  $("detail-title").textContent = nameOf(container);
  $("detail-state").textContent = container.State;
  $("detail-state").className = `badge ${container.State === "running" ? "running" : ""}`;
  $("detail-image").textContent = container.Image;
  $("detail-id").textContent = container.Id;
  $("detail-output").textContent = "Choose Logs or Inspect to load details.";
  $("detail-note").textContent = "Logs and inspection are on-demand snapshots.";
  $("logs").classList.remove("active");
  $("inspect").classList.remove("active");
  render();
}

function clearSelection() {
  selectedId = null;
  requestSerial++;
  $("selection-empty").hidden = false;
  $("selection").hidden = true;
  $("detail-title").textContent = "Container details";
  render();
}

function render() {
  const running = containers.filter((c) => c.State === "running").length;
  for (const [id, value] of Object.entries({
    "stat-total": containers.length, "stat-running": running,
    "stat-stopped": containers.length - running, "stat-images": new Set(containers.map((c) => c.Image)).size,
    "nav-total": containers.length, "nav-running": running, "nav-stopped": containers.length - running,
  })) $(id).textContent = connected ? value : "—";
  const query = $("search").value.toLowerCase().trim();
  const visible = containers.filter((c) => (filter === "all" || (filter === "running" ? c.State === "running" : c.State !== "running"))
    && `${nameOf(c)} ${c.Image} ${c.Id}`.toLowerCase().includes(query));
  const rows = visible.map((container) => {
    const row = element("tr", selectedId === container.Id ? "selected" : "");
    const nameCell = element("td");
    const button = element("button", "container-name", nameOf(container));
    button.type = "button";
    button.addEventListener("click", () => select(container));
    nameCell.append(button, element("span", "container-id", container.Id.slice(0, 12)));
    const stateCell = element("td");
    stateCell.append(element("span", `badge ${container.State === "running" ? "running" : ""}`, container.State));
    const actions = element("td");
    const buttons = element("div", "row-actions");
    for (const [action, label] of [[container.State === "running" ? "stop" : "start", container.State === "running" ? "Stop" : "Start"], ["restart", "Restart"], ["remove", "Delete"]]) {
      const actionButton = element("button", `button ${action === "remove" ? "remove" : ""}`, label);
      actionButton.type = "button";
      actionButton.dataset.operation = action;
      actionButton.disabled = busy || !connected;
      actionButton.setAttribute("aria-label", `${label} ${nameOf(container)}`);
      actionButton.addEventListener("click", () => {
        if (action === "remove") {
          deleteTarget = { id: container.Id, name: nameOf(container) };
          $("delete-description").textContent = `You're about to delete "${deleteTarget.name}". This cannot be undone.`;
          $("delete-error").textContent = "";
          $("delete-dialog").showModal();
        } else runAction(container.Id, action, nameOf(container));
      });
      buttons.append(actionButton);
    }
    actions.append(buttons);
    row.append(nameCell, stateCell, element("td", "image-cell", container.Image), element("td", "status-cell", container.Status || "—"), actions);
    return row;
  });
  $("containers").replaceChildren(...rows);
  $("empty").hidden = visible.length > 0;
  $("empty-title").textContent = connected ? (containers.length ? "No matching containers." : "A clean slate.") : "Your runtime isn't connected yet.";
  $("empty-description").textContent = connected ? (containers.length ? "Try another search or filter." : "Create your first container to get started.") : "Start your Podman machine, then refresh. Your containers stay on your computer.";
  $("view-count").textContent = connected ? `${visible.length} of ${containers.length} containers` : "Runtime unavailable";
}

async function refresh(manual = false) {
  if (busy || loading) return;
  loading = true;
  $("refresh").disabled = true;
  try {
    const data = await api("/api/containers");
    containers = data.containers;
    setConnection(true);
    if (selectedId && !containers.some((c) => c.Id === selectedId)) clearSelection();
    else if (selectedId) {
      const current = containers.find((c) => c.Id === selectedId);
      $("detail-state").textContent = current.State;
      $("detail-state").className = `badge ${current.State === "running" ? "running" : ""}`;
    }
    if (manual) { $("error").hidden = true; $("notice").textContent = "Container list refreshed."; }
    $("last-update").textContent = `Updated ${new Date().toLocaleTimeString()} · every 5s`;
  } catch (error) {
    setConnection(false);
    showError(error);
  } finally {
    loading = false;
    setBusy(busy);
    render();
  }
}

async function runAction(id, action, name) {
  if (busy || loading) { $("notice").textContent = "Wait for the current request to finish."; return; }
  setBusy(true);
  record(`${action} requested · ${name}`);
  $("notice").textContent = `${action} in progress · ${name}`;
  try {
    const result = await api(`/api/containers/${encodeURIComponent(id)}/${action}`, {});
    record(`${result.message} · ${name}`);
    $("notice").textContent = result.message;
    $("error").hidden = true;
    if (action === "remove") $("delete-dialog").close();
    if (id === selectedId) $("detail-output").textContent = "Container changed. Reload Logs or Inspect.";
  } catch (error) {
    record(`${action} failed · ${name} · ${error.message}`);
    showError(error);
    if (action === "remove") $("delete-error").textContent = error.message;
    $("notice").textContent = "Operation failed. Refresh before retrying.";
  } finally {
    setBusy(false);
    await refresh();
  }
}

async function loadDetail(action) {
  if (!selectedId || busy || loading) return;
  const id = selectedId;
  const serial = ++requestSerial;
  setBusy(true);
  $("detail-output").textContent = `Loading ${action}…`;
  try {
    const result = await api(`/api/containers/${encodeURIComponent(id)}/${action}`);
    if (selectedId !== id || requestSerial !== serial) return;
    $("detail-output").textContent = result.text || "No output.";
    $("detail-note").textContent = action === "logs" ? "Last 200 lines · snapshot · stdout and stderr shown separately." : "Podman inspect JSON · snapshot.";
    $("logs").classList.toggle("active", action === "logs");
    $("inspect").classList.toggle("active", action === "inspect");
  } catch (error) {
    showError(error);
    if (selectedId === id && requestSerial === serial) $("detail-output").textContent = error.message;
  } finally { setBusy(false); }
}

function switchFilter(next) {
  filter = next;
  activityView = false;
  $("inventory").hidden = false;
  $("activity").hidden = true;
  $("activity-nav").classList.remove("active");
  $("breadcrumb").textContent = { all: "All containers", running: "Running", stopped: "Not running" }[filter];
  for (const button of document.querySelectorAll("[data-filter]")) {
    button.classList.toggle("active", button.dataset.filter === filter);
    button.setAttribute("aria-pressed", String(button.dataset.filter === filter));
  }
  render();
}

function openCreate() {
  if (busy || !connected) return;
  $("create-error").textContent = "";
  $("create-dialog").showModal();
}

for (const button of document.querySelectorAll("[data-filter]")) button.addEventListener("click", () => switchFilter(button.dataset.filter));
for (const button of document.querySelectorAll("[data-close]")) button.addEventListener("click", () => $(button.dataset.close).close());
$("refresh").addEventListener("click", () => refresh(true));
$("search").addEventListener("input", render);
$("detail-clear").addEventListener("click", clearSelection);
$("logs").addEventListener("click", () => loadDetail("logs"));
$("inspect").addEventListener("click", () => loadDetail("inspect"));
$("create-open").addEventListener("click", openCreate);
$("help-open").addEventListener("click", () => $("help-dialog").showModal());
$("error-dismiss").addEventListener("click", () => { $("error").hidden = true; });
$("delete-form").addEventListener("submit", (event) => {
  event.preventDefault();
  if (deleteTarget) runAction(deleteTarget.id, "remove", deleteTarget.name);
});
$("create-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  if (busy || loading) { $("create-error").textContent = "Wait for the current request to finish."; return; }
  const form = new FormData(event.currentTarget);
  const input = Object.fromEntries(["image", "name", "port"].map((field) => [field, String(form.get(field)).trim()]));
  setBusy(true);
  $("create-error").textContent = "";
  $("notice").textContent = "Creating container. Pulling an image may take up to three minutes.";
  record(`create requested · ${input.name || input.image}`);
  try {
    const result = await api("/api/containers", input);
    record(result.message);
    $("notice").textContent = result.message;
    $("error").hidden = true;
    $("create-dialog").close();
    $("create-form").reset();
  } catch (error) {
    $("create-error").textContent = error.message;
    showError(error);
    record(`create failed · ${error.message}`);
    $("notice").textContent = "Creation failed. Refresh before retrying.";
  } finally { setBusy(false); await refresh(); }
});
$("activity-nav").addEventListener("click", () => {
  activityView = true;
  $("inventory").hidden = true;
  $("activity").hidden = false;
  $("breadcrumb").textContent = "Session activity";
  for (const button of document.querySelectorAll("[data-filter]")) { button.classList.remove("active"); button.setAttribute("aria-pressed", "false"); }
  $("activity-nav").classList.add("active");
});

function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  $("theme-toggle").setAttribute("aria-label", `Switch to ${theme === "light" ? "dark" : "light"} theme`);
}
try { applyTheme(localStorage.getItem("podtui-theme") || "dark"); }
catch { applyTheme("dark"); }
$("theme-toggle").addEventListener("click", () => {
  const theme = document.documentElement.dataset.theme === "light" ? "dark" : "light";
  applyTheme(theme);
  try { localStorage.setItem("podtui-theme", theme); }
  catch { $("notice").textContent = "Theme changed for this page; browser storage is unavailable."; }
});
document.addEventListener("keydown", (event) => {
  if (event.ctrlKey || event.metaKey || event.altKey || event.target.closest("input, textarea, select, [contenteditable]") || document.querySelector("dialog[open]")) return;
  const key = event.key.toLowerCase();
  if (key === "/") { event.preventDefault(); if (!activityView) $("search").focus(); }
  else if (key === "c") openCreate();
  else if (key === "r") refresh(true);
  else if (key === "l") loadDetail("logs");
  else if (key === "i") loadDetail("inspect");
  else if (key === "?") $("help-dialog").showModal();
});
refresh();
setInterval(() => { if (!document.hidden && !document.querySelector("dialog[open]")) refresh(); }, 5000);
