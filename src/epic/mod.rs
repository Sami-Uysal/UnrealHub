mod auth;
mod download;
pub(crate) mod http;
mod install;
mod library;
mod manifest;
mod window;

pub use auth::{Account, Status, TokenStorage, login_url};
pub use download::{VaultItem, discard_download, vault_item};
pub use install::{InstallPlan, InstallTarget, Installed, OnConflict, install, plan_install};
pub use library::{
    Asset, AssetVersion, Kind, Library, Listing, Shop, VersionChoice, project_engine,
};
pub use manifest::{Chunk, File, Guid, Hash, Manifest, Part};
pub use window::{WINDOW_COMMAND, ask_code, show_window};

use crate::{Code, Error, files::is_file_name, store::Store};
use auth::Session;
use http::{EPIC, Http};
use std::sync::{Arc, Mutex};

pub struct Endpoints {
    account: String,
    fab: String,
    library: String,
    catalog: String,
    launcher: String,
    local: Option<String>,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            account: "https://account-public-service-prod03.ol.epicgames.com".into(),
            fab: "https://www.fab.com".into(),
            library: "https://library-service.live.use1a.on.epicgames.com".into(),
            catalog: "https://catalog-public-service-prod06.ol.epicgames.com".into(),
            launcher: "https://launcher-public-service-prod06.ol.epicgames.com".into(),
            local: None,
        }
    }
}

impl Endpoints {
    pub fn local(port: u16) -> Self {
        let base = format!("http://127.0.0.1:{port}");
        Self {
            account: base.clone(),
            fab: base.clone(),
            library: base.clone(),
            catalog: base.clone(),
            launcher: base.clone(),
            local: Some(base),
        }
    }
}

pub struct Epic {
    store: Arc<Store>,
    endpoints: Endpoints,
    http: Http,
    session: Mutex<Session>,
}

impl Epic {
    pub fn new(store: Arc<Store>, endpoints: Endpoints) -> Self {
        let epic = Self {
            http: Http::new(&EPIC, endpoints.local.clone()),
            store,
            endpoints,
            session: Mutex::default(),
        };
        epic.load_session();
        epic
    }
}

fn plain_id(id: &str) -> Result<&str, Error> {
    let plain = id
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
    if plain && is_file_name(id) {
        Ok(id)
    } else {
        Err(Error::new(Code::InvalidName, id, "not a plain identifier"))
    }
}
