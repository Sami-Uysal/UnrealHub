use super::{
    App, Done, SCROLL, Screen,
    dialogs::{Ask, Body, Dialog},
    done, page, project_header,
    projects::plural,
    scroll,
    state::Item,
    theme::{self, Weight, font},
    widgets::{
        Kind, Search, button, choice, combo, empty, focus_ring, galley, icon_button_at, label,
        marked, named_input, segments, text_at, toggle,
    },
};
use crate::{
    Code, Error,
    detect::Reporter,
    files::ProjectDir,
    i18n::I18n,
    ini::{ConfigFile, ENGINE_FILE, Ini, Line, QUICK_SETTINGS, Setting},
    plugins::{
        Plugin, PluginSource, engine_plugins, plugin_references, project_plugins, set_plugin,
    },
};
use eframe::egui::{
    Align, Align2, CursorIcon, Frame, Id, Label, Layout, Margin, Panel, Popup, Pos2, Rect,
    RichText, Role, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, pos2,
    text::CCursor, vec2,
};
use egui_phosphor::regular as icon;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    mem,
    ops::Range,
    path::Path,
};

pub const SAVING: &str = "config-save";
pub const BAR: f32 = 68.0;
const PLUGINS: &str = "plugins";
const HEAD: f32 = 52.0;
const ROW: f32 = 56.0;
const PLUGIN_ROW: f32 = 64.0;
const FOOT: f32 = 48.0;
const SIDE: f32 = 236.0;

#[derive(Default)]
pub struct View {
    files: Option<Result<Vec<String>, Error>>,
    docs: BTreeMap<String, Result<Doc, Error>>,
    shown: Option<String>,
    raw: Option<String>,
    search: String,
    pub focus: bool,
    found: usize,
    editing: Option<(usize, String)>,
    plugins: Option<Result<Vec<Entry>, Error>>,
    wanted: BTreeMap<String, Option<bool>>,
    filter: Filter,
}

struct Doc {
    file: Option<ConfigFile>,
    ini: Ini,
    conflict: bool,
}

struct Entry {
    name: String,
    title: String,
    detail: String,
    badge: Option<&'static str>,
    project: bool,
    known: bool,
    default: bool,
    saved: Option<bool>,
    needle: String,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Project,
    Enabled,
    Disabled,
    Experimental,
}

const FILTERS: [(Filter, &str); 5] = [
    (Filter::All, "config.allPlugins"),
    (Filter::Project, "config.projectPlugins"),
    (Filter::Enabled, "config.enabledPlugins"),
    (Filter::Disabled, "config.disabledPlugins"),
    (Filter::Experimental, "config.experimentalPlugins"),
];

enum Edit {
    Set(usize, String),
    Remove(Range<usize>),
    Quick(&'static Setting, String),
    Property(usize),
    Section,
}

impl Doc {
    fn new(file: ConfigFile) -> Self {
        Self {
            ini: file.ini.clone(),
            file: Some(file),
            conflict: false,
        }
    }

    fn changes(&self) -> (HashSet<usize>, usize) {
        match &self.file {
            Some(file) if file.ini != self.ini => changes(&file.ini, &self.ini),
            _ => (HashSet::new(), 0),
        }
    }
}

fn changes(old: &Ini, new: &Ini) -> (HashSet<usize>, usize) {
    fn named(ini: &Ini) -> impl Iterator<Item = (usize, (&str, Line<'_>))> {
        let lines = ini.lines().enumerate();
        let named = lines.scan("", |section, (index, line)| {
            if let Line::Section { name } = line {
                *section = name;
            }
            Some((index, (*section, line)))
        });
        named.filter(|(_, (_, line))| *line != Line::Blank)
    }
    let mut left = HashMap::new();
    for (_, line) in named(old) {
        *left.entry(line).or_insert(0usize) += 1;
    }
    let mut added = HashSet::new();
    for (index, line) in named(new) {
        match left.get_mut(&line) {
            Some(count) if *count > 0 => *count -= 1,
            _ => {
                added.insert(index);
            }
        }
    }
    let count = left.values().sum::<usize>().max(added.len()).max(1);
    (added, count)
}

impl View {
    pub fn unsaved(&self) -> usize {
        let docs = self.docs.values().flatten();
        docs.map(|doc| doc.changes().1).sum::<usize>() + self.wanted.len()
    }

    fn discard(&mut self) {
        for doc in self.docs.values_mut().flatten() {
            if let Some(file) = &doc.file {
                doc.ini = file.ini.clone();
            }
        }
        self.wanted.clear();
        self.editing = None;
        self.reset_raw();
    }

    fn doc(&mut self) -> Option<&mut Doc> {
        self.docs.get_mut(self.shown.as_ref()?)?.as_mut().ok()
    }

    fn open(&mut self, name: Option<String>) {
        self.shown = name;
        self.editing = None;
        self.search.clear();
        self.reset_raw();
    }

    fn reset_raw(&mut self) {
        self.found = 0;
        if self.raw.is_some() {
            let text = self.doc().map(|doc| doc.ini.text().replace("\r\n", "\n"));
            self.raw = Some(text.unwrap_or_default());
        }
    }

    pub fn add_section(&mut self, name: &str) -> Result<(), Error> {
        let name = name.trim();
        let header = format!("[{name}]");
        let same = Line::Section { name };
        if Ini::parse(&header).lines().next() != Some(same) || name.contains(['[', ']']) {
            return Err(Error::new(Code::InvalidValue, name, "not a section name"));
        }
        let Some(doc) = self.doc() else {
            return Ok(());
        };
        if !doc.ini.sections(name).is_empty() {
            return Err(Error::new(Code::AlreadyExists, name, "section exists"));
        }
        let end = doc.ini.lines().len();
        if end > 0 && doc.ini.lines().next_back() != Some(Line::Blank) {
            doc.ini.insert_line(end, "")?;
        }
        let end = doc.ini.lines().len();
        doc.ini.insert_line(end, &header)?;
        self.search = name.to_string();
        Ok(())
    }

    pub fn add_property(&mut self, header: usize, key: &str, value: &str) -> Result<(), Error> {
        let key = key.trim();
        let line = format!("{key}={}", value.trim());
        let parsed = Ini::parse(&line);
        let refused = || Error::new(Code::InvalidValue, key, "not a property name");
        let Some(Line::Property {
            prefix,
            key: name,
            value,
        }) = parsed.lines().next()
        else {
            return Err(refused());
        };
        if name.is_empty() || key.contains('=') {
            return Err(refused());
        }
        let Some(doc) = self.doc() else {
            return Ok(());
        };
        let mut place = header + 1;
        let mut known = None;
        let body = doc.ini.lines().enumerate().skip(header + 1);
        for (index, line) in body.take_while(|(_, line)| !matches!(line, Line::Section { .. })) {
            if line != Line::Blank {
                place = index + 1;
            }
            if let Line::Property {
                prefix: None,
                key: same,
                ..
            } = line
                && prefix.is_none()
                && same.eq_ignore_ascii_case(name)
            {
                known = Some(index);
            }
        }
        match known {
            Some(index) => doc.ini.set_value(index, value),
            None => doc.ini.insert_line(place, &line),
        }
    }
}

impl Entry {
    fn new(plugin: Plugin) -> Self {
        let detail = if plugin.description.is_empty() {
            plugin.category
        } else {
            plugin.description
        };
        let badge = if plugin.experimental {
            Some("config.experimental")
        } else if plugin.beta {
            Some("config.beta")
        } else {
            None
        };
        Self {
            needle: format!("{}\n{}\n{detail}", plugin.friendly_name, plugin.name).to_lowercase(),
            title: plugin.friendly_name,
            name: plugin.name,
            detail: detail.lines().next().unwrap_or_default().to_string(),
            badge,
            project: plugin.source == PluginSource::Project,
            known: true,
            default: plugin.enabled_by_default,
            saved: None,
        }
    }

    fn missing(name: &str, saved: Option<bool>) -> Self {
        Self {
            name: name.to_string(),
            title: name.to_string(),
            detail: String::new(),
            badge: None,
            project: false,
            known: false,
            default: false,
            saved,
            needle: name.to_lowercase(),
        }
    }

    fn on(&self, wanted: &BTreeMap<String, Option<bool>>) -> bool {
        let chosen = wanted.get(&self.name).unwrap_or(&self.saved);
        chosen.unwrap_or(self.default)
    }

    fn set(&self, wanted: &mut BTreeMap<String, Option<bool>>, next: Option<bool>) {
        let next = next.filter(|on| self.saved.is_some() || !self.known || *on != self.default);
        if next == self.saved {
            wanted.remove(&self.name);
        } else {
            wanted.insert(self.name.clone(), next);
        }
    }
}

fn load_entries(
    project: &Path,
    engine: Option<&Path>,
    reporter: &Reporter<Plugin>,
) -> Result<Vec<Entry>, Error> {
    let references = plugin_references(project)?;
    let mut found = project_plugins(project, reporter).0;
    if let Some(engine) = engine {
        found.extend(engine_plugins(engine, reporter).0);
    }
    let mut seen = HashSet::new();
    let mut entries: Vec<_> = found
        .into_iter()
        .filter(|plugin| seen.insert(plugin.name.to_lowercase()))
        .map(Entry::new)
        .collect();
    let mut missing = Vec::new();
    for reference in references {
        let same = |entry: &&mut Entry| entry.name.eq_ignore_ascii_case(&reference.name);
        match entries.iter_mut().find(same) {
            Some(entry) => entry.saved = Some(reference.enabled),
            None => missing.push(Entry::missing(&reference.name, Some(reference.enabled))),
        }
    }
    entries.extend(missing);
    entries.sort_by_key(|entry| (!entry.project, entry.saved.is_none()));
    Ok(entries)
}

impl App {
    fn config_job(
        &mut self,
        key: &str,
        item: &Item,
        work: impl FnOnce(&Path, &Reporter<Plugin>) -> Done + Send + 'static,
    ) {
        if !self.environment.scan || self.running(key) {
            return;
        }
        let (owner, path) = (item.key.clone(), item.project.path.clone());
        self.start(key, None, move |control| {
            let mut reporter = Reporter::silent();
            reporter.cancel = control.cancel.clone();
            let finish = work(&path, &reporter);
            done(move |app| {
                let shown = app.project.as_ref().is_some_and(|item| item.key == owner);
                if shown && app.screen == Screen::Config {
                    finish(app);
                }
            })
        });
    }

    fn load_config(&mut self, item: &Item) {
        if self.config.files.is_none() {
            return self.config_job("config", item, |path, _| {
                let files = ProjectDir::open(path).and_then(|dir| ConfigFile::list(&dir));
                Box::new(move |app| {
                    if let Ok(files) = &files {
                        let engine = files.iter().find(|name| *name == ENGINE_FILE);
                        app.config.shown = engine.or(files.first()).cloned();
                    }
                    app.config.files = Some(files);
                })
            });
        }
        if let Some(name) = self.config.shown.clone() {
            if self.config.docs.contains_key(&name) {
                return;
            }
            return self.config_job("config", item, move |path, _| {
                let file = ProjectDir::open(path).and_then(|dir| ConfigFile::open(&dir, &name));
                Box::new(move |app| {
                    app.config.docs.insert(name, file.map(Doc::new));
                    app.config.reset_raw();
                })
            });
        }
        if self.config.plugins.is_none() {
            let engines = self.engines.clone();
            let engine = super::engines::engine_of(item, &engines).map(|found| found.path.clone());
            self.config_job(PLUGINS, item, move |path, reporter| {
                let entries = load_entries(path, engine.as_deref(), reporter);
                Box::new(move |app| app.config.plugins = Some(entries))
            });
        }
    }

    pub(super) fn close_config(&mut self) {
        self.config = View::default();
        for task in &mut self.tasks {
            if task.key == PLUGINS {
                task.job.cancel();
            }
        }
    }

    pub(super) fn leave(&mut self, then: impl Fn(&mut Self) + Clone + Send + 'static) {
        if self.running(SAVING) {
            return;
        }
        let count = self.config.unsaved();
        if self.screen != Screen::Config || count == 0 {
            return then(self);
        }
        let message = self.t("config.leaveMessage");
        let message = format!("{}\n{message}", plural(self, "config.unsaved", count));
        let after = then.clone();
        let save = move |app: &mut Self| app.save_config(Some(Box::new(after)));
        let ask = Ask::new("config.leaveTitle", message, "config.save", save);
        self.ask(ask.or("config.discard", move |app| {
            app.config.discard();
            then(app);
        }));
    }

    fn save_config(&mut self, then: Option<Done>) {
        let Some(item) = self.project.clone() else {
            return;
        };
        if self.running(SAVING) {
            return;
        }
        let mut files = Vec::new();
        for (name, doc) in &mut self.config.docs {
            if let Ok(doc) = doc
                && doc.changes().1 > 0
                && let Some(file) = doc.file.take()
            {
                files.push((name.clone(), file, doc.ini.clone()));
            }
        }
        let wanted = self.config.wanted.clone();
        self.start(SAVING, None, move |_| {
            let mut errors = Vec::new();
            let mut saved = Vec::new();
            for (name, mut file, ini) in files {
                let before = mem::replace(&mut file.ini, ini);
                let error = file.save().err();
                let conflict = error
                    .as_ref()
                    .is_some_and(|error| error.code == Code::FileChanged);
                if error.is_some() {
                    file.ini = before;
                }
                errors.extend(error);
                saved.push((name, file, conflict));
            }
            let mut toggled = Vec::new();
            for (name, enabled) in wanted {
                match set_plugin(&item.project.path, &name, enabled) {
                    Ok(()) => toggled.push((name, enabled)),
                    Err(error) => {
                        errors.push(error);
                        break;
                    }
                }
            }
            done(move |app| {
                let view = &mut app.config;
                for (name, file, conflict) in saved {
                    if let Some(Ok(doc)) = view.docs.get_mut(&name) {
                        doc.file = Some(file);
                        doc.conflict = conflict;
                    }
                }
                for (name, enabled) in toggled {
                    view.wanted.remove(&name);
                    let entries = view.plugins.iter_mut().flatten().flatten();
                    for entry in entries.filter(|entry| entry.name == name) {
                        entry.saved = enabled;
                    }
                }
                if !errors.is_empty() {
                    for error in &errors {
                        app.fail(error);
                    }
                    return;
                }
                let message = app.t("config.success");
                app.notify(message, String::new(), false);
                if let Some(then) = then {
                    then(app);
                }
            })
        });
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(item) = app.project.clone() else {
        return app.go(Screen::Projects);
    };
    let text = app.text.clone();
    app.load_config(&item);
    let saving = app.running(SAVING);
    let unsaved = app.config.unsaved();
    if unsaved > 0 {
        bar(app, ui, unsaved, saving, &text);
    }
    page(app.page_margin(), ui, |ui| {
        let names = [text.t("config.structured"), text.t("config.rawText")];
        let file = app.config.doc().is_some();
        let on = usize::from(app.config.raw.is_some());
        let mut chosen = None;
        let back = project_header(ui, &text, &item, text.t("config.title"), |ui| {
            if file {
                chosen = segments(ui, &names, on);
            }
        });
        if let Some(chosen) = chosen {
            app.config.raw = (chosen == 1).then(String::new);
            app.config.reset_raw();
        }
        if back {
            app.go(Screen::Projects);
        }
        ui.add_enabled_ui(!saving, |ui| match app.config.files.clone() {
            None => loading(ui, &text),
            Some(Err(error)) => {
                if problem(ui, &error, &text) {
                    app.config = View::default();
                }
            }
            Some(Ok(files)) => content(app, ui, &item, &files, &text),
        });
    });
}

fn loading(ui: &mut Ui, text: &I18n) {
    let message = text.t("common.loading");
    let color = theme::TEXT_MUTED;
    label(ui, message, theme::BODY, Weight::Regular, color);
}

fn problem(ui: &mut Ui, error: &Error, text: &I18n) -> bool {
    let detail = error.path.display().to_string();
    empty(ui, icon::WARNING, text.t(&error.code.key()), &detail);
    let name = text.t("git.retry");
    let retry = |ui: &mut Ui| button(ui, Kind::Secondary, None, name, vec2(0.0, 40.0));
    ui.vertical_centered(retry).inner.clicked()
}

fn bar(app: &mut App, ui: &mut Ui, unsaved: usize, saving: bool, text: &I18n) {
    let margin = Margin::symmetric(app.page_margin(), 0);
    let frame = Frame::new().fill(theme::SIDEBAR).inner_margin(margin);
    let panel = Panel::bottom("unsaved")
        .exact_size(BAR)
        .resizable(false)
        .show_separator_line(false)
        .frame(frame);
    panel.show(ui, |ui| {
        let rect = ui.max_rect();
        let line = Stroke::new(1.0, theme::LINE);
        ui.painter()
            .hline(ui.clip_rect().x_range(), rect.top(), line);
        let builder = UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center));
        let mut right = ui.new_child(builder);
        right.spacing_mut().item_spacing.x = 10.0;
        if saving {
            right.disable();
        }
        let size = vec2(0.0, 40.0);
        let name = text.t("config.save");
        if button(&mut right, Kind::Primary, None, name, size).clicked() {
            app.save_config(None);
        }
        let name = text.t("config.cancel");
        if button(&mut right, Kind::Secondary, None, name, size).clicked() {
            let message = text.t("config.discardMessage").to_string();
            let (title, name) = ("config.discardTitle", "config.discard");
            app.ask(Ask::new(title, message, name, |app| app.config.discard()));
        }
        let dot = pos2(rect.left() + 4.0, rect.center().y);
        ui.painter().circle_filled(dot, 4.0, theme::FAVORITE);
        let message = plural(app, "config.unsaved", unsaved);
        let place = Rect::from_min_max(pos2(rect.left() + 18.0, rect.top()), rect.max);
        let layout = Layout::left_to_right(Align::Center);
        let mut place = ui.new_child(UiBuilder::new().max_rect(place).layout(layout));
        let color = theme::TEXT;
        label(&mut place, &message, theme::BODY, Weight::Regular, color);
    });
}

fn content(app: &mut App, ui: &mut Ui, item: &Item, files: &[String], text: &I18n) {
    let split = ui.available_width() >= 760.0;
    if !split {
        let width = (ui.available_width() - SCROLL).min(320.0);
        let shown = app.config.shown.clone();
        let shown = shown.unwrap_or_else(|| text.t("config.tabPlugins").into());
        let menu = combo(ui, text.t("config.files"), &shown, width);
        Popup::menu(&menu).show(|ui| {
            ui.set_width(width - 12.0);
            scroll("config-files")
                .max_height(320.0)
                .auto_shrink([false, true])
                .show(ui, |ui| menu_of_files(app, ui, files, text));
        });
        ui.add_space(4.0);
    }
    let bottom = if app.config.unsaved() > 0 { 12.0 } else { 24.0 };
    let size = vec2(ui.available_width(), ui.available_height() - bottom);
    let (mut rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if split {
        let side = Rect::from_min_size(rect.min, vec2(SIDE, rect.height()));
        rect.min.x = side.right() + 20.0;
        let mut side = card(ui, side, Vec2::splat(8.0));
        scroll("config-files").show(&mut side, |ui| menu_of_files(app, ui, files, text));
    }
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(rect));
    ui.spacing_mut().item_spacing.y = 12.0;
    let Some(name) = app.config.shown.clone() else {
        return plugins(app, ui, text);
    };
    let conflict = match app.config.docs.get(&name) {
        None => return loading(ui, text),
        Some(Ok(doc)) => doc.conflict,
        Some(Err(error)) => {
            if problem(ui, error, text) {
                app.config.docs.remove(&name);
            }
            return;
        }
    };
    if conflict && changed_outside(ui, text) {
        app.config.docs.remove(&name);
        return;
    }
    let next = search(&mut app.config, ui, "config.searchFile", text);
    if app.config.raw.is_some() {
        raw(&mut app.config, ui, next, text);
    } else {
        structured(app, ui, item, name == ENGINE_FILE, text);
    }
}

fn card(ui: &mut Ui, rect: Rect, margin: Vec2) -> Ui {
    let line = Stroke::new(1.0, theme::LINE);
    let radius = theme::RADIUS_CARD;
    ui.painter()
        .rect(rect, radius, theme::CARD, line, StrokeKind::Inside);
    ui.new_child(UiBuilder::new().max_rect(rect.shrink2(margin)))
}

fn menu_of_files(app: &mut App, ui: &mut Ui, files: &[String], text: &I18n) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let group = |ui: &mut Ui, key: &str| {
        let margin = Margin {
            left: 12,
            right: 12,
            top: 8,
            bottom: 4,
        };
        Frame::new().inner_margin(margin).show(ui, |ui| {
            let color = theme::TEXT_MUTED;
            label(ui, text.t(key), theme::SMALL, Weight::Regular, color);
        });
    };
    let mark = text.t("config.notSaved");
    let mut chosen = None;
    group(ui, "config.files");
    if files.is_empty() {
        let margin = Margin::symmetric(12, 4);
        Frame::new().inner_margin(margin).show(ui, |ui| {
            let none = text.t("config.noConfigFiles");
            label(ui, none, theme::SMALL, Weight::Regular, theme::TEXT_MID);
        });
    }
    let view = &app.config;
    for name in files {
        let doc = view.docs.get(name).and_then(|doc| doc.as_ref().ok());
        let mark = doc.filter(|doc| doc.changes().1 > 0).map(|_| mark);
        if marked(ui, view.shown.as_ref() == Some(name), name, mark) {
            chosen = Some(Some(name.clone()));
        }
    }
    ui.add_space(6.0);
    group(ui, "config.project");
    let mark = (!view.wanted.is_empty()).then_some(mark);
    let name = text.t("config.tabPlugins");
    if marked(ui, view.shown.is_none(), name, mark) {
        chosen = Some(None);
    }
    if let Some(chosen) = chosen {
        app.config.open(chosen);
        ui.close();
    }
}

fn changed_outside(ui: &mut Ui, text: &I18n) -> bool {
    let frame = Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::FAVORITE))
        .corner_radius(theme::RADIUS_BUTTON)
        .inner_margin(Margin::symmetric(14, 10));
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width() - SCROLL);
        let message = text.t("config.changedOutside");
        label(ui, message, theme::BODY, Weight::Regular, theme::TEXT);
        let name = text.t("config.reload");
        button(ui, Kind::Secondary, None, name, vec2(0.0, 34.0)).clicked()
    });
    shown.inner
}

fn search(view: &mut View, ui: &mut Ui, hint: &str, text: &I18n) -> bool {
    let width = ui.available_width() - SCROLL;
    let before = view.search.clone();
    let field = Search {
        id: "config-search",
        hint: text.t(hint),
        keys: "Ctrl F",
        clear: text.t("projects.clearSearch"),
    };
    let entered = field.show(ui, &mut view.search, width, &mut view.focus);
    let changed = view.search != before;
    if changed {
        view.found = 0;
    }
    entered || changed
}

fn raw(view: &mut View, ui: &mut Ui, next: bool, text: &I18n) {
    let Some(mut value) = view.raw.take() else {
        return;
    };
    let word = view.search.to_ascii_lowercase();
    if next && !word.is_empty() {
        let body = value.to_ascii_lowercase();
        let rest = body.get(view.found..).unwrap_or_default();
        let place = rest.find(&word).map(|place| place + view.found);
        let place = place.or_else(|| body.find(&word));
        view.found = place.map_or(0, |place| place + word.len());
    }
    let start = view.found.checked_sub(word.len());
    let start = start.filter(|start| {
        let found = value.get(*start..view.found);
        !word.is_empty() && found.is_some_and(|found| found.eq_ignore_ascii_case(&word))
    });
    let range = start.map(|start| {
        let start = value[..start].chars().count();
        start..start + word.chars().count()
    });
    let size = ui.available_size() - vec2(SCROLL, 0.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut changed = false;
    let mut inner = card(ui, rect, vec2(16.0, 12.0));
    scroll("config-raw").show(&mut inner, |ui| {
        let edit = TextEdit::multiline(&mut value)
            .id(Id::unique("config-raw-text"))
            .frame(Frame::NONE)
            .desired_width(f32::INFINITY)
            .text_color(theme::TEXT_MID)
            .desired_rows((ui.available_height() / 18.0) as usize);
        let output = edit.show(ui);
        if let Some(range) = range {
            let shift = output.galley_pos.to_vec2();
            let [from, to] = [range.start, range.end]
                .map(|index| output.galley.pos_from_cursor(CCursor::new(index)));
            let place = if from.top() == to.top() {
                from.union(to)
            } else {
                from
            };
            let place = place.translate(shift);
            let color = ui.visuals().selection.bg_fill.gamma_multiply(0.45);
            ui.painter().rect_filled(place.expand(1.0), 3, color);
            if next {
                ui.scroll_to_rect(place, Some(Align::Center));
            }
        }
        let response = output.response.response;
        changed = response.changed();
        response.accessible_name(text.t("config.rawText"));
    });
    if changed && let Some(doc) = view.doc() {
        doc.ini.set_text(&value);
    }
    view.raw = Some(value);
}

struct Part {
    header: Option<usize>,
    name: String,
    title: Option<&'static str>,
    end: usize,
    rows: Vec<Content>,
}

enum Content {
    Line(usize),
    Missing(&'static Setting),
}

impl Part {
    fn new(header: Option<usize>, name: &str) -> Self {
        Self {
            header,
            name: name.to_string(),
            title: title_of(name),
            end: 0,
            rows: Vec::new(),
        }
    }

    fn height(&self) -> f32 {
        let foot = if self.header.is_some() { FOOT } else { 8.0 };
        HEAD + self.rows.len() as f32 * ROW + foot
    }
}

fn title_of(section: &str) -> Option<&'static str> {
    let [first, .., last] = &QUICK_SETTINGS;
    if section.eq_ignore_ascii_case(first.section) {
        Some("config.rendering")
    } else if section.eq_ignore_ascii_case(last.section) {
        Some("config.windows")
    } else {
        None
    }
}

fn setting_of(section: &str, key: &str) -> Option<&'static Setting> {
    QUICK_SETTINGS.iter().find(|setting| {
        setting.section.eq_ignore_ascii_case(section) && setting.key.eq_ignore_ascii_case(key)
    })
}

fn parts(ini: &Ini, engine: bool, search: &str, text: &I18n) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let lines: Vec<_> = ini.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        match line {
            Line::Section { name } => parts.push(Part::new(Some(index), name)),
            Line::Property { .. } => {
                if parts.is_empty() {
                    parts.push(Part::new(None, ""));
                }
                if let Some(part) = parts.last_mut() {
                    part.rows.push(Content::Line(index));
                }
            }
            _ => {}
        }
        if let Some(part) = parts.last_mut() {
            part.end = index + 1;
        }
    }
    if engine {
        for setting in &QUICK_SETTINGS {
            if ini.get(setting.section, setting.key).is_some() {
                continue;
            }
            let same = |part: &Part| part.name.eq_ignore_ascii_case(setting.section);
            let place = parts.iter().rposition(same).unwrap_or_else(|| {
                parts.push(Part::new(None, setting.section));
                parts.len() - 1
            });
            parts[place].rows.push(Content::Missing(setting));
        }
        parts.sort_by_key(|part| part.title.is_none());
    }
    let search = search.trim().to_lowercase();
    if search.is_empty() {
        return parts;
    }
    let matches = |value: &str| value.to_lowercase().contains(&search);
    parts.retain_mut(|part| {
        if matches(&part.name) || part.title.is_some_and(|title| matches(text.t(title))) {
            return true;
        }
        let section = &part.name;
        part.rows.retain(|row| match row {
            Content::Missing(setting) => matches(setting.key) || matches(text.t(setting.label)),
            Content::Line(index) => match lines[*index] {
                Line::Property { key, value, .. } => {
                    let setting = setting_of(section, key);
                    let named = setting.is_some_and(|setting| matches(text.t(setting.label)));
                    named || matches(key) || matches(value)
                }
                _ => false,
            },
        });
        !part.rows.is_empty()
    });
    parts
}

fn structured(app: &mut App, ui: &mut Ui, item: &Item, engine: bool, text: &I18n) {
    let view = &mut app.config;
    let search = view.search.clone();
    let mut editing = view.editing.take();
    let Some(doc) = view.doc() else { return };
    let parts = parts(&doc.ini, engine, &search, text);
    let (changed, _) = doc.changes();
    let lines: Vec<_> = doc.ini.lines().collect();
    let mut edits = Vec::new();
    if parts.is_empty() && !search.is_empty() {
        empty(ui, icon::MAGNIFYING_GLASS, text.t("config.noMatch"), "");
    } else if parts.is_empty() {
        empty(ui, icon::FILE_TEXT, text.t("config.emptyFile"), "");
    }
    let gap = theme::CARD_GAP;
    let total: f32 = parts.iter().map(|part| part.height() + gap).sum();
    scroll("config-rows").show_viewport(ui, |ui, viewport| {
        let width = ui.available_width() - SCROLL;
        let origin = ui.max_rect().min;
        ui.allocate_space(vec2(width, total + 40.0));
        let mut top = 0.0;
        let seen = |top: f32, height: f32| {
            top + height >= viewport.top() - ROW && top <= viewport.bottom() + ROW
        };
        for part in &parts {
            let height = part.height();
            if seen(top, height) {
                let size = vec2(width, height);
                let place = Rect::from_min_size(origin + vec2(0.0, top), size);
                let mut ui = card(ui, place, vec2(20.0, 0.0));
                let inner = ui.max_rect();
                heading(&mut ui, part, text, &mut edits);
                for (index, row) in part.rows.iter().enumerate() {
                    let start = HEAD + index as f32 * ROW;
                    if !seen(top + start, ROW) {
                        continue;
                    }
                    let at = inner.min + vec2(0.0, start);
                    let rect = Rect::from_min_size(at, vec2(inner.width(), ROW));
                    let line = Stroke::new(1.0, theme::LINE);
                    ui.painter().hline(rect.x_range(), rect.top(), line);
                    let builder = UiBuilder::new().max_rect(rect);
                    match row {
                        Content::Missing(setting) => {
                            let builder = builder.id_salt(setting.key);
                            let ui = &mut ui.new_child(builder);
                            missing(ui, setting, text, &mut edits);
                        }
                        Content::Line(index) => {
                            let state = (*index, changed.contains(index));
                            let ui = &mut ui.new_child(builder.id_salt(index));
                            let line = lines[*index];
                            let name = &part.name;
                            property(ui, name, line, state, &mut editing, text, &mut edits);
                        }
                    }
                }
                if let Some(header) = part.header {
                    let at = pos2(inner.left(), inner.bottom() - FOOT / 2.0);
                    if link(&ui, at, ("add", header), text.t("config.addProperty")) {
                        edits.push(Edit::Property(header));
                    }
                }
            }
            top += height + gap;
        }
        let at = origin + vec2(20.0, top + 12.0);
        if link(ui, at, ("add", usize::MAX), text.t("config.addNewSection")) {
            edits.push(Edit::Section);
        }
    });
    app.config.editing = editing;
    for edit in edits {
        let Some(doc) = app.config.doc() else { return };
        let result = match edit {
            Edit::Set(line, value) => doc.ini.set_value(line, &value),
            Edit::Remove(range) => doc.ini.remove_lines(range),
            Edit::Quick(setting, value) => doc.ini.set(setting.section, setting.key, &value),
            Edit::Property(header) => {
                let body = Body::Property {
                    header,
                    key: String::new(),
                    value: String::new(),
                };
                app.dialog = Some(Dialog::new(item, body));
                Ok(())
            }
            Edit::Section => {
                app.dialog = Some(Dialog::new(item, Body::Section(String::new())));
                Ok(())
            }
        };
        if let Err(error) = result {
            app.fail(&error);
        }
    }
}

fn link(ui: &Ui, at: Pos2, id: (&str, usize), name: &str) -> bool {
    let color = ui.visuals().hyperlink_color;
    let medium = font(theme::BODY, Weight::Medium);
    let shown = text_at(ui, at, Align2::LEFT_CENTER, name, medium, color, 400.0);
    let response = ui.interact(shown.expand(6.0), Id::unique(id), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    focus_ring(ui, &response, 6);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn heading(ui: &mut Ui, part: &Part, text: &I18n, edits: &mut Vec<Edit>) {
    let rect = ui.max_rect();
    let y = rect.top() + HEAD / 2.0;
    let title = match part.title {
        Some(title) => text.t(title),
        None if part.name.is_empty() => text.t("config.noSection"),
        None => &part.name,
    };
    let anchor = Align2::LEFT_CENTER;
    let strong = font(theme::HEADING, Weight::Semibold);
    let mut right = rect.right();
    if let Some(header) = part.header {
        let center = pos2(right - 14.0, y);
        let place = Rect::from_center_size(center, Vec2::splat(30.0));
        let id = Id::unique(("delete-section", header));
        let name = text.tf("config.deleteNamed", &[("name", &title)]);
        let color = theme::TEXT_MUTED;
        if icon_button_at(ui, place, id, icon::TRASH, &name, color).clicked() {
            edits.push(Edit::Remove(header..part.end));
        }
        right -= 40.0;
    }
    let at = pos2(rect.left(), y);
    let space = right - rect.left();
    let shown = text_at(ui, at, anchor, title, strong, theme::TEXT, space);
    let left = shown.right() + 12.0;
    let space = right - left;
    if part.title.is_some() && space > 80.0 {
        let (small, color) = (font(12.0, Weight::Regular), theme::TEXT_MUTED);
        let at = pos2(left, y + 1.0);
        text_at(ui, at, anchor, &part.name, small, color, space);
    }
}

fn names(ui: &Ui, title: &str, key: &str, changed: Option<&str>, space: f32) {
    let rect = ui.max_rect();
    let anchor = Align2::LEFT_CENTER;
    let medium = font(theme::BODY, Weight::Medium);
    let y = rect.center().y;
    let shift = if key.is_empty() { 0.0 } else { 9.0 };
    let at = pos2(rect.left(), y - shift);
    text_at(ui, at, anchor, title, medium, theme::TEXT, space);
    if !key.is_empty() {
        let (small, color) = (font(12.0, Weight::Regular), theme::TEXT_MUTED);
        let at = pos2(rect.left(), y + 10.0);
        text_at(ui, at, anchor, key, small, color, space);
    }
    let place = Rect::from_min_size(rect.min, vec2(space, rect.height()));
    let response = ui.interact(place, ui.scope_id().with("name"), Sense::hover());
    let name = joined([title, key, changed.unwrap_or_default()]);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
    response.on_hover_text(if key.is_empty() { title } else { key });
}

fn joined(words: [&str; 3]) -> String {
    let words: Vec<_> = words.into_iter().filter(|word| !word.is_empty()).collect();
    words.join(", ")
}

fn control_width(ui: &Ui) -> f32 {
    (ui.max_rect().width() * 0.42).clamp(160.0, 300.0)
}

fn missing(ui: &mut Ui, setting: &'static Setting, text: &I18n, edits: &mut Vec<Edit>) {
    let width = control_width(ui);
    let rect = ui.max_rect();
    let title = text.t(setting.label);
    names(ui, title, setting.key, None, rect.width() - width - 56.0);
    let left = rect.right() - 40.0 - width;
    let place = Rect::from_min_size(pos2(left, rect.center().y - 18.0), vec2(width, 36.0));
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(place));
    let shown = text.t("config.engineDefault");
    if let Some(value) = values(ui, setting, None, shown, width, text) {
        edits.push(Edit::Quick(setting, value));
    }
}

fn values(
    ui: &mut Ui,
    setting: &Setting,
    current: Option<&str>,
    shown: &str,
    width: f32,
    text: &I18n,
) -> Option<String> {
    let menu = combo(ui, text.t(setting.label), shown, width);
    let mut chosen = None;
    Popup::menu(&menu).show(|ui| {
        ui.set_width(width - 12.0);
        for value in setting.values {
            let on = current.is_some_and(|current| current.eq_ignore_ascii_case(value));
            if choice(ui, on, &value_name(setting, value, text)) {
                chosen = Some(value.to_string());
                ui.close();
            }
        }
    });
    chosen
}

fn value_name(setting: &Setting, value: &str, text: &I18n) -> String {
    if let [off, on] = setting.values {
        if value.eq_ignore_ascii_case(on) {
            return text.t("config.on").into();
        }
        if value.eq_ignore_ascii_case(off) {
            return text.t("config.off").into();
        }
        return value.into();
    }
    if let Some(short) = value.strip_prefix("DefaultGraphicsRHI_") {
        return short.replace("DX", "DirectX ");
    }
    match value {
        "0" => text.t("config.aaNone").into(),
        "1" => "FXAA".into(),
        "2" => "TAA".into(),
        "3" => "MSAA".into(),
        "4" => "TSR".into(),
        _ => value.into(),
    }
}

fn switch_of(setting: Option<&Setting>, value: &str) -> Option<(bool, [&'static str; 2])> {
    let known = setting.is_some_and(|setting| setting.values.len() == 2);
    match value.to_ascii_lowercase().as_str() {
        "true" => Some((true, ["False", "True"])),
        "false" => Some((false, ["False", "True"])),
        "1" if known => Some((true, ["0", "1"])),
        "0" if known => Some((false, ["0", "1"])),
        _ => None,
    }
}

fn property(
    ui: &mut Ui,
    section: &str,
    line: Line<'_>,
    (index, changed): (usize, bool),
    editing: &mut Option<(usize, String)>,
    text: &I18n,
    edits: &mut Vec<Edit>,
) {
    let Line::Property { prefix, key, value } = line else {
        return;
    };
    let full = prefix.map_or(key.to_string(), |prefix| format!("{prefix}{key}"));
    let setting = setting_of(section, key).filter(|_| prefix.is_none());
    let title = setting.map_or(full.as_str(), |setting| text.t(setting.label));
    let rect = ui.max_rect();
    let width = control_width(ui);
    let y = rect.center().y;
    let left = rect.right() - 40.0 - width;
    let state = changed.then(|| text.t("config.notSaved"));
    let space = rect.width() - width - 76.0;
    let second = if setting.is_some() { key } else { "" };
    names(ui, title, second, state, space);
    if changed {
        let dot = pos2(left - 16.0, y);
        ui.painter().circle_filled(dot, 4.0, theme::FAVORITE);
    }
    let switch = switch_of(setting, value);
    let area = if switch.is_some() {
        Rect::from_min_size(pos2(rect.right() - 80.0, y - 11.0), vec2(40.0, 22.0))
    } else {
        Rect::from_min_size(pos2(left, y - 18.0), vec2(width, 36.0))
    };
    let inner = &mut ui.new_child(UiBuilder::new().id_salt("value").max_rect(area));
    if let Some((mut on, words)) = switch {
        let response = toggle(inner, &mut on, title);
        if response.changed() {
            edits.push(Edit::Set(index, words[usize::from(on)].into()));
        }
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
    } else if let Some(setting) = setting {
        let shown = value_name(setting, value, text);
        if let Some(value) = values(inner, setting, Some(value), &shown, width, text) {
            edits.push(Edit::Set(index, value));
        }
    } else {
        let id = Id::unique(("config-value", index));
        let focused = inner.memory(|memory| memory.has_focus(id));
        let mut shown = match editing {
            Some((line, text)) if *line == index && focused => text.clone(),
            _ => value.to_string(),
        };
        let response = named_input(inner, id, &mut shown, &full, width);
        if response.changed() {
            edits.push(Edit::Set(index, shown.clone()));
        }
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        if response.has_focus() {
            *editing = Some((index, shown));
        }
    }
    let place = Rect::from_center_size(pos2(rect.right() - 14.0, y), Vec2::splat(30.0));
    let id = Id::unique(("delete-line", index));
    let name = text.tf("config.deleteNamed", &[("name", &full)]);
    let color = theme::TEXT_MUTED;
    if icon_button_at(ui, place, id, icon::TRASH, &name, color).clicked() {
        edits.push(Edit::Remove(index..index + 1));
    }
}

fn plugins(app: &mut App, ui: &mut Ui, text: &I18n) {
    let mut entries = match app.config.plugins.take() {
        None => return loading(ui, text),
        Some(Err(error)) => {
            if !problem(ui, &error, text) {
                app.config.plugins = Some(Err(error));
            }
            return;
        }
        Some(Ok(entries)) => entries,
    };
    let view = &mut app.config;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let wide = 200.0;
    let place = row.with_max_x(row.right() - wide - 10.0);
    let field = &mut ui.new_child(UiBuilder::new().max_rect(place));
    search(view, field, "config.searchPlugins", text);
    let at = pos2(row.right() - SCROLL - wide, row.top() + 2.0);
    let place = Rect::from_min_size(at, vec2(wide, 36.0));
    let inner = &mut ui.new_child(UiBuilder::new().max_rect(place));
    let current = FILTERS.iter().find(|filter| filter.0 == view.filter);
    let shown = current.map_or("", |filter| text.t(filter.1));
    let menu = combo(inner, text.t("config.filter"), shown, wide);
    Popup::menu(&menu).show(|ui| {
        ui.set_width(wide - 12.0);
        for (filter, key) in FILTERS {
            if choice(ui, filter == view.filter, text.t(key)) {
                view.filter = filter;
                ui.close();
            }
        }
    });
    let needle = view.search.trim().to_lowercase();
    let kept = |entry: &&Entry| {
        let kept = match view.filter {
            Filter::All => true,
            Filter::Project => entry.project,
            Filter::Enabled => entry.on(&view.wanted),
            Filter::Disabled => !entry.on(&view.wanted),
            Filter::Experimental => entry.badge.is_some(),
        };
        kept && entry.needle.contains(&needle)
    };
    let shown: Vec<_> = entries.iter().filter(kept).collect();
    let mut added = None;
    if shown.is_empty() {
        empty(ui, icon::PUZZLE_PIECE, text.t("config.noPlugins"), "");
        let name = view.search.trim();
        let same = |entry: &Entry| entry.name.to_lowercase() == needle;
        let plain = |letter: char| letter.is_alphanumeric() || letter == '_';
        if !name.is_empty() && name.chars().all(plain) && !entries.iter().any(same) {
            let title = text.tf("config.addPluginNamed", &[("name", &name)]);
            let size = vec2(0.0, 40.0);
            ui.vertical_centered(|ui| {
                if button(ui, Kind::Secondary, Some(icon::PLUS), &title, size).clicked() {
                    added = Some(Entry::missing(name, None));
                }
            });
        }
    } else {
        let size = ui.available_size() - vec2(SCROLL, 0.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let mut ui = card(ui, rect, vec2(20.0, 8.0));
        ui.spacing_mut().item_spacing.y = 0.0;
        let total = shown.len();
        scroll("config-plugins").show_rows(&mut ui, PLUGIN_ROW, total, |ui, range| {
            for index in range {
                plugin(ui, shown[index], index, &mut view.wanted, text);
            }
        });
    }
    if let Some(entry) = added {
        entry.set(&mut view.wanted, Some(true));
        entries.insert(0, entry);
    }
    view.plugins = Some(Ok(entries));
}

fn plugin(
    ui: &mut Ui,
    entry: &Entry,
    index: usize,
    wanted: &mut BTreeMap<String, Option<bool>>,
    text: &I18n,
) {
    let width = ui.available_width();
    let (_, rect) = ui.allocate_space(vec2(width, PLUGIN_ROW));
    if index > 0 {
        let line = Stroke::new(1.0, theme::LINE);
        ui.painter().hline(rect.x_range(), rect.top(), line);
    }
    let rect = rect.with_max_x(rect.right() - 8.0);
    let anchor = Align2::LEFT_CENTER;
    let y = rect.center().y;
    let changed = wanted.contains_key(&entry.name);
    let badge = entry.badge.map(|badge| text.t(badge));
    let project = entry.project.then(|| text.t("config.project"));
    let badges: Vec<_> = project.into_iter().chain(badge).collect();
    let space = rect.width() - if entry.known { 76.0 } else { 112.0 };
    let medium = font(theme::BODY, Weight::Medium);
    let at = pos2(rect.left(), y - 10.0);
    let free = space - badges.len() as f32 * 104.0;
    let shown = text_at(ui, at, anchor, &entry.title, medium, theme::TEXT, free);
    let mut left = shown.right() + 10.0;
    for badge in badges {
        let (small, color) = (font(12.0, Weight::Regular), theme::TEXT_MID);
        let shown = galley(ui, badge, small, color, 84.0);
        let size = vec2(shown.size().x + 14.0, 20.0);
        let place = Rect::from_min_size(pos2(left, y - 20.0), size);
        ui.painter().rect_filled(place, 6, theme::RAISED);
        let at = place.center() - shown.size() / 2.0;
        ui.painter().galley(at, shown, color);
        left = place.right() + 6.0;
    }
    let (detail, color) = if entry.known {
        (entry.detail.as_str(), theme::TEXT_MUTED)
    } else {
        (text.t("config.pluginMissing"), theme::FAVORITE)
    };
    let at = pos2(rect.left(), y + 11.0);
    let small = font(theme::SMALL, Weight::Regular);
    text_at(ui, at, anchor, detail, small, color, space);
    let words = Rect::from_min_size(rect.min, vec2(space, rect.height()));
    let id = Id::unique(("plugin", &entry.name));
    let state = if changed {
        text.t("config.notSaved")
    } else {
        ""
    };
    let name = joined([&entry.title, detail, state]);
    let response = ui.interact(words, id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
    response.on_hover_ui(|ui| {
        ui.set_max_width(420.0);
        label(ui, &entry.name, theme::SMALL, Weight::Medium, theme::TEXT);
        let detail = RichText::new(detail).size(theme::SMALL);
        ui.add(Label::new(detail.color(theme::TEXT_MID)).wrap());
    });
    if changed {
        let dot = pos2(rect.right() - 56.0, y);
        ui.painter().circle_filled(dot, 4.0, theme::FAVORITE);
    }
    let place = Rect::from_min_size(pos2(rect.right() - 40.0, y - 11.0), vec2(40.0, 22.0));
    let builder = UiBuilder::new().id_salt(&entry.name).max_rect(place);
    let mut on = entry.on(wanted);
    if toggle(&mut ui.new_child(builder), &mut on, &entry.title).changed() {
        entry.set(wanted, Some(on));
    }
    if !entry.known {
        let center = pos2(rect.right() - 84.0, y);
        let place = Rect::from_center_size(center, Vec2::splat(30.0));
        let name = text.tf("config.deleteNamed", &[("name", &entry.name)]);
        let color = theme::TEXT_MUTED;
        let id = id.with("remove");
        if icon_button_at(ui, place, id, icon::TRASH, &name, color).clicked() {
            entry.set(wanted, None);
        }
    }
}

#[cfg(test)]
impl View {
    pub fn demo(files: &[&str], docs: Vec<(&str, ConfigFile, Ini)>, plugins: Vec<Plugin>) -> Self {
        let names = files.iter().map(|name| name.to_string()).collect();
        let docs = docs.into_iter().map(|(name, file, ini)| {
            let doc = Doc {
                ini,
                ..Doc::new(file)
            };
            (name.to_string(), Ok(doc))
        });
        Self {
            files: Some(Ok(names)),
            shown: Some(ENGINE_FILE.into()),
            docs: docs.collect(),
            plugins: Some(Ok(plugins.into_iter().map(Entry::new).collect())),
            ..Self::default()
        }
    }

    pub fn show_raw(&mut self, search: &str) {
        self.raw = Some(String::new());
        self.reset_raw();
        self.search = search.into();
        self.found = self.raw.as_ref().and_then(|raw| raw.find(search)).unwrap() + search.len();
    }

    pub fn show_conflict(&mut self) {
        self.raw = None;
        self.search.clear();
        self.doc().unwrap().conflict = true;
    }

    pub fn show_plugins(&mut self, changed: &str) {
        self.open(None);
        self.wanted.insert(changed.into(), Some(false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_changed_lines() {
        let old = Ini::parse("[A]\nx=1\n+p=1\n+p=1\n\n[B]\nx=1\n");
        let check = |text: &str, lines: &[usize], count| {
            let (added, total) = changes(&old, &Ini::parse(text));
            let mut added: Vec<_> = added.into_iter().collect();
            added.sort_unstable();
            assert_eq!((added.as_slice(), total), (lines, count), "{text}");
        };
        check("[A]\nx=2\n+p=1\n+p=1\n\n[B]\nx=1\n", &[1], 1);
        check("[A]\nx=1\n+p=1\n\n[B]\nx=1\n", &[], 1);
        check("[A]\nx=1\n+p=1\n+p=1\n\n[B]\nx=1\ny=2\nz=3\n", &[7, 8], 2);
        check("[A]\nx=1\n+p=1\n+p=1\n[B]\nx=1\n", &[], 1);
    }
}
