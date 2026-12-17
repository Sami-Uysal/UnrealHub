use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};
use tempfile::TempDir;
use unreal_hub::{
    Code, ProjectDir,
    backup::{backup_name, create_backup},
    detect::{Locations, ProjectInput, Reporter, find_editor, scan_engines, scan_projects},
    git,
    ini::{ConfigFile, ENGINE_FILE, QUICK_SETTINGS},
    jobs::{Control, Job},
    launch::{logs_folder, project_editor},
    library::{Folders, thumbnail_data},
    plugins::{engine_plugins, plugin_references, project_plugins, set_plugin},
    projects::{
        cached_size, clean_cache, clone_project, delete_project, engine_association, measure_size,
        project_stats, switch_engine,
    },
    store::{self, Store},
};

const UPROJECT: &str = concat!(
    "{\r\n",
    "\t\"FileVersion\": 3,\r\n",
    "\t\"EngineAssociation\": \"5.6\",\r\n",
    "\t\"Description\": \"a, \\\"b\\\" [c] {\",\r\n",
    "\t\"Modules\": [ { \"Name\":\"Game\" } ],\r\n",
    "\t\"Plugins\": [\r\n",
    "\t\t{\r\n",
    "\t\t\t\"Name\": \"Water\",\r\n",
    "\t\t\t\"Enabled\": false,\r\n",
    "\t\t\t\"SupportedTargetPlatforms\": [ \"Win64\" ]\r\n",
    "\t\t},\r\n",
    "\t\t{ \"Name\": \"NoFlag\" }\r\n",
    "\t]\r\n",
    "}",
);

fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

fn temp() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = unreal_hub::paths::canonical(dir.path());
    (dir, path)
}

fn game(root: &Path) -> PathBuf {
    let dir = root.join("My Oyun ğ");
    for file in [
        "Intermediate/a/b.obj",
        "DerivedDataCache/x.ddc",
        "Saved/Logs/Game.log",
        "Binaries/Win64/Game.dll",
        ".git/config",
        ".vs/x",
        ".gitignore",
        "Content/BP_Hero.uasset",
        "Content/Maps/Çöl.umap",
        "Content/Maps/Rock.uasset",
        "Source/Game/Game.cpp",
        "Source/Game/Game.h",
        "Plugins/Tool/Binaries/Tool.dll",
    ] {
        write(dir.join(file), file);
    }
    fs::create_dir_all(dir.join("Content/Empty")).unwrap();
    let project = dir.join("Game.uproject");
    write(&project, UPROJECT);
    project
}

fn link(target: &Path, link: &Path) {
    #[cfg(windows)]
    {
        let output = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([link, target])
            .output()
            .unwrap();
        assert!(output.status.success());
    }
    #[cfg(not(windows))]
    std::os::unix::fs::symlink(target, link).unwrap();
}

fn files(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                pending.push(entry.path());
            } else {
                let path = entry.path();
                let relative = path.strip_prefix(root).unwrap();
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}

fn code<T: std::fmt::Debug>(result: Result<T, unreal_hub::Error>) -> Code {
    result.unwrap_err().code
}

fn cancelled() -> Control {
    let control = Control::default();
    control.cancel.cancel();
    control
}

const KEPT: [&str; 8] = [
    ".gitignore",
    "Content/BP_Hero.uasset",
    "Content/Maps/Rock.uasset",
    "Content/Maps/Çöl.umap",
    "Game.uproject",
    "Plugins/Tool/Binaries/Tool.dll",
    "Source/Game/Game.cpp",
    "Source/Game/Game.h",
];

#[test]
fn refuses_paths_that_are_not_projects() {
    let (_guard, root) = temp();
    write(root.join("NoProject/Intermediate/keep"), "x");
    write(root.join("NoProject/Game.txt"), "x");
    fs::create_dir_all(root.join("Dir/Folder.uproject")).unwrap();
    for path in [
        "NoProject/Game.uproject",
        "NoProject/Game.txt",
        "NoProject",
        "Dir/Folder.uproject",
    ] {
        let path = root.join(path);
        let control = Control::default();
        assert_eq!(code(clean_cache(&path, &control)), Code::NotProject);
        assert_eq!(code(delete_project(&path, &control)), Code::NotProject);
        assert_eq!(
            code(clone_project(&path, "New", &control)),
            Code::NotProject
        );
        let target = root.join("x.zip");
        assert_eq!(
            code(create_backup(&path, &target, &control)),
            Code::NotProject
        );
        assert_eq!(code(switch_engine(&path, "5.7")), Code::NotProject);
        assert_eq!(code(git::init(&path, false)), Code::NotProject);
    }
    assert_eq!(text(root.join("NoProject/Intermediate/keep")), "x");
    assert!(!root.join("x.zip").exists());

    let project = ProjectDir::open(game(&root)).unwrap();
    for path in ["", "..", "../x", "Config/../../x", "/x"] {
        assert_eq!(code(project.inside(path)), Code::UnsafePath, "{path}");
    }
}

#[test]
fn cleans_only_caches_and_never_follows_links() {
    let (_guard, root) = temp();
    let project = game(&root);
    let dir = project.parent().unwrap();
    let outside = root.join("Outside");
    write(outside.join("precious.txt"), "x");
    link(&outside, &dir.join("Intermediate").join("Link"));
    let locked = dir.join("Intermediate/readonly.txt");
    write(&locked, "x");
    let mut permissions = fs::metadata(&locked).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&locked, permissions).unwrap();

    assert_eq!(code(clean_cache(&project, &cancelled())), Code::Cancelled);
    assert!(locked.exists());
    clean_cache(&project, &Control::default()).unwrap();
    assert!(!dir.join("Intermediate").exists() && !dir.join("DerivedDataCache").exists());
    assert!(dir.join("Saved/Logs/Game.log").exists() && dir.join("Binaries").exists());
    assert_eq!(text(outside.join("precious.txt")), "x");
    clean_cache(&project, &Control::default()).unwrap();

    write(dir.join("Intermediate/keep"), "x");
    link(&outside, &dir.join("DerivedDataCache"));
    let result = clean_cache(&project, &Control::default());
    assert_eq!(code(result), Code::UnsafePath);
    assert!(dir.join("Intermediate/keep").exists());
    assert_eq!(text(outside.join("precious.txt")), "x");
}

#[test]
fn clones_without_generated_folders() {
    let (_guard, root) = temp();
    let project = game(&root);
    let outside = root.join("Outside");
    write(outside.join("shared.uasset"), "x");
    link(&outside, &project.with_file_name("Content").join("Shared"));

    let control = Control::default();
    for name in ["", "..", "a/b", "My Oyun ğ/x", "nul"] {
        assert_eq!(
            code(clone_project(&project, name, &control)),
            Code::InvalidName
        );
    }
    assert_eq!(
        code(clone_project(&project, "Outside", &control)),
        Code::AlreadyExists
    );
    assert_eq!(
        code(clone_project(&project, "Kopya", &cancelled())),
        Code::Cancelled
    );
    assert_eq!(fs::read_dir(&root).unwrap().count(), 2);

    let copied = clone_project(&project, "Kopya", &control).unwrap();
    assert_eq!(copied.path, root.join("Kopya/Kopya.uproject"));
    assert_eq!(copied.skipped, [Path::new("Content").join("Shared")]);
    assert_eq!(text(&copied.path), UPROJECT);
    let mut expected = KEPT.map(|name| name.replace("Game.uproject", "Kopya.uproject"));
    expected.sort();
    assert_eq!(files(&root.join("Kopya")), expected);
    assert!(root.join("Kopya/Content/Empty").is_dir());
    assert!(project.exists());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 3);
}

#[test]
fn backs_up_to_a_zip_without_caches() {
    let (_guard, root) = temp();
    let project = game(&root);
    let name = backup_name(&project).unwrap();
    assert!(name.starts_with("My Oyun ğ_Backup_") && name.ends_with(".zip"));
    let out = root.join("out");
    fs::create_dir(&out).unwrap();
    let target = out.join(name);

    let job_project = project.clone();
    let job_target = target.clone();
    let mut job = Job::start(move |control| create_backup(&job_project, &job_target, control));
    let backup = job.wait().unwrap().unwrap();
    assert_eq!(job.progress().total, job.progress().done);
    assert_eq!(backup.files, KEPT.len());
    assert_eq!(backup.size, fs::metadata(&target).unwrap().len());

    let mut zip = zip::ZipArchive::new(fs::File::open(&target).unwrap()).unwrap();
    let mut found = HashMap::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).unwrap();
        let mut contents = String::new();
        entry.read_to_string(&mut contents).unwrap();
        assert!(entry.is_dir() || entry.last_modified().unwrap().year() > 2000);
        found.insert(entry.name().unwrap().into_owned(), contents);
    }
    assert!(found.contains_key("Content/Empty/"));
    found.retain(|name, _| !name.ends_with('/'));
    let mut names: Vec<_> = found.keys().map(String::as_str).collect();
    names.sort();
    assert_eq!(names, KEPT);
    assert_eq!(found["Game.uproject"], UPROJECT);
    assert_eq!(found["Content/Maps/Çöl.umap"], "Content/Maps/Çöl.umap");

    let before = fs::read(&target).unwrap();
    let control = Control::default();
    assert_eq!(
        code(create_backup(&project, &target, &control)),
        Code::AlreadyExists
    );
    assert_eq!(fs::read(&target).unwrap(), before);
    assert_eq!(
        code(create_backup(&project, &out.join("x.rar"), &control)),
        Code::InvalidName
    );
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
}

#[test]
fn cancelled_backup_leaves_nothing_behind() {
    let (_guard, root) = temp();
    let project = game(&root);
    let mut seed = 1u32;
    let noise: Vec<u8> = std::iter::repeat_with(|| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as u8
    })
    .take(64 << 20)
    .collect();
    write(project.with_file_name("Content").join("big.uasset"), noise);
    let out = root.join("out");
    fs::create_dir(&out).unwrap();
    let target = out.join("a.zip");
    let mut job = Job::start(move |control| create_backup(&project, &target, control));
    while job.progress().total == 0 {
        assert!(job.poll().is_none());
        thread::sleep(Duration::from_micros(200));
    }
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    job.cancel();
    assert_eq!(code(job.wait().unwrap()), Code::Cancelled);
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
}

#[test]
fn switches_the_engine_with_a_backup() {
    let (_guard, root) = temp();
    let project = game(&root);
    assert_eq!(switch_engine(&project, "5.6").unwrap(), None);
    let backup = switch_engine(&project, "{ABC}").unwrap().unwrap();
    assert_eq!(text(&backup), UPROJECT);
    assert_eq!(text(&project), UPROJECT.replace("\"5.6\"", "\"{ABC}\""));

    for broken in [
        "{\"EngineAssociation\": \"5.6\",}",
        "[]",
        "",
        "{\"Plugins\": 5}",
    ] {
        write(&project, broken);
        assert_eq!(code(switch_engine(&project, "5.7")), Code::FileCorrupt);
        assert_eq!(text(&project), broken);
    }
    write(&project, "\u{feff}{}");
    switch_engine(&project, "5.7").unwrap();
    assert_eq!(
        fs::read(&project).unwrap(),
        "\u{feff}{\n\t\"EngineAssociation\": \"5.7\"\n}".as_bytes()
    );
}

#[test]
fn resolves_editors_and_associations() {
    let (_guard, root) = temp();
    let project = game(&root);
    let (installed, source) = (root.join("UE_5.6"), root.join("Custom"));
    for (path, minor) in [(&installed, 6), (&source, 9)] {
        let version = json!({"MajorVersion": 5, "MinorVersion": minor, "PatchVersion": 1});
        write(path.join("Engine/Build/Build.version"), version.to_string());
        write(path.join("Engine/Binaries/Win64/UnrealEditor.exe"), "");
    }
    write(installed.join("Engine/Build/InstalledBuild.txt"), "");
    let mut locations = Locations::default();
    let folders = [installed.clone(), source.clone()];
    let engines = scan_engines(&locations, &folders, &Reporter::silent()).engines;
    let name = |index: usize, locations: &Locations| engine_association(&engines[index], locations);
    assert_eq!(name(1, &locations).unwrap(), "5.6");
    assert_eq!(code(name(0, &locations)), Code::EngineUnregistered);
    locations.registry.builds.items = vec![("{GUID}".into(), source.clone())];
    assert_eq!(name(0, &locations).unwrap(), "{GUID}");

    let editor = project_editor(&project, &locations, &engines).unwrap();
    assert_eq!(Some(editor), find_editor(&installed));
    switch_engine(&project, "{guid}").unwrap();
    let editor = project_editor(&project, &locations, &engines).unwrap();
    assert_eq!(Some(editor), find_editor(&source));
    switch_engine(&project, "4.27").unwrap();
    let missing = project_editor(&project, &locations, &engines);
    assert_eq!(code(missing), Code::EngineMissing);

    let dir = project.parent().unwrap();
    assert_eq!(logs_folder(&project).unwrap(), dir.join("Saved/Logs"));
    fs::remove_dir_all(dir.join("Saved")).unwrap();
    assert_eq!(logs_folder(&project).unwrap(), dir);
}

#[test]
fn edits_plugin_references_in_place() {
    let (_guard, root) = temp();
    let project = game(&root);
    set_plugin(&project, "Water", Some(false)).unwrap();
    assert_eq!(text(&project), UPROJECT);
    set_plugin(&project, "water", Some(true)).unwrap();
    let enabled = UPROJECT.replace("\"Enabled\": false", "\"Enabled\": true");
    assert_eq!(text(&project), enabled);
    set_plugin(&project, "NoFlag", Some(true)).unwrap();
    let flagged = enabled.replace("\"NoFlag\"", "\"NoFlag\", \"Enabled\": true");
    assert_eq!(text(&project), flagged);
    set_plugin(&project, "Yeni", Some(false)).unwrap();
    let added = flagged.replace(
        "true }\r\n\t]",
        "true },\r\n\t\t{\r\n\t\t\t\"Name\": \"Yeni\",\r\n\t\t\t\"Enabled\": false\r\n\t\t}\r\n\t]",
    );
    assert_eq!(text(&project), added);
    let references = plugin_references(&project).unwrap();
    let states: Vec<_> = references
        .iter()
        .map(|item| (item.name.as_str(), item.enabled))
        .collect();
    assert_eq!(states, [("Water", true), ("NoFlag", true), ("Yeni", false)]);
    set_plugin(&project, "Yeni", None).unwrap();
    assert_eq!(text(&project), flagged);
    set_plugin(&project, "Water", None).unwrap();
    set_plugin(&project, "NoFlag", None).unwrap();
    assert!(text(&project).contains("\"Plugins\": []"));
    assert_eq!(code(set_plugin(&project, "a/b", None)), Code::InvalidName);

    write(&project, "{\n  \"FileVersion\": 3\n}\n");
    set_plugin(&project, "A\"b", Some(true)).unwrap();
    let value: Value = serde_json::from_str(&text(&project)).unwrap();
    assert_eq!(
        value,
        json!({"FileVersion": 3, "Plugins": [{"Name": "A\"b", "Enabled": true}]})
    );
    assert!(text(&project).starts_with("{\n  \"FileVersion\": 3,\n  \"Plugins\": [\n"));
}

#[test]
fn lists_plugins_with_their_state() {
    let (_guard, root) = temp();
    let project = game(&root);
    let plugins = project.with_file_name("Plugins");
    write(
        plugins.join("Tool/Tool.uplugin"),
        "\u{feff}{\"FriendlyName\": \"The Tool\", \"Modules\": [{\"Name\": \"Tool\"},],}",
    );
    write(plugins.join("Tool/Inner/Hidden.uplugin"), "{}");
    write(plugins.join("Tool/Resources/Icon128.png"), "");
    write(
        plugins.join("Group/Off/Off.uplugin"),
        "{\"EnabledByDefault\": false}",
    );
    write(plugins.join("Broken/Broken.uplugin"), "{");
    link(&plugins, &plugins.join("Loop"));
    let (found, errors) = project_plugins(&project, &Reporter::silent());
    let names: Vec<_> = found.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["Off", "Tool"]);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, Code::SourceCorrupt);
    assert_eq!(found[1].friendly_name, "The Tool");
    assert_eq!(found[1].modules, ["Tool"]);
    assert!(found[1].icon.is_some());
    set_plugin(&project, "tool", Some(false)).unwrap();
    let references = plugin_references(&project).unwrap();
    assert!(!found[0].is_enabled(&references) && !found[1].is_enabled(&references));
    assert!(found[1].is_enabled(&[]));

    write(
        root.join("UE/Engine/Plugins/FX/Niagara/Niagara.uplugin"),
        "{}",
    );
    let (found, errors) = engine_plugins(&root.join("UE"), &Reporter::silent());
    assert!(found.len() == 1 && errors.is_empty() && !found[0].enabled_by_default);
}

#[test]
fn edits_config_files_without_touching_other_bytes() {
    let (_guard, root) = temp();
    let path = game(&root);
    let project = ProjectDir::open(&path).unwrap();
    assert!(ConfigFile::list(&project).unwrap().is_empty());
    let config = project.dir.join("Config");
    let body = "[/Script/Engine.RendererSettings]\r\nr.Nanite=1\r\n+A=x\n+A=x\r\n; \u{e7}\r\n";
    let utf16: Vec<u8> = std::iter::once(0xFEFF)
        .chain(body.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let latin: Vec<u8> = body.chars().map(|c| c as u8).collect();
    write(config.join(ENGINE_FILE), &utf16);
    write(config.join("DefaultGame.INI"), &latin);
    write(config.join("notes.txt"), "");
    assert_eq!(
        ConfigFile::list(&project).unwrap(),
        [ENGINE_FILE, "DefaultGame.INI"]
    );
    for (name, original) in [(ENGINE_FILE, &utf16), ("DefaultGame.INI", &latin)] {
        let mut file = ConfigFile::open(&project, name).unwrap();
        file.save().unwrap();
        assert_eq!(&fs::read(config.join(name)).unwrap(), original);
        let nanite = QUICK_SETTINGS[2];
        assert_eq!(file.ini.get(nanite.section, nanite.key), Some("1"));
        file.ini.set(nanite.section, nanite.key, "0").unwrap();
        file.save().unwrap();
        let mut expected = original.clone();
        let index = expected.iter().position(|byte| *byte == b'1').unwrap();
        expected[index] = b'0';
        assert_eq!(fs::read(config.join(name)).unwrap(), expected);
    }

    let mut file = ConfigFile::open(&project, "DefaultGame.INI").unwrap();
    file.ini.set("A", "k", "ğ").unwrap();
    assert_eq!(code(file.save()), Code::InvalidValue);
    let mut file = ConfigFile::open(&project, "DefaultGame.INI").unwrap();
    file.ini.set("A", "k", "1").unwrap();
    write(config.join("DefaultGame.INI"), "[Other]\n");
    assert_eq!(code(file.save()), Code::FileChanged);
    assert_eq!(text(config.join("DefaultGame.INI")), "[Other]\n");

    write(root.join("secret.ini"), "x");
    for name in [
        "../../secret.ini",
        r"..\..\secret.ini",
        "notes.txt",
        "a.ini:b.ini",
    ] {
        let result = ConfigFile::open(&project, name).map(|_| ());
        assert_eq!(code(result), Code::UnsafePath, "{name}");
    }
    fs::remove_dir_all(&config).unwrap();
    link(&root, &config);
    let result = ConfigFile::open(&project, "secret.ini").map(|_| ());
    assert_eq!(code(result), Code::UnsafePath);
}

#[test]
fn measures_sizes_and_counts_content() {
    let (_guard, root) = temp();
    let project = game(&root);
    let name = project.to_str().unwrap();
    let store = Store::new(root.join("data"));
    assert_eq!(cached_size(&store, name).unwrap(), None);
    let expected: u64 = files(project.parent().unwrap())
        .iter()
        .map(|file| fs::metadata(project.with_file_name(file)).unwrap().len())
        .sum();
    let control = Control::default();
    assert_eq!(measure_size(&store, name, &control).unwrap(), expected);
    assert_eq!(cached_size(&store, name).unwrap(), Some(expected));
    fs::File::options()
        .write(true)
        .open(&project)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    assert_eq!(cached_size(&store, name).unwrap(), None);

    let stats = project_stats(&project, &control).unwrap();
    assert_eq!(
        (
            stats.blueprints,
            stats.assets,
            stats.maps,
            stats.cpp,
            stats.headers
        ),
        (1, 2, 1, 1, 1)
    );
}

#[test]
fn stores_project_details_under_one_key() {
    let (_guard, root) = temp();
    let project = game(&root);
    let name = project.to_str().unwrap();
    let store = Store::new(root.join("data"));
    let other = if cfg!(windows) {
        name.to_uppercase()
    } else {
        name.to_string()
    };
    store.hide_project(name).unwrap();
    store.add_project(&project).unwrap();
    let config = store.add_project(&project).unwrap();
    assert_eq!(
        config.project_paths,
        [project.parent().unwrap().to_str().unwrap()]
    );
    assert!(store.read(&store::EXCLUDED).unwrap().is_empty());
    let missing = store.add_project(&root.join("x.uproject"));
    assert_eq!(code(missing), Code::NotProject);

    store
        .edit_project(name, |item| item.name = Some("Yeni".into()))
        .unwrap();
    store
        .edit_project(&other, |item| item.thumbnail = Some("t.png".into()))
        .unwrap();
    let config = store.read(&store::CONFIG).unwrap();
    assert_eq!(config.project_overrides.len(), 1);
    let input = ProjectInput::load(&store);
    let scan = scan_projects(&Locations::default(), &input, &Reporter::silent());
    assert_eq!(scan.projects[0].name, "Yeni");

    store.set_note(name, "a\nb").unwrap();
    store.set_note(&other, "c").unwrap();
    assert_eq!(store.read(&store::NOTES).unwrap().len(), 1);
    let tags = [" a ", "a", "", "b"].map(String::from);
    store.set_tags(name, &tags).unwrap();
    let all = store.read(&store::TAGS).unwrap();
    assert_eq!(store::find(&all, &other).unwrap(), &["a", "b"]);

    let folder = project.parent().unwrap().to_str().unwrap();
    let config = store.remove_folder(Folders::Projects, folder).unwrap();
    assert!(config.project_paths.is_empty());

    let image = root.join("image.jpg");
    write(&image, [0xFF, 0xD8, 0xFF, 0]);
    assert_eq!(
        thumbnail_data(&image).unwrap(),
        "data:image/jpeg;base64,/9j/AA=="
    );
    assert_eq!(code(thumbnail_data(&project)), Code::FileCorrupt);
}

#[test]
fn edits_the_task_board() {
    let (_guard, root) = temp();
    let store = Store::new(&root);
    let board = store
        .edit_board("A.uproject", |board| {
            let todo = board.add_list(" To Do ").unwrap();
            let done = board.add_list("Done").unwrap();
            assert!(board.add_list(" ").is_none());
            let first = board.add_card(&todo, "One", "").unwrap();
            let second = board.add_card(&todo, "Two", " text ").unwrap();
            assert_ne!(first, second);
            assert!(board.add_card("x", "Lost", "").is_none());
            assert!(!board.move_card(&first, "x", 0));
            assert!(board.move_card(&first, &done, 9));
            assert!(board.edit_card(&first, "Uno", "d"));
            assert!(!board.edit_card(&first, "", ""));
            board.move_list(&done, 0);
        })
        .unwrap();
    assert_eq!(store.board("A.uproject").unwrap(), board);
    let titles: Vec<_> = board.lists.iter().map(|list| list.title.as_str()).collect();
    assert_eq!(titles, ["Done", "To Do"]);
    assert_eq!(board.lists[0].cards[0].title, "Uno");
    assert_eq!(board.lists[1].cards[0].description.as_deref(), Some("text"));
    let (list, card) = (
        board.lists[0].id.clone(),
        board.lists[1].cards[0].id.clone(),
    );
    let board = store
        .edit_board("A.uproject", |board| {
            board.remove_list(&list);
            board.remove_card(&card);
        })
        .unwrap();
    assert!(board.lists.len() == 1 && board.lists[0].cards.is_empty());
}

#[test]
fn refuses_to_recycle_unsafe_folders() {
    let (_guard, root) = temp();
    let project = game(&root);
    let control = Control::default();
    assert_eq!(
        code(delete_project(&project, &cancelled())),
        Code::Cancelled
    );

    let parent = root.join("Parent.uproject");
    write(&parent, "{}");
    let error = delete_project(&parent, &control).unwrap_err();
    assert_eq!(error.code, Code::UnsafePath);
    assert_eq!(error.path, project.parent().unwrap());

    let alias = root.join("Alias");
    link(project.parent().unwrap(), &alias);
    let result = delete_project(&alias.join("Game.uproject"), &control);
    assert_eq!(code(result), Code::UnsafePath);
    assert!(project.exists() && parent.exists());
}

#[cfg(windows)]
#[test]
#[ignore = "leaves a small folder in the recycle bin"]
fn moves_a_project_to_the_recycle_bin() {
    let (_guard, root) = temp();
    let dir = root.join(format!("unreal-hub-test-{}", std::process::id()));
    let project = dir.join("Game.uproject");
    write(&project, "{}");
    delete_project(&project, &Control::default()).unwrap();
    assert!(!dir.exists() && root.exists());
}

#[cfg(windows)]
#[test]
#[ignore = "needs the C$ administrative share"]
fn never_deletes_where_there_is_no_recycle_bin() {
    let (_guard, root) = temp();
    let project = game(&root);
    let share = project.to_str().unwrap().replacen(':', "$", 1);
    let share = PathBuf::from(format!(r"\\localhost\{share}"));
    assert!(share.exists());
    let result = delete_project(&share, &Control::default());
    assert_eq!(code(result), Code::RecycleFailed);
    assert!(project.exists());
}

fn git_command(dir: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
        ])
        .args(arguments)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "{arguments:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

use unreal_hub::git::{Change, ChangeKind};

#[test]
fn works_with_a_git_repository() {
    let (_guard, root) = temp();
    let project = game(&root);
    let dir = project.parent().unwrap();
    fs::remove_dir_all(dir.join(".git")).unwrap();
    fs::remove_file(dir.join(".gitignore")).unwrap();
    let control = Control::default();
    assert!(!git::is_repository(&project).unwrap());
    assert_eq!(code(git::status(&project)), Code::GitNotRepository);
    assert_eq!(
        code(git::commit_all(&project, &control)),
        Code::GitNotRepository
    );

    let lfs = Command::new("git")
        .args(["lfs", "version"])
        .output()
        .is_ok_and(|output| output.status.success());
    git::init(&project, lfs).unwrap();
    assert!(git::is_repository(&project).unwrap());
    assert_eq!(dir.join(".gitattributes").exists(), lfs);
    assert_eq!(code(git::init(&project, false)), Code::AlreadyExists);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
    ] {
        git_command(dir, &["config", "--local", key, value]);
    }
    assert!(git::history(&project, None, 0, 10).unwrap().is_empty());
    let status = git::status(&project).unwrap();
    assert!(status.commit.is_none() && status.branch.is_some() && status.changes > 0);

    let first = git::commit_all(&project, &control).unwrap();
    let tracked = git_command(dir, &["-c", "core.quotepath=off", "ls-files"]);
    assert!(tracked.contains("Content/Maps/Çöl.umap") && !tracked.contains("Saved/"));
    assert!(!tracked.contains("Intermediate"));
    assert_eq!(
        code(git::commit_all(&project, &control)),
        Code::GitNoChanges
    );
    write(dir.join("Content/new file.txt"), "x");
    fs::rename(
        dir.join("Source/Game/Game.h"),
        dir.join("Source/Game/Renamed.h"),
    )
    .unwrap();
    git_command(dir, &["add", "Source"]);
    write(project.with_extension("ini"), "x");
    git_command(dir, &["add", "Game.ini"]);
    let change = |kind, path: &str| Change {
        kind,
        path: path.into(),
    };
    let status = git::status(&project).unwrap();
    assert_eq!((status.changes, status.unfinished), (3, false));
    assert_eq!(
        status.files,
        [
            change(ChangeKind::Added, "Game.ini"),
            change(ChangeKind::Renamed, "Source/Game/Renamed.h"),
            change(ChangeKind::Added, "Content/new file.txt"),
        ]
    );
    git::commit_all(&project, &control).unwrap();

    git_command(dir, &["checkout", "-q", "-b", "yan/dal", &first]);
    write(dir.join("Content/new file.txt"), "y");
    git_command(dir, &["add", "."]);
    git_command(dir, &["commit", "-q", "-m", "konu, \"x\"\n\ngövde\nsatır"]);
    git_command(dir, &["tag", "v1"]);
    let history = git::history(&project, None, 0, 10).unwrap();
    assert_eq!(history.len(), 3);
    let branch = git::history(&project, Some("heads/yan/dal"), 0, 10).unwrap();
    assert_eq!(branch.len(), 2);
    let commit = history.iter().find(|item| item.message == "konu, \"x\"");
    let commit = commit.unwrap();
    assert_eq!(commit.parents, [first.as_str()]);
    assert_eq!(commit.body, "gövde\nsatır");
    assert_eq!(commit.refs, ["HEAD -> yan/dal", "tag: v1"]);
    assert_eq!(history[2].hash, first);
    assert!(history[2].message.starts_with("Auto-Backup: "));
    assert_eq!(git::history(&project, None, 1, 1).unwrap().len(), 1);

    let status = git::status(&project).unwrap();
    assert_eq!(status.branch.as_deref(), Some("yan/dal"));
    assert_eq!(status.branches.len(), 2);
    assert_eq!(status.changes, 0);
    let other = status.branches.iter().find(|name| *name != "yan/dal");
    let merge = Command::new("git")
        .args(["merge", other.unwrap()])
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(!merge.status.success());
    let status = git::status(&project).unwrap();
    assert_eq!((status.conflicts, status.unfinished), (1, true));
    assert_eq!(
        status.files[0],
        change(ChangeKind::Conflict, "Content/new file.txt")
    );
    assert_eq!(code(git::commit_all(&project, &control)), Code::GitBusy);
    git_command(dir, &["merge", "--abort"]);
    git_command(dir, &["checkout", "-q", "--detach"]);
    assert_eq!(git::status(&project).unwrap().branch, None);
}

#[test]
fn git_backup_stays_inside_the_project_folder() {
    let (_guard, root) = temp();
    let project = root.join("Game/Game.uproject");
    write(&project, "{}");
    write(root.join("other.txt"), "x");
    git_command(&root, &["init", "-q"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
    ] {
        git_command(&root, &["config", "--local", key, value]);
    }
    git_command(&root, &["add", "other.txt"]);
    git::commit_all(&project, &Control::default()).unwrap();
    assert_eq!(
        git_command(&root, &["show", "--format=", "--name-only", "HEAD"]).trim(),
        "Game/Game.uproject"
    );
    assert!(git_command(&root, &["status", "--porcelain"]).contains("A  other.txt"));
}
