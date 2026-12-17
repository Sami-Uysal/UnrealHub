use serde_json::{Value, json};
use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};
use unreal_hub::{
    Error,
    detect::Locations,
    epic::{
        Endpoints, Epic, InstallTarget, Kind, Library, OnConflict, VersionChoice, install,
        login_url, plan_install, project_engine, vault_item,
    },
    jobs::{Control, Job},
    store::Store,
};

pub fn run(store: Store, command: &[&str]) -> Result<Option<Value>, String> {
    let (flags, words): (Vec<&str>, Vec<&str>) =
        command.iter().partition(|word| word.starts_with("--"));
    let flag = |name: &str| flags.contains(&name);
    let known = ["--refresh", "--overwrite", "--skip", "--any-engine"];
    if flags.iter().any(|flag| !known.contains(flag)) {
        return Ok(None);
    }
    if words == ["login-url"] {
        return Ok(Some(json!({"url": login_url()})));
    }
    let text = |error: Error| error.to_string();
    let epic = Arc::new(Epic::new(Arc::new(store), Endpoints::default()));
    let locations = Locations::system();
    let control = Control::default();
    Ok(Some(match words.as_slice() {
        ["login"] => {
            eprintln!("Paste the code or the whole text of the page, then press Enter:");
            let mut line = String::new();
            io::stdin()
                .read_line(&mut line)
                .map_err(|error| error.to_string())?;
            epic.login(&line).map_err(text)?;
            json!({"signedIn": true, "status": epic.status()})
        }
        ["status"] => {
            let checked = epic.verify(&control);
            json!({"signedIn": checked.is_ok(), "check": checked.err(), "status": epic.status()})
        }
        ["logout"] => {
            let ended = epic.logout().map_err(text)?;
            json!({"signedIn": false, "endedOnServer": ended})
        }
        ["library"] => {
            let refresh = flag("--refresh");
            let library = wait(move |control| epic.library(refresh, control))?;
            json!({"count": library.assets.len(), "library": library})
        }
        ["vault"] => {
            let (items, errors) = epic.vault_items(&locations);
            let folder = epic.vault_dir(&locations).map_err(text)?;
            json!({"folder": folder, "items": items, "errors": errors})
        }
        ["vault", folder] => {
            epic.set_vault_dir(Path::new(folder)).map_err(text)?;
            json!({"folder": epic.vault_dir(&locations).map_err(text)?})
        }
        ["download", id] => {
            let vault = epic.vault_dir(&locations).map_err(text)?;
            let id = id.to_string();
            let item = wait(move |control| {
                let library = epic.library(false, control)?;
                let (asset, _) = library.find(&id).ok_or_else(|| missing(&id))?;
                epic.download(&vault, asset, &id, control)
            })?;
            json!({"downloaded": item})
        }
        ["install", id, project] => {
            let vault = epic.vault_dir(&locations).map_err(text)?;
            let item = vault_item(&vault, id).map_err(text)?;
            let library = epic.cached_library().unwrap_or_default();
            let project = PathBuf::from(project);
            let kind = library.find(id).and_then(|(asset, _)| asset.kind.clone());
            if !flag("--any-engine") && project.exists() {
                check_engine(&library, id, &project, &locations)?;
            }
            let kind = kind.or_else(|| item.kind.clone());
            let target = target(kind.as_ref(), project)?;
            let plan = plan_install(&item, kind.as_ref(), target, &control).map_err(text)?;
            let choice = match (flag("--overwrite"), flag("--skip")) {
                (true, true) => return Ok(None),
                (_, true) => OnConflict::Skip,
                (true, _) => OnConflict::Overwrite,
                _ if plan.conflicts.is_empty() => OnConflict::Skip,
                _ => return Ok(Some(json!({"installed": false, "plan": plan}))),
            };
            json!({"installed": wait(move |control| install(&plan, choice, control))?})
        }
        _ => return Ok(None),
    }))
}

fn missing(id: &str) -> Error {
    Error::new(unreal_hub::Code::AssetMissing, id, "not in the library")
}

fn check_engine(
    library: &Library,
    id: &str,
    project: &Path,
    locations: &Locations,
) -> Result<(), String> {
    let Some((asset, version)) = library.find(id) else {
        return Ok(());
    };
    let engine = project_engine(project, locations);
    match asset.version_for(engine.as_deref()) {
        VersionChoice::Match(found) if found == version => Ok(()),
        choice => Err(format!(
            "this version does not fit the project engine; choose another or add --any-engine\n{}",
            json!({"engine": engine, "versions": choice}),
        )),
    }
}

fn target(kind: Option<&Kind>, project: PathBuf) -> Result<InstallTarget, String> {
    if kind != Some(&Kind::CompleteProject) {
        return Ok(InstallTarget::Project(project));
    }
    let project = unreal_hub::paths::absolute(project);
    let name = project.file_stem().map(|name| name.to_string_lossy());
    let folder = project.parent();
    let same = folder
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy())
        == name;
    match (name, folder.and_then(Path::parent)) {
        (Some(name), Some(folder)) if same => Ok(InstallTarget::NewProject {
            name: name.into_owned(),
            folder: folder.to_path_buf(),
        }),
        _ => Err("a complete project needs a new path like FOLDER\\NAME\\NAME.uproject".into()),
    }
}

fn wait<T: Send + 'static>(
    work: impl FnOnce(&Control) -> Result<T, Error> + Send + 'static,
) -> Result<T, String> {
    let mut job = Job::start(work);
    let mut shown = None;
    loop {
        if let Some(result) = job.poll() {
            return result.map_err(|error| error.to_string());
        }
        let progress = job.progress();
        let percent = (progress.done * 100).checked_div(progress.total);
        if percent.is_some() && percent != shown {
            eprintln!("{}%", percent.unwrap_or_default());
            shown = percent;
        }
        thread::sleep(Duration::from_millis(100));
    }
}
