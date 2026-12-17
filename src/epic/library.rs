use super::{
    Epic,
    auth::now_ms,
    http::{Request, query},
    manifest::{hex, sha1},
    plain_id,
};
use crate::{
    Code, Error,
    detect::{Locations, Resolver, association, compare_versions, version_group},
    files::overwrite,
    jobs::Control,
    store::{FAB_LIBRARY, Store},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const PICTURES: &str = "store-images";
const PICTURE_LIMIT: u64 = 16 << 20;
const FRESH_MS: f64 = 3_600_000.0;
const MAX_PAGES: usize = 1000;
const CATALOG_BATCH: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    AssetPack,
    CodePlugin,
    CompleteProject,
    Engine,
    Other(String),
}

impl Kind {
    fn parse(text: &str) -> Self {
        match &*text.to_uppercase() {
            "ASSET_PACK" => Self::AssetPack,
            "CODE_PLUGIN" => Self::CodePlugin,
            "COMPLETE_PROJECT" => Self::CompleteProject,
            "ENGINE" => Self::Engine,
            _ => Self::Other(text.to_string()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shop {
    Fab,
    Marketplace,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    pub namespace: String,
    pub title: String,
    pub shop: Shop,
    pub kind: Option<Kind>,
    pub seller: Option<String>,
    pub thumbnail: Option<String>,
    pub listing: Option<String>,
    pub legacy_id: Option<String>,
    pub versions: Vec<AssetVersion>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetVersion {
    pub artifact_id: String,
    pub engines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    pub assets: Vec<Asset>,
    pub fetched_at: f64,
    #[serde(skip_deserializing)]
    pub errors: Vec<Error>,
    complete: bool,
}

impl Library {
    pub fn find(&self, artifact_id: &str) -> Option<(&Asset, &AssetVersion)> {
        self.assets.iter().find_map(|asset| {
            let version = asset
                .versions
                .iter()
                .find(|version| version.artifact_id == artifact_id)?;
            Some((asset, version))
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum VersionChoice<'a> {
    Match(&'a AssetVersion),
    NoMatch {
        engine: Option<String>,
        available: &'a [AssetVersion],
    },
}

impl Asset {
    pub fn version_for(&self, engine: Option<&str>) -> VersionChoice<'_> {
        let engine = engine.and_then(version_group);
        let found = self.versions.iter().find(|version| {
            engine
                .as_ref()
                .is_some_and(|engine| version.engines.contains(engine))
        });
        match found {
            Some(version) => VersionChoice::Match(version),
            None => VersionChoice::NoMatch {
                engine,
                available: &self.versions,
            },
        }
    }
}

pub fn project_engine(project: &Path, locations: &Locations) -> Option<String> {
    let association = association(project).unwrap_or_default();
    Resolver::new(locations).version(project, &association)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Listing {
    pub title: String,
    pub description: String,
    pub seller: Option<String>,
    pub images: Vec<String>,
    pub engines: Vec<String>,
    pub kind: Option<Kind>,
}

pub(super) fn forget(store: &Store) {
    let _ = fs::remove_file(store.dir().join(FAB_LIBRARY.name));
    let _ = fs::remove_dir_all(store.dir().join(PICTURES));
}

impl Epic {
    pub fn picture(&self, url: &str) -> Result<PathBuf, Error> {
        let folder = self.store.dir().join(PICTURES);
        let path = folder.join(hex(&sha1(url.as_bytes())));
        if path.is_file() {
            return Ok(path);
        }
        let bytes = self
            .http
            .download("picture", url, PICTURE_LIMIT)
            .map_err(|(_, error)| error)?;
        fs::create_dir_all(&folder)
            .and_then(|()| overwrite(&path, &bytes))
            .map_err(|error| Error::new(Code::FileWrite, &path, error))?;
        Ok(path)
    }

    pub fn cached_library(&self) -> Option<Library> {
        self.store
            .read(&FAB_LIBRARY)
            .ok()
            .filter(|library| library.fetched_at > 0.0)
    }

    pub fn library(&self, force: bool, control: &Control) -> Result<Library, Error> {
        let account = self.account_id()?;
        let now = now_ms();
        let fresh = self.cached_library().filter(|library| {
            library.complete && (0.0..FRESH_MS).contains(&(now - library.fetched_at))
        });
        if let Some(library) = fresh.filter(|_| !force) {
            return Ok(library);
        }
        let mut assets = self.fab_assets(&account, control)?;
        let mut errors = Vec::new();
        match self.marketplace_assets(control) {
            Ok((items, catalog_error)) => {
                let known: HashSet<_> = assets
                    .iter()
                    .flat_map(|asset| asset.legacy_id.iter().chain([&asset.id]))
                    .cloned()
                    .collect();
                assets.extend(items.into_iter().filter(|item| !known.contains(&item.id)));
                errors.extend(catalog_error);
            }
            Err(error) if matches!(error.code, Code::Cancelled | Code::EpicSignedOut) => {
                return Err(error);
            }
            Err(error) => errors.push(error),
        }
        assets.sort_by_cached_key(|asset| (asset.title.to_lowercase(), asset.id.clone()));
        let library = Library {
            assets,
            fetched_at: now,
            complete: errors.is_empty(),
            errors,
        };
        if self.store.read(&FAB_LIBRARY).is_err() {
            forget(&self.store);
        }
        self.store
            .update(&FAB_LIBRARY, |cached| *cached = library.clone())?;
        Ok(library)
    }

    pub fn listing(&self, uid: &str, control: &Control) -> Result<Listing, Error> {
        let url = format!("{}/i/listings/{}", self.endpoints.fab, plain_id(uid)?);
        let get = |label, url| self.http.call(&Request::get(label, url), control);
        let item = get("listing", url.clone())?.json()?;
        let format = get(
            "listing-format",
            format!("{url}/asset-formats/unreal-engine"),
        )
        .and_then(|reply| reply.json());
        let format = match format {
            Err(error) if error.code == Code::Cancelled => return Err(error),
            format => format.unwrap_or_default(),
        };
        let mut engines: Vec<_> = list(&format["versions"])
            .flat_map(|version| list(&version["engineVersions"]))
            .filter_map(|engine| version_group(engine.as_str()?))
            .collect();
        sort_engines(&mut engines);
        let details = format["techDetails"].as_object();
        let method = details
            .into_iter()
            .flat_map(|details| details.values())
            .find_map(|detail| text(&detail["distributionMethod"]));
        Ok(Listing {
            title: text(&item["title"]).unwrap_or_default(),
            description: text(&item["description"]).unwrap_or_default(),
            seller: text(&item["user"]["sellerName"]),
            images: list(&item["medias"])
                .filter_map(|media| text(&media["mediaUrl"]))
                .filter(|url| url.starts_with("https://"))
                .collect(),
            engines,
            kind: method.as_deref().map(Kind::parse),
        })
    }

    fn fab_assets(&self, account: &str, control: &Control) -> Result<Vec<Asset>, Error> {
        let account = plain_id(account)?;
        let url = format!("{}/e/accounts/{account}/ue/library", self.endpoints.fab);
        let items = self.pages("fab-library", &url, &[("count", "100")], control, |page| {
            (page["results"].as_array(), &page["cursors"]["next"])
        })?;
        let mut seen = HashSet::new();
        Ok(items
            .iter()
            .filter_map(fab_asset)
            .filter(|asset| seen.insert((asset.namespace.clone(), asset.id.clone())))
            .collect())
    }

    fn marketplace_assets(&self, control: &Control) -> Result<(Vec<Asset>, Option<Error>), Error> {
        let url = format!("{}/library/api/public/items", self.endpoints.library);
        let fields = [("includeMetadata", "true")];
        let records = self.pages("library-service", &url, &fields, control, |page| {
            let cursor = &page["responseMetadata"]["nextCursor"];
            (page["records"].as_array(), cursor)
        })?;
        let mut assets: BTreeMap<String, Asset> = BTreeMap::new();
        for record in records.iter().filter(|item| item["namespace"] == "ue") {
            let Some(name) = text(&record["appName"]).filter(|name| plain_id(name).is_ok()) else {
                continue;
            };
            let id = text(&record["catalogItemId"]).unwrap_or_else(|| name.clone());
            let asset = assets.entry(id.clone()).or_insert_with(|| Asset {
                id,
                namespace: "ue".into(),
                title: clean_title(&name),
                shop: Shop::Marketplace,
                kind: None,
                seller: None,
                thumbnail: None,
                listing: None,
                legacy_id: None,
                versions: Vec::new(),
            });
            if !asset.versions.iter().any(|item| item.artifact_id == name) {
                asset.versions.push(AssetVersion {
                    engines: name_engine(&name).into_iter().collect(),
                    artifact_id: name,
                });
            }
        }
        let error = match self.add_catalog(&mut assets, control) {
            Err(error) if error.code == Code::Cancelled => return Err(error),
            result => result.err(),
        };
        Ok((assets.into_values().collect(), error))
    }

    fn add_catalog(
        &self,
        assets: &mut BTreeMap<String, Asset>,
        control: &Control,
    ) -> Result<(), Error> {
        let ids: Vec<_> = assets.keys().cloned().collect();
        for batch in ids.chunks(CATALOG_BATCH) {
            let mut fields: Vec<_> = batch.iter().map(|id| ("id", id.as_str())).collect();
            fields.extend([("country", "US"), ("locale", "en")]);
            let url = format!(
                "{}/catalog/api/shared/namespace/ue/bulk/items?{}",
                self.endpoints.catalog,
                query(&fields)
            );
            let items = self
                .authorized(Request::get("catalog", url), control)?
                .json()?;
            for id in batch {
                let (Some(asset), Some(item)) = (assets.get_mut(id), items.get(id)) else {
                    continue;
                };
                if let Some(title) = text(&item["title"]) {
                    asset.title = title;
                }
                asset.seller = text(&item["developer"]);
                asset.thumbnail = image(&item["keyImages"]);
                for version in &mut asset.versions {
                    let release = list(&item["releaseInfo"])
                        .find(|release| release["appId"] == version.artifact_id.as_str());
                    let apps = release.map(|release| &release["compatibleApps"]);
                    version.engines.extend(
                        apps.into_iter()
                            .flat_map(list)
                            .filter_map(|app| version_group(app.as_str()?)),
                    );
                    sort_engines(&mut version.engines);
                }
            }
        }
        Ok(())
    }

    fn pages(
        &self,
        label: &'static str,
        url: &str,
        fields: &[(&str, &str)],
        control: &Control,
        parts: impl Fn(&Value) -> (Option<&Vec<Value>>, &Value),
    ) -> Result<Vec<Value>, Error> {
        let mut items = Vec::new();
        let mut cursors = HashSet::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_PAGES {
            control.report(items.len() as u64, 0, Path::new(label));
            let mut fields = fields.to_vec();
            fields.extend(cursor.as_deref().map(|cursor| ("cursor", cursor)));
            let request = Request::get(label, format!("{url}?{}", query(&fields)));
            let reply = self.authorized(request, control)?;
            let page = reply.json()?;
            let (found, next) = parts(&page);
            let found = found.ok_or_else(|| reply.unexpected("the item list is missing"))?;
            items.extend(found.iter().cloned());
            cursor = text(next);
            match &cursor {
                Some(next) if cursors.insert(next.clone()) => {}
                Some(_) => return Err(reply.unexpected("a page repeats")),
                None => return Ok(items),
            }
        }
        Err(Error::new(Code::EpicRefused, label, "too many pages"))
    }
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn sort_engines(engines: &mut Vec<String>) {
    engines.sort_by(|a, b| compare_versions(a, b));
    engines.dedup();
}

fn image(images: &Value) -> Option<String> {
    list(images)
        .find(|image| matches!(image["type"].as_str(), Some("Thumbnail" | "Featured")))
        .or_else(|| list(images).next())
        .and_then(|image| text(&image["url"]))
        .filter(|url| url.starts_with("https://"))
}

fn fab_asset(item: &Value) -> Option<Asset> {
    let id = text(&item["assetId"])?;
    let versions = list(&item["projectVersions"])
        .filter_map(|version| {
            let artifact_id = text(&version["artifactId"])?;
            plain_id(&artifact_id).ok()?;
            let mut engines: Vec<_> = list(&version["engineVersions"])
                .filter_map(|engine| version_group(engine.as_str()?))
                .collect();
            sort_engines(&mut engines);
            Some(AssetVersion {
                artifact_id,
                engines,
            })
        })
        .collect();
    let listing = list(&item["customAttributes"])
        .find_map(|attribute| text(&attribute["ListingIdentifier"]))
        .or_else(|| Some(text(&item["url"])?.rsplit('/').next()?.to_string()))
        .filter(|uid| plain_id(uid).is_ok());
    Some(Asset {
        title: text(&item["title"]).unwrap_or_else(|| id.clone()),
        namespace: text(&item["assetNamespace"]).unwrap_or_default(),
        shop: Shop::Fab,
        kind: text(&item["distributionMethod"]).map(|method| Kind::parse(&method)),
        seller: text(&item["seller"]),
        thumbnail: image(&item["images"]),
        listing,
        legacy_id: text(&item["legacyItemId"]),
        versions,
        id,
    })
}

fn name_engine(name: &str) -> Option<String> {
    let (_, version) = name.rsplit_once('_')?;
    version_group(version)
}

fn clean_title(name: &str) -> String {
    let title = match (name_engine(name), name.rsplit_once('_')) {
        (Some(_), Some((title, _))) => title,
        _ => name,
    };
    title.replace('_', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_incomplete_items() {
        assert_eq!(fab_asset(&json!({"title": "x"})), None);
        assert_eq!(fab_asset(&json!(null)), None);
        let asset = fab_asset(&json!({
            "assetId": "a",
            "projectVersions": [
                {"artifactId": "../x"},
                3,
                {"artifactId": "ok", "engineVersions": [null, "UE_5.10", "UE_5.9", "x"]},
            ],
            "distributionMethod": "new_kind",
            "images": [{"url": "http://x"}],
            "future": 1,
        }))
        .unwrap();
        assert_eq!((&*asset.title, asset.thumbnail), ("a", None));
        assert_eq!(asset.kind, Some(Kind::Other("new_kind".into())));
        assert_eq!(asset.versions.len(), 1);
        assert_eq!(asset.versions[0].engines, ["5.9", "5.10"]);
    }

    #[test]
    fn chooses_the_version_for_the_engine() {
        let version = |id: &str, engines: &[&str]| AssetVersion {
            artifact_id: id.into(),
            engines: engines.iter().map(|engine| engine.to_string()).collect(),
        };
        let mut asset = fab_asset(&json!({"assetId": "a"})).unwrap();
        asset.versions = vec![version("new", &["5.10"]), version("old", &["5.0", "5.1"])];
        let matched = |engine| match asset.version_for(engine) {
            VersionChoice::Match(version) => Some(version.artifact_id.as_str()),
            VersionChoice::NoMatch { available, .. } => {
                assert_eq!(available.len(), 2);
                None
            }
        };
        assert_eq!(matched(Some("5.1.1")), Some("old"));
        assert_eq!(matched(Some("5.10")), Some("new"));
        assert_eq!(matched(Some("5.2.0")), None);
        assert_eq!(matched(None), None);
    }
}
