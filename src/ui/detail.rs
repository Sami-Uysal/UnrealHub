use super::{
    App, Screen,
    board::done_list,
    desktop::Pick,
    dialogs::Dialog,
    done, format,
    projects::favorite_button,
    scroll,
    state::Item,
    theme::{self, Weight},
    widgets::{
        Kind, action_row, button, check_row, chip, fact, icon_button, label, menu_item, picture,
        separator,
    },
};
use crate::{Code, i18n::I18n, launch};
use eframe::egui::{
    Align, Color32, CornerRadius, CursorIcon, Frame, Label, Layout, Margin, Popup, Rect, RichText,
    Sense, Ui, Vec2, vec2,
};
use egui_phosphor::{fill, regular as icon};

const TASKS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Launch,
    Board,
    History,
    Config,
    Folder,
    Logs,
    Edit,
    Tags,
    Stats,
    Notes,
    Clone,
    Switch,
    Clean,
    Backup,
    Commit,
    Remove,
    Delete,
}

pub const MENU: [(Action, &str, &str, &str); 17] = [
    (Action::Launch, "launch", icon::PLAY, "contextMenu.launch"),
    (Action::Board, "kanban", icon::KANBAN, "contextMenu.kanban"),
    (
        Action::History,
        "gitHistory",
        icon::GIT_BRANCH,
        "contextMenu.gitHistory",
    ),
    (
        Action::Config,
        "editConfig",
        icon::SLIDERS_HORIZONTAL,
        "contextMenu.editConfig",
    ),
    (
        Action::Folder,
        "showInExplorer",
        icon::FOLDER,
        "contextMenu.showInExplorer",
    ),
    (
        Action::Logs,
        "showLogs",
        icon::FILE_TEXT,
        "contextMenu.showLogs",
    ),
    (
        Action::Edit,
        "edit",
        icon::PENCIL_SIMPLE,
        "contextMenu.edit",
    ),
    (
        Action::Tags,
        "manageTags",
        icon::TAG,
        "contextMenu.manageTags",
    ),
    (Action::Notes, "notes", icon::NOTE, "contextMenu.notes"),
    (Action::Stats, "stats", icon::CHART_BAR, "contextMenu.stats"),
    (Action::Clone, "clone", icon::COPY, "contextMenu.clone"),
    (
        Action::Switch,
        "switchEngine",
        icon::SWAP,
        "contextMenu.switchEngine",
    ),
    (
        Action::Backup,
        "smartBackup",
        icon::ARCHIVE,
        "contextMenu.smartBackup",
    ),
    (
        Action::Commit,
        "gitAutoBackup",
        icon::GIT_COMMIT,
        "contextMenu.gitAutoBackup",
    ),
    (
        Action::Clean,
        "cleanCache",
        icon::BROOM,
        "contextMenu.cleanCache",
    ),
    (
        Action::Remove,
        "removeProject",
        icon::EYE_SLASH,
        "contextMenu.removeProject",
    ),
    (
        Action::Delete,
        "deleteProject",
        icon::TRASH,
        "contextMenu.deleteProject",
    ),
];

pub fn menu(app: &mut App, ui: &mut Ui, item: &Item) {
    let text = app.text.clone();
    ui.set_width(250.0);
    ui.set_max_height(app.ctx.content_rect().height() - 32.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    scroll("menu").auto_shrink(true).show(ui, |ui| {
        for (action, id, icon, key) in MENU {
            if app.settings.hidden_menu.iter().any(|hidden| hidden == id)
                || matches!(action, Action::Commit | Action::History) && !app.settings.git
            {
                continue;
            }
            let color = if action == Action::Delete {
                theme::DANGER_TEXT
            } else {
                theme::TEXT_MID
            };
            if menu_item(ui, icon, text.t(key), color) {
                app.act(action, item);
            }
        }
    });
}

impl App {
    pub(super) fn launch(&mut self, item: &Item, arguments: Vec<String>) {
        let key = format!("launch {}", item.key);
        if self.running(&key) {
            return;
        }
        let path = item.project.path.clone();
        let engines = self.engines.clone();
        let locations = self.environment.locations;
        let name = item.project.name.clone();
        self.start(key, None, move |_| {
            launch::launch_project(&path, &locations(), &engines, &arguments)?;
            done(move |app| {
                let text = app.text.tf("projects.launching", &[("name", &name)]);
                app.notify(text, String::new(), false);
            })
        });
    }

    pub(super) fn busy(&self, item: &Item) -> bool {
        self.tasks
            .iter()
            .any(|task| task.key == item.key && task.label.is_some())
    }

    pub(super) fn act(&mut self, action: Action, item: &Item) {
        let changes = matches!(
            action,
            Action::Clone
                | Action::Switch
                | Action::Clean
                | Action::Backup
                | Action::Commit
                | Action::Delete
        );
        if changes && self.busy(item) {
            let text = self.t("projects.busy");
            self.notify(text, item.project.name.clone(), true);
            return;
        }
        let path = item.project.path.clone();
        match action {
            Action::Launch => self.launch(item, Vec::new()),
            Action::Board => self.open_page(Screen::Board, item),
            Action::History => self.open_page(Screen::History, item),
            Action::Config => self.open_page(Screen::Config, item),
            Action::Folder => self.quietly(move |_| launch::show_in_folder(&path)),
            Action::Logs => {
                self.quietly(move |_| launch::open(&launch::logs_folder(&path)?));
            }
            Action::Backup => self.pick = Some(Pick::Backup(Box::new(item.clone()))),
            _ => self.dialog = Some(Dialog::open(self, action, item)),
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui, item: &Item) {
    app.load_git(item);
    let text = app.text.clone();
    scroll("detail").show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        let (hero, _) = ui.allocate_exact_size(vec2(width, width * 0.54), Sense::hover());
        let texture = app.thumbs.get(ui.ctx(), &item.project);
        picture(ui, hero, texture.as_ref(), CornerRadius::ZERO);
        Frame::new()
            .inner_margin(Margin::symmetric(24, 18))
            .show(ui, |ui| content(app, ui, item, &text));
    });
}

fn content(app: &mut App, ui: &mut Ui, item: &Item, text: &I18n) {
    let width = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(width - 36.0);
            let name = RichText::new(&item.project.name)
                .font(theme::font(26.0, Weight::Bold))
                .color(theme::TEXT);
            ui.add(Label::new(name).truncate());
        });
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
        favorite_button(app, ui, rect, item, false);
    });
    ui.add_space(4.0);
    let folder = item.folder();
    let line = RichText::new(&folder).size(theme::SMALL);
    ui.add(Label::new(line.color(theme::TEXT_MUTED)).truncate())
        .on_hover_text(&folder);
    ui.add_space(14.0);
    launch_buttons(app, ui, item, text);
    ui.add_space(12.0);
    facts(app, ui, item, text);

    let tags = app.data.tags.get(&item.key).cloned().unwrap_or_default();
    if !tags.is_empty() {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for tag in &tags {
                chip(ui, theme::tag_color(tag), tag, None);
            }
        });
    }
    tasks(app, ui, item, text);
    separator(ui, 14.0);
    note(app, ui, item, text);
    separator(ui, 14.0);

    for action in [
        Action::History,
        Action::Config,
        Action::Folder,
        Action::Backup,
        Action::Clean,
    ] {
        if action == Action::History && !app.settings.git {
            continue;
        }
        if let Some((_, _, icon, key)) = MENU.iter().find(|entry| entry.0 == action)
            && action_row(ui, icon, text.t(key), theme::TEXT_MID).clicked()
        {
            app.act(action, item);
        }
    }
    let more = action_row(
        ui,
        icon::DOTS_THREE,
        text.t("projects.more"),
        theme::TEXT_MID,
    );
    Popup::menu(&more).show(|ui| menu(app, ui, item));
}

fn launch_buttons(app: &mut App, ui: &mut Ui, item: &Item, text: &I18n) {
    ui.horizontal(|ui| {
        let size = vec2(ui.available_width() - 52.0, 46.0);
        let name = text.t("projects.launch");
        if button(ui, Kind::Primary, Some(fill::PLAY), name, size).clicked() {
            app.launch(item, Vec::new());
        }
        let name = text.t("projects.launchOptions");
        let size = vec2(44.0, 46.0);
        let options = icon_button(ui, icon::CARET_DOWN, name, size, theme::RAISED);
        Popup::menu(&options)
            .align(eframe::egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                ui.set_width(280.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for profile in &item.project.launch_profiles {
                    let name = if profile.name.is_empty() {
                        &profile.args
                    } else {
                        &profile.name
                    };
                    if menu_item(ui, icon::PLAY, name, theme::TEXT_MID) {
                        app.launch(item, launch::split_arguments(&profile.args));
                    }
                }
                if item.project.launch_profiles.is_empty() {
                    Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| {
                        let none = text.t("projects.noProfiles");
                        label(ui, none, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
                    });
                }
                let name = text.t("projects.editProfiles");
                if menu_item(ui, icon::PENCIL_SIMPLE, name, theme::TEXT_MID) {
                    app.act(Action::Edit, item);
                }
            });
    });
}

fn facts(app: &App, ui: &mut Ui, item: &Item, text: &I18n) {
    let project = &item.project;
    let engine = match (&project.engine_version, &item.group) {
        (Some(version), _) => super::engines::engine_of(item, &app.engines)
            .map_or(format!("UE {version}"), |engine| {
                format!("UE {}", engine.version)
            }),
        (None, _) => text.t("projects.unknownEngineVersion").to_string(),
    };
    fact(
        ui,
        Some(icon::VECTOR_THREE),
        text.t("projects.engine"),
        &engine,
    );
    if app.settings.git {
        let branch = match app.git.get(&item.key) {
            None => text.t("common.loading").to_string(),
            Some(Ok(status)) => status
                .branch
                .clone()
                .unwrap_or_else(|| text.t("git.detached").into()),
            Some(Err(error)) if error.code == Code::GitNotRepository => {
                text.t("projects.noRepository").to_string()
            }
            Some(Err(error)) => text.t(&error.code.key()).to_string(),
        };
        fact(
            ui,
            Some(icon::GIT_BRANCH),
            text.t("projects.branch"),
            &branch,
        );
        if let Some(Ok(status)) = app.git.get(&item.key)
            && status.changes > 0
        {
            let changes = super::projects::plural(app, "projects.changes", status.changes);
            fact(
                ui,
                Some(icon::GIT_DIFF),
                text.t("projects.changesTitle"),
                &changes,
            );
        }
    }
    let size = match app.data.size(item) {
        Some(size) => format::size(size, text),
        None => text.t("projects.measuring").to_string(),
    };
    fact(ui, Some(icon::HARD_DRIVE), text.t("projects.size"), &size);
}

fn tasks(app: &mut App, ui: &mut Ui, item: &Item, text: &I18n) {
    let board = app.data.boards.get(&item.key).cloned().unwrap_or_default();
    let board = &board;
    let finished = done_list(board).map(str::to_string);
    let cards: Vec<_> = board
        .lists
        .iter()
        .flat_map(|list| {
            let checked = finished.as_ref() == Some(&list.id);
            list.cards
                .iter()
                .map(move |card| (card.id.clone(), card.title.clone(), checked))
        })
        .collect();
    let open = board
        .lists
        .iter()
        .find(|list| finished.as_ref() != Some(&list.id))
        .map(|list| list.id.clone());
    separator(ui, 14.0);
    let total = cards.len();
    let count = cards.iter().filter(|card| card.2).count();
    ui.horizontal(|ui| {
        label(
            ui,
            text.t("projects.tasks"),
            theme::BODY,
            Weight::Semibold,
            theme::TEXT,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let name = text.t("kanban.open");
            let size = Vec2::splat(28.0);
            if icon_button(ui, icon::KANBAN, name, size, Color32::TRANSPARENT).clicked() {
                app.act(Action::Board, item);
            }
            let shown = if finished.is_some() {
                format!("{count} / {total}")
            } else {
                total.to_string()
            };
            if total > 0 {
                label(ui, &shown, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
            }
        });
    });
    ui.add_space(4.0);
    if total == 0 {
        let none = text.t("kanban.noCards");
        label(ui, none, theme::BODY, Weight::Regular, theme::TEXT_MUTED);
    }
    for (id, title, checked) in cards.into_iter().take(TASKS) {
        let target = if checked { &open } else { &finished };
        let Some(target) = target.clone().filter(|_| finished.is_some()) else {
            let line = format!("•  {title}");
            let line = RichText::new(line).color(theme::TEXT_MID);
            ui.add(Label::new(line).truncate());
            ui.add_space(6.0);
            continue;
        };
        if check_row(ui, checked, &title) {
            app.change_board(item, |board| {
                board.move_card(&id, &target, usize::MAX);
            });
        }
    }
    if total > TASKS {
        let more = text.tf("projects.moreTasks", &[("count", &(total - TASKS))]);
        label(ui, &more, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
    }
}

fn note(app: &mut App, ui: &mut Ui, item: &Item, text: &I18n) {
    let note = app.data.notes.get(&item.key).cloned().unwrap_or_default();
    let mut open = false;
    ui.horizontal(|ui| {
        label(
            ui,
            text.t("projects.note"),
            theme::BODY,
            Weight::Semibold,
            theme::TEXT,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let name = text.t("projects.editNote");
            let size = Vec2::splat(28.0);
            let clear = Color32::TRANSPARENT;
            open = icon_button(ui, icon::PENCIL_SIMPLE, name, size, clear).clicked();
        });
    });
    let (shown, color) = if note.trim().is_empty() {
        (text.t("projects.noNote"), theme::TEXT_MUTED)
    } else {
        (note.trim(), theme::TEXT_MID)
    };
    let mut lines: Vec<_> = shown.lines().take(6).collect();
    if shown.lines().count() > 6 {
        lines.push("…");
    }
    let line = RichText::new(lines.join("\n"))
        .color(color)
        .line_height(Some(21.0));
    let response = ui.add(Label::new(line).wrap().sense(Sense::click()));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if open || response.clicked() {
        app.act(Action::Notes, item);
    }
}

pub fn small_picture(app: &mut App, ui: &mut Ui, rect: Rect, item: &Item) {
    let texture = app.thumbs.get(ui.ctx(), &item.project);
    picture(ui, rect, texture.as_ref(), CornerRadius::same(6));
}
