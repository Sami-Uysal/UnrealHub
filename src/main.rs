#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod epic_cli;

use serde::Serialize;
use serde_json::{Value, json};
use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};
use unreal_hub::{
    Error, ProjectDir,
    detect::{Locations, ProjectInput, Reporter, scan_engines, scan_projects},
    epic, git,
    ini::ConfigFile,
    jobs::Control,
    plugins::{engine_plugins, plugin_references, project_plugins},
    projects,
    store::{CONFIG, Store},
    ui,
};

const USAGE: &str = "usage: unreal-hub [--data-dir DIR]
       unreal-hub scan engines|projects [--data-dir DIR]
       unreal-hub engine plugins DIR
       unreal-hub project size|stats|plugins|configs|git|log FILE.uproject
       unreal-hub epic login-url|login|status|logout [--data-dir DIR]
       unreal-hub epic library [--refresh] [--data-dir DIR]
       unreal-hub epic vault [DIR] [--data-dir DIR]
       unreal-hub epic download ARTIFACT_ID [--data-dir DIR]
       unreal-hub epic install ARTIFACT_ID FILE.uproject [--overwrite|--skip] [--any-engine] [--data-dir DIR]";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Output<T> {
    elapsed_ms: f64,
    #[serde(flatten)]
    scan: T,
}

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args().skip(1).collect();
    if !arguments.is_empty() {
        ui::attach_console();
    }
    match run(arguments) {
        Ok(json) if json.is_empty() => ExitCode::SUCCESS,
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn run(mut arguments: Vec<String>) -> Result<String, String> {
    let dir = match arguments.iter().position(|item| item == "--data-dir") {
        Some(index) if index + 1 < arguments.len() => {
            let value = PathBuf::from(arguments.remove(index + 1));
            arguments.remove(index);
            value
        }
        Some(_) => return Err(USAGE.into()),
        None => Store::default_dir().ok_or("no data directory")?,
    };
    let store = Store::new(dir);
    let started = Instant::now();
    let words: Vec<_> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] => ui::run(store).map(|()| String::new()),
        ["scan", "engines"] => {
            let config = store.read(&CONFIG).map_err(|error| error.to_string())?;
            let folders: Vec<_> = config.engine_paths.iter().map(PathBuf::from).collect();
            let scan = scan_engines(&Locations::system(), &folders, &Reporter::silent());
            print(started, scan)
        }
        ["scan", "projects"] => {
            let input = ProjectInput::load(&store);
            let scan = scan_projects(&Locations::system(), &input, &Reporter::silent());
            print(started, scan)
        }
        ["engine", "plugins", engine] => {
            let (plugins, errors) = engine_plugins(Path::new(engine), &Reporter::silent());
            print(started, json!({"plugins": plugins, "errors": errors}))
        }
        ["project", what, project] => {
            let value = inspect(what, Path::new(project)).map_err(|error| error.to_string())?;
            print(started, json!({*what: value.ok_or(USAGE)?}))
        }
        command if command == epic::WINDOW_COMMAND => epic::show_window(&epic::login_url()),
        ["epic", command @ ..] => {
            let value = epic_cli::run(store, command)?;
            print(started, value.ok_or(USAGE)?)
        }
        _ => Err(USAGE.into()),
    }
}

fn inspect(what: &str, project: &Path) -> Result<Option<Value>, Error> {
    let control = Control::default();
    Ok(Some(match what {
        "size" => json!(projects::project_size(project, &control)?),
        "stats" => json!(projects::project_stats(project, &control)?),
        "git" => json!(git::status(project)?),
        "log" => json!(git::history(project, None, 0, 50)?),
        "configs" => json!(ConfigFile::list(&ProjectDir::open(project)?)?),
        "plugins" => {
            let references = plugin_references(project)?;
            let (plugins, errors) = project_plugins(project, &Reporter::silent());
            json!({"references": references, "installed": plugins, "errors": errors})
        }
        _ => return Ok(None),
    }))
}

fn print(started: Instant, scan: impl Serialize) -> Result<String, String> {
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    serde_json::to_string_pretty(&Output { elapsed_ms, scan }).map_err(|error| error.to_string())
}
