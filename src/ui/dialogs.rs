use super::{
    App, Done,
    board::list_title,
    desktop::Pick,
    detail::Action,
    done, format,
    market::{Install, install_body},
    scroll,
    state::Item,
    theme::{self, Weight},
    thumbs,
    widgets::{
        Kind, button, check_row, chip, choice, combo, fact, icon_button, input, input_area, label,
        picture, separator,
    },
};
use crate::{
    Error, backup,
    detect::Thumbnail,
    git,
    i18n::I18n,
    library::thumbnail_data,
    projects::{self, Stats},
    store::{KanbanCard, LaunchProfile},
};
use eframe::egui::{
    Align, Color32, CornerRadius, Frame, Id, Key, Label, Layout, Margin, Modal, Popup, Response,
    RichText, Sense, Stroke, Ui, Vec2, vec2,
};
use egui_phosphor::regular as icon;
use std::{fmt::Display, path::PathBuf};

pub enum Image {
    Keep,
    Default,
    New(PathBuf),
}

pub struct Ask {
    title: &'static str,
    message: String,
    confirm: &'static str,
    kind: Kind,
    then: Done,
    other: Option<(&'static str, Done)>,
}

impl Ask {
    pub fn new(
        title: &'static str,
        message: String,
        confirm: &'static str,
        then: impl FnOnce(&mut App) + Send + 'static,
    ) -> Self {
        Self {
            title,
            message,
            confirm,
            kind: Kind::Primary,
            then: Box::new(then),
            other: None,
        }
    }

    pub fn delete(
        title: &'static str,
        message: String,
        then: impl FnOnce(&mut App) + Send + 'static,
    ) -> Self {
        Self {
            kind: Kind::Danger,
            ..Self::new(title, message, "kanban.delete", then)
        }
    }

    pub fn or(mut self, name: &'static str, then: impl FnOnce(&mut App) + Send + 'static) -> Self {
        self.other = Some((name, Box::new(then)));
        self
    }
}

impl App {
    pub(super) fn ask(&mut self, ask: Ask) {
        if self.dialog.is_some() {
            self.asks.push_back(ask);
        } else {
            self.dialog = Some(Dialog::alone(Body::Ask(ask)));
        }
    }
}

pub enum Body {
    Ask(Ask),
    Install(Box<Install>),
    List(String),
    Card {
        id: Option<String>,
        list: String,
        title: String,
        detail: String,
        changed: bool,
    },
    Edit {
        name: String,
        image: Image,
        profiles: Vec<LaunchProfile>,
    },
    Tags(String),
    Note {
        text: String,
        before: String,
    },
    Clone(String),
    Engine(Option<PathBuf>),
    Stats(Option<Result<Stats, Error>>),
    Commit,
    Section(String),
    Property {
        header: usize,
        key: String,
        value: String,
    },
    Init(bool),
    Clean,
    Remove,
    Delete,
}

impl Body {
    pub fn card(card: Option<&KanbanCard>, list: &str) -> Self {
        let (id, title, detail) = match card.cloned() {
            Some(card) => (Some(card.id), card.title, card.description),
            None => Default::default(),
        };
        Self::Card {
            id,
            list: list.to_string(),
            title,
            detail: detail.unwrap_or_default(),
            changed: false,
        }
    }
}

pub struct Dialog {
    item: Option<Item>,
    body: Body,
    fresh: bool,
}

pub enum Outcome {
    Open,
    Cancel,
    Confirm,
    Other,
}

impl Dialog {
    pub fn new(item: &Item, body: Body) -> Self {
        Self {
            item: Some(item.clone()),
            body,
            fresh: true,
        }
    }

    pub fn alone(body: Body) -> Self {
        Self {
            item: None,
            body,
            fresh: true,
        }
    }

    pub fn install(&mut self) -> Option<&mut Install> {
        match &mut self.body {
            Body::Install(install) => Some(install),
            _ => None,
        }
    }

    pub fn open(app: &mut App, action: Action, item: &Item) -> Self {
        let project = &item.project;
        let body = match action {
            Action::Tags => Body::Tags(String::new()),
            Action::Notes => {
                let text = app.data.notes.get(&item.key).cloned().unwrap_or_default();
                let before = text.clone();
                Body::Note { text, before }
            }
            Action::Clone => {
                let name = project.path.file_stem().unwrap_or_default();
                let name = name.to_string_lossy();
                Body::Clone(app.text.tf("dialogs.cloneName", &[("name", &name)]))
            }
            Action::Switch => Body::Engine(None),
            Action::Stats => {
                let path = project.path.clone();
                let key = item.key.clone();
                app.start("stats", None, move |control| {
                    let stats = projects::project_stats(&path, control);
                    done(move |app| {
                        if let Some(dialog) = &mut app.dialog
                            && dialog.item.as_ref().is_some_and(|item| item.key == key)
                            && matches!(dialog.body, Body::Stats(_))
                        {
                            dialog.body = Body::Stats(Some(stats));
                        }
                    })
                });
                Body::Stats(None)
            }
            Action::Commit => {
                app.git.remove(&item.key);
                app.load_git(item);
                Body::Commit
            }
            Action::Clean => Body::Clean,
            Action::Remove => Body::Remove,
            Action::Delete => Body::Delete,
            _ => Body::Edit {
                name: project.name.clone(),
                image: Image::Keep,
                profiles: project.launch_profiles.clone(),
            },
        };
        Self::new(item, body)
    }

    pub fn set_image(&mut self, path: PathBuf) {
        if let Body::Edit { image, .. } = &mut self.body {
            *image = Image::New(path);
        }
    }

    fn title(&self) -> &'static str {
        match &self.body {
            Body::Ask(ask) => ask.title,
            Body::Install(install) => install.heading(),
            Body::List(_) => "kanban.addList",
            Body::Card { id: None, .. } => "kanban.newCard",
            Body::Card { .. } => "kanban.editCard",
            Body::Edit { .. } => "projects.editProjectTitle",
            Body::Tags(_) => "dialogs.tagsTitle",
            Body::Note { .. } => "dialogs.notesTitle",
            Body::Clone(_) => "dialogs.cloneProjectTitle",
            Body::Engine(_) => "dialogs.switchEngineTitle",
            Body::Stats(_) => "dialogs.statsTitle",
            Body::Commit => "dialogs.commitTitle",
            Body::Section(_) => "config.addNewSection",
            Body::Property { .. } => "config.addProperty",
            Body::Init(_) => "git.init",
            Body::Clean => "dialogs.cleanCacheTitle",
            Body::Remove => "contextMenu.removeProject",
            Body::Delete => "dialogs.deleteProjectTitle",
        }
    }
}

pub fn show(app: &mut App) {
    let waiting = || Some(Dialog::alone(Body::Ask(app.asks.pop_front()?)));
    let Some(mut dialog) = app.dialog.take().or_else(waiting) else {
        return;
    };
    let text = app.text.clone();
    let window = app.ctx.content_rect().size();
    let width = match dialog.body {
        Body::Edit { .. } | Body::Note { .. } | Body::Card { .. } => 560.0,
        _ => 460.0,
    };
    let frame = Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::RAISED_HOVER))
        .corner_radius(theme::RADIUS_CARD)
        .inner_margin(Margin::same(24));
    let modal = Modal::new(Id::unique("dialog"))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(170));
    let shown = modal.show(&app.ctx.clone(), |ui| {
        ui.set_width(f32::min(width, window.x - 96.0));
        ui.spacing_mut().item_spacing.y = 10.0;
        label(
            ui,
            text.t(dialog.title()),
            20.0,
            Weight::Semibold,
            theme::TEXT,
        );
        body(app, ui, &mut dialog, &text)
    });
    let edited = match &dialog.body {
        Body::Note { text, before } => text != before,
        Body::Card { changed, .. } => *changed,
        _ => false,
    };
    let outcome = match shown.inner {
        Outcome::Open if shown.should_close() && !edited => Outcome::Cancel,
        outcome => outcome,
    };
    dialog.fresh = false;
    match outcome {
        Outcome::Open => app.dialog = Some(dialog),
        Outcome::Cancel => {}
        Outcome::Confirm => confirm(app, dialog),
        Outcome::Other => {
            if let Body::Ask(Ask {
                other: Some((_, other)),
                ..
            }) = dialog.body
            {
                other(app);
            }
        }
    }
}

fn ask(ui: &mut Ui, text: &I18n, ask: &Ask) -> Outcome {
    plain(ui, &ask.message);
    let other = ask.other.as_ref().map(|(name, _)| *name);
    let careful = ask.kind == Kind::Danger;
    choices(ui, text, (ask.confirm, ask.kind), other, true, careful)
}

fn body(app: &mut App, ui: &mut Ui, dialog: &mut Dialog, text: &I18n) -> Outcome {
    if let Body::Ask(question) = &dialog.body {
        return ask(ui, text, question);
    }
    if let Body::Install(install) = &mut dialog.body {
        return install_body(app, ui, install, text);
    }
    let Some(item) = &dialog.item else {
        return Outcome::Cancel;
    };
    let name = &item.project.name;
    let folder = item.folder();
    let fresh = dialog.fresh;
    let hint = if matches!(dialog.body, Body::Section(_)) {
        "config.sectionName"
    } else {
        "kanban.listName"
    };
    match &mut dialog.body {
        Body::Ask(_) | Body::Install(_) => Outcome::Cancel,
        Body::Property { key, value, .. } => {
            let width = ui.available_width();
            let name = text.t("config.key");
            label(ui, name, theme::SMALL, Weight::Medium, theme::TEXT);
            let first = input(ui, key, name, width);
            if fresh {
                first.request_focus();
            }
            let name = text.t("config.value");
            label(ui, name, theme::SMALL, Weight::Medium, theme::TEXT);
            let second = input(ui, value, name, width);
            let ready = !key.trim().is_empty();
            let enter = ready && (entered(ui, &first) || entered(ui, &second));
            let outcome = buttons(ui, text, "projects.addShort", Kind::Primary, ready, false);
            if enter { Outcome::Confirm } else { outcome }
        }
        Body::List(title) | Body::Section(title) => {
            let hint = text.t(hint);
            let width = ui.available_width();
            let field = input(ui, title, hint, width);
            if fresh {
                field.request_focus();
            }
            let ready = !title.trim().is_empty();
            let enter = entered(ui, &field) && ready;
            let outcome = buttons(ui, text, "projects.addShort", Kind::Primary, ready, false);
            if enter { Outcome::Confirm } else { outcome }
        }
        Body::Card {
            id,
            list,
            title,
            detail,
            changed,
        } => {
            let width = ui.available_width();
            let name = text.t("kanban.newTitle");
            label(ui, name, theme::SMALL, Weight::Medium, theme::TEXT);
            let field = input(ui, title, name, width);
            if fresh {
                field.request_focus();
            }
            let name = text.t("kanban.newDesc");
            label(ui, name, theme::SMALL, Weight::Medium, theme::TEXT);
            let height = (app.ctx.content_rect().height() * 0.3).min(200.0);
            let area = scroll("card")
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add_space(2.0);
                    input_area(ui, detail, name, 5)
                });
            *changed |= field.changed() || area.inner.changed();
            let name = text.t("kanban.list");
            label(ui, name, theme::SMALL, Weight::Medium, theme::TEXT);
            let lists = app.data.boards.get(&item.key).map(|board| &board.lists);
            let lists = lists.map(Vec::as_slice).unwrap_or_default();
            let current = lists.iter().find(|known| known.id == *list);
            let shown = current.map_or("", |list| list_title(text, list));
            let menu = combo(ui, name, shown, width);
            Popup::menu(&menu).show(|ui| {
                ui.set_width(width - 12.0);
                for known in lists {
                    if choice(ui, known.id == *list, list_title(text, known)) {
                        *list = known.id.clone();
                        *changed = true;
                        ui.close();
                    }
                }
            });
            let ready = !title.trim().is_empty();
            let enter = entered(ui, &field) && ready;
            let confirm = if id.is_none() {
                "projects.addShort"
            } else {
                "config.save"
            };
            let outcome = buttons(ui, text, confirm, Kind::Primary, ready, false);
            if enter { Outcome::Confirm } else { outcome }
        }
        Body::Edit {
            name,
            image,
            profiles,
        } => {
            edit(app, ui, item, name, image, profiles, text, fresh);
            buttons(ui, text, "config.save", Kind::Primary, true, false)
        }
        Body::Tags(value) => {
            tags(app, ui, item, value, text, fresh);
            closing(ui, text)
        }
        Body::Note { text: note, .. } => {
            label(ui, name, theme::BODY, Weight::Regular, theme::TEXT_MUTED);
            let height = (app.ctx.content_rect().height() * 0.4).min(320.0);
            scroll("note")
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add_space(2.0);
                    let hint = text.t("dialogs.notesPlaceholder");
                    let area = input_area(ui, note, hint, 10);
                    if fresh {
                        area.request_focus();
                    }
                });
            buttons(ui, text, "config.save", Kind::Primary, true, false)
        }
        Body::Clone(value) => {
            let parent = item.project.path.parent().and_then(|dir| dir.parent());
            let parent = parent.map(|dir| dir.display().to_string());
            let values: &[(&str, &dyn Display)] =
                &[("name", name), ("folder", &parent.unwrap_or_default())];
            plain(ui, &text.tf("dialogs.cloneDesc", values));
            let message = text.t("dialogs.cloneProjectMessage");
            let width = ui.available_width();
            label(ui, message, theme::SMALL, Weight::Medium, theme::TEXT);
            let field = input(ui, value, message, width);
            if fresh {
                field.request_focus();
            }
            let ready = !value.trim().is_empty();
            let enter = entered(ui, &field) && ready;
            let outcome = buttons(ui, text, "dialogs.clone", Kind::Primary, ready, false);
            if enter { Outcome::Confirm } else { outcome }
        }
        Body::Engine(chosen) => {
            plain(ui, text.t("dialogs.switchEngineMessage"));
            let engines = app.engines.clone();
            let current = super::engines::engine_of(item, &engines).map(|engine| &engine.path);
            if engines.is_empty() {
                label(
                    ui,
                    text.t("engines.noEngines"),
                    theme::BODY,
                    Weight::Regular,
                    theme::TEXT_MUTED,
                );
            }
            scroll("engines")
                .max_height(240.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for engine in engines.iter() {
                        let line = format!("UE {}   {}", engine.version, engine.path.display());
                        let on = chosen.as_ref().or(current) == Some(&engine.path);
                        if choice(ui, on, &line) {
                            *chosen = Some(engine.path.clone());
                        }
                    }
                });
            let ready = chosen.as_ref().is_some_and(|path| Some(path) != current);
            buttons(
                ui,
                text,
                "dialogs.switchEngine",
                Kind::Primary,
                ready,
                false,
            )
        }
        Body::Stats(stats) => {
            label(ui, name, theme::BODY, Weight::Regular, theme::TEXT_MUTED);
            match stats {
                None => {
                    let message = text.t("dialogs.statsCalculating");
                    label(ui, message, theme::BODY, Weight::Regular, theme::TEXT_MID);
                }
                Some(Err(error)) => {
                    let message = text.t(&error.code.key()).to_string();
                    label(
                        ui,
                        &message,
                        theme::BODY,
                        Weight::Regular,
                        theme::DANGER_TEXT,
                    );
                }
                Some(Ok(stats)) => {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (key, value) in [
                        ("dialogs.statsBlueprints", stats.blueprints),
                        ("dialogs.statsAssets", stats.assets - stats.blueprints),
                        ("dialogs.statsMaps", stats.maps),
                        ("dialogs.statsCpp", stats.cpp),
                        ("dialogs.statsHeaders", stats.headers),
                    ] {
                        fact(ui, None, text.t(key), &value.to_string());
                    }
                }
            }
            closing(ui, text)
        }
        Body::Commit => {
            plain(
                ui,
                &text.tf("dialogs.commitMessage", &[("folder", &folder)]),
            );
            app.load_git(item);
            let mut ready = false;
            let state = match app.git.get(&item.key) {
                None => text.t("common.loading").to_string(),
                Some(Ok(status)) if status.changes == 0 => text.t("git.noChanges").to_string(),
                Some(Ok(status)) => {
                    ready = true;
                    super::projects::plural(app, "projects.changes", status.changes)
                }
                Some(Err(error)) => text.t(&error.code.key()).to_string(),
            };
            label(ui, &state, theme::BODY, Weight::Semibold, theme::TEXT);
            buttons(ui, text, "dialogs.commit", Kind::Primary, ready, false)
        }
        Body::Init(large) => {
            plain(ui, &text.tf("git.initDesc", &[("folder", &folder)]));
            if check_row(ui, *large, text.t("git.largeFiles")) {
                *large = !*large;
            }
            let hint = text.t("git.largeFilesDesc");
            label(ui, hint, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
            buttons(ui, text, "git.create", Kind::Primary, true, false)
        }
        Body::Clean => {
            let values: &[(&str, &dyn Display)] = &[("folder", &folder)];
            plain(ui, &text.tf("dialogs.cleanCacheIn", values));
            plain(ui, text.t("dialogs.cleanCacheMessage"));
            buttons(ui, text, "dialogs.clean", Kind::Primary, true, true)
        }
        Body::Remove => {
            plain(
                ui,
                &text.tf("dialogs.removeProjectMessage", &[("name", name)]),
            );
            buttons(ui, text, "projects.remove", Kind::Primary, true, true)
        }
        Body::Delete => {
            let question = text.tf("dialogs.deleteProjectConfirm", &[("name", name)]);
            label(ui, &question, theme::HEADING, Weight::Semibold, theme::TEXT);
            Frame::new()
                .fill(theme::BG)
                .corner_radius(8)
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    label(ui, &folder, theme::BODY, Weight::Medium, theme::TEXT);
                });
            plain(ui, text.t("dialogs.deleteProjectMessage"));
            buttons(
                ui,
                text,
                "dialogs.moveToRecycleBin",
                Kind::Danger,
                true,
                true,
            )
        }
    }
}

pub fn plain(ui: &mut Ui, message: &str) {
    let line = RichText::new(message)
        .color(theme::TEXT_MID)
        .line_height(Some(21.0));
    ui.add(Label::new(line).wrap());
}

pub fn buttons(
    ui: &mut Ui,
    text: &I18n,
    confirm: &str,
    kind: Kind,
    ready: bool,
    focus_cancel: bool,
) -> Outcome {
    choices(ui, text, (confirm, kind), None, ready, focus_cancel)
}

pub fn entered(ui: &Ui, field: &Response) -> bool {
    field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
}

fn choices(
    ui: &mut Ui,
    text: &I18n,
    (confirm, kind): (&str, Kind),
    other: Option<&str>,
    ready: bool,
    focus_cancel: bool,
) -> Outcome {
    footer(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let size = vec2(0.0, 40.0);
        let confirmed = ui
            .add_enabled_ui(ready, |ui| button(ui, kind, None, text.t(confirm), size))
            .inner
            .clicked();
        if let Some(other) = other
            && button(ui, Kind::Secondary, None, text.t(other), size).clicked()
        {
            return Outcome::Other;
        }
        let cancel = button(ui, Kind::Secondary, None, text.t("config.cancel"), size);
        if focus_cancel && ui.memory(|memory| memory.focused().is_none()) {
            cancel.request_focus();
        }
        if confirmed {
            Outcome::Confirm
        } else if cancel.clicked() {
            Outcome::Cancel
        } else {
            Outcome::Open
        }
    })
}

fn footer(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> Outcome) -> Outcome {
    ui.add_space(8.0);
    let size = vec2(ui.available_width(), 40.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), content)
        .inner
}

fn closing(ui: &mut Ui, text: &I18n) -> Outcome {
    footer(ui, |ui| {
        let name = text.t("common.close");
        if button(ui, Kind::Secondary, None, name, vec2(0.0, 40.0)).clicked() {
            Outcome::Cancel
        } else {
            Outcome::Open
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn edit(
    app: &mut App,
    ui: &mut Ui,
    item: &Item,
    name: &mut String,
    image: &mut Image,
    profiles: &mut Vec<LaunchProfile>,
    text: &I18n,
    fresh: bool,
) {
    let height = app.ctx.content_rect().height() - 220.0;
    scroll("edit")
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let width = ui.available_width() - 6.0;
            let title = text.t("projects.editProjectNameLabel");
            label(ui, title, theme::SMALL, Weight::Medium, theme::TEXT);
            let field = input(ui, name, title, width);
            if fresh {
                field.request_focus();
            }
            ui.add_space(6.0);
            let title = text.t("projects.editProjectImageLabel");
            label(ui, title, theme::SMALL, Weight::Medium, theme::TEXT);
            ui.horizontal(|ui| {
                let shown = match image {
                    Image::Keep => item.project.thumbnail.clone(),
                    Image::Default => None,
                    Image::New(path) => Some(Thumbnail::File(path.clone())),
                };
                let texture = shown.and_then(|thumbnail| {
                    app.thumbs
                        .load(&app.ctx, thumbs::key(&thumbnail), &thumbnail)
                });
                let (rect, _) = ui.allocate_exact_size(vec2(148.0, 80.0), Sense::hover());
                picture(ui, rect, texture.as_ref(), CornerRadius::same(8));
                ui.vertical(|ui| {
                    let size = vec2(0.0, 36.0);
                    let name = text.t("projects.selectImage");
                    if button(ui, Kind::Secondary, Some(icon::IMAGE), name, size).clicked() {
                        app.pick = Some(Pick::Image);
                    }
                    let name = text.t("projects.defaultImage");
                    if button(ui, Kind::Secondary, None, name, size).clicked() {
                        *image = Image::Default;
                    }
                });
            });
            separator(ui, 6.0);
            let title = text.t("projects.launchOptions");
            label(ui, title, theme::BODY, Weight::Semibold, theme::TEXT);
            if profiles.is_empty() {
                let none = text.t("projects.noProfiles");
                label(ui, none, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
            }
            let mut removed = None;
            for (index, profile) in profiles.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        let space = width - 46.0;
                        let hint = text.t("projects.profileName");
                        input(ui, &mut profile.name, hint, space * 0.36 - 12.0);
                        let hint = text.t("projects.profileArgs");
                        input(ui, &mut profile.args, hint, space * 0.64 - 4.0);
                        let name = text.t("projects.removeProfile");
                        let size = Vec2::splat(34.0);
                        if icon_button(ui, icon::TRASH, name, size, Color32::TRANSPARENT).clicked()
                        {
                            removed = Some(index);
                        }
                    });
                });
            }
            if let Some(index) = removed {
                profiles.remove(index);
            }
            let name = text.t("projects.addProfile");
            let size = vec2(0.0, 36.0);
            if button(ui, Kind::Secondary, Some(icon::PLUS), name, size).clicked() {
                profiles.push(LaunchProfile {
                    id: format!("{}-{}", super::now(), profiles.len()),
                    ..LaunchProfile::default()
                });
            }
        });
}

fn tags(app: &mut App, ui: &mut Ui, item: &Item, value: &mut String, text: &I18n, fresh: bool) {
    let mut tags = app.data.tags.get(&item.key).cloned().unwrap_or_default();
    let before = tags.clone();
    let name = &item.project.name;
    label(ui, name, theme::BODY, Weight::Regular, theme::TEXT_MUTED);
    if tags.is_empty() {
        let none = text.t("dialogs.noTags");
        label(ui, none, theme::BODY, Weight::Regular, theme::TEXT_MUTED);
    } else {
        ui.horizontal_wrapped(|ui| {
            for tag in &before {
                let remove = text.tf("dialogs.removeTag", &[("name", tag)]);
                let chip = chip(ui, theme::tag_color(tag), tag, Some(icon::X));
                if chip.on_hover_text(remove).clicked() {
                    tags.retain(|known| known != tag);
                }
            }
        });
    }
    ui.horizontal(|ui| {
        let hint = text.t("dialogs.tagNamePlaceholder");
        let width = ui.available_width() - 130.0;
        let field = input(ui, value, hint, width);
        if fresh {
            field.request_focus();
        }
        let enter = entered(ui, &field);
        let name = text.t("projects.addShort");
        let size = vec2(ui.available_width(), 38.0);
        let add = button(ui, Kind::Secondary, Some(icon::PLUS), name, size);
        if enter || add.clicked() {
            let tag = std::mem::take(value).trim().to_string();
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
            field.request_focus();
        }
    });
    let mut known: Vec<_> = app
        .data
        .tags
        .values()
        .flatten()
        .filter(|tag| !before.contains(tag))
        .cloned()
        .collect();
    known.sort();
    known.dedup();
    if !known.is_empty() {
        let title = text.t("dialogs.suggestedTags");
        label(ui, title, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
        ui.horizontal_wrapped(|ui| {
            for tag in known.into_iter().take(20) {
                let add = chip(ui, theme::tag_color(&tag), &tag, Some(icon::PLUS));
                if add.clicked() {
                    tags.push(tag);
                }
            }
        });
    }
    if tags != before {
        app.data.tags.insert(item.key.clone(), tags.clone());
        let path = item.path.clone();
        app.writer.write(move |store| store.set_tags(&path, &tags));
    }
}

fn confirm(app: &mut App, dialog: Dialog) {
    let Dialog { item, body, .. } = dialog;
    let body = match body {
        Body::Ask(ask) => return (ask.then)(app),
        Body::Install(install) => return app.confirm_install(*install),
        body => body,
    };
    let Some(item) = item else { return };
    let path = item.project.path.clone();
    let name = item.project.name.clone();
    let text = app.text.clone();
    let label = |key: &str| Some(text.tf(key, &[("name", &name)]));
    match body {
        Body::List(title) => app.change_board(&item, |board| drop(board.add_list(&title))),
        Body::Card {
            id,
            list,
            title,
            detail,
            ..
        } => app.change_board(&item, |board| match id {
            None => drop(board.add_card(&list, &title, &detail)),
            Some(id) => {
                board.edit_card(&id, &title, &detail);
                let mut lists = board.lists.iter().filter(|known| known.id == list);
                if !lists.any(|list| list.cards.iter().any(|card| card.id == id)) {
                    board.move_card(&id, &list, usize::MAX);
                }
            }
        }),
        Body::Edit {
            name,
            image,
            profiles,
        } => {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let name = name.trim().to_string();
            let name = (!name.is_empty() && name != stem).then_some(name);
            let profiles: Vec<_> = profiles
                .into_iter()
                .filter(|profile| {
                    !profile.name.trim().is_empty() || !profile.args.trim().is_empty()
                })
                .collect();
            app.change_list(move |store| {
                let image = match image {
                    Image::Keep => None,
                    Image::Default => Some(None),
                    Image::New(path) => Some(Some(thumbnail_data(&path)?)),
                };
                let change = |saved: &mut crate::store::ProjectOverride| {
                    saved.name = name;
                    saved.launch_profiles = Some(profiles);
                    if let Some(image) = image {
                        saved.thumbnail = image;
                    }
                };
                store.edit_project(&item.path, change).map(drop)
            });
        }
        Body::Note { text, .. } => {
            app.data.notes.insert(item.key, text.clone());
            app.writer
                .write(move |store| store.set_note(&item.path, &text));
        }
        Body::Clone(name) => {
            let name = name.trim().to_string();
            app.start(item.key, label("jobs.clone"), move |control| {
                let copied = projects::clone_project(&path, &name, control)?;
                let folder = copied.path.parent().unwrap_or(&copied.path).to_path_buf();
                done(move |app| {
                    let store = app.store.clone();
                    let message = app.t("dialogs.cloneProjectSuccess");
                    app.notify(message, folder.display().to_string(), false);
                    let file = copied.path;
                    app.start("list", None, move |_| {
                        store.add_project(&file)?;
                        done(App::rescan)
                    });
                })
            });
        }
        Body::Engine(Some(engine)) => {
            let Some(engine) = app.engines.iter().find(|item| item.path == engine).cloned() else {
                return;
            };
            let locations = app.environment.locations;
            app.start(item.key, label("jobs.switchEngine"), move |_| {
                let association = projects::engine_association(&engine, &locations())?;
                let backup = projects::switch_engine(&path, &association)?;
                done(move |app| {
                    let version = engine.version.to_string();
                    let message = app
                        .text
                        .tf("dialogs.switchEngineSuccess", &[("version", &version)]);
                    let backup = backup.map(|file| file.display().to_string());
                    app.notify(message, backup.unwrap_or_default(), false);
                    app.rescan();
                })
            });
        }
        Body::Commit => {
            app.start(item.key.clone(), label("jobs.commit"), move |control| {
                let commit = git::commit_all(&path, control)?;
                done(move |app| {
                    app.refresh_git(&item.key);
                    let message = app.t("dialogs.gitAutoBackupSuccess");
                    app.notify(message, commit, false);
                })
            });
        }
        Body::Section(name) => {
            if let Err(error) = app.config.add_section(&name) {
                app.fail(&error);
            }
        }
        Body::Property { header, key, value } => {
            if let Err(error) = app.config.add_property(header, &key, &value) {
                app.fail(&error);
            }
        }
        Body::Init(large) => app.start(item.key.clone(), label("jobs.init"), move |_| {
            git::init(&path, large)?;
            done(move |app| {
                app.refresh_git(&item.key);
                let message = app.t("git.created");
                app.notify(message, item.folder(), false);
            })
        }),
        Body::Clean => {
            let store = app.store.clone();
            app.start(item.key, label("jobs.clean"), move |control| {
                projects::clean_cache(&path, control)?;
                projects::measure_size(&store, &item.path, control)?;
                done(|app| {
                    let message = app.t("dialogs.cleanCacheSuccess");
                    app.notify(message, String::new(), false);
                    app.writer.reload();
                })
            });
        }
        Body::Remove => {
            app.view.selected = None;
            app.sheet = false;
            app.change_list(move |store| store.hide_project(&item.path));
        }
        Body::Delete => {
            let folder = item.folder();
            app.start(item.key, label("jobs.delete"), move |control| {
                projects::delete_project(&path, control)?;
                done(move |app| {
                    app.view.selected = None;
                    app.sheet = false;
                    let message = app.t("dialogs.deleteProjectSuccess");
                    app.notify(message, folder, false);
                    app.rescan();
                })
            });
        }
        Body::Ask(_) | Body::Install(_) | Body::Engine(None) | Body::Tags(_) | Body::Stats(_) => {}
    }
}

pub fn back_up(app: &mut App, item: Item, target: PathBuf) {
    let name = &item.project.name;
    let label = app.text.tf("jobs.backup", &[("name", name)]);
    let path = item.project.path.clone();
    app.start(item.key, Some(label), move |control| {
        let copied = backup::create_backup(&path, &target, control)?;
        let size = std::fs::metadata(&copied.path).map_or(0, |file| file.len());
        done(move |app| {
            let size = format::size(size, &app.text);
            let message = app.text.tf("dialogs.backupSuccess", &[("size", &size)]);
            app.notify(message, copied.path.display().to_string(), false);
        })
    });
}
