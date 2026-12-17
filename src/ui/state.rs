use crate::{
    Error,
    detect::{Engine, Project, version_group},
    paths,
    store::{
        CONFIG, Config, EXCLUDED, FAVORITES, File, KANBAN, KanbanBoard, NOTES, SIZES, Store, TAGS,
    },
    ui::format::searchable,
};
use eframe::egui::Context;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
};

const SETTINGS: File<Settings> = File::new("ui-settings.json");
const SCAN_CACHE: File<ScanCache> = File::new("scan-cache.json");

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Date,
    Name,
    Engine,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub language: Option<String>,
    pub accent: String,
    pub font_size: u8,
    pub reduce_motion: bool,
    pub list_view: bool,
    pub sort: Sort,
    pub git: bool,
    pub hidden_menu: Vec<String>,
    pub card_size: u8,
    pub last_update_check: f64,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            accent: "blue".into(),
            font_size: 0,
            reduce_motion: false,
            list_view: false,
            sort: Sort::Date,
            git: true,
            hidden_menu: Vec::new(),
            card_size: 1,
            last_update_check: 0.0,
            extra: serde_json::Map::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScanCache {
    pub scanned_at: f64,
    pub projects: Vec<Project>,
    pub engines: Vec<Engine>,
    pub engine_sizes: BTreeMap<String, u64>,
}

pub fn size_key(engine: &Engine) -> String {
    format!("{} {}", engine.version, paths::key(&engine.path))
}

#[derive(Clone, Debug)]
pub struct Item {
    pub project: Project,
    pub path: String,
    pub key: String,
    pub group: Option<String>,
    pub search: String,
}

impl Item {
    pub fn new(project: Project) -> Self {
        Self {
            path: project.path.to_string_lossy().into_owned(),
            key: paths::key(&project.path),
            group: project.engine_version.as_deref().and_then(version_group),
            search: searchable(&project.name),
            project,
        }
    }

    pub fn folder(&self) -> String {
        let path = &self.project.path;
        path.parent().unwrap_or(path).to_string_lossy().into_owned()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Data {
    pub config: Config,
    pub favorites: HashSet<String>,
    pub tags: HashMap<String, Vec<String>>,
    pub notes: HashMap<String, String>,
    pub boards: HashMap<String, KanbanBoard>,
    pub sizes: HashMap<String, (u64, f64)>,
    pub hidden: Vec<String>,
    pub errors: Vec<Error>,
}

impl Data {
    pub fn load(store: &Store) -> Self {
        fn by_key<T>(map: BTreeMap<String, T>) -> HashMap<String, T> {
            map.into_iter()
                .map(|(path, value)| (paths::key(path), value))
                .collect()
        }
        let mut data = Self::default();
        let errors = &mut data.errors;
        data.config = take(store, &CONFIG, errors);
        data.favorites = take(store, &FAVORITES, errors)
            .into_iter()
            .map(paths::key)
            .collect();
        data.tags = by_key(take(store, &TAGS, errors));
        data.notes = by_key(take(store, &NOTES, errors));
        data.boards = by_key(take(store, &KANBAN, errors));
        data.sizes = take(store, &SIZES, errors)
            .into_iter()
            .map(|(path, size)| (paths::key(path), (size.size, size.last_modified)))
            .collect();
        data.hidden = take(store, &EXCLUDED, errors);
        data
    }

    pub fn size(&self, item: &Item) -> Option<u64> {
        self.sizes
            .get(&item.key)
            .filter(|(_, modified)| *modified == item.project.last_modified)
            .map(|(size, _)| *size)
    }
}

fn take<T: DeserializeOwned + Default>(
    store: &Store,
    file: &File<T>,
    errors: &mut Vec<Error>,
) -> T {
    store.read(file).unwrap_or_else(|error| {
        errors.push(error);
        T::default()
    })
}

pub struct Prelude {
    pub settings: Settings,
    pub cache: ScanCache,
    pub data: Data,
}

impl Prelude {
    pub fn load(store: &Store) -> Self {
        let data = Data::load(store);
        Self {
            settings: store.read(&SETTINGS).unwrap_or_default(),
            cache: store.read(&SCAN_CACHE).unwrap_or_default(),
            data,
        }
    }
}

type Write = Box<dyn FnOnce(&Store) -> Result<(), Error> + Send>;

enum Order {
    Write(Write),
    Load(u64),
}

pub enum Reply {
    Failed(Error),
    Loaded(u64, Box<Data>),
}

pub struct Writer {
    orders: Option<Sender<Order>>,
    replies: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
    edits: u64,
}

impl Writer {
    pub fn new(store: Arc<Store>, ctx: Context) -> Self {
        let (orders, queue) = channel();
        let (sender, replies) = channel();
        let thread = thread::spawn(move || {
            for order in queue {
                let reply = match order {
                    Order::Write(write) => match write(&store) {
                        Ok(()) => continue,
                        Err(error) => Reply::Failed(error),
                    },
                    Order::Load(edits) => Reply::Loaded(edits, Box::new(Data::load(&store))),
                };
                let _ = sender.send(reply);
                ctx.request_repaint();
            }
        });
        Self {
            orders: Some(orders),
            replies,
            thread: Some(thread),
            edits: 0,
        }
    }

    pub fn write(&mut self, write: impl FnOnce(&Store) -> Result<(), Error> + Send + 'static) {
        self.edits += 1;
        self.send(Order::Write(Box::new(write)));
    }

    pub fn reload(&self) {
        self.send(Order::Load(self.edits));
    }

    pub fn poll(&self) -> Option<Reply> {
        match self.replies.try_recv().ok()? {
            Reply::Loaded(edits, _) if edits != self.edits => {
                self.reload();
                None
            }
            reply => Some(reply),
        }
    }

    pub fn save_settings(&mut self, settings: &Settings) {
        let settings = settings.clone();
        self.write(move |store| {
            store.set_aside_corrupt(&SETTINGS)?;
            store.update(&SETTINGS, |saved| *saved = settings).map(drop)
        });
    }

    pub fn save_cache(&mut self, cache: ScanCache) {
        self.write(move |store| {
            let _ = store.set_aside_corrupt(&SCAN_CACHE);
            store.update(&SCAN_CACHE, |saved| *saved = cache).map(drop)
        });
    }

    pub fn finish(&mut self) {
        self.orders = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn send(&self, order: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(order);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{EngineKind, Source, Thumbnail, Version};

    #[test]
    fn scan_cache_and_settings_survive_a_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let cache = ScanCache {
            scanned_at: 1.5,
            projects: vec![Project {
                path: r"C:\A\A.uproject".into(),
                name: "A".into(),
                version: "5.7".into(),
                engine_version: Some("5.7".into()),
                last_modified: 12.25,
                thumbnail: Some(Thumbnail::Data("data:image/png;base64,AA".into())),
                launch_profiles: Vec::new(),
            }],
            engines: vec![Engine {
                path: r"C:\UE_5.7".into(),
                version: Version::parse("5.7.4").unwrap(),
                kind: EngineKind::Installed,
                editor: None,
                sources: vec![Source::LauncherV2],
                incomplete: false,
                needs_repair: true,
            }],
            engine_sizes: BTreeMap::from([("x".into(), 7)]),
        };
        let settings = Settings {
            language: Some("tr".into()),
            sort: Sort::Engine,
            ..Settings::default()
        };
        let mut writer = Writer::new(Arc::new(Store::new(dir.path())), Context::default());
        writer.save_cache(cache.clone());
        writer.save_settings(&settings);
        writer.finish();
        let prelude = Prelude::load(&store);
        assert_eq!(prelude.cache, cache);
        assert_eq!(prelude.settings, settings);
    }

    #[test]
    fn a_load_older_than_an_edit_is_repeated() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = Writer::new(Arc::new(Store::new(dir.path())), Context::default());
        writer.reload();
        writer.write(|store| store.toggle_favorite("C:/A.uproject").map(drop));
        let data = loop {
            if let Some(Reply::Loaded(_, data)) = writer.poll() {
                break data;
            }
            thread::yield_now();
        };
        assert_eq!(data.favorites.len(), 1);
    }
}
