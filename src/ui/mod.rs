mod board;
mod config;
mod desktop;
mod detail;
mod dialogs;
mod engines;
mod format;
mod history;
mod market;
mod projects;
mod settings;
mod state;
#[cfg(test)]
mod tests;
mod theme;
mod thumbs;
mod updates;
mod widgets;

pub use desktop::{attach_console, run};

use crate::{
    Code, Error,
    detect::{
        Engine, Locations, Project, ProjectInput, Scanner, SourceStatus, scan_engines,
        scan_projects,
    },
    git,
    i18n::I18n,
    jobs::{Control, Job},
    paths,
    projects::{cached_size, folder_size, measure_size},
    store::{CONFIG, Store},
    update,
};
use eframe::egui::{
    self, Align, Align2, Area, Color32, Context, CursorIcon, Frame, Id, Key, Layout, Margin,
    Modifiers, Order, Panel, Pos2, ProgressBar, Rect, ResizeDirection, Response, Role, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, ViewportCommand, WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;
use state::{Data, Item, Prelude, Reply, ScanCache, Settings, Writer, size_key};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use theme::{Weight, font};
use widgets::{Kind, button, focus_ring, icon_at, icon_button, icon_button_at, label, text_at};

const WIDE: f32 = 1180.0;
const SCROLL: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Screen {
    Projects,
    Engines,
    Market,
    Settings,
    Board,
    History,
    Config,
}

impl Screen {
    fn of_project(self) -> bool {
        matches!(self, Self::Board | Self::History | Self::Config)
    }

    const MENU: [(Self, &'static str, &'static str); 3] = [
        (Self::Projects, icon::SQUARES_FOUR, "sidebar.projects"),
        (Self::Engines, icon::VECTOR_THREE, "sidebar.engines"),
        (Self::Market, icon::CUBE, "sidebar.marketplace"),
    ];

    fn count(self, app: &App) -> Option<usize> {
        match self {
            Self::Projects => Some(app.projects.len()),
            Self::Engines => Some(app.engines.len()),
            Self::Market => Some(app.market.waiting()).filter(|count| *count > 0),
            _ => None,
        }
    }

    fn show(self, app: &mut App, ui: &mut Ui) {
        match self {
            Self::Projects => projects::show(app, ui),
            Self::Engines => engines::show(app, ui),
            Self::Market => market::show(app, ui),
            Self::Settings => settings::show(app, ui),
            Self::Board => board::show(app, ui),
            Self::History => history::show(app, ui),
            Self::Config => config::show(app, ui),
        }
    }
}

type Done = Box<dyn FnOnce(&mut App) + Send>;

fn done(work: impl FnOnce(&mut App) + Send + 'static) -> Result<Done, Error> {
    Ok(Box::new(work))
}

struct Task {
    key: String,
    label: Option<String>,
    job: Job<Done>,
    cancelled: bool,
}

impl Task {
    fn must_finish(&self) -> bool {
        self.label.is_some() || self.key == config::SAVING
    }
}

type Offer = (&'static str, Done);

struct Notice {
    text: String,
    detail: String,
    error: bool,
    until: f64,
    action: Option<Offer>,
}

#[derive(Clone)]
struct Environment {
    locations: fn() -> Locations,
    scan: bool,
    custom_frame: bool,
}

struct App {
    ctx: Context,
    store: Arc<Store>,
    environment: Environment,
    text: Arc<I18n>,
    settings: Settings,
    data: Data,
    projects: Arc<Vec<Item>>,
    engines: Arc<Vec<Engine>>,
    engine_sizes: BTreeMap<String, u64>,
    engine_sources: Arc<Mutex<Vec<SourceStatus>>>,
    project_scan: Scanner<Project>,
    engine_scan: Scanner<Engine>,
    scans: u64,
    scanning: bool,
    growing: bool,
    scan_errors: Vec<Error>,
    scanned_at: f64,
    git: HashMap<String, Result<git::Status, Error>>,
    tasks: Vec<Task>,
    notices: Vec<Notice>,
    damaged: BTreeSet<String>,
    writer: Writer,
    thumbs: thumbs::Thumbs,
    screen: Screen,
    project: Option<Item>,
    history: history::View,
    config: config::View,
    market: market::Market,
    updates: updates::View,
    view: projects::View,
    engine: Option<PathBuf>,
    focus_search: bool,
    focused: bool,
    sheet: bool,
    sections: settings::Sections,
    dialog: Option<dialogs::Dialog>,
    asks: VecDeque<dialogs::Ask>,
    pick: Option<desktop::Pick>,
    tray: Option<desktop::Tray>,
    quitting: bool,
    first_frame: Option<PathBuf>,
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as f64
}

impl App {
    fn new(ctx: &Context, store: Arc<Store>, prelude: Prelude, environment: Environment) -> Self {
        let Prelude {
            settings,
            cache,
            data,
        } = prelude;
        theme::install_fonts(ctx);
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        let items = |projects: &[Project]| projects.iter().cloned().map(Item::new).collect();
        let mut app = Self {
            ctx: ctx.clone(),
            text: Arc::new(I18n::new(&language(&settings))),
            projects: Arc::new(items(&cache.projects)),
            engines: Arc::new(cache.engines.clone()),
            engine_sizes: cache.engine_sizes,
            engine_sources: Arc::default(),
            project_scan: Scanner::new(cache.projects, |project| paths::key(&project.path)),
            engine_scan: Scanner::new(cache.engines, |engine| paths::key(&engine.path)),
            scans: 0,
            scanning: false,
            growing: false,
            scan_errors: Vec::new(),
            scanned_at: cache.scanned_at,
            git: HashMap::new(),
            tasks: Vec::new(),
            notices: Vec::new(),
            damaged: BTreeSet::new(),
            writer: Writer::new(store.clone(), ctx.clone()),
            thumbs: thumbs::Thumbs::new(ctx),
            screen: Screen::Projects,
            project: None,
            history: history::View::default(),
            config: config::View::default(),
            market: market::Market::default(),
            updates: updates::View::default(),
            view: projects::View::default(),
            engine: None,
            focus_search: false,
            focused: false,
            sheet: false,
            sections: settings::Sections::default(),
            dialog: None,
            asks: VecDeque::new(),
            pick: None,
            tray: None,
            quitting: false,
            first_frame: None,
            settings,
            data,
            store,
            environment,
        };
        app.apply_look();
        for error in app.data.errors.clone() {
            app.fail(&error);
        }
        if app.environment.scan {
            app.writer.write(Store::sync_hidden);
            app.rescan();
        }
        app
    }

    fn t(&self, key: &str) -> String {
        self.text.t(key).to_string()
    }

    fn apply_look(&self) {
        let settings = &self.settings;
        theme::apply(
            &self.ctx,
            theme::accent(&settings.accent),
            settings.reduce_motion,
        );
        self.ctx
            .set_zoom_factor([1.0, 1.1, 1.2][usize::from(settings.font_size.min(2))]);
    }

    fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings == before {
            return;
        }
        if self.settings.language != before.language {
            self.text = Arc::new(I18n::new(&language(&self.settings)));
            if let Some(tray) = &self.tray {
                tray.translate(&self.text);
            }
        }
        self.apply_look();
        self.writer.save_settings(&self.settings);
    }

    fn notify(&mut self, text: String, detail: String, error: bool) {
        self.notify_with(text, detail, error, None);
    }

    fn notify_with(&mut self, text: String, detail: String, error: bool, action: Option<Offer>) {
        let seconds = match (&action, error) {
            (Some(_), _) => f64::INFINITY,
            (None, true) => 20.0,
            (None, false) => 6.0,
        };
        self.notices
            .retain(|notice| (&notice.text, &notice.detail) != (&text, &detail));
        if self.notices.len() >= 3 {
            let plain = |notice: &Notice| notice.action.is_none();
            let oldest = self.notices.iter().position(plain);
            self.notices.remove(oldest.unwrap_or(0));
        }
        self.notices.push(Notice {
            text,
            detail,
            error,
            until: now() + seconds * 1000.0,
            action,
        });
        self.ctx.request_repaint();
    }

    fn offer_aside(&mut self, text: String, name: String) {
        self.damaged.insert(name);
        self.notices.retain(|notice| notice.text != text);
        let mut lines: Vec<_> = self.damaged.iter().cloned().collect();
        lines.push(self.t("data.setAsideDesc"));
        let action: Done = Box::new(Self::set_aside);
        let action = Some(("data.setAside", action));
        self.notify_with(text, lines.join("\n"), true, action);
    }

    fn set_aside(&mut self) {
        let names = std::mem::take(&mut self.damaged);
        let store = self.store.clone();
        self.start("set-aside", None, move |_| {
            let mut kept = Vec::new();
            for name in names {
                kept.extend(store.set_aside(&name)?);
            }
            done(move |app| {
                let names = kept.iter().filter_map(|path| path.file_name());
                let names: Vec<_> = names.map(|name| name.to_string_lossy()).collect();
                let message = app.t("data.setAsideDone");
                app.notify(message, names.join("\n"), false);
                app.writer.reload();
                if app.environment.scan {
                    app.rescan();
                }
            })
        });
    }

    fn fail(&mut self, error: &Error) {
        let text = self.t(&error.code.key());
        if error.code == Code::StoreCorrupt
            && let Some(name) = error.path.file_name()
        {
            return self.offer_aside(text, name.to_string_lossy().into_owned());
        }
        if error.code == Code::Cancelled {
            self.notify(text, String::new(), false);
        } else {
            self.notify(text, error.path.display().to_string(), true);
        }
    }

    fn start(
        &mut self,
        key: impl Into<String>,
        label: Option<String>,
        work: impl FnOnce(&Control) -> Result<Done, Error> + Send + 'static,
    ) {
        let ctx = self.ctx.clone();
        self.tasks.push(Task {
            key: key.into(),
            label,
            job: Job::start(move |control| {
                let result = work(control);
                ctx.request_repaint();
                result
            }),
            cancelled: false,
        });
        self.ctx.request_repaint();
    }

    fn quietly(&mut self, work: impl FnOnce(&Store) -> Result<(), Error> + Send + 'static) {
        let store = self.store.clone();
        self.start("quiet", None, move |_| {
            work(&store)?;
            done(|_| {})
        });
    }

    fn change_list(&mut self, work: impl FnOnce(&Store) -> Result<(), Error> + Send + 'static) {
        let store = self.store.clone();
        self.start("list", None, move |_| {
            work(&store)?;
            done(Self::rescan)
        });
    }

    fn running(&self, key: &str) -> bool {
        self.tasks.iter().any(|task| task.key == key)
    }

    fn rescan(&mut self) {
        self.scans += 1;
        self.scanning = true;
        self.growing = self.projects.is_empty() || self.engines.is_empty();
        self.scan_errors.clear();
        let signature = self.scans.to_string();
        let locations = self.environment.locations;
        let store = self.store.clone();
        self.project_scan
            .request(&signature, true, move |reporter| {
                let input = ProjectInput::load(&store);
                let scan = scan_projects(&locations(), &input, reporter);
                let mut errors = scan.errors;
                errors.extend(scan.sources.into_iter().flat_map(|source| source.errors));
                (scan.projects, errors)
            });
        let store = self.store.clone();
        let sources = self.engine_sources.clone();
        self.engine_scan.request(&signature, true, move |reporter| {
            let mut errors = Vec::new();
            let config = store.read(&CONFIG).unwrap_or_else(|error| {
                errors.push(error);
                Default::default()
            });
            let folders: Vec<_> = config.engine_paths.iter().map(PathBuf::from).collect();
            let scan = scan_engines(&locations(), &folders, reporter);
            if !scan.cancelled && errors.is_empty() {
                let found: Vec<_> = scan.engines.iter().map(|engine| &engine.path).collect();
                errors.extend(store.remember_engines(&found).err());
            }
            errors.extend(
                scan.sources
                    .iter()
                    .flat_map(|source| source.errors.iter().cloned()),
            );
            *sources.lock().unwrap_or_else(PoisonError::into_inner) = scan.sources;
            (scan.engines, errors)
        });
        self.ctx.request_repaint();
    }

    fn poll_scan(&mut self) {
        if !self.scanning {
            return;
        }
        let projects = self.project_scan.poll();
        let engines = self.engine_scan.poll();
        let finished = !projects.scanning && !engines.scanning;
        if finished || self.growing && projects.items.len() != self.projects.len() {
            self.projects = Arc::new(projects.items.iter().cloned().map(Item::new).collect());
        }
        if finished || self.growing && engines.items.len() != self.engines.len() {
            self.engines = Arc::new(engines.items.clone());
        }
        if !finished {
            return;
        }
        self.scanning = false;
        self.scan_errors = projects.errors.clone();
        for error in &engines.errors {
            if !self.scan_errors.contains(error) {
                self.scan_errors.push(error.clone());
            }
        }
        self.scanned_at = now();
        self.git.clear();
        if self.scans > 1 {
            self.thumbs.reload();
        }
        self.writer.reload();
        self.save_cache();
        self.measure_projects();
    }

    fn save_cache(&mut self) {
        let damaged = [Code::StoreRead, Code::StoreCorrupt, Code::ScanFailed];
        if self
            .scan_errors
            .iter()
            .any(|error| damaged.contains(&error.code))
        {
            return;
        }
        self.writer.save_cache(ScanCache {
            scanned_at: self.scanned_at,
            projects: self
                .projects
                .iter()
                .map(|item| item.project.clone())
                .collect(),
            engines: self.engines.to_vec(),
            engine_sizes: self.engine_sizes.clone(),
        });
    }

    fn measure_projects(&mut self) {
        if self.running("sizes") {
            return;
        }
        let paths: Vec<_> = self.projects.iter().map(|item| item.path.clone()).collect();
        let store = self.store.clone();
        self.start("sizes", None, move |control| {
            for path in paths {
                if cached_size(&store, &path)?.is_none() {
                    match measure_size(&store, &path, control) {
                        Err(error) if error.code == Code::NotProject => {}
                        other => drop(other?),
                    }
                }
            }
            done(|app| {
                app.writer.reload();
                app.measure_engines();
            })
        });
    }

    fn measure_engines(&mut self) {
        let missing: Vec<_> = self
            .engines
            .iter()
            .filter(|engine| !self.engine_sizes.contains_key(&size_key(engine)))
            .map(|engine| (size_key(engine), engine.path.clone()))
            .collect();
        if missing.is_empty() {
            return;
        }
        self.start("sizes", None, move |control| {
            let mut sizes = Vec::new();
            for (key, path) in missing {
                sizes.push((key, folder_size(&path, control)?));
            }
            done(move |app| {
                app.engine_sizes.extend(sizes);
                app.save_cache();
            })
        });
    }

    fn load_git(&mut self, item: &Item) {
        if !self.settings.git
            || !self.environment.scan
            || self.git.contains_key(&item.key)
            || self.running("git")
        {
            return;
        }
        let (key, path) = (item.key.clone(), item.project.path.clone());
        self.start("git", None, move |_| {
            let status = git::status(&path);
            done(move |app| {
                app.git.insert(key, status);
            })
        });
    }

    fn update(&mut self) {
        self.poll_scan();
        let mut index = 0;
        while index < self.tasks.len() {
            match self.tasks[index].job.poll() {
                Some(result) => {
                    self.tasks.remove(index);
                    match result {
                        Ok(finish) => finish(self),
                        Err(error) if self.quitting && error.code == Code::Cancelled => {}
                        Err(error) => self.fail(&error),
                    }
                }
                None => index += 1,
            }
        }
        while let Some(reply) = self.writer.poll() {
            match reply {
                Reply::Loaded(_, data) => {
                    let before = std::mem::replace(&mut self.data, *data);
                    if self.data.errors != before.errors {
                        for error in self.data.errors.clone() {
                            self.fail(&error);
                        }
                    }
                }
                Reply::Failed(error) => {
                    self.fail(&error);
                    self.writer.reload();
                }
            }
        }
        self.poll_downloads();
        self.thumbs.poll(&self.ctx);
        let time = now();
        self.notices.retain(|notice| notice.until > time);
        let next = self
            .notices
            .iter()
            .map(|notice| notice.until - time)
            .fold(f64::INFINITY, f64::min);
        if next.is_finite() {
            let wait = Duration::from_millis(next as u64 + 20);
            self.ctx.request_repaint_after(wait);
        }
        if self.scanning || !self.tasks.is_empty() {
            self.ctx.request_repaint_after(Duration::from_millis(100));
        }
        let busy = self.market.working() || self.tasks.iter().any(Task::must_finish);
        if self.quitting && !busy {
            if let Some(file) = self.updates.install.take()
                && let Err(error) = update::install(&file)
            {
                self.quitting = false;
                return self.fail(&error);
            }
            self.writer.finish();
            self.ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn quit(&mut self) {
        self.quitting = true;
        self.project_scan.cancel();
        self.engine_scan.cancel();
        self.scanning = false;
        self.market.stop();
        for task in &mut self.tasks {
            task.job.cancel();
            task.cancelled = true;
        }
        self.ctx.request_repaint();
    }

    fn go(&mut self, screen: Screen) {
        self.leave(move |app| app.enter(screen));
    }

    fn enter(&mut self, screen: Screen) {
        if self.screen == Screen::Market {
            self.leave_market();
        }
        self.screen = screen;
        self.sheet = false;
        self.history = history::View::default();
        self.close_config();
        if screen == Screen::Market {
            self.load_market();
        }
    }

    fn open_page(&mut self, screen: Screen, item: &Item) {
        let item = item.clone();
        self.leave(move |app| {
            app.enter(screen);
            app.project = Some(item.clone());
        });
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        ui.painter().vline(
            rect.right() - 0.5,
            rect.y_range(),
            Stroke::new(1.0, theme::LINE),
        );
        let tile = Rect::from_min_size(rect.min + vec2(20.0, 26.0), vec2(36.0, 36.0));
        let line = Stroke::new(1.5, theme::TEXT);
        ui.painter().rect_stroke(tile, 9, line, StrokeKind::Inside);
        ui.painter().text(
            tile.center(),
            Align2::CENTER_CENTER,
            "U",
            font(21.0, Weight::Bold),
            theme::TEXT,
        );
        ui.painter().text(
            pos2(rect.left() + 68.0, tile.center().y),
            Align2::LEFT_CENTER,
            "UnrealHub",
            font(17.0, Weight::Semibold),
            theme::TEXT,
        );

        let row = |top: f32, height: f32| {
            Rect::from_min_size(
                pos2(rect.left() + 12.0, top),
                vec2(rect.width() - 24.0, height),
            )
        };
        let mut top = rect.top() + 92.0;
        for (screen, icon, key) in Screen::MENU {
            let name = self.t(key);
            let count = screen.count(self);
            if nav_item(
                ui,
                row(top, 42.0),
                icon,
                &name,
                count,
                self.screen == screen || screen == Screen::Projects && self.screen.of_project(),
            )
            .clicked()
            {
                self.go(screen);
            }
            top += 46.0;
        }
        let bottom = rect.bottom() - 104.0;
        if self.screen == Screen::Projects {
            let space = Rect::from_min_max(
                pos2(rect.left(), top + 8.0),
                pos2(rect.right() - 1.0, bottom - 4.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(space), |ui| {
                projects::filters(self, ui);
            });
        }

        let line = Rect::from_min_size(
            pos2(rect.left() + 20.0, bottom),
            vec2(rect.width() - 40.0, 1.0),
        );
        ui.painter().rect_filled(line, 0, theme::LINE);
        let status = if self.scanning {
            self.t("scan.running")
        } else if self.scanned_at > 0.0 {
            let time = format::clock(self.scanned_at);
            self.text.tf("scan.last", &[("time", &time)])
        } else {
            self.t("scan.refresh")
        };
        let area = row(bottom + 6.0, 32.0);
        let response = ui.interact(area, Id::unique("rescan"), Sense::click());
        let name = self.t("scan.refresh");
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        if response.hovered() {
            ui.painter().rect_filled(area, 8, theme::RAISED);
        }
        let y = area.center().y;
        icon_at(
            ui,
            pos2(area.left() + 24.0, y),
            icon::ARROWS_CLOCKWISE,
            16.0,
            theme::TEXT_MUTED,
        );
        text_at(
            ui,
            pos2(area.left() + 42.0, y),
            Align2::LEFT_CENTER,
            &status,
            font(theme::SMALL, Weight::Regular),
            theme::TEXT_MUTED,
            area.width() - 50.0,
        );
        focus_ring(ui, &response, 8);
        let response = response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{name} (F5)"));
        if response.clicked() && !self.scanning {
            self.rescan();
        }
        let name = self.t("sidebar.settings");
        let selected = self.screen == Screen::Settings;
        let area = row(rect.bottom() - 62.0, 42.0);
        if nav_item(ui, area, icon::GEAR, &name, None, selected).clicked() {
            self.go(Screen::Settings);
        }
    }

    fn side(&mut self, ui: &mut Ui, content: impl FnOnce(&mut Self, &mut Ui)) {
        let frame = Frame::new().fill(theme::PANEL);
        if self.wide() {
            Panel::right("detail")
                .exact_size(theme::DETAIL_WIDTH)
                .resizable(false)
                .show_separator_line(false)
                .frame(frame)
                .show(ui, |ui| {
                    let rect = ui.max_rect();
                    ui.painter()
                        .vline(rect.left(), rect.y_range(), Stroke::new(1.0, theme::LINE));
                    content(self, ui);
                });
            return;
        }
        if !self.sheet {
            return;
        }
        let window = self.ctx.content_rect();
        let width = theme::DETAIL_WIDTH.min(window.width() - 48.0);
        let close = self.t("common.close");
        Area::new(Id::unique("sheet-back"))
            .order(Order::Middle)
            .fixed_pos(window.min)
            .show(&self.ctx.clone(), |ui| {
                let (rect, response) = ui.allocate_exact_size(window.size(), Sense::click());
                ui.painter()
                    .rect_filled(rect, 0, Color32::from_black_alpha(140));
                if response.clicked() {
                    self.sheet = false;
                }
            });
        let sheet = Rect::from_min_max(pos2(window.right() - width, window.top()), window.max);
        let area = Area::new(Id::unique("sheet"))
            .order(Order::Middle)
            .fixed_pos(sheet.min)
            .show(&self.ctx.clone(), |ui| {
                ui.set_min_size(sheet.size());
                ui.set_max_size(sheet.size());
                ui.set_clip_rect(sheet);
                ui.painter().rect_filled(sheet, 0, theme::PANEL);
                content(self, &mut ui.new_child(UiBuilder::new().max_rect(sheet)));
                let place = Rect::from_min_size(sheet.min + vec2(12.0, 10.0), vec2(32.0, 32.0));
                ui.painter()
                    .rect_filled(place, 8, Color32::from_black_alpha(190));
                icon_button_at(
                    ui,
                    place,
                    Id::unique("sheet-close"),
                    icon::X,
                    &close,
                    theme::TEXT,
                )
                .clicked()
            });
        self.ctx.move_to_top(area.response.layer_id);
        if area.inner {
            self.sheet = false;
        }
    }

    fn wide(&self) -> bool {
        self.ctx.content_rect().width() >= WIDE
    }

    fn page_margin(&self) -> i8 {
        if self.wide() { 32 } else { 24 }
    }

    fn shortcuts(&mut self, ui: &Ui) {
        if self.dialog.is_some() {
            return;
        }
        let pressed = |modifiers: Modifiers, key: Key| {
            ui.input_mut(|input| input.consume_key(modifiers, key))
        };
        if pressed(Modifiers::COMMAND, Key::F) || pressed(Modifiers::COMMAND, Key::K) {
            match self.screen {
                Screen::History => self.history.focus = true,
                Screen::Config => self.config.focus = true,
                Screen::Market => self.market.focus_search(),
                _ => {
                    self.go(Screen::Projects);
                    self.focus_search = true;
                }
            }
        }
        if pressed(Modifiers::NONE, Key::F5) {
            match (self.screen, self.project.clone()) {
                (Screen::History, Some(item)) => self.refresh_git(&item.key),
                (Screen::Config, _) => self.go(Screen::Config),
                (Screen::Market, _) => self.refresh_market(),
                _ if !self.scanning => self.rescan(),
                _ => {}
            }
        }
        let free =
            !egui::Popup::is_any_open(&self.ctx) && !egui::DragAndDrop::has_any_payload(&self.ctx);
        if free && self.sheet && pressed(Modifiers::NONE, Key::Escape) {
            self.sheet = false;
        }
        let free = free && !self.focused && self.screen.of_project();
        if free && pressed(Modifiers::NONE, Key::Escape) {
            self.go(Screen::Projects);
        }
    }

    fn drop_files(&mut self, ui: &Ui) {
        let (hovering, dropped) = ui.input(|input| {
            let dropped: Vec<PathBuf> = input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect();
            (!input.raw.hovered_files.is_empty(), dropped)
        });
        for path in dropped {
            self.add_project(path);
        }
        if hovering {
            let window = self.ctx.content_rect();
            let painter = self.ctx.layer_painter(egui::LayerId::new(
                Order::Foreground,
                Id::unique("drop-target"),
            ));
            painter.rect_filled(window, 0, Color32::from_black_alpha(190));
            painter.rect_stroke(
                window.shrink(16.0),
                theme::RADIUS_CARD,
                ui.visuals().selection.stroke,
                StrokeKind::Inside,
            );
            painter.text(
                window.center(),
                Align2::CENTER_CENTER,
                self.text.t("projects.dragDrop"),
                font(24.0, Weight::Semibold),
                theme::TEXT,
            );
        }
    }

    fn add_project(&mut self, path: PathBuf) {
        self.change_list(move |store| store.add_project(&path).map(drop));
    }

    fn messages(&mut self) {
        if self.notices.is_empty() && !self.tasks.iter().any(|task| task.label.is_some()) {
            return;
        }
        let text = self.text.clone();
        let frame = Frame::new()
            .fill(theme::RAISED)
            .stroke(Stroke::new(1.0, theme::CONTROL_LINE))
            .corner_radius(12)
            .shadow(self.ctx.global_style().visuals.popup_shadow)
            .inner_margin(Margin::symmetric(14, 10));
        let mut closed = None;
        let mut accepted = false;
        let lift = if self.config.unsaved() > 0 {
            config::BAR
        } else {
            0.0
        };
        Area::new(Id::unique("messages"))
            .order(Order::Foreground)
            .anchor(
                Align2::LEFT_BOTTOM,
                vec2(theme::SIDEBAR_WIDTH + 16.0, -16.0 - lift),
            )
            .show(&self.ctx.clone(), |ui| {
                ui.set_width(380.0);
                for task in &mut self.tasks {
                    let Some(name) = &task.label else { continue };
                    let progress = task.job.progress();
                    frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width() - 100.0);
                                label(ui, name, theme::BODY, Weight::Medium, theme::TEXT);
                                let state = if task.cancelled {
                                    text.t("common.cancelling").to_string()
                                } else if progress.total > 0 {
                                    let share = progress.done as f32 / progress.total as f32;
                                    ui.add(
                                        ProgressBar::new(share)
                                            .desired_height(6.0)
                                            .fill(ui.visuals().selection.stroke.color),
                                    );
                                    let percent = (share.min(1.0) * 100.0) as u32;
                                    text.tf("common.percent", &[("value", &percent)])
                                } else if progress.done > 0 {
                                    text.tf("common.filesChecked", &[("count", &progress.done)])
                                } else {
                                    text.t("common.working").to_string()
                                };
                                label(ui, &state, theme::SMALL, Weight::Regular, theme::TEXT_MID);
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_enabled_ui(!task.cancelled, |ui| {
                                    let name = text.t("config.cancel");
                                    if button(ui, Kind::Secondary, None, name, vec2(0.0, 34.0))
                                        .clicked()
                                    {
                                        task.job.cancel();
                                        task.cancelled = true;
                                    }
                                });
                            });
                        });
                    });
                }
                for (index, notice) in self.notices.iter().enumerate() {
                    frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (icon, color) = if notice.error {
                                (icon::WARNING, theme::DANGER_TEXT)
                            } else {
                                (icon::CHECK_CIRCLE, theme::SUCCESS)
                            };
                            ui.label(
                                egui::RichText::new(icon)
                                    .font(font(20.0, Weight::Icon))
                                    .color(color),
                            );
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width() - 40.0);
                                label(ui, &notice.text, theme::BODY, Weight::Medium, theme::TEXT);
                                if !notice.detail.is_empty() {
                                    label(
                                        ui,
                                        &notice.detail,
                                        theme::SMALL,
                                        Weight::Regular,
                                        theme::TEXT_MID,
                                    );
                                }
                                if let Some((name, _)) = notice.action {
                                    let name = text.t(name);
                                    let size = vec2(0.0, 34.0);
                                    if button(ui, Kind::Primary, None, name, size).clicked() {
                                        closed = Some(index);
                                        accepted = true;
                                    }
                                }
                            });
                            let name = text.t("common.close");
                            let size = vec2(30.0, 30.0);
                            if icon_button(ui, icon::X, name, size, Color32::TRANSPARENT).clicked()
                            {
                                closed = Some(index);
                            }
                        });
                    });
                }
            });
        if let Some(index) = closed
            && let Some((_, action)) = self.notices.remove(index).action
            && accepted
        {
            action(self);
        }
    }

    fn window_controls(&mut self) {
        if !self.environment.custom_frame {
            return;
        }
        let maximized = self
            .ctx
            .input(|input| input.viewport().maximized.unwrap_or(false));
        let text = self.text.clone();
        let close = if self.tray.is_some() {
            "common.closeToTray"
        } else {
            "common.close"
        };
        let ctx = self.ctx.clone();
        Area::new(Id::unique("window-controls"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_TOP, vec2(-8.0, 10.0))
            .show(&ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(2, 6, 23, 180))
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let size = vec2(38.0, 28.0);
                            let control = |ui: &mut Ui, icon, key, command| {
                                let name = text.t(key);
                                if icon_button(ui, icon, name, size, Color32::TRANSPARENT).clicked()
                                {
                                    ctx.send_viewport_cmd(command);
                                }
                            };
                            let minimize = ViewportCommand::Minimized(true);
                            control(ui, icon::MINUS, "common.minimize", minimize);
                            let (shape, key) = if maximized {
                                (icon::COPY_SIMPLE, "common.restore")
                            } else {
                                (icon::SQUARE, "common.maximize")
                            };
                            let resize = ViewportCommand::Maximized(!maximized);
                            control(ui, shape, key, resize);
                            control(ui, icon::X, close, ViewportCommand::Close);
                        });
                    });
            });
        if !maximized {
            resize_edges(&ctx);
        }
    }

    fn drag_strip(&self, ui: &Ui) {
        if !self.environment.custom_frame {
            return;
        }
        let window = ui.max_rect();
        let strip = Rect::from_min_size(window.min, vec2(window.width(), 44.0));
        let response = ui.interact(strip, Id::unique("drag-strip"), Sense::drag());
        let twice = ui.input(|input| {
            let button = egui::PointerButton::Primary;
            input.pointer.button_double_clicked(button)
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pos| strip.contains(pos))
        });
        if twice && response.contains_pointer() {
            let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
            self.ctx
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if response.drag_started() {
            self.ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }

    fn draw(&mut self, ui: &mut Ui) {
        ui.painter().rect_filled(ui.max_rect(), 0, theme::BG);
        self.shortcuts(ui);
        self.drag_strip(ui);
        Panel::left("sidebar")
            .exact_size(theme::SIDEBAR_WIDTH)
            .resizable(false)
            .frame(Frame::new().fill(theme::SIDEBAR))
            .show(ui, |ui| self.sidebar(ui));
        self.screen.show(self, ui);
        self.messages();
        self.window_controls();
        dialogs::show(self);
        self.focused = ui.memory(|memory| memory.focused().is_some());
        self.drop_files(ui);
        if self.quitting {
            let message = self.t("common.finishing");
            egui::Modal::new(Id::unique("finishing")).show(&self.ctx.clone(), |ui| {
                label(ui, &message, theme::HEADING, Weight::Semibold, theme::TEXT);
            });
        }
    }
}

const ATLAS_WIDTH: usize = 4096;

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.update();
        desktop::events(self, ctx);
        if let Some(pick) = self.pick.take() {
            desktop::open(self, frame, pick);
        }
    }

    fn raw_input_hook(&mut self, _: &Context, input: &mut egui::RawInput) {
        input.max_texture_side = input.max_texture_side.map(|side| side.min(ATLAS_WIDTH));
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
        if let Some(file) = self.first_frame.take() {
            desktop::report_first_frame(file);
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.quit();
        for task in &mut self.tasks {
            if task.must_finish() {
                task.job.wait();
            }
        }
        self.market.wait();
        self.writer.finish();
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn language(settings: &Settings) -> String {
    settings
        .language
        .clone()
        .or_else(sys_locale::get_locale)
        .unwrap_or_default()
}

fn nav_item(
    ui: &Ui,
    rect: Rect,
    icon: &str,
    name: &str,
    count: Option<usize>,
    selected: bool,
) -> Response {
    let response = ui.interact(rect, Id::unique(("nav", icon)), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
    let accent = &ui.visuals().selection;
    let (text, icon_color) = if selected {
        ui.painter()
            .rect_filled(rect, theme::RADIUS_BUTTON, theme::RAISED);
        let bar =
            Rect::from_center_size(pos2(rect.right() - 6.5, rect.center().y), vec2(3.0, 18.0));
        ui.painter().rect_filled(bar, 1, accent.stroke.color);
        (theme::TEXT, ui.visuals().hyperlink_color)
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, theme::RADIUS_BUTTON, theme::CARD);
        (theme::TEXT, theme::TEXT_MID)
    } else {
        (theme::TEXT_MUTED, theme::TEXT_MUTED)
    };
    let y = rect.center().y;
    icon_at(ui, pos2(rect.left() + 26.0, y), icon, 20.0, icon_color);
    text_at(
        ui,
        pos2(rect.left() + 50.0, y),
        Align2::LEFT_CENTER,
        name,
        font(15.0, Weight::Medium),
        text,
        rect.width() - 100.0,
    );
    if let Some(count) = count {
        ui.painter().text(
            pos2(rect.right() - 20.0, y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            font(theme::SMALL, Weight::Regular),
            theme::TEXT_MUTED,
        );
    }
    focus_ring(ui, &response, theme::RADIUS_BUTTON);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn resize_edges(ctx: &Context) {
    let window = ctx.content_rect();
    let Some(pos) = ctx.input(|input| input.pointer.interact_pos()) else {
        return;
    };
    let Some((direction, cursor)) = edge(window, pos) else {
        return;
    };
    if ctx.input(|input| input.pointer.is_decidedly_dragging()) {
        return;
    }
    ctx.set_cursor_icon(cursor);
    if ctx.input(|input| input.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

fn edge(window: Rect, pos: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    const NEAR: f32 = 5.0;
    let west = pos.x <= window.left() + NEAR;
    let east = pos.x >= window.right() - NEAR;
    let north = pos.y <= window.top() + NEAR;
    let south = pos.y >= window.bottom() - NEAR;
    Some(match (north, south, west, east) {
        (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNwSe),
        (true, _, _, true) => (ResizeDirection::NorthEast, CursorIcon::ResizeNeSw),
        (_, true, true, _) => (ResizeDirection::SouthWest, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeNwSe),
        (true, ..) => (ResizeDirection::North, CursorIcon::ResizeVertical),
        (_, true, ..) => (ResizeDirection::South, CursorIcon::ResizeVertical),
        (_, _, true, _) => (ResizeDirection::West, CursorIcon::ResizeHorizontal),
        (_, _, _, true) => (ResizeDirection::East, CursorIcon::ResizeHorizontal),
        _ => return None,
    })
}

fn page(margin: i8, ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    Frame::new()
        .inner_margin(Margin {
            left: margin,
            right: margin - SCROLL as i8,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            content(ui);
        });
}

fn header(ui: &mut Ui, title: &str, count: &str, controls: impl FnOnce(&mut Ui)) {
    ui.add_space(52.0);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width() - SCROLL, 40.0), Sense::hover());
    let y = rect.center().y;
    let title_font = font(theme::TITLE, Weight::Bold);
    let anchor = Align2::LEFT_CENTER;
    let space = rect.width() * 0.5;
    let title_rect = text_at(
        ui,
        pos2(rect.left(), y),
        anchor,
        title,
        title_font,
        theme::TEXT,
        space,
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, title));
    let mut place = rect;
    place.min.x = title_rect.right() + 16.0;
    let builder = UiBuilder::new()
        .max_rect(place)
        .layout(Layout::right_to_left(Align::Center));
    let mut bar = ui.new_child(builder);
    bar.spacing_mut().item_spacing.x = 10.0;
    controls(&mut bar);
    let left = title_rect.right() + 20.0;
    let free = bar.cursor().right() - left - 4.0;
    let count_font = font(theme::BODY, Weight::Regular);
    let width = ui
        .painter()
        .layout_no_wrap(count.to_string(), count_font.clone(), theme::TEXT_MUTED)
        .size()
        .x;
    if width <= free {
        let at = pos2(left, y + 4.0);
        text_at(ui, at, anchor, count, count_font, theme::TEXT_MUTED, free);
    }
    ui.add_space(20.0);
}

fn project_header(
    ui: &mut Ui,
    text: &I18n,
    item: &Item,
    title: &str,
    controls: impl FnOnce(&mut Ui),
) -> bool {
    ui.add_space(52.0);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width() - SCROLL, 40.0), Sense::hover());
    let place = Rect::from_min_size(rect.min, vec2(40.0, 40.0));
    let line = Stroke::new(1.0, theme::LINE);
    let radius = theme::RADIUS_BUTTON;
    ui.painter()
        .rect(place, radius, theme::CARD, line, StrokeKind::Inside);
    let name = text.t("common.back");
    let id = Id::unique("back");
    let back = icon_button_at(ui, place, id, icon::CARET_LEFT, name, theme::TEXT);
    let mut place = rect;
    place.min.x += 56.0;
    let builder = UiBuilder::new()
        .max_rect(place)
        .layout(Layout::right_to_left(Align::Center));
    let mut bar = ui.new_child(builder);
    bar.spacing_mut().item_spacing.x = 10.0;
    controls(&mut bar);
    let space = bar.cursor().right() - place.left() - 8.0;
    let anchor = Align2::LEFT_CENTER;
    let at = place.min + vec2(0.0, 10.0);
    let title_font = font(24.0, Weight::Bold);
    text_at(ui, at, anchor, title, title_font, theme::TEXT, space);
    let at = place.min + vec2(0.0, 35.0);
    let small = font(theme::BODY, Weight::Regular);
    let name = &item.project.name;
    text_at(ui, at, anchor, name, small, theme::TEXT_MUTED, space);
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, format!("{title}, {name}")));
    ui.add_space(24.0);
    back.clicked()
}

fn scroll(id: &str) -> ScrollArea {
    ScrollArea::vertical().auto_shrink(false).id_salt(id)
}
