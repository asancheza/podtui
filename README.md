# podtui

A local-first **Podman** workspace in Rust: Ratatui terminal UI, Axum local
web interface, and a static product site ready for GitHub Pages.
Linear-inspired dark styling in both interfaces; dark/light themes in the web
app and product site. No Docker dependency.
Runs on macOS and Linux. Podman provides the container engine; this application
does not implement a new runtime.

[Source](https://github.com/asancheza/podtui) ·
[Product site](https://asancheza.github.io/podtui/)

## Start on macOS

Install Rust and Homebrew if needed, then:

```sh
brew install podman
podman machine init
podman machine start
git clone https://github.com/asancheza/podtui.git
cd podtui
cargo run -- --check
cargo run
```

Run `podman machine init` only when you do not already have a machine.
On macOS, Linux containers run inside Podman's Linux VM. The app uses the
default Podman connection and respects Podman's connection configuration.
On Linux, install Podman through your distribution and run the same Cargo commands
without the machine steps.

To install the TUI binary:

```sh
cargo install --path .
podtui
```

## Local web interface

```sh
cargo run -- --web
# Or after cargo install --path .:
podtui --web
```

Open **http://127.0.0.1:8787**. The server embeds its HTML, CSS and JavaScript;
no Node.js server, frontend build or extra asset directory is needed at runtime.
It can start without Podman installed and displays the runtime failure explicitly.
Container operations still require a reachable Podman runtime.

The web UI includes container search and state filters, real inventory counts,
selection with a detail inspector, logs/inspect snapshots, create/start/stop/restart,
and delete confirmation. The list refreshes every five seconds while the page is
visible and no dialog or operation is open. Session activity records the latest
100 attempted mutations in this browser tab only; it is not persistent.

Shortcuts: `/` search, `c` create, `r` refresh, `l` logs, `i` inspect, `?` help.
Actions are disabled while another request runs. The theme button switches
between dark and light; the preference stays in browser local storage if available.

The server binds **only to 127.0.0.1:8787**. Host and Origin checks, cross-site
request rejection, per-process API tokens, a content security policy and a small
request-body limit protect the local interface. There is no CORS access from the
product site. Do not proxy it onto a network or expose its port. It is not
multi-user authentication or a boundary against other programs running as your user.
Port publication by Podman itself is separate and may expose a container externally.

## GitHub Pages product site

`docs/` contains a self-contained, responsive landing page with large, switchable
**Web / TUI** illustrative previews, features, terminal/web comparison, install commands and a quick
guide. Every displayed sample container/log is explicitly labeled synthetic.
Direct preview links: [Web](https://asancheza.github.io/podtui/#web) and
[TUI](https://asancheza.github.io/podtui/#tui). The selector supports arrow keys
and Home/End; without JavaScript, both previews remain visible.
Preview it locally at **http://127.0.0.1:8787/site/** while `podtui --web` runs.
The product site is static and cannot manage containers.

The public repository is **[asancheza/podtui](https://github.com/asancheza/podtui)**.
`.github/workflows/pages.yml` deploys the product site. To configure or redeploy it:

1. Push the project to its `main` branch, or adjust the workflow's branch filter.
2. In **Settings → Pages → Build and deployment**, select **GitHub Actions**.
3. Run **Deploy product site to GitHub Pages** from Actions (or push a docs change).

The workflow deploys only `docs/` to **https://asancheza.github.io/podtui/**.
Relative asset links work under the repository Pages path.
Prebuilt release binaries are not published yet.
The localhost link requires users to run `podtui --web` themselves.

## Terminal controls

| Key | Action |
| --- | --- |
| `j/k`, arrows | Select a container |
| `c` | Create and start a container |
| `s` / `x` / `R` | Start / stop / restart |
| `d` | Delete, then confirm with `y` or cancel with `n` / Escape |
| `l` | Load the last 200 log lines, including stderr |
| `i` | Inspect container JSON |
| Page Up / Page Down | Scroll details |
| `r` | Refresh |
| `q` / Ctrl+C | Quit |

The creation form accepts an image, optional name and optional `HOST:CONTAINER`
port mapping (TCP). Use a fully qualified image such as
`docker.io/library/nginx:alpine` to avoid short-name resolution prompts. Podman
downloads missing images. Tab switches fields; Enter creates and starts.
Published ports use Podman's default bind address; omit them if not needed.

Lists refresh every three seconds. Logs and inspect are snapshots. Actions run
off the UI thread, with timeouts and visible errors. Log stdout and stderr are
shown in separate sections, not merged chronologically.
Delete never uses `--force`; stop a running container first.
Quitting cancels the local Podman subprocess;
an already submitted runtime operation may still complete. Refresh before retrying
an interrupted or timed-out operation.

Both interfaces manage containers only: no image browser, volume editor,
Compose, exec shell, VM lifecycle controls, or live resource statistics.
It does not initialize/start VMs or change your Podman configuration automatically.

## Development

```sh
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
node --check web/app.js
node --check docs/site.js
```

Rust tests cover the shared Podman backend, TUI behavior, web request guards,
API dispatch against a temporary fake Podman executable and explicit runtime
failures. Live container lifecycle validation requires an installed Podman runtime.
