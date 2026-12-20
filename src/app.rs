use crate::backend::{Container, Job, validate_create};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, Borders, Clear, Paragraph, Row, Table, TableState, Wrap},
};

#[derive(Default)]
pub struct CreateForm {
    fields: [String; 3],
    active: usize,
}

#[derive(Default)]
pub struct App {
    pub containers: Vec<Container>,
    pub table: TableState,
    pub detail: String,
    pub status: String,
    pub busy: bool,
    pub quit: bool,
    pub confirm: Option<(String, String)>,
    pub form: Option<CreateForm>,
    scroll: u16,
}

impl App {
    pub fn connecting() -> Self {
        Self {
            status: "Connecting to Podman...".into(),
            busy: true,
            ..Self::default()
        }
    }

    pub fn replace(&mut self, containers: Vec<Container>) {
        let selected = self.selected().map(|c| c.id.clone());
        let index = selected
            .as_ref()
            .and_then(|id| containers.iter().position(|c| &c.id == id));
        let same = index.is_some();
        self.containers = containers;
        self.table
            .select(index.or_else(|| (!self.containers.is_empty()).then_some(0)));
        if !same {
            self.detail.clear();
            self.scroll = 0;
        }
    }

    fn selected(&self) -> Option<&Container> {
        self.table.selected().and_then(|i| self.containers.get(i))
    }

    pub fn key(&mut self, key: KeyEvent) -> Option<Job> {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.quit = true;
            return None;
        }
        if let Some((id, _)) = &self.confirm {
            let job = (key.code == KeyCode::Char('y')).then(|| Job::Remove(id.clone()));
            if matches!(key.code, KeyCode::Char('y' | 'n') | KeyCode::Esc) {
                self.confirm = None;
            }
            return job;
        }
        if let Some(form) = &mut self.form {
            match key.code {
                KeyCode::Esc => self.form = None,
                KeyCode::Tab | KeyCode::Down => form.active = (form.active + 1) % 3,
                KeyCode::BackTab | KeyCode::Up => form.active = (form.active + 2) % 3,
                KeyCode::Backspace => {
                    form.fields[form.active].pop();
                }
                KeyCode::Char(c) => form.fields[form.active].push(c),
                KeyCode::Enter => {
                    let [image, name, port] = form.fields.clone().map(|v| v.trim().to_string());
                    if let Err(error) = validate_create(&image, &name, &port) {
                        self.status = error.to_string();
                    } else {
                        self.form = None;
                        return Some(Job::Create { image, name, port });
                    }
                }
                _ => {}
            }
            return None;
        }
        if key.code == KeyCode::Char('q') {
            self.quit = true;
            return None;
        }
        if self.busy {
            return None;
        }
        match key.code {
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Up | KeyCode::Char('k') => {
                if !self.containers.is_empty() {
                    let current = self.table.selected().unwrap_or(0);
                    let next = if matches!(key.code, KeyCode::Down | KeyCode::Char('j')) {
                        (current + 1).min(self.containers.len() - 1)
                    } else {
                        current.saturating_sub(1)
                    };
                    if next != current {
                        self.table.select(Some(next));
                        self.detail.clear();
                        self.scroll = 0;
                    }
                }
            }
            KeyCode::PageDown => self.scroll = self.scroll.saturating_add(10),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(10),
            KeyCode::Char('r') => return Some(Job::List),
            KeyCode::Char('c') => self.form = Some(CreateForm::default()),
            _ => {
                let container = self.selected()?;
                let id = container.id.clone();
                return match key.code {
                    KeyCode::Char('s') => Some(Job::Start(id)),
                    KeyCode::Char('x') => Some(Job::Stop(id)),
                    KeyCode::Char('R') => Some(Job::Restart(id)),
                    KeyCode::Char('l') => {
                        self.scroll = 0;
                        Some(Job::Logs(id))
                    }
                    KeyCode::Char('i') => {
                        self.scroll = 0;
                        Some(Job::Inspect(id))
                    }
                    KeyCode::Char('d') => {
                        self.confirm = Some((id, container.name().to_string()));
                        None
                    }
                    _ => None,
                };
            }
        }
        None
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let accent = Color::Rgb(153, 149, 255);
        frame.render_widget(
            Block::default().style(
                Style::default()
                    .bg(Color::Rgb(8, 9, 10))
                    .fg(Color::Rgb(242, 243, 245)),
            ),
            frame.area(),
        );
        let areas = Layout::vertical([
            Constraint::Length(2),
            Constraint::Percentage(45),
            Constraint::Min(3),
            Constraint::Length(3),
            Constraint::Length(2),
        ])
        .split(frame.area());
        frame.render_widget(
            Paragraph::new(" PODTUI  /  Podman container manager")
                .style(Style::default().fg(accent)),
            areas[0],
        );
        let rows = self.containers.iter().map(|c| {
            Row::new(vec![
                c.name().to_string(),
                c.state.clone(),
                c.image.clone(),
                c.status.clone(),
            ])
            .style(Style::default().fg(if c.state == "running" {
                Color::Rgb(131, 213, 164)
            } else {
                Color::Gray
            }))
        });
        let table = Table::new(
            rows,
            [
                Constraint::Percentage(20),
                Constraint::Length(12),
                Constraint::Percentage(40),
                Constraint::Min(10),
            ],
        )
        .header(Row::new(["NAME", "STATE", "IMAGE", "STATUS"]).style(Style::default().fg(accent)))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" Containers ({}) ", self.containers.len())),
        )
        .row_highlight_style(Style::default().bg(Color::Rgb(35, 33, 60)))
        .highlight_symbol("> ");
        frame.render_stateful_widget(table, areas[1], &mut self.table);
        let detail = if self.detail.is_empty() {
            "Select a container and press l for logs or i to inspect."
        } else {
            &self.detail
        };
        frame.render_widget(
            Paragraph::new(detail)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Details / PgUp PgDown "),
                )
                .scroll((self.scroll, 0))
                .wrap(Wrap { trim: false }),
            areas[2],
        );
        frame.render_widget(
            Paragraph::new(format!(
                "{}{}",
                if self.busy { "[working] " } else { "" },
                self.status
            ))
            .wrap(Wrap { trim: false })
            .style(Style::default().fg(Color::Rgb(229, 186, 121))),
            areas[3],
        );
        frame.render_widget(Paragraph::new(
            "j/k select | c create | s start | x stop | R restart | d delete\nl logs | i inspect | r refresh | q quit",
        ), areas[4]);
        if let Some((_, name)) = &self.confirm {
            let area = popup(frame.area(), 7);
            frame.render_widget(Clear, area);
            frame.render_widget(Paragraph::new(format!("Delete container '{name}'?\n\n[y] delete   [n/Esc] cancel\nRunning containers must be stopped first."))
                .wrap(Wrap { trim: false })
                .block(Block::default().borders(Borders::ALL).title(" Confirm deletion ")), area);
        }
        if let Some(form) = &self.form {
            let area = popup(frame.area(), 10);
            frame.render_widget(Clear, area);
            let mut text = String::from("Image is required; name and port are optional.\n\n");
            for (i, label) in ["Image", "Name", "Port (8080:80)"].iter().enumerate() {
                text.push_str(&format!(
                    "{} {label}: {}\n",
                    if form.active == i { ">" } else { " " },
                    form.fields[i]
                ));
            }
            text.push_str("\nTab: next | Enter: create & start | Esc: cancel");
            frame.render_widget(
                Paragraph::new(text).wrap(Wrap { trim: false }).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Create container "),
                ),
                area,
            );
        }
    }
}

fn popup(area: Rect, height: u16) -> Rect {
    let width = area.width.min(76);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn container(id: &str) -> Container {
        Container {
            id: id.into(),
            names: vec![id.into()],
            image: "nginx".into(),
            state: "exited".into(),
            status: String::new(),
        }
    }
    fn press(app: &mut App, c: char) -> Option<Job> {
        app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
    }

    #[test]
    fn refresh_keeps_selection_by_id_not_position() {
        let mut app = App::default();
        app.replace(vec![container("a"), container("b")]);
        press(&mut app, 'j');
        app.replace(vec![container("b"), container("a")]);
        assert_eq!(app.selected().unwrap().id, "b");
        app.replace(vec![]);
        assert!(app.selected().is_none());
    }

    #[test]
    fn deletion_requires_confirmation_and_freezes_target() {
        let mut app = App::default();
        app.replace(vec![container("a")]);
        assert!(press(&mut app, 'd').is_none());
        app.replace(vec![container("b")]);
        assert!(matches!(press(&mut app, 'y'), Some(Job::Remove(id)) if id == "a"));
        press(&mut app, 'd');
        assert!(press(&mut app, 'n').is_none());
        assert!(app.confirm.is_none());
    }

    #[test]
    fn busy_blocks_duplicate_actions_but_allows_quit() {
        let mut app = App {
            busy: true,
            ..App::default()
        };
        app.replace(vec![container("a")]);
        assert!(press(&mut app, 's').is_none());
        assert!(press(&mut app, 'c').is_none());
        press(&mut app, 'q');
        assert!(app.quit);
    }

    #[test]
    fn renders_small_and_normal_terminals_with_dialogs() {
        for (w, h) in [(100, 35), (30, 8), (1, 1)] {
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
            let mut app = App::default();
            app.replace(vec![container("web")]);
            press(&mut app, 'c');
            terminal.draw(|frame| app.draw(frame)).unwrap();
        }
    }
}
