use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::channel,
    time::{Duration, SystemTime},
};
use tempfile::TempDir;
use unreal_hub::{
    Code,
    detect::{
        Cancel, EngineKind, Event, Locations, Project, ProjectInput, ProjectScan, Read, Reporter,
        Resolver, Source, SourceState, Thumbnail, find_editor, scan_engines, scan_projects,
    },
    store::{self, BACKUP_DIR, Config, Store},
};

fn write(path: impl AsRef<Path>, contents: impl ToString) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents.to_string()).unwrap();
}

fn temp() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = unreal_hub::paths::canonical(dir.path());
    (dir, path)
}

fn engine(path: &Path, version: [u32; 3], installed: bool) {
    let [major, minor, patch] = version;
    write(
        path.join("Engine/Build/Build.version"),
        json!({"MajorVersion": major, "MinorVersion": minor, "PatchVersion": patch}),
    );
    if installed {
        write(path.join("Engine/Build/InstalledBuild.txt"), "");
    } else {
        fs::create_dir_all(path.join("Engine/Source")).unwrap();
    }
}

fn link(target: &Path, link: &Path) {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([link, target])
            .output()
            .unwrap()
            .status;
        assert!(status.success());
    }
    #[cfg(not(windows))]
    std::os::unix::fs::symlink(target, link).unwrap();
}

fn read<T>(items: Vec<T>) -> Read<T> {
    Read {
        items,
        present: true,
        errors: Vec::new(),
    }
}

fn projects_in(folders: &[&Path]) -> ProjectScan {
    let input = ProjectInput {
        folders: folders.iter().map(|path| path.to_path_buf()).collect(),
        ..ProjectInput::default()
    };
    scan_projects(&Locations::default(), &input, &Reporter::silent())
}

fn project_paths(scan: &ProjectScan) -> Vec<PathBuf> {
    sorted(
        scan.projects
            .iter()
            .map(|project| project.path.clone())
            .collect(),
    )
}

fn sorted(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn finds_engines_in_nested_duplicate_and_cyclic_folders() {
    let (_guard, root) = temp();
    let folder = root.join("Engines");
    let source = folder.join("Deep").join("SourceBuild-CustomName");
    let installed = folder
        .join("Releases")
        .join("Deep")
        .join("UE_not_the_real_version");
    engine(&source, [5, 10, 2], false);
    engine(&installed, [5, 7, 1], true);
    fs::create_dir_all(folder.join("UE_999")).unwrap();
    write(
        folder.join("Malformed/Engine/Build/Build.version"),
        "{invalid",
    );
    write(
        folder.join("NoEngine/Engine/Build/Build.version"),
        json!({"MajorVersion": 5, "MinorVersion": 1, "PatchVersion": 0}),
    );
    link(&folder, &source.join("Cycle"));

    let folders = [
        folder.clone(),
        source.clone(),
        installed.clone(),
        folder,
        root.join("Missing"),
    ];
    let scan = scan_engines(&Locations::default(), &folders, &Reporter::silent());
    let found: Vec<_> = scan
        .engines
        .iter()
        .map(|engine| (engine.path.clone(), engine.version.to_string(), engine.kind))
        .collect();
    assert_eq!(
        found,
        [
            (source.clone(), "5.10.2".into(), EngineKind::Source),
            (installed, "5.7.1".into(), EngineKind::Installed),
        ]
    );
    let alone = scan_engines(&Locations::default(), &[source], &Reporter::silent());
    assert_eq!(alone.engines.len(), 1);
}

#[test]
fn merges_engine_sources_and_survives_broken_ones() {
    let (_guard, root) = temp();
    let (a, b, c) = (
        root.join("UE_5.8"),
        root.join("UE_5.7"),
        root.join("UE_5.6"),
    );
    engine(&a, [5, 8, 4], true);
    engine(&b, [5, 7, 4], true);
    engine(&c, [5, 6, 1], true);
    write(a.join("Engine/Binaries/Win64/UnrealEditor.exe"), "");
    let epic = root.join("epic");
    write(
        epic.join("cache/prod/engines-cache.json"),
        json!([
            {"appId": {"appName": "UE_5.8"}, "installed": false, "incomplete": true, "installLocation": a},
            {"appId": {"appName": "UE_5.5"}, "installed": false, "installLocation": null},
            7,
        ]),
    );
    let data = root.join("ProgramData");
    write(
        data.join("Epic/UnrealEngineLauncher/LauncherInstalled.dat"),
        json!({"InstallationList": [
            {"AppName": "UE_5.7", "InstallLocation": b},
            {"AppName": "Fortnite", "InstallLocation": c},
        ]}),
    );
    write(
        data.join("Epic/EpicGamesLauncher/Data/Manifests/x.item"),
        json!({"AppName": "UE_5.6", "InstallLocation": c}),
    );
    let mut locations = Locations {
        epic_data: Some(epic.clone()),
        program_data: Some(data),
        ..Locations::default()
    };
    locations.registry.builds = read(vec![(
        "5.8".into(),
        a.to_string_lossy().replace('\\', "/").into(),
    )]);
    locations.registry.installed = read(vec![("5.5".into(), root.join("UE_5.5"))]);

    let scan = scan_engines(&locations, &[], &Reporter::silent());
    let versions: Vec<_> = scan
        .engines
        .iter()
        .map(|engine| engine.version.to_string())
        .collect();
    assert_eq!(versions, ["5.8.4", "5.7.4", "5.6.1"]);
    assert!(scan.engines[0].incomplete);
    assert_eq!(
        scan.engines[0].sources,
        [Source::LauncherV2, Source::UserRegistry]
    );
    assert_eq!(scan.engines[0].editor, find_editor(&a));
    assert!(scan.engines[0].editor.is_some() && scan.engines[1].editor.is_none());
    let states: Vec<_> = scan
        .sources
        .iter()
        .map(|source| (source.state, source.found, source.stale))
        .collect();
    assert_eq!(
        states,
        [
            (SourceState::Ok, 1, 0),
            (SourceState::Ok, 1, 0),
            (SourceState::Ok, 0, 1),
            (SourceState::Ok, 2, 0),
            (SourceState::Missing, 0, 0),
        ]
    );

    write(epic.join("cache/prod/engines-cache.json"), "{broken");
    let scan = scan_engines(&locations, &[], &Reporter::silent());
    assert_eq!(scan.engines.len(), 3);
    assert_eq!(scan.sources[0].state, SourceState::Failed);
    assert_eq!(scan.sources[0].errors[0].code, Code::SourceCorrupt);
}

#[test]
fn finds_projects_and_prunes_generated_trees() {
    let (_guard, root) = temp();
    let folder = root.join("Projects");
    let first = folder.join("Root.uproject");
    let nested = folder.join("A").join("B").join("C").join("Nested.UPROJECT");
    let second = nested.with_file_name("Second.uproject");
    let source = root.join("SourceEngine");
    let sample = source.join("Samples").join("SourceProject.uproject");
    engine(&source, [5, 10, 2], false);
    write(&first, json!({"EngineAssociation": "5.7"}));
    write(&nested, json!({"EngineAssociation": "5.10"}));
    write(&second, json!({"EngineAssociation": "5.6"}));
    write(&sample, json!({"EngineAssociation": ""}));
    for generated in [
        "Saved",
        "Intermediate",
        "node_modules",
        "Plugins/Example",
        "$RECYCLE.BIN",
    ] {
        write(folder.join(generated).join("Generated.uproject"), "{}");
    }
    for index in 0..200 {
        write(
            folder.join(format!("Content/Resource{index}/Generated.uproject")),
            "{}",
        );
    }
    link(&folder, &folder.join("A").join("Cycle"));

    let expected = sorted(vec![first, nested.clone(), second]);
    let scan = projects_in(&[&folder, nested.parent().unwrap(), &folder]);
    assert_eq!(project_paths(&scan), expected);
    assert!(scan.directories < 10);

    let scan = projects_in(&[&source]);
    assert_eq!(project_paths(&scan), [sample]);
    assert_eq!(scan.projects[0].engine_version.as_deref(), Some("5.10.2"));
    assert_eq!(scan.projects[0].version, "Unknown");

    let explicit = projects_in(&[&folder.join("Content").join("Resource0")]);
    assert_eq!(explicit.projects.len(), 1);

    let alias = root.join("Alias");
    link(&folder, &alias);
    assert_eq!(project_paths(&projects_in(&[&alias])), expected);
    assert_eq!(project_paths(&projects_in(&[&alias, &folder])), expected);

    let (sender, events) = channel();
    let input = ProjectInput {
        folders: vec![folder],
        ..ProjectInput::default()
    };
    let cancel = Cancel::default();
    let reporter = Reporter::new(sender, cancel.clone());
    scan_projects(&Locations::default(), &input, &reporter);
    let events: Vec<_> = events.try_iter().collect();
    let count =
        |test: fn(&Event<Project>) -> bool| events.iter().filter(|event| test(event)).count();
    assert_eq!(count(|event| matches!(event, Event::Found(_))), 3);
    assert!(count(|event| matches!(event, Event::Progress { .. })) > 0);
    cancel.cancel();
    let scan = scan_projects(&Locations::default(), &input, &reporter);
    assert!(scan.cancelled && scan.projects.is_empty());
}

#[test]
fn resolves_engine_associations() {
    let (_guard, root) = temp();
    let source = root.join("Custom");
    let installed = root.join("UE_5.7");
    engine(&source, [5, 10, 2], false);
    engine(&installed, [5, 7, 1], true);
    let guid = "12345678-1234-1234-1234-123456789abc";
    let mut locations = Locations::default();
    locations.registry.builds = read(vec![
        (format!("{{{}}}", guid.to_uppercase()), source.clone()),
        ("5.6".into(), root.join("Gone")),
    ]);
    let resolver = Resolver::new(&locations);
    let outside = root.join("Game").join("Game.uproject");
    let inside = source.join("Samples").join("Game.uproject");
    let version = |project: &Path, association: &str| resolver.version(project, association);
    assert_eq!(
        version(&outside, &format!("{{{guid}}}")).as_deref(),
        Some("5.10.2")
    );
    assert_eq!(version(&inside, "").as_deref(), Some("5.10.2"));
    assert_eq!(version(&outside, "5.7").as_deref(), Some("5.7"));
    assert_eq!(version(&outside, "{unknown}"), None);

    let engines = scan_engines(
        &Locations::default(),
        std::slice::from_ref(&root),
        &Reporter::silent(),
    )
    .engines;
    let path =
        |project: &Path, association: &str| resolver.engine_path(project, association, &engines);
    assert_eq!(path(&outside, guid), Some(source.clone()));
    assert_eq!(path(&outside, "5.7"), Some(installed));
    assert_eq!(path(&outside, "5.1"), None);
    assert_eq!(path(&outside, "5.6"), None);
    assert_eq!(path(&inside, ""), Some(source));
}

#[test]
fn combines_stored_recent_and_scanned_projects() {
    let (_guard, root) = temp();
    let folder = root.join("Projects");
    let first = folder.join("Root.uproject");
    let nested = folder.join("A").join("Nested.uproject");
    let hidden = folder.join("A").join("Hidden.uproject");
    let recent = root.join("Çalışma").join("Recent").join("Recent.uproject");
    let sibling = root.join("Çalışma").join("Other").join("Other.uproject");
    for (age, path) in [&nested, &first, &hidden, &recent, &sibling]
        .into_iter()
        .enumerate()
    {
        write(path, json!({"EngineAssociation": "5.7"}));
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60 * age as u64))
            .unwrap();
    }
    let screenshot = folder.join("Saved").join("AutoScreenshot.png");
    write(&screenshot, "fixture");
    let data = root.join("data");
    write(
        data.join("config.json"),
        json!({
            "enginePaths": [], "projectPaths": [folder, folder],
            "projectOverrides": {first.to_str().unwrap(): {
                "name": "Root override",
                "launchProfiles": [{"id": "x", "name": "Test", "args": "-game"}],
            }},
        }),
    );
    write(
        data.join("projects.json"),
        json!([
            {"id": first, "path": first, "name": "Root", "version": "5.7", "lastModified": 1},
            {"id": "gone", "path": root.join("Gone.uproject"), "name": "Gone", "version": "5.7", "lastModified": 1},
        ]),
    );
    write(data.join("excluded-projects.json"), json!([hidden]));
    let settings = format!(
        "CreatedProjectPaths={}\r\nRecentlyOpenedProjectFiles=(ProjectName=\"{}\",LastOpenTime=2026.02.02-19.41.30)\r\nRecentlyOpenedProjectFiles=(ProjectName=\"{}\")\r\n",
        root.join("Çalışma").display(),
        recent.to_string_lossy().replace('\\', "/"),
        root.join("Nowhere.uproject").display(),
    );
    let utf16: Vec<u8> = [0xFEFF]
        .into_iter()
        .chain(settings.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let ini = root.join("UnrealEngine/5.7/Saved/Config/WindowsEditor/EditorSettings.ini");
    write(&ini, "");
    fs::write(&ini, utf16).unwrap();

    let store = Store::new(&data);
    let before = names(&data);
    let locations = Locations {
        unreal_settings: Some(root.join("UnrealEngine")),
        ..Locations::default()
    };
    let input = ProjectInput::load(&store);
    let scan = scan_projects(&locations, &input, &Reporter::silent());
    let paths: Vec<_> = scan
        .projects
        .iter()
        .map(|project| project.path.clone())
        .collect();
    assert_eq!(paths, [nested, first, recent, sibling]);
    let project = &scan.projects[1];
    assert_eq!(project.name, "Root override");
    assert_eq!(project.launch_profiles[0].args, "-game");
    assert_eq!(project.engine_version.as_deref(), Some("5.7"));
    assert_eq!(project.thumbnail, Some(Thumbnail::File(screenshot)));
    let stale: Vec<_> = scan.sources.iter().map(|source| source.stale).collect();
    assert_eq!(stale, [1, 1, 0]);
    assert_eq!(names(&data), before);

    write(data.join("projects.json"), "{broken");
    let input = ProjectInput::load(&store);
    assert_eq!(input.errors[0].code, Code::StoreCorrupt);
    let scan = scan_projects(&locations, &input, &Reporter::silent());
    assert_eq!(scan.projects.len(), 4);
    assert_eq!(scan.errors.len(), 1);
}

#[test]
fn round_trips_every_file_without_losing_fields() {
    let (_guard, dir) = temp();
    let store = Store::new(&dir);
    let json = |name: &str| -> Value {
        serde_json::from_str(&fs::read_to_string(dir.join(name)).unwrap()).unwrap()
    };
    macro_rules! check {
        ($file:expr, $data:expr, $change:expr, $pointer:expr, $value:expr) => {{
            let mut expected = $data;
            write(dir.join($file.name), &expected);
            store.update(&$file, $change).unwrap();
            *expected.pointer_mut($pointer).unwrap() = $value;
            assert_eq!(json($file.name), expected, "{}", $file.name);
        }};
    }
    check!(
        store::CONFIG,
        json!({
            "enginePaths": ["D:\\Unreal"], "projectPaths": [], "vaultPaths": ["C:\\Vault"],
            "projectOverrides": {"P.uproject": {"name": "P", "color": "red",
                "launchProfiles": [{"id": "1", "name": "n", "args": "-game", "env": {"A": 1}}]}},
        }),
        |config| config.project_paths.push("C:\\Projects".into()),
        "/projectPaths",
        json!(["C:\\Projects"])
    );
    check!(
        store::PROJECTS,
        json!([{"id": "a", "name": "A", "path": "C:\\A.uproject", "version": "5.7",
            "lastModified": 1779365223827.3364, "thumbnail": "data:image/png;base64,AA", "future": [1, null]}]),
        |projects| projects[0].name = "B".into(),
        "/0/name",
        json!("B")
    );
    check!(
        store::FAVORITES,
        json!(["A.uproject"]),
        |items| items.push("x".into()),
        "",
        json!(["A.uproject", "x"])
    );
    check!(
        store::TAGS,
        json!({"A.uproject": ["Öğren"]}),
        |tags| tags.get_mut("A.uproject").unwrap().push("y".into()),
        "/A.uproject",
        json!(["Öğren", "y"])
    );
    check!(
        store::NOTES,
        json!({"A.uproject": "not\nsatır", "B.uproject": "b"}),
        |notes| *notes.get_mut("B.uproject").unwrap() = "c".into(),
        "/B.uproject",
        json!("c")
    );
    check!(
        store::KANBAN,
        json!({"A.uproject": {"view": "x", "lists": [{"id": "l", "title": "T", "wip": 3,
            "cards": [{"id": "c", "title": "C", "description": "d", "createdAt": 1779365223827i64, "due": "y"}]}]}}),
        |boards| boards.get_mut("A.uproject").unwrap().lists[0].title = "U".into(),
        "/A.uproject/lists/0/title",
        json!("U")
    );
    check!(
        store::SIZES,
        json!({"A.uproject": {"size": 29063469022u64, "lastModified": 1779365223827.3364, "files": 2}}),
        |sizes| sizes.get_mut("A.uproject").unwrap().size = 1,
        "/A.uproject/size",
        json!(1)
    );
    assert!(names(&dir).iter().all(|name| !name.ends_with(".tmp")));
}

#[test]
fn backs_up_once_before_the_first_write() {
    let (_guard, root) = temp();
    let dir = root.join("data");
    let store = Store::new(&dir);
    assert_eq!(store.read(&store::CONFIG).unwrap(), Config::default());
    assert!(!dir.exists());
    write(dir.join("favorites.json"), "[\"old\"]");
    write(dir.join("epic_library_cache.json"), "{}");
    write(dir.join("epic_token.json"), "{}");
    write(dir.join("Preferences"), "{}");
    write(
        dir.join(format!("{BACKUP_DIR}.partial/favorites.json")),
        "half",
    );
    store.update(&store::FAVORITES, |_| {}).unwrap();
    assert!(!dir.join(BACKUP_DIR).exists());

    store.toggle_favorite("new").unwrap();
    store.toggle_favorite("newer").unwrap();
    let backup = dir.join(BACKUP_DIR);
    assert_eq!(
        names(&backup),
        ["epic_library_cache.json", "favorites.json"]
    );
    assert_eq!(
        fs::read_to_string(backup.join("favorites.json")).unwrap(),
        "[\"old\"]"
    );
    assert_eq!(
        store.read(&store::FAVORITES).unwrap(),
        ["old", "new", "newer"]
    );
    assert!(!dir.join(format!("{BACKUP_DIR}.partial")).exists());
}

#[test]
fn never_overwrites_a_corrupt_file() {
    let (_guard, dir) = temp();
    let store = Store::new(&dir);
    for broken in ["{\"enginePaths\": [", "", "{\"enginePaths\": 5}"] {
        write(dir.join("config.json"), broken);
        let error = store
            .update(&store::CONFIG, |config| config.engine_paths.clear())
            .unwrap_err();
        assert_eq!(error.code, Code::StoreCorrupt);
        assert_eq!(fs::read_to_string(dir.join("config.json")).unwrap(), broken);
    }
    write(dir.join("excluded.json"), "{");
    assert!(store.hide_project("A.uproject").is_err());
    assert_eq!(names(&dir), ["config.json", "excluded.json"]);

    let moved = store.set_aside_corrupt(&store::CONFIG).unwrap().unwrap();
    assert_eq!(fs::read_to_string(moved).unwrap(), "{\"enginePaths\": 5}");
    assert_eq!(store.set_aside_corrupt(&store::CONFIG).unwrap(), None);
    store
        .update(&store::CONFIG, |config| {
            config.project_paths.push("x".into())
        })
        .unwrap();
}

#[test]
fn hides_projects_for_the_app_and_the_plugin() {
    let (_guard, dir) = temp();
    let store = Store::new(&dir);
    let file = |name: &str| -> Vec<String> {
        serde_json::from_str(&fs::read_to_string(dir.join(name)).unwrap()).unwrap()
    };
    let (old, new) = (dir.join("Old.uproject"), dir.join("New.uproject"));
    let (old, new) = (old.to_str().unwrap(), new.to_str().unwrap());
    write(dir.join("excluded-projects.json"), json!([old]));
    store.sync_hidden().unwrap();
    assert_eq!(file("excluded.json"), [old]);
    store.hide_project(new).unwrap();
    store.hide_project(new).unwrap();
    assert_eq!(file("excluded.json"), [old, new]);
    assert_eq!(file("excluded-projects.json"), [old, new]);
    store.unhide_project(old).unwrap();
    assert_eq!(file("excluded.json"), [new]);
    assert_eq!(file("excluded-projects.json"), [new]);
}

#[test]
fn remembers_only_engines_the_plugin_cannot_see() {
    let (_guard, dir) = temp();
    let store = Store::new(&dir);
    let parent = dir.join("Unreal");
    store
        .update(&store::CONFIG, |config| {
            config.engine_paths = vec![parent.to_str().unwrap().into()];
        })
        .unwrap();
    let engines = [
        parent.join("UE_5.7"),
        parent.join("Custom"),
        dir.join("UE_5.8"),
    ];
    store.remember_engines(&engines).unwrap();
    let config = store.remember_engines(&engines).unwrap();
    assert_eq!(
        config.engine_paths,
        [&parent, &engines[1], &engines[2]].map(|path| path.to_str().unwrap().to_string())
    );
}
