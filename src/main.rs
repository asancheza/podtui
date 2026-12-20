mod app;
mod backend;
mod web;

use anyhow::{Context, Result, bail};
use app::App;
use backend::{Job, Output, Podman};
use crossterm::event::{self, Event, KeyEventKind};
use std::{
    io::IsTerminal,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("--web") => return web::serve().await,
        Some("--check") => {
            Podman::default().check().await.context(
                "Podman is not ready. On macOS: podman machine init (once), then podman machine start",
            )?;
            println!("Podman is reachable and ready.");
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!(
                "podtui [--check | --web]\n\nDefault: terminal UI.\n--web: local web UI at http://127.0.0.1:8787\n--check: verify Podman without opening a UI."
            );
            return Ok(());
        }
        Some(arg) => bail!("Unknown argument: {arg}. Use --help"),
        None => {}
    }
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        bail!("The TUI requires an interactive terminal. Use --check to verify Podman.");
    }
    let mut terminal = ratatui::try_init()?;
    // Restore the terminal on errors as well as normal exit.
    let result = run(&mut terminal).await;
    ratatui::try_restore()?;
    result
}

async fn run(terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
    let (jobs_tx, mut jobs_rx) = mpsc::channel::<Job>(1);
    let (results_tx, mut results_rx) = mpsc::channel(1);
    let worker = tokio::spawn(async move {
        let backend = Podman::default();
        while let Some(job) = jobs_rx.recv().await {
            let result = backend.execute(&job).await;
            if results_tx.send(result).await.is_err() {
                break;
            }
        }
    });
    let mut app = App::connecting();
    jobs_tx.send(Job::List).await?;
    let mut last_refresh = Instant::now();
    let outcome: Result<()> = async {
        while !app.quit {
            match results_rx.try_recv() {
                Ok(result) => {
                    app.busy = false;
                    last_refresh = Instant::now();
                    match result {
                        Ok(Output::Containers(containers)) => {
                            app.replace(containers);
                            if app.status == "Connecting to Podman..."
                                || app.status == "Running List"
                            {
                                app.status = "Connected to Podman".into();
                            }
                        }
                        Ok(Output::Detail(text)) => {
                            app.detail = if text.is_empty() {
                                "No output.".into()
                            } else {
                                text
                            };
                            app.status =
                                "Details loaded (snapshot; press l again to update logs)".into();
                        }
                        Ok(Output::Changed(message)) => {
                            app.status = message;
                            app.detail.clear();
                            app.busy = true;
                            jobs_tx.send(Job::List).await?;
                        }
                        Err(error) => {
                            app.status = format!("{error:#}");
                        }
                    }
                }
                Err(mpsc::error::TryRecvError::Disconnected) => bail!("Podman worker disconnected"),
                Err(mpsc::error::TryRecvError::Empty) => {}
            }
            terminal.draw(|frame| app.draw(frame))?;
            if event::poll(Duration::from_millis(50))?
                && let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
                && let Some(job) = app.key(key)
            {
                app.busy = true;
                app.status = format!("Running {job:?}");
                jobs_tx.send(job).await?;
            }
            if !app.busy
                && app.form.is_none()
                && app.confirm.is_none()
                && last_refresh.elapsed() >= Duration::from_secs(3)
            {
                app.busy = true;
                jobs_tx.send(Job::List).await?;
            }
        }
        Ok(())
    }
    .await;
    worker.abort();
    match worker.await {
        Ok(()) => {}
        Err(error) if error.is_cancelled() => {}
        Err(error) => return Err(error.into()),
    }
    outcome
}
