use serde::Serialize;
use std::{env, path::PathBuf, process::ExitCode, time::Instant};
use unreal_hub::{
    detect::{Locations, ProjectInput, Reporter, scan_engines, scan_projects},
    store::{CONFIG, Store},
};

const USAGE: &str = "usage: unreal-hub scan engines|projects [--data-dir DIR]";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Output<T> {
    elapsed_ms: f64,
    #[serde(flatten)]
    scan: T,
}

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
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
        _ => Err(USAGE.into()),
    }
}

fn print(started: Instant, scan: impl Serialize) -> Result<String, String> {
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    serde_json::to_string_pretty(&Output { elapsed_ms, scan }).map_err(|error| error.to_string())
}
