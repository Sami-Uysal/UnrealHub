use super::{
    App, Done, SCROLL, Screen,
    desktop::Pick,
    dialogs::{Ask, Body, Dialog, Outcome, buttons, entered, plain},
    done, format, page,
    projects::{CARD_TEXT, Line, card_image, cards, outline, plural, surface},
    scroll,
    theme::{self, Weight, font},
    widgets::{
        Kind as Style, Search, action_row, button, card_frame, choice, empty, fact, icon_button,
        input, label, menu_item, noted, picture, secret_input, segments, separator, text_at,
    },
};
use crate::{
    Code, Error,
    detect::{Locations, compare_versions},
    epic::{
        Account, Asset, Endpoints, Epic, InstallPlan, InstallTarget, Installed, Kind, Library,
        Listing, OnConflict, TokenStorage, VaultItem, VersionChoice, ask_code, discard_download,
        install, login_url, plan_install,
    },
    i18n::I18n,
    jobs::{Control, Job, Progress},
    launch, paths,
};
use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Frame, Id, Label, Layout, Margin, OpenUrl, Popup,
    ProgressBar, Rect, RichText, Role, Sense, Stroke, TextEdit, TextureHandle, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;
use std::{
    collections::HashMap,
    fmt::Display,
    mem,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const LOADING: &str = "store";
const SIGNING: &str = "store-sign-in";
const LIBRARY: &str = "store-library";
const LISTING: &str = "store-listing";
const VAULT: &str = "store-vault";
const CODE: &str = "store-code";
const FILES: usize = 6;
const KINDS: [(Kind, &str); 4] = [
    (Kind::AssetPack, "marketplace.kindAssetPack"),
    (Kind::CodePlugin, "marketplace.kindCodePlugin"),
    (Kind::CompleteProject, "marketplace.kindCompleteProject"),
    (Kind::Engine, "marketplace.kindEngine"),
];

#[derive(Clone, Copy, Default, PartialEq)]
enum Tab {
    #[default]
    Library,
    Vault,
    Downloads,
}

const TABS: [Tab; 3] = [Tab::Library, Tab::Vault, Tab::Downloads];

#[derive(Clone, Copy, Default, PartialEq)]
enum Order {
    #[default]
    Name,
    NameDown,
    Seller,
}

const ORDERS: [(Order, &str); 3] = [
    (Order::Name, "marketplace.sortAZ"),
    (Order::NameDown, "marketplace.sortZA"),
    (Order::Seller, "marketplace.sortDeveloper"),
];

struct Entry {
    key: String,
    title: String,
    seller: String,
    kind: Option<Kind>,
    engines: Vec<String>,
    picture: Option<String>,
    asset: Option<usize>,
    items: Vec<usize>,
    finished: bool,
    search: String,
}

#[derive(Default)]
struct View {
    focus: bool,
    tab: Tab,
    search: String,
    kind: Option<Kind>,
    engine: Option<String>,
    order: Order,
    selected: Option<String>,
    code: String,
    library: Option<Library>,
    vault: Option<Vec<VaultItem>>,
    folder: Option<PathBuf>,
    owned: Arc<Vec<Entry>>,
    stored: Arc<Vec<Entry>>,
    error: Option<Error>,
    listings: HashMap<String, Result<Listing, Error>>,
}

impl View {
    fn filtered(&self) -> bool {
        !self.search.trim().is_empty() || self.kind.is_some() || self.engine.is_some()
    }

    fn clear(&mut self) {
        self.search.clear();
        self.kind = None;
        self.engine = None;
    }

    fn asset(&self, entry: &Entry) -> Option<&Asset> {
        self.library.as_ref()?.assets.get(entry.asset?)
    }

    fn items(&self, entry: &Entry) -> Vec<&VaultItem> {
        let vault = self.vault.as_deref().unwrap_or_default();
        entry.items.iter().map(|index| &vault[*index]).collect()
    }

    fn arrange(&mut self) {
        let assets = self.library.as_ref().map(|library| &library.assets[..]);
        let assets = assets.unwrap_or_default();
        let items = self.vault.as_deref().unwrap_or_default();
        let places: HashMap<_, _> = items
            .iter()
            .enumerate()
            .map(|(index, item)| (&*item.id, index))
            .collect();
        let mut owners = HashMap::new();
        let mut owned = Vec::with_capacity(assets.len());
        for (index, asset) in assets.iter().enumerate() {
            let mut engines = Vec::new();
            let mut stored = Vec::new();
            for version in &asset.versions {
                owners.insert(&*version.artifact_id, (index, &version.engines));
                engines.extend(version.engines.clone());
                stored.extend(places.get(&*version.artifact_id).copied());
            }
            engines.sort_by(|left, right| compare_versions(left, right));
            engines.dedup();
            let seller = asset.seller.clone().unwrap_or_default();
            owned.push(Entry {
                key: format!("{} {}", asset.namespace, asset.id),
                search: format::searchable(&format!("{} {seller}", asset.title)),
                title: asset.title.clone(),
                seller,
                kind: asset.kind.clone(),
                engines,
                picture: asset.thumbnail.clone(),
                asset: Some(index),
                finished: stored.iter().any(|index| items[*index].complete),
                items: stored,
            });
        }
        let stored = items.iter().enumerate().map(|(index, item)| {
            let owner = owners.get(&*item.id);
            let asset = owner.map(|(index, _)| &assets[*index]);
            let title = asset
                .map(|asset| asset.title.clone())
                .or_else(|| item.title.clone())
                .unwrap_or_else(|| item.id.clone());
            let seller = asset.and_then(|asset| asset.seller.clone());
            let seller = seller.unwrap_or_default();
            Entry {
                key: paths::key(&item.path),
                search: format::searchable(&format!("{title} {seller}")),
                title,
                seller,
                kind: asset
                    .and_then(|asset| asset.kind.clone())
                    .or_else(|| item.kind.clone()),
                engines: owner
                    .map(|(_, engines)| engines.to_vec())
                    .unwrap_or_default(),
                picture: asset.and_then(|asset| asset.thumbnail.clone()),
                asset: owner.map(|(index, _)| *index),
                items: vec![index],
                finished: item.complete,
            }
        });
        let stored = stored.collect();
        self.owned = Arc::new(owned);
        self.stored = Arc::new(stored);
    }

    fn shown(&self, entries: &[Entry]) -> Vec<usize> {
        let wanted = format::searchable(self.search.trim());
        let engine = self.engine.as_ref();
        let mut shown: Vec<_> = (0..entries.len())
            .filter(|index| {
                let entry = &entries[*index];
                entry.search.contains(&wanted)
                    && (self.kind.is_none() || entry.kind == self.kind)
                    && engine.is_none_or(|engine| entry.engines.contains(engine))
            })
            .collect();
        match self.order {
            Order::Name => shown.sort_by_key(|index| &entries[*index].search),
            Order::NameDown => {
                shown.sort_by_key(|index| std::cmp::Reverse(&entries[*index].search));
            }
            Order::Seller => shown.sort_by_cached_key(|index| {
                let entry = &entries[*index];
                let seller = format::searchable(&entry.seller);
                (seller.is_empty(), seller, entry.search.clone())
            }),
        }
        shown
    }
}

enum State {
    Waiting,
    Running,
    Pausing,
    Paused,
    Stopping,
    Failed(Error),
}

struct Download {
    asset: Asset,
    artifact: String,
    vault: PathBuf,
    state: State,
    started: bool,
    seen: Progress,
    job: Option<Job<VaultItem>>,
}

#[derive(Default)]
pub struct Market {
    pub epic: Option<Arc<Epic>>,
    account: Option<Account>,
    ready: bool,
    forgets: bool,
    downloads: Vec<Download>,
    view: View,
}

impl Market {
    pub fn focus_search(&mut self) {
        self.view.focus = true;
    }

    pub fn waiting(&self) -> usize {
        self.downloads.len()
    }

    pub fn working(&self) -> bool {
        self.downloads.iter().any(|item| item.job.is_some())
    }

    pub fn stop(&self) {
        for job in self.downloads.iter().filter_map(|item| item.job.as_ref()) {
            job.cancel();
        }
    }

    pub fn wait(&mut self) {
        for item in &mut self.downloads {
            if let Some(job) = &mut item.job {
                job.wait();
            }
        }
    }

    fn pause(&mut self, index: usize) {
        let item = &mut self.downloads[index];
        match (&item.job, &item.state) {
            (Some(job), State::Running) => {
                job.cancel();
                item.state = State::Pausing;
            }
            (None, State::Waiting) => item.state = State::Paused,
            _ => {}
        }
    }
}

type Vault = (Vec<VaultItem>, Vec<Error>, Result<PathBuf, Error>);

fn read_vault(epic: &Epic, locations: &Locations) -> Vault {
    let (items, errors) = epic.vault_items(locations);
    (items, errors, epic.vault_dir(locations))
}

#[derive(Clone)]
struct Request {
    title: String,
    item: VaultItem,
    kind: Option<Kind>,
    target: InstallTarget,
}

fn finish_install(result: Result<Installed, Error>, request: Request) -> Result<Done, Error> {
    match result {
        Err(error) if error.code == Code::FileChanged => {
            done(move |app| app.start_install(request))
        }
        Err(error) => Err(error),
        Ok(installed) => done(move |app| app.installed(&request, installed)),
    }
}

impl App {
    pub(super) fn load_market(&mut self) {
        if !self.environment.scan || self.running(LOADING) {
            return;
        }
        let (store, epic) = (self.store.clone(), self.market.epic.clone());
        let locations = self.environment.locations;
        self.start(LOADING, None, move |_| {
            let epic = epic.unwrap_or_else(|| Arc::new(Epic::new(store, Endpoints::default())));
            let status = epic.status();
            let library = epic.cached_library();
            let vault = read_vault(&epic, &locations());
            done(move |app| {
                let market = &mut app.market;
                let first = !mem::replace(&mut market.ready, true);
                market.epic = Some(epic);
                market.account = status.account;
                market.forgets = status.storage == TokenStorage::MemoryOnly;
                if let Some(error) = status.error.filter(|_| first) {
                    app.fail(&error);
                }
                if app.screen != Screen::Market {
                    return;
                }
                app.market.view.library = library;
                app.show_vault(vault);
                app.load_library(false);
            })
        });
    }

    pub(super) fn leave_market(&mut self) {
        self.thumbs.leave_web();
        self.market.view = View::default();
        self.stop_loading();
    }

    fn stop_loading(&mut self) {
        for task in &self.tasks {
            if [LIBRARY, LISTING].contains(&&*task.key) {
                task.job.cancel();
            }
        }
    }

    pub(super) fn refresh_market(&mut self) {
        self.market.view.listings.clear();
        self.load_vault();
        self.load_library(true);
    }

    fn load_library(&mut self, force: bool) {
        let Some(epic) = self.market.epic.clone() else {
            return;
        };
        if self.market.account.is_none() || self.running(LIBRARY) {
            return;
        }
        self.start(LIBRARY, None, move |control| {
            let result = epic.library(force, control);
            done(move |app| {
                if matches!(&result, Err(error) if error.code == Code::EpicSignedOut) {
                    app.market.account = None;
                }
                let view = &mut app.market.view;
                match result {
                    _ if app.screen != Screen::Market => {}
                    Err(error) if error.code == Code::Cancelled => {}
                    Err(error) => view.error = Some(error),
                    Ok(library) => {
                        view.error = library.errors.first().cloned();
                        view.library = Some(library);
                        view.arrange();
                    }
                }
            })
        });
    }

    fn load_vault(&mut self) {
        let Some(epic) = self.market.epic.clone() else {
            return;
        };
        if self.screen != Screen::Market {
            return;
        }
        let locations = self.environment.locations;
        self.start(VAULT, None, move |_| {
            let vault = read_vault(&epic, &locations());
            done(move |app| {
                if app.screen == Screen::Market {
                    app.show_vault(vault);
                }
            })
        });
    }

    fn show_vault(&mut self, (items, errors, folder): Vault) {
        let view = &mut self.market.view;
        view.vault = Some(items);
        view.arrange();
        match folder {
            Ok(folder) => view.folder = Some(folder),
            Err(error) => self.fail(&error),
        }
        if let Some(error) = errors.first() {
            self.fail(error);
        }
    }

    pub(super) fn set_vault(&mut self, folder: PathBuf) {
        let Some(epic) = self.market.epic.clone() else {
            return;
        };
        self.start("quiet", None, move |_| {
            epic.set_vault_dir(&folder)?;
            done(Self::load_vault)
        });
    }

    fn load_listing(&mut self, uid: &str) {
        let Some(epic) = self.market.epic.clone() else {
            return;
        };
        if self.running(LISTING) {
            return;
        }
        let uid = uid.to_string();
        self.start(LISTING, None, move |control| {
            let listing = epic.listing(&uid, control);
            done(move |app| {
                let cancelled = matches!(&listing, Err(error) if error.code == Code::Cancelled);
                if app.screen == Screen::Market && !cancelled {
                    app.market.view.listings.insert(uid, listing);
                }
            })
        });
    }

    fn sign_in(&mut self, in_window: bool) {
        let code = mem::take(&mut self.market.view.code);
        let id = Id::unique(CODE);
        if let Some(mut state) = TextEdit::load_state(&self.ctx, id) {
            state.clear_undoer();
            state.store(&self.ctx, id);
        }
        let Some(epic) = self.market.epic.clone() else {
            return;
        };
        if self.running(SIGNING) {
            return;
        }
        self.market.view.error = None;
        self.start(SIGNING, None, move |control| {
            let result = if in_window {
                match ask_code(control) {
                    Ok(Some(page)) => epic.login(&page),
                    Ok(None) => return done(|_| {}),
                    Err(error) => Err(error),
                }
            } else {
                epic.login(&code)
            };
            drop(code);
            let status = epic.status();
            done(move |app| {
                app.market.account = status.account;
                app.market.forgets = status.storage == TokenStorage::MemoryOnly;
                match result {
                    Ok(_) => app.load_library(false),
                    Err(error) => app.market.view.error = Some(error),
                }
            })
        });
    }

    fn sign_out(&mut self) {
        let Some(epic) = self.market.epic.clone() else {
            return;
        };
        for index in 0..self.market.downloads.len() {
            self.market.pause(index);
        }
        self.stop_loading();
        self.start("quiet", None, move |_| {
            epic.logout()?;
            done(|app| {
                app.thumbs.leave_web();
                app.market.account = None;
                let view = &mut app.market.view;
                view.library = None;
                view.error = None;
                view.listings.clear();
                view.arrange();
            })
        });
    }

    pub(super) fn poll_downloads(&mut self) {
        let mut index = 0;
        while index < self.market.downloads.len() {
            let item = &mut self.market.downloads[index];
            let Some(result) = item.job.as_mut().and_then(Job::poll) else {
                let progress = item.job.as_ref().map(Job::progress);
                if let Some(progress) = progress.filter(|progress| progress.total > 0) {
                    item.seen = progress;
                }
                index += 1;
                continue;
            };
            item.job = None;
            match result {
                Ok(_) => {
                    let item = self.market.downloads.remove(index);
                    let values: &[(&str, &dyn Display)] = &[("name", &item.asset.title)];
                    let message = self.text.tf("marketplace.downloadDone", values);
                    self.notify(message, String::new(), false);
                    self.load_vault();
                }
                Err(_) if matches!(item.state, State::Stopping) => {
                    let item = self.market.downloads.remove(index);
                    self.discard(item.vault, item.artifact);
                }
                Err(error) if error.code == Code::Cancelled => {
                    item.state = State::Paused;
                    index += 1;
                }
                Err(error) => {
                    item.state = State::Failed(error.clone());
                    index += 1;
                    if error.code == Code::EpicSignedOut {
                        self.market.account = None;
                    }
                    self.fail(&error);
                }
            }
        }
        if !self.quitting && self.environment.scan && !self.market.working() {
            self.start_download();
        }
        if self.market.working() {
            self.ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn start_download(&mut self) {
        let Some(epic) = self.market.epic.clone() else {
            return;
        };
        let mut items = self.market.downloads.iter_mut();
        let Some(item) = items.find(|item| matches!(item.state, State::Waiting)) else {
            return;
        };
        item.state = State::Running;
        item.started = true;
        let (asset, id) = (item.asset.clone(), item.artifact.clone());
        let (vault, ctx) = (item.vault.clone(), self.ctx.clone());
        item.job = Some(Job::start(move |control| {
            let result = epic.download(&vault, &asset, &id, control);
            ctx.request_repaint();
            result
        }));
    }

    pub(super) fn download(&mut self, asset: &Asset, artifact: &str) {
        let mut items = self.market.downloads.iter_mut();
        if let Some(item) = items.find(|item| item.artifact == artifact) {
            if matches!(item.state, State::Paused | State::Failed(_)) {
                item.state = State::Waiting;
            }
        } else if let Some(vault) = self.market.view.folder.clone() {
            self.market.downloads.push(Download {
                asset: asset.clone(),
                artifact: artifact.to_string(),
                vault,
                state: State::Waiting,
                started: false,
                seen: Progress::default(),
                job: None,
            });
        }
        self.ctx.request_repaint();
    }

    fn cancel_download(&mut self, index: usize) {
        let item = &mut self.market.downloads[index];
        if let Some(job) = &item.job {
            job.cancel();
            item.state = State::Stopping;
            return;
        }
        let item = self.market.downloads.remove(index);
        if item.started {
            self.discard(item.vault, item.artifact);
        }
    }

    fn discard(&mut self, vault: PathBuf, id: String) {
        self.start("quiet", None, move |_| {
            match discard_download(&vault, &id) {
                Err(error) if error.code != Code::UnsafePath => Err(error),
                _ => done(Self::load_vault),
            }
        });
    }

    fn start_install(&mut self, request: Request) {
        let key = match &request.target {
            InstallTarget::Project(path) | InstallTarget::Engine(path) => paths::key(path),
            InstallTarget::NewProject { folder, name } => paths::key(folder.join(name)),
        };
        if self.running(&key) {
            let message = self.t("projects.busy");
            return self.notify(message, request.title, true);
        }
        let label = self.text.tf("jobs.install", &[("name", &request.title)]);
        self.start(key, Some(label), move |control| {
            let (kind, target) = (request.kind.as_ref(), request.target.clone());
            let plan = plan_install(&request.item, kind, target, control)?;
            if plan.conflicts.is_empty() {
                return finish_install(install(&plan, OnConflict::Skip, control), request);
            }
            done(move |app| app.ask_conflict(request, plan))
        });
    }

    fn conflict_text(&self, folder: &Path, conflicts: &[PathBuf]) -> String {
        let count = conflicts.len();
        let folder = folder.display();
        let values: &[(&str, &dyn Display)] = &[("count", &count), ("folder", &folder)];
        let mut lines = vec![self.text.tf("marketplace.conflictDesc", values)];
        let files = conflicts.iter().take(FILES);
        lines.extend(files.map(|file| format!("•  {}", file.display())));
        if count > FILES {
            let more = count - FILES;
            lines.push(
                self.text
                    .tf("marketplace.conflictMore", &[("count", &more)]),
            );
        }
        lines.push(self.t("marketplace.conflictHint"));
        lines.join("\n")
    }

    fn ask_conflict(&mut self, request: Request, plan: InstallPlan) {
        let message = self.conflict_text(&plan.destination, &plan.conflicts);
        let work = Arc::new((request, plan));
        let start = |choice| {
            let work = work.clone();
            move |app: &mut Self| app.place(work, choice)
        };
        let ask = Ask::new(
            "marketplace.conflictTitle",
            message,
            "marketplace.overwrite",
            start(OnConflict::Overwrite),
        );
        self.ask(ask.or("marketplace.keep", start(OnConflict::Skip)));
    }

    fn place(&mut self, work: Arc<(Request, InstallPlan)>, choice: OnConflict) {
        let (InstallTarget::Project(path) | InstallTarget::Engine(path)) = &work.0.target else {
            return;
        };
        let key = paths::key(path);
        if self.running(&key) {
            let message = self.t("projects.busy");
            return self.notify(message, work.0.title.clone(), true);
        }
        let label = self.text.tf("jobs.install", &[("name", &work.0.title)]);
        self.start(key, Some(label), move |control: &Control| {
            finish_install(install(&work.1, choice, control), work.0.clone())
        });
    }

    fn installed(&mut self, request: &Request, installed: Installed) {
        let name = &request.title;
        let message = self.text.tf("marketplace.installed", &[("name", name)]);
        let mut lines = vec![installed.path.display().to_string()];
        if !installed.kept.is_empty() {
            lines.push(plural(self, "marketplace.kept", installed.kept.len()));
        }
        match &request.target {
            InstallTarget::Project(project) => drop(self.git.remove(&paths::key(project))),
            InstallTarget::NewProject { .. } => self.add_project(installed.path),
            InstallTarget::Engine(_) => {}
        }
        let Some(backup) = installed.backup else {
            return self.notify(message, lines.join("\n"), false);
        };
        let path = backup.display();
        lines.push(self.text.tf("marketplace.backupAt", &[("path", &path)]));
        let open = move |app: &mut Self| app.quietly(move |_| launch::open(&backup));
        let action: (_, Done) = ("marketplace.openBackup", Box::new(open));
        self.notify_with(message, lines.join("\n"), false, Some(action));
    }

    fn open_install(&mut self, entry: &Entry, goal: Goal) {
        let view = &self.market.view;
        let items = view.items(entry).into_iter().filter(|item| item.complete);
        let known = entry.kind.clone();
        let new = Install {
            goal,
            kind: known.filter(|kind| !matches!(kind, Kind::Other(_))),
            name: safe_name(&entry.title),
            title: entry.title.clone(),
            asset: view.asset(entry).cloned(),
            items: items.cloned().collect(),
            search: String::new(),
            target: None,
            version: None,
            folder: self.data.config.project_paths.first().map(PathBuf::from),
        };
        self.dialog = Some(Dialog::alone(Body::Install(Box::new(new))));
    }

    pub(super) fn confirm_install(&mut self, dialog: Install) {
        let Some(id) = dialog.chosen() else { return };
        let Some(item) = dialog.items.iter().find(|item| item.id == id).cloned() else {
            if let Some(asset) = &dialog.asset {
                self.download(asset, &id);
            }
            return;
        };
        let target = match (dialog.goal, dialog.target, dialog.folder) {
            (Goal::Project, Some((path, _)), _) => InstallTarget::Project(path),
            (Goal::Engine, Some((path, _)), _) => InstallTarget::Engine(path),
            (Goal::New, _, Some(folder)) => InstallTarget::NewProject {
                folder,
                name: dialog.name.trim().to_string(),
            },
            _ => return,
        };
        self.start_install(Request {
            kind: dialog.kind.or_else(|| item.kind.clone()),
            title: dialog.title,
            item,
            target,
        });
    }

    fn store_picture(&mut self, entry: &Entry) -> Option<TextureHandle> {
        let epic = self.market.epic.as_ref()?;
        self.thumbs.web(&self.ctx, epic, entry.picture.as_ref()?)
    }
}

fn safe_name(title: &str) -> String {
    let name: String = title
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .skip_while(char::is_ascii_digit)
        .take(20)
        .collect();
    if name.is_empty() {
        "NewProject".into()
    } else {
        name
    }
}

fn version_names(engines: &[String]) -> String {
    let parse = |text: &str| -> Option<(u32, u32)> {
        let (major, minor) = text.split_once('.')?;
        Some((major.parse().ok()?, minor.parse().ok()?))
    };
    let next = |left: &String, right: &String| matches!((parse(left), parse(right)), (Some(a), Some(b)) if a.0 == b.0 && a.1 + 1 == b.1);
    let ranges = engines.chunk_by(next).map(|range| match range {
        [first, .., last] => format!("{first} - {last}"),
        _ => range[0].clone(),
    });
    ranges.collect::<Vec<_>>().join(", ")
}

fn version_name(engines: &[String], text: &I18n) -> String {
    if engines.is_empty() {
        text.t("projects.unknownEngineVersion").to_string()
    } else {
        format!("UE {}", version_names(engines))
    }
}

fn plain_text(html: &str) -> String {
    let mut output = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        output.push_str(&rest[..start]);
        rest = &rest[start..];
        let tag = rest[1..].trim_start_matches('/');
        if !tag.starts_with(|letter: char| letter.is_ascii_alphabetic() || letter == '!') {
            output.push('<');
            rest = &rest[1..];
            continue;
        }
        let name: String = tag
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        match &*name.to_ascii_lowercase() {
            "li" if !rest.starts_with("</") => output.push_str("\n•  "),
            "br" | "p" | "div" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" => output.push('\n'),
            _ => {}
        }
        rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
    }
    output.push_str(rest);
    for (name, letter) in [
        ("&nbsp;", " "),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&amp;", "&"),
    ] {
        output = output.replace(name, letter);
    }
    let lines: Vec<_> = output.lines().map(str::trim).collect();
    let lines = lines.chunk_by(|left, right| left.is_empty() && right.is_empty());
    let lines: Vec<_> = lines.map(|same| same[0]).collect();
    lines.join("\n").trim().to_string()
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    let market = &app.market;
    let tab = market.view.tab;
    let entries = match tab {
        Tab::Library if market.account.is_some() => market.view.owned.clone(),
        Tab::Vault => market.view.stored.clone(),
        _ => Arc::default(),
    };
    let shown = market.view.shown(&entries);
    let wanted = market.view.selected.as_ref();
    let selected = shown
        .iter()
        .map(|index| &entries[*index])
        .find(|entry| Some(&entry.key) == wanted)
        .or_else(|| app.wide().then_some(&entries[*shown.first()?]));
    match selected {
        Some(entry) => app.side(ui, |app, ui| detail(app, ui, entry, &text)),
        None => app.sheet = false,
    }
    page(app.page_margin(), ui, |ui| {
        let count = if app.running(LIBRARY) && tab == Tab::Library {
            text.t("marketplace.refreshing").to_string()
        } else if entries.is_empty() {
            String::new()
        } else if app.market.view.filtered() {
            let total = entries.len();
            let values: &[(&str, &dyn Display)] = &[("count", &shown.len()), ("total", &total)];
            text.tf("marketplace.filteredCount", values)
        } else {
            plural(app, "marketplace.count", entries.len())
        };
        super::header(ui, text.t("sidebar.marketplace"), &count, |ui| {
            if entries.is_empty() {
                app.market.view.focus = false;
                return;
            }
            let width = ui.available_width().clamp(130.0, 250.0);
            let search = Search {
                id: "store-search",
                hint: text.t("marketplace.search"),
                keys: text.t("projects.searchKeys"),
                clear: text.t("projects.clearSearch"),
            };
            let view = &mut app.market.view;
            search.show(ui, &mut view.search, width, &mut view.focus);
        });
        bar(app, ui, &entries, &text);
        ui.add_space(8.0);
        match tab {
            Tab::Downloads => downloads(app, ui, &text),
            Tab::Library if app.market.ready && app.market.account.is_none() => {
                sign_in(app, ui, &text);
            }
            _ => {
                if tab == Tab::Vault {
                    vault_folder(app, ui, &text);
                } else {
                    problem(app, ui, &text);
                }
                if shown.is_empty() {
                    return nothing(app, ui, &text);
                }
                let selected = selected.map(|entry| &*entry.key);
                let lines = |columns| shown.chunks(columns).map(Line::Items).collect();
                cards(app, ui, "store", lines, |app, ui, rect, index| {
                    let entry = &entries[index];
                    card(app, ui, rect, entry, selected == Some(&entry.key), &text);
                });
            }
        }
    });
}

fn bar(app: &mut App, ui: &mut Ui, entries: &[Entry], text: &I18n) {
    let count = app.market.waiting();
    let mut last = text.t("marketplace.downloads").to_string();
    if count > 0 {
        last = format!("{last} {count}");
    }
    let names = [
        text.t("marketplace.library"),
        text.t("marketplace.vault"),
        &last,
    ];
    let size = vec2(ui.available_width() - SCROLL, 40.0);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        let view = &mut app.market.view;
        let current = TABS.iter().position(|tab| *tab == view.tab);
        if let Some(index) = segments(ui, &names, current.unwrap_or(0)) {
            view.tab = TABS[index];
            view.kind = None;
            view.engine = None;
            view.selected = None;
            app.sheet = false;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let size = Vec2::splat(40.0);
            let name = text.t("marketplace.account");
            let account = icon_button(ui, icon::USER, name, size, theme::CARD);
            Popup::menu(&account).show(|ui| account_menu(app, ui, text));
            if entries.is_empty() {
                return;
            }
            let name = text.t("projects.sortBy");
            let sort = icon_button(ui, icon::SORT_ASCENDING, name, size, theme::CARD);
            Popup::menu(&sort).show(|ui| {
                ui.set_width(180.0);
                for (order, key) in ORDERS {
                    if choice(ui, app.market.view.order == order, text.t(key)) {
                        app.market.view.order = order;
                        ui.close();
                    }
                }
            });
            let view = &app.market.view;
            let fill = if view.kind.is_some() || view.engine.is_some() {
                ui.visuals().selection.bg_fill
            } else {
                theme::CARD
            };
            let name = text.t("marketplace.filter");
            let filter = icon_button(ui, icon::FUNNEL, name, size, fill);
            Popup::menu(&filter).show(|ui| filters(app, ui, entries, text));
        });
    });
}

fn account_menu(app: &mut App, ui: &mut Ui, text: &I18n) {
    ui.set_width(270.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let color = theme::TEXT_MID;
    let account = app.market.account.clone();
    if let Some(account) = &account {
        let margin = Margin::symmetric(10, 8);
        Frame::new().inner_margin(margin).show(ui, |ui| {
            let name = text.tf("marketplace.signedInAs", &[("name", &account.name)]);
            label(ui, &name, theme::SMALL, Weight::Medium, theme::TEXT);
            if app.market.forgets {
                let note = text.t("marketplace.memoryOnly");
                label(ui, note, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
            }
        });
        let name = text.t("marketplace.refresh");
        if menu_item(ui, icon::ARROWS_CLOCKWISE, name, color) {
            app.refresh_market();
        }
    }
    if menu_item(ui, icon::FOLDER, text.t("marketplace.chooseVault"), color) {
        app.pick = Some(Pick::Vault);
    }
    if account.is_some() && menu_item(ui, icon::SIGN_OUT, text.t("marketplace.logout"), color) {
        app.sign_out();
    }
}

fn filters(app: &mut App, ui: &mut Ui, entries: &[Entry], text: &I18n) {
    ui.set_width(230.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    let height = app.ctx.content_rect().height() * 0.6;
    let view = &mut app.market.view;
    scroll("store-filters")
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if choice(ui, view.kind.is_none(), text.t("marketplace.allKinds")) {
                view.kind = None;
            }
            for (kind, key) in KINDS {
                let on = view.kind.as_ref() == Some(&kind);
                let known = |entry: &Entry| entry.kind.as_ref() == Some(&kind);
                if entries.iter().any(known) && choice(ui, on, text.t(key)) {
                    view.kind = Some(kind);
                }
            }
            separator(ui, 6.0);
            if choice(ui, view.engine.is_none(), text.t("marketplace.allEngines")) {
                view.engine = None;
            }
            let mut engines: Vec<_> = entries.iter().flat_map(|entry| &entry.engines).collect();
            engines.sort_by(|left, right| compare_versions(right, left));
            engines.dedup();
            for engine in engines {
                let on = view.engine.as_ref() == Some(engine);
                if choice(ui, on, &format!("UE {engine}")) {
                    view.engine = Some(engine.clone());
                }
            }
        });
}

fn error_text(error: &Error, text: &I18n) -> String {
    let place = error.path.display();
    let line = format!("{} {place}", text.t(&error.code.key()));
    let line = line.trim();
    if error.code == Code::EpicRefused {
        return format!("{line} ({})", error.detail);
    }
    line.to_string()
}

fn problem(app: &mut App, ui: &mut Ui, text: &I18n) {
    let view = &app.market.view;
    let (Some(error), Some(library)) = (view.error.clone(), &view.library) else {
        return;
    };
    let title = if library.errors.is_empty() {
        let date = format::moment(library.fetched_at, text);
        text.tf("marketplace.oldList", &[("date", &date)])
    } else {
        text.t("marketplace.partial").to_string()
    };
    let busy = app.running(LIBRARY);
    let width = ui.available_width() - SCROLL - 28.0;
    Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::DANGER_TEXT))
        .corner_radius(theme::RADIUS_BUTTON)
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_max_width(width);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(width - 150.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    label(ui, &title, theme::BODY, Weight::Medium, theme::TEXT);
                    let detail = error_text(&error, text);
                    label(ui, &detail, theme::SMALL, Weight::Regular, theme::TEXT_MID);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(!busy, |ui| retry(app, ui, text));
                });
            });
        });
    ui.add_space(4.0);
}

fn retry(app: &mut App, ui: &mut Ui, text: &I18n) {
    let name = text.t("marketplace.retry");
    if button(ui, Style::Secondary, None, name, vec2(0.0, 36.0)).clicked() {
        app.load_library(true);
    }
}

fn vault_folder(app: &App, ui: &mut Ui, text: &I18n) {
    let Some(folder) = &app.market.view.folder else {
        return;
    };
    let path = folder.display().to_string();
    let line = format!("{}: {path}", text.t("marketplace.vaultFolder"));
    let line = RichText::new(line).size(theme::SMALL);
    ui.add(Label::new(line.color(theme::TEXT_MUTED)).truncate())
        .on_hover_text(path);
}

fn nothing(app: &mut App, ui: &mut Ui, text: &I18n) {
    let view = &app.market.view;
    if view.filtered() {
        let title = text.t("marketplace.noMatch");
        let detail = text.t("marketplace.noMatchDesc");
        empty(ui, icon::MAGNIFYING_GLASS, title, detail);
        ui.vertical_centered(|ui| {
            let name = text.t("projects.clearAll");
            if button(ui, Style::Secondary, None, name, vec2(0.0, 40.0)).clicked() {
                app.market.view.clear();
            }
        });
        return;
    }
    if view.tab == Tab::Vault {
        if view.vault.is_none() {
            return empty(ui, icon::ARCHIVE, text.t("marketplace.readingVault"), "");
        }
        let title = text.t("marketplace.noVault");
        return empty(ui, icon::ARCHIVE, title, text.t("marketplace.noVaultDesc"));
    }
    if view.library.is_some() && view.error.is_none() && !app.running(LIBRARY) {
        let title = text.t("marketplace.noLibrary");
        return empty(ui, icon::CUBE, title, text.t("marketplace.noLibraryDesc"));
    }
    let error = view.error.clone();
    let Some(error) = error.filter(|_| view.library.is_none() && !app.running(LIBRARY)) else {
        let title = text.t("marketplace.loadingLibrary");
        return empty(ui, icon::CUBE, title, "");
    };
    let mut detail = error.path.display().to_string();
    if error.code == Code::EpicRefused {
        detail = format!("{detail} ({})", error.detail);
    }
    empty(ui, icon::WARNING, text.t(&error.code.key()), &detail);
    ui.vertical_centered(|ui| retry(app, ui, text));
}

fn sign_in(app: &mut App, ui: &mut Ui, text: &I18n) {
    let busy = app.running(SIGNING);
    scroll("sign-in").show(ui, |ui| {
        ui.add_space((ui.available_height() * 0.1).max(8.0));
        let space = ui.available_width() - SCROLL;
        let width = space.min(560.0);
        ui.horizontal(|ui| {
            ui.add_space((space - width) / 2.0);
            card_frame().show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(width - 50.0);
                    ui.spacing_mut().item_spacing.y = 10.0;
                    let title = text.t("marketplace.loginTitle");
                    label(ui, title, 20.0, Weight::Semibold, theme::TEXT);
                    let size = vec2(0.0, 42.0);
                    if cfg!(windows) {
                        plain(ui, text.t("marketplace.windowDesc"));
                        let name = text.t(if busy {
                            "marketplace.loggingIn"
                        } else {
                            "marketplace.windowLogin"
                        });
                        let open = ui.add_enabled_ui(!busy, |ui| {
                            button(ui, Style::Primary, None, name, size).clicked()
                        });
                        if open.inner {
                            app.sign_in(true);
                        }
                        separator(ui, 4.0);
                    }
                    plain(ui, text.t("marketplace.loginDesc"));
                    let name = text.t("marketplace.openLogin");
                    let icon = Some(icon::ARROW_SQUARE_OUT);
                    if button(ui, Style::Secondary, icon, name, size).clicked() {
                        app.ctx.open_url(OpenUrl::new_tab(login_url()));
                    }
                    ui.add_space(6.0);
                    let name = text.t("marketplace.loginCode");
                    label(ui, name, theme::SMALL, Weight::Medium, theme::TEXT);
                    let width = ui.available_width();
                    let view = &mut app.market.view;
                    let field = secret_input(ui, Id::unique(CODE), &mut view.code, name, width);
                    let ready = !view.code.trim().is_empty() && !busy;
                    let enter = entered(ui, &field) && ready;
                    let name = text.t(if busy {
                        "marketplace.loggingIn"
                    } else {
                        "marketplace.loginButton"
                    });
                    let sign = ui.add_enabled_ui(ready, |ui| {
                        button(ui, Style::Secondary, None, name, size).clicked()
                    });
                    if let Some(error) = &app.market.view.error {
                        let line = error_text(error, text);
                        label(ui, &line, theme::BODY, Weight::Regular, theme::DANGER_TEXT);
                    }
                    if enter || sign.inner {
                        app.sign_in(false);
                    }
                });
            });
        });
        ui.add_space(24.0);
    });
}

fn card(app: &mut App, ui: &mut Ui, rect: Rect, entry: &Entry, selected: bool, text: &I18n) {
    let response = ui.interact(rect, Id::unique(("asset", &entry.key)), Sense::click());
    let (state, color) = if entry.finished {
        (text.t("marketplace.downloaded"), theme::SUCCESS)
    } else if entry.items.is_empty() {
        ("", theme::SUCCESS)
    } else {
        (text.t("marketplace.unfinished"), theme::FAVORITE)
    };
    let mut name = vec![&*entry.title, &*entry.seller, state];
    name.retain(|part| !part.is_empty());
    let name = name.join(", ");
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &name));
    if response.clicked() {
        app.market.view.selected = Some(entry.key.clone());
        app.sheet = !app.wide();
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    surface(ui, rect, &response, selected);
    let texture = app.store_picture(entry);
    card_image(ui, rect, texture.as_ref());
    outline(ui, rect, &response, selected);
    let (left, right) = (rect.left() + 14.0, rect.right() - 14.0);
    let top = rect.bottom() - CARD_TEXT;
    let width = right - left;
    let title = font(theme::HEADING, Weight::Semibold);
    let at = pos2(left, top + 22.0);
    let anchor = Align2::LEFT_CENTER;
    text_at(ui, at, anchor, &entry.title, title, theme::TEXT, width);
    let y = top + 46.0;
    let small = font(theme::SMALL, Weight::Regular);
    let (at, end) = (pos2(right, y), Align2::RIGHT_CENTER);
    let drawn = text_at(ui, at, end, state, small.clone(), color, width);
    let space = drawn.left() - left - 8.0;
    if space > 24.0 {
        let (at, color) = (pos2(left, y), theme::TEXT_MUTED);
        text_at(ui, at, anchor, &entry.seller, small, color, space);
    }
    response.on_hover_cursor(CursorIcon::PointingHand);
}

fn detail(app: &mut App, ui: &mut Ui, entry: &Entry, text: &I18n) {
    let view = &app.market.view;
    let asset = view.asset(entry).cloned();
    let uid = asset.as_ref().and_then(|asset| asset.listing.clone());
    if let Some(uid) = &uid
        && !view.listings.contains_key(uid)
        && app.environment.scan
    {
        app.load_listing(uid);
    }
    scroll("asset").id_salt(&entry.key).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        let (hero, _) = ui.allocate_exact_size(vec2(width, width * 0.54), Sense::hover());
        let texture = app.store_picture(entry);
        picture(ui, hero, texture.as_ref(), CornerRadius::ZERO);
        let frame = Frame::new().inner_margin(Margin::symmetric(24, 18));
        frame.show(ui, |ui| {
            label(ui, &entry.title, 24.0, Weight::Bold, theme::TEXT);
            ui.add_space(4.0);
            let seller = &entry.seller;
            if !seller.is_empty() {
                let color = theme::TEXT_MUTED;
                label(ui, seller, theme::BODY, Weight::Regular, color);
            }
            ui.add_space(14.0);
            main_action(app, ui, entry, asset.as_ref(), text);
            ui.add_space(12.0);
            facts(app, ui, entry, text);
            if let Some(uid) = &uid {
                separator(ui, 14.0);
                description(app, ui, uid, text);
            }
            if uid.is_some() || !entry.items.is_empty() {
                separator(ui, 14.0);
                actions(app, ui, entry, asset.as_ref(), text);
            }
        });
    });
}

fn main_action(app: &mut App, ui: &mut Ui, entry: &Entry, asset: Option<&Asset>, text: &I18n) {
    let same = |item: &Download| {
        asset.is_some_and(|asset| asset.id == item.asset.id && asset.shop == item.asset.shop)
    };
    if let Some(index) = app.market.downloads.iter().position(same) {
        ui.scope(|ui| progress(app, ui, index, text));
        return;
    }
    if entry.kind == Some(Kind::Engine) {
        return plain(ui, text.t("marketplace.launcherOnly"));
    }
    let size = vec2(ui.available_width(), 46.0);
    if entry.finished {
        let (goal, key) = if entry.kind == Some(Kind::CompleteProject) {
            (Goal::New, "marketplace.createProject")
        } else {
            (Goal::Project, "marketplace.installProject")
        };
        if button(ui, Style::Primary, Some(icon::PLUS), text.t(key), size).clicked() {
            app.open_install(entry, goal);
        }
        return;
    }
    let Some(asset) = asset else {
        return plain(ui, text.t("errors.downloadIncomplete"));
    };
    let items = app.market.view.items(entry);
    let unfinished = items.first().map(|item| item.id.clone());
    let icon = Some(icon::DOWNLOAD_SIMPLE);
    if let Some(id) = unfinished {
        let name = text.t("marketplace.resumeDownload");
        let signed = app.market.account.is_some();
        let resume = ui.add_enabled_ui(signed, |ui| {
            button(ui, Style::Primary, icon, name, size).clicked()
        });
        if resume.inner {
            app.download(asset, &id);
        }
        return;
    }
    let ready = !asset.versions.is_empty() && app.market.view.folder.is_some();
    let name = text.t("marketplace.download");
    let response = ui
        .add_enabled_ui(ready, |ui| button(ui, Style::Primary, icon, name, size))
        .inner;
    if let [only] = &asset.versions[..] {
        if response.clicked() {
            app.download(asset, &only.artifact_id);
        }
    } else {
        Popup::menu(&response).show(|ui| versions_menu(app, ui, asset, &[], size.x, text));
    }
}

fn versions_menu(
    app: &mut App,
    ui: &mut Ui,
    asset: &Asset,
    stored: &[String],
    width: f32,
    text: &I18n,
) {
    ui.set_width(width - 12.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    for version in asset.versions.iter().rev() {
        let have = stored.contains(&version.artifact_id);
        let mark = have.then(|| text.t("marketplace.downloaded"));
        let name = version_name(&version.engines, text);
        if noted(ui, false, &name, mark) && !have {
            app.download(asset, &version.artifact_id);
            ui.close();
        }
    }
}

fn progress(app: &mut App, ui: &mut Ui, index: usize, text: &I18n) {
    let item = &app.market.downloads[index];
    let mut versions = item.asset.versions.iter();
    let version = versions.find(|version| version.artifact_id == item.artifact);
    let version = version.map(|version| version_name(&version.engines, text));
    let (done, total) = (item.seen.done.min(item.seen.total), item.seen.total);
    let share = if total > 0 {
        done as f32 / total as f32
    } else {
        0.0
    };
    let key = match &item.state {
        State::Waiting => "marketplace.waiting",
        State::Running => "marketplace.downloading",
        State::Pausing => "marketplace.pausing",
        State::Paused => "marketplace.paused",
        State::Stopping => "common.cancelling",
        State::Failed(_) => "marketplace.failed",
    };
    let failure = match &item.state {
        State::Failed(error) => Some(error_text(error, text)),
        _ => None,
    };
    let can_pause = matches!(item.state, State::Running | State::Waiting);
    let can_resume = matches!(item.state, State::Paused | State::Failed(_));
    let stopping = matches!(item.state, State::Stopping);
    let mut lines = vec![text.t(key).to_string()];
    lines.extend(version);
    if total > 0 {
        let percent = (share * 100.0) as u32;
        lines.push(text.tf("common.percent", &[("value", &percent)]));
        lines.push(format::size(total, text));
    }
    ui.spacing_mut().item_spacing.y = 8.0;
    let line = lines.join("  ·  ");
    label(ui, &line, theme::SMALL, Weight::Regular, theme::TEXT_MID);
    ui.add(
        ProgressBar::new(share)
            .desired_height(6.0)
            .fill(ui.visuals().selection.stroke.color),
    );
    if let Some(failure) = failure {
        let color = theme::DANGER_TEXT;
        label(ui, &failure, theme::SMALL, Weight::Regular, color);
    }
    ui.horizontal(|ui| {
        let size = vec2(0.0, 38.0);
        if can_pause {
            let name = text.t("marketplace.pause");
            if button(ui, Style::Secondary, Some(icon::PAUSE), name, size).clicked() {
                app.market.pause(index);
            }
        } else if can_resume {
            let name = text.t("marketplace.resume");
            let icon = Some(icon::DOWNLOAD_SIMPLE);
            let signed = app.market.account.is_some();
            let resume = ui.add_enabled_ui(signed, |ui| {
                button(ui, Style::Primary, icon, name, size).clicked()
            });
            if resume.inner {
                app.market.downloads[index].state = State::Waiting;
                app.ctx.request_repaint();
            }
        }
        let cancel = ui.add_enabled_ui(!stopping, |ui| {
            button(ui, Style::Secondary, None, text.t("config.cancel"), size).clicked()
        });
        if cancel.inner {
            app.cancel_download(index);
        }
    });
}

fn facts(app: &App, ui: &mut Ui, entry: &Entry, text: &I18n) {
    let kind = entry.kind.as_ref();
    let kind = KINDS.iter().find(|(known, _)| Some(known) == kind);
    let kind = kind.map_or("marketplace.unknown", |(_, key)| key);
    fact(ui, None, text.t("marketplace.kind"), text.t(kind));
    let versions = if entry.engines.is_empty() {
        text.t("marketplace.unknown").to_string()
    } else {
        version_names(&entry.engines)
    };
    let name = text.t("marketplace.supportedVersions");
    fact(ui, None, name, &versions);
    let items = app.market.view.items(entry);
    let size: u64 = items.iter().filter_map(|item| item.size).sum();
    if size > 0 {
        let size = format::size(size, text);
        fact(ui, None, text.t("marketplace.downloadSize"), &size);
    }
}

fn description(app: &App, ui: &mut Ui, uid: &str, text: &I18n) {
    let title = text.t("marketplace.description");
    label(ui, title, theme::BODY, Weight::Semibold, theme::TEXT);
    ui.add_space(8.0);
    let (line, color) = match app.market.view.listings.get(uid) {
        None => (text.t("common.loading").to_string(), theme::TEXT_MUTED),
        Some(Err(error)) => (error_text(error, text), theme::DANGER_TEXT),
        Some(Ok(listing)) => match plain_text(&listing.description) {
            line if line.is_empty() => {
                (text.t("marketplace.noDesc").to_string(), theme::TEXT_MUTED)
            }
            line => (line, theme::TEXT_MID),
        },
    };
    let line = RichText::new(line).color(color).line_height(Some(22.0));
    ui.add(Label::new(line).wrap());
}

fn actions(app: &mut App, ui: &mut Ui, entry: &Entry, asset: Option<&Asset>, text: &I18n) {
    let color = theme::TEXT_MID;
    let items = app.market.view.items(entry);
    let stored: Vec<_> = items.iter().map(|item| item.id.clone()).collect();
    let folder = items.first().map(|item| item.path.clone());
    let busy = |id: &str| app.market.downloads.iter().any(|item| item.artifact == id);
    let unfinished = items
        .iter()
        .find(|item| !item.complete && !busy(&item.id))
        .map(|item| (item.path.clone(), item.id.clone()));
    if entry.finished && entry.kind == Some(Kind::CodePlugin) {
        let name = text.t("marketplace.installEngine");
        if action_row(ui, icon::VECTOR_THREE, name, color).clicked() {
            app.open_install(entry, Goal::Engine);
        }
    }
    let name = text.t("marketplace.openFolder");
    if let Some(path) = folder
        && action_row(ui, icon::FOLDER, name, color).clicked()
    {
        app.quietly(move |_| launch::open(&path));
    }
    if let Some(asset) = asset
        && entry.finished
        && asset.versions.len() > stored.len()
        && entry.kind != Some(Kind::Engine)
    {
        let name = text.t("marketplace.downloadOther");
        let more = action_row(ui, icon::DOWNLOAD_SIMPLE, name, color);
        let width = more.rect.width();
        Popup::menu(&more).show(|ui| versions_menu(app, ui, asset, &stored, width, text));
    }
    if let Some(uid) = asset.and_then(|asset| asset.listing.as_ref()) {
        let name = text.t("marketplace.openFab");
        if action_row(ui, icon::ARROW_SQUARE_OUT, name, color).clicked() {
            let url = format!("https://www.fab.com/listings/{uid}");
            app.ctx.open_url(OpenUrl::new_tab(url));
        }
    }
    if let Some((path, id)) = unfinished {
        let name = text.t("marketplace.discard");
        if action_row(ui, icon::TRASH, name, theme::DANGER_TEXT).clicked() {
            let place = path.display();
            let message = text.tf("marketplace.discardDesc", &[("folder", &place)]);
            let vault = path.parent().unwrap_or(&path).to_path_buf();
            app.ask(Ask::delete("marketplace.discard", message, move |app| {
                app.discard(vault, id);
            }));
        }
    }
}

fn downloads(app: &mut App, ui: &mut Ui, text: &I18n) {
    let count = app.market.waiting();
    if count == 0 {
        let title = text.t("marketplace.noDownloads");
        let detail = text.t("marketplace.noDownloadsDesc");
        return empty(ui, icon::DOWNLOAD_SIMPLE, title, detail);
    }
    scroll("downloads").show(ui, |ui| {
        let width = ui.available_width() - SCROLL;
        for index in 0..count {
            let Some(item) = app.market.downloads.get(index) else {
                break;
            };
            let (title, key) = (item.asset.title.clone(), item.artifact.clone());
            ui.push_id(key, |ui| {
                card_frame().show(ui, |ui| {
                    ui.set_width(width - 50.0);
                    let color = theme::TEXT;
                    label(ui, &title, theme::HEADING, Weight::Semibold, color);
                    progress(app, ui, index, text);
                });
            });
            ui.add_space(4.0);
        }
        ui.add_space(24.0);
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Goal {
    Project,
    Engine,
    New,
}

pub struct Install {
    goal: Goal,
    title: String,
    kind: Option<Kind>,
    asset: Option<Asset>,
    items: Vec<VaultItem>,
    search: String,
    target: Option<(PathBuf, Option<String>)>,
    version: Option<String>,
    folder: Option<PathBuf>,
    name: String,
}

impl Install {
    pub fn heading(&self) -> &'static str {
        match self.goal {
            Goal::Project => "marketplace.installProject",
            Goal::Engine => "marketplace.installEngine",
            Goal::New => "marketplace.createProject",
        }
    }

    pub fn set_folder(&mut self, folder: PathBuf) {
        self.folder = Some(folder);
    }

    fn fitting(&self) -> Option<String> {
        let (_, engine) = self.target.as_ref()?;
        match self.asset.as_ref()?.version_for(engine.as_deref()) {
            VersionChoice::Match(version) => Some(version.artifact_id.clone()),
            VersionChoice::NoMatch { .. } => None,
        }
    }

    fn chosen(&self) -> Option<String> {
        if self.asset.is_none() || self.goal == Goal::New && self.version.is_none() {
            return self.items.last().map(|item| item.id.clone());
        }
        self.version.clone().or_else(|| self.fitting())
    }

    fn stored(&self, id: &str) -> bool {
        self.items.iter().any(|item| item.id == id)
    }

    fn select(&mut self, path: &Path, engine: Option<String>) {
        self.target = Some((path.to_path_buf(), engine));
        self.version = None;
    }
}

pub fn install_body(app: &mut App, ui: &mut Ui, dialog: &mut Install, text: &I18n) -> Outcome {
    let color = theme::TEXT_MUTED;
    label(ui, &dialog.title, theme::BODY, Weight::Regular, color);
    let placed = if dialog.goal == Goal::New {
        new_project(app, ui, dialog, text)
    } else {
        targets(app, ui, dialog, text);
        dialog.target.is_some()
    };
    if placed {
        versions(ui, dialog, text);
    }
    let chosen = dialog.chosen();
    let missing = chosen.as_ref().is_some_and(|id| !dialog.stored(id));
    let ready = placed && chosen.is_some();
    if ready && missing {
        plain(ui, text.t("marketplace.notDownloaded"));
    }
    let confirm = if ready && missing {
        "marketplace.download"
    } else {
        "marketplace.install"
    };
    buttons(ui, text, confirm, Style::Primary, ready, false)
}

fn targets(app: &App, ui: &mut Ui, dialog: &mut Install, text: &I18n) {
    let engines = dialog.goal == Goal::Engine;
    let mut lines: Vec<(PathBuf, String, Option<String>)> = if engines {
        let lines = app.engines.iter().map(|engine| {
            let name = format!("UE {}   {}", engine.version, engine.path.display());
            (engine.path.clone(), name, Some(engine.version.to_string()))
        });
        lines.collect()
    } else {
        if app.projects.len() > 8 {
            let width = ui.available_width();
            input(ui, &mut dialog.search, text.t("projects.search"), width);
        }
        let wanted = format::searchable(dialog.search.trim());
        let items = app.projects.iter();
        let items = items.filter(|item| item.search.contains(&wanted));
        let lines = items.map(|item| {
            let name = match &item.group {
                Some(group) => format!("{}   UE {group}", item.project.name),
                None => item.project.name.clone(),
            };
            let engine = item.project.engine_version.clone();
            (item.project.path.clone(), name, engine)
        });
        lines.collect()
    };
    if lines.is_empty() {
        let none = if engines {
            "engines.noEngines"
        } else {
            "marketplace.noTargets"
        };
        return plain(ui, text.t(none));
    }
    let fits = |engine: &Option<String>| {
        dialog.asset.as_ref().is_some_and(|asset| {
            matches!(
                asset.version_for(engine.as_deref()),
                VersionChoice::Match(_)
            )
        })
    };
    lines.sort_by_cached_key(|(_, name, engine)| (!fits(engine), name.to_lowercase()));
    let mut selected = None;
    let height = (app.ctx.content_rect().height() * 0.28).min(220.0);
    scroll("targets")
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (path, name, engine) in lines {
                let target = dialog.target.as_ref();
                let on = target.is_some_and(|target| target.0 == path);
                let mark = fits(&engine).then(|| text.t("marketplace.fitsShort"));
                if noted(ui, on, &name, mark) {
                    selected = Some((path, engine));
                }
            }
        });
    if let Some((path, engine)) = selected {
        dialog.select(&path, engine);
    }
}

fn versions(ui: &mut Ui, dialog: &mut Install, text: &I18n) {
    let Some(asset) = &dialog.asset else {
        return plain(ui, text.t("marketplace.unknownPackage"));
    };
    if dialog.goal != Goal::New {
        let engine = dialog.target.as_ref().and_then(|target| target.1.clone());
        let engine = engine.unwrap_or_default();
        let fits = dialog.fitting().is_some();
        let line = if fits {
            text.tf("marketplace.fits", &[("version", &engine)])
        } else if engine.is_empty() {
            text.t("marketplace.unknownFit").to_string()
        } else {
            text.tf("marketplace.noFit", &[("version", &engine)])
        };
        plain(ui, &line);
        if fits {
            return;
        }
    } else if asset.versions.len() < 2 {
        return;
    }
    let chosen = dialog.chosen();
    let mut picked = None;
    scroll("versions")
        .max_height(130.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for version in asset.versions.iter().rev() {
                let id = &version.artifact_id;
                let mark = dialog.stored(id);
                let mark = mark.then(|| text.t("marketplace.downloaded"));
                let name = version_name(&version.engines, text);
                if noted(ui, chosen.as_ref() == Some(id), &name, mark) {
                    picked = Some(id.clone());
                }
            }
        });
    if picked.is_some() {
        dialog.version = picked;
    }
}

fn new_project(app: &mut App, ui: &mut Ui, dialog: &mut Install, text: &I18n) -> bool {
    let name = text.t("marketplace.projectName");
    label(ui, name, theme::SMALL, Weight::Medium, theme::TEXT);
    let width = ui.available_width();
    input(ui, &mut dialog.name, name, width);
    let name = text.t("marketplace.parentFolder");
    label(ui, name, theme::SMALL, Weight::Medium, theme::TEXT);
    let row = Layout::right_to_left(Align::Center);
    ui.allocate_ui_with_layout(vec2(width, 38.0), row, |ui| {
        let name = text.t("marketplace.chooseFolder");
        if button(ui, Style::Secondary, None, name, vec2(0.0, 38.0)).clicked() {
            app.pick = Some(Pick::NewFolder);
        }
        let folder = dialog.folder.as_ref();
        let shown = folder.map_or("-".into(), |folder| folder.display().to_string());
        let builder = UiBuilder::new()
            .max_rect(ui.available_rect_before_wrap())
            .layout(Layout::left_to_right(Align::Center));
        let line = RichText::new(&shown).color(theme::TEXT_MID);
        ui.new_child(builder)
            .add(Label::new(line).truncate())
            .on_hover_text(&shown);
    });
    !dialog.name.trim().is_empty() && dialog.folder.is_some()
}

#[cfg(test)]
#[derive(Default)]
pub struct Demo {
    pub epic: Option<Arc<Epic>>,
    pub account: Option<&'static str>,
    pub library: Option<Library>,
    pub vault: Vec<VaultItem>,
    pub listing: Option<(String, Listing)>,
    pub error: Option<Error>,
}

#[cfg(test)]
impl Market {
    pub fn demo(demo: Demo) -> Self {
        let listings = demo.listing.into_iter();
        let mut view = View {
            library: demo.library,
            vault: Some(demo.vault),
            folder: Some(r"D:\Epic\VaultCache".into()),
            listings: listings.map(|(uid, listing)| (uid, Ok(listing))).collect(),
            error: demo.error,
            ..View::default()
        };
        view.arrange();
        Self {
            epic: demo.epic,
            account: demo.account.map(|name| Account {
                id: String::new(),
                name: name.into(),
            }),
            ready: true,
            view,
            ..Self::default()
        }
    }

    pub fn show_tab(&mut self, index: usize) {
        self.view.tab = TABS[index];
    }

    pub fn select(&mut self, title: &str) {
        let entries = [&self.view.owned, &self.view.stored];
        let mut entries = entries.into_iter().flat_map(|entries| entries.iter());
        let entry = entries.find(|entry| entry.title == title).unwrap();
        self.view.selected = Some(entry.key.clone());
    }

    pub fn search(&mut self, text: &str) {
        self.view.search = text.into();
    }

    pub fn code(&self) -> &str {
        &self.view.code
    }

    pub fn owned(&self) -> usize {
        self.view.owned.len()
    }

    pub fn paused(&self) -> bool {
        let mut items = self.downloads.iter();
        items.any(|item| matches!(item.state, State::Paused))
    }

    pub fn demo_downloads(&mut self) {
        let library = self.view.library.as_ref().unwrap();
        let refused = Error::new(Code::HostRefused, "cdn.example-host.com", "");
        let states = [
            State::Running,
            State::Waiting,
            State::Paused,
            State::Failed(refused),
        ];
        let assets = library.assets.iter();
        let assets = assets.filter(|asset| asset.versions.len() == 1);
        for (index, (asset, state)) in assets.zip(states).enumerate() {
            let total = if index == 1 { 0 } else { 1_400_000_000 };
            self.downloads.push(Download {
                asset: asset.clone(),
                artifact: asset.versions[0].artifact_id.clone(),
                vault: PathBuf::new(),
                state,
                started: false,
                seen: Progress {
                    done: total / 100 * (64 - index as u64 * 20),
                    total,
                    path: PathBuf::new(),
                },
                job: None,
            });
        }
    }
}

#[cfg(test)]
impl App {
    pub fn demo_conflict(&mut self) {
        let project = self.projects[0].project.path.clone();
        let names = [
            "Cliff_A", "Cliff_B", "Cliff_C", "Foam", "Rock_01", "Rock_02",
        ];
        let mut conflicts: Vec<_> = names
            .map(|name| format!(r"Content\CoastalCliffs\Meshes\{name}.uasset").into())
            .into();
        conflicts.resize(19, PathBuf::new());
        let message = self.conflict_text(project.parent().unwrap(), &conflicts);
        let (title, confirm) = ("marketplace.conflictTitle", "marketplace.overwrite");
        self.ask(Ask::new(title, message, confirm, |_| {}).or("marketplace.keep", |_| {}));
    }

    pub fn demo_install(&mut self, title: &str, project: Option<usize>) {
        let entries = self.market.view.owned.clone();
        let entry = entries.iter().find(|entry| entry.title == title).unwrap();
        let goal = if entry.kind == Some(Kind::CompleteProject) {
            Goal::New
        } else {
            Goal::Project
        };
        self.open_install(entry, goal);
        let project = project.map(|index| self.projects[index].project.clone());
        if let (Some(dialog), Some(project)) = (&mut self.dialog, project)
            && let Some(install) = dialog.install()
        {
            install.select(&project.path, project.engine_version);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_descriptions_and_versions() {
        let html = "<p>Wet &amp; dry</p><ul><li>Rain</li><li>a < b</li></ul><br/><script x>";
        assert_eq!(plain_text(html), "Wet & dry\n\n•  Rain\n•  a < b");
        let engines = ["4.27", "5.0", "5.1", "5.2", "5.4"].map(String::from);
        assert_eq!(version_names(&engines), "4.27, 5.0 - 5.2, 5.4");
        assert_eq!(safe_name("3 Old City: Çarşı!"), "OldCityar");
        assert_eq!(safe_name("çş 12"), "NewProject");
    }
}
