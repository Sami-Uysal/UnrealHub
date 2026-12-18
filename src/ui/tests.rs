use super::{
    detail::Action,
    dialogs::Dialog,
    state::{Data, Item, Prelude, ScanCache, Settings, Sort, size_key},
    *,
};
use crate::{
    detect::{EngineKind, Source, SourceState, Thumbnail, Version},
    epic::{Asset, Endpoints, Epic, Kind as Package, Library, Listing, VaultItem},
    library::Folders,
    plugins::{Plugin, PluginSource},
    store::{
        EXCLUDED, FAVORITES, KANBAN, KanbanBoard, KanbanCard, KanbanList, LaunchProfile, NOTES,
    },
};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use egui::{Vec2, accesskit::Role as Kind};
use egui_kittest::{
    Harness, HarnessBuilder,
    kittest::{NodeT, Queryable},
};
use image::{Rgb, RgbImage};
use std::{fs, io::Cursor, path::Path, thread, time::Instant};

#[path = "../../tests/mock/mod.rs"]
mod mock;

type Test = Harness<'static, App>;

fn open(
    builder: HarnessBuilder<App>,
    store: Store,
    prelude: Prelude,
    environment: Environment,
) -> Test {
    builder
        .with_max_steps(60)
        .allow_missing_glyphs()
        .with_context_setup(|ctx| {
            let fonts = egui_system_font_provider::SystemFontProvider::new();
            ctx.add_font_provider(Arc::new(fonts.with_locale(Some("zh-Hans"))));
        })
        .build_eframe(move |creation| {
            App::new(&creation.egui_ctx, Arc::new(store), prelude, environment)
        })
}

fn wait(test: &mut Test, what: &str, ready: impl Fn(&App) -> bool) {
    let started = Instant::now();
    while !ready(test.state()) {
        assert!(started.elapsed() < Duration::from_secs(20), "{what}");
        thread::sleep(Duration::from_millis(5));
        test.step();
    }
    test.run_steps(3);
}

struct Real {
    folder: tempfile::TempDir,
    test: Test,
}

impl Real {
    fn new(size: [f32; 2], projects: &[&str]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        for name in projects {
            let dir = folder.path().join("work").join(name);
            fs::create_dir_all(&dir).unwrap();
            let file = dir.join(format!("{name}.uproject"));
            fs::write(file, r#"{"FileVersion": 3, "EngineAssociation": "5.7"}"#).unwrap();
        }
        let store = Store::new(folder.path().join("data"));
        store
            .add_folder(Folders::Projects, &folder.path().join("work"))
            .unwrap();
        let mut prelude = Prelude::load(&store);
        prelude.settings = Settings {
            language: Some("en".into()),
            ..Settings::default()
        };
        let environment = Environment {
            locations: Locations::default,
            scan: true,
            custom_frame: true,
        };
        let builder = Harness::builder().with_size(size);
        let mut test = open(builder, store, prelude, environment);
        let expected = projects.len();
        wait(&mut test, "first scan", |app| {
            !app.scanning && app.projects.len() == expected && app.tasks.is_empty()
        });
        Self { folder, test }
    }

    fn store(&self) -> Store {
        Store::new(self.folder.path().join("data"))
    }

    fn project(&self, name: &str) -> PathBuf {
        let dir = self.folder.path().join("work").join(name);
        dir.join(format!("{name}.uproject"))
    }

    fn act(&mut self, action: Action, name: &str) {
        let items = self.test.state().projects.clone();
        let item = items.iter().find(|item| item.project.name == name).unwrap();
        self.test.state_mut().act(action, item);
        self.test.run_steps(3);
    }

    fn click(&mut self, name: &str) {
        self.test.get_by_role_and_label(Kind::Button, name).click();
        self.test.run_steps(3);
    }

    fn cards(&self) -> usize {
        self.test
            .query_all_by_role(Kind::Button)
            .filter(|node| {
                let label = node.accesskit_node().label();
                label.is_some_and(|label| label.ends_with(", UE 5.7"))
            })
            .count()
    }

    fn settle(&mut self) {
        wait(&mut self.test, "tasks", |app| {
            app.tasks.is_empty() && !app.scanning
        });
        self.test.state_mut().writer.finish();
    }
}

#[test]
fn search_filters_the_cards() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha", "Beta", "Alphabet"]);
    assert_eq!(real.cards(), 3);
    real.test
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    real.test.run_steps(3);
    let field = real.test.get_by_role(Kind::TextInput);
    assert!(field.is_focused());
    field.type_text("ALPHA");
    real.test.run_steps(3);
    assert_eq!(real.cards(), 2);
    real.click("Clear search");
    assert_eq!(real.cards(), 3);
}

#[test]
fn favorite_is_saved_and_shown_first() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha", "Beta"]);
    real.test.get_by_label("Beta, UE 5.7").click();
    real.test.run_steps(3);
    assert_eq!(
        real.test.state().view.selected,
        Some(paths::key(real.project("Beta")))
    );
    let on_the_panel = real
        .test
        .get_all_by_role_and_label(Kind::Button, "Add to favorites")
        .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
    on_the_panel.unwrap().click();
    real.test.run_steps(3);
    let key = paths::key(real.project("Beta"));
    assert!(real.test.state().data.favorites.contains(&key));
    real.settle();
    let saved = real.store().read(&FAVORITES).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(paths::key(&saved[0]), key);
}

#[test]
fn delete_asks_first_and_cancel_keeps_the_project() {
    let mut real = Real::new([900.0, 600.0], &["Alpha"]);
    for close in ["button", "escape", "enter"] {
        real.act(Action::Delete, "Alpha");
        let folder = real.folder.path().join("work").join("Alpha");
        real.test.get_by_label(&folder.display().to_string());
        real.test.get_by_label("Move Alpha to the recycle bin?");
        match close {
            "button" => real.click("Cancel"),
            "escape" => real.test.key_press(egui::Key::Escape),
            _ => real.test.key_press(egui::Key::Enter),
        }
        real.test.run_steps(3);
        assert!(real.test.state().dialog.is_none(), "{close}");
        assert!(real.test.state().tasks.is_empty(), "{close}");
        assert!(real.project("Alpha").exists());
    }
}

#[test]
fn removing_hides_the_project_until_it_is_shown_again() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha", "Beta"]);
    real.act(Action::Remove, "Alpha");
    real.click("Remove");
    wait(&mut real.test, "hidden", |app| {
        app.projects.len() == 1 && app.data.hidden.len() == 1 && !app.scanning
    });
    assert!(real.project("Alpha").exists());
    assert_eq!(real.store().read(&EXCLUDED).unwrap().len(), 1);
    real.click("Settings");
    real.test
        .get_by_role_and_label(Kind::Tab, "Hidden projects")
        .click();
    real.test.run_steps(30);
    real.click("Show Alpha in the list again");
    wait(&mut real.test, "shown", |app| {
        app.projects.len() == 2 && app.data.hidden.is_empty() && !app.scanning
    });
}

#[test]
fn a_copy_is_made_and_listed() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    real.act(Action::Clone, "Alpha");
    real.click("Copy");
    wait(&mut real.test, "copy", |app| {
        app.projects.len() == 2 && !app.scanning
    });
    assert!(real.project("Alpha_Copy").exists());
}

#[test]
fn a_changed_note_is_not_lost_by_escape() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    real.act(Action::Notes, "Alpha");
    let field = real.test.get_by_role(Kind::MultilineTextInput);
    field.type_text("Cook before Friday");
    real.test.run_steps(3);
    real.test.key_press(egui::Key::Escape);
    real.test.run_steps(3);
    assert!(real.test.state().dialog.is_some());
    real.click("Save");
    assert!(real.test.state().dialog.is_none());
    real.settle();
    let notes = real.store().read(&NOTES).unwrap();
    assert_eq!(notes.into_values().next().unwrap(), "Cook before Friday");
}

#[test]
fn running_work_can_be_cancelled() {
    let mut real = Real::new([900.0, 600.0], &["Alpha"]);
    real.test
        .state_mut()
        .start("x", Some("Backing up Alpha".into()), |control| {
            loop {
                control.check()?;
                thread::sleep(Duration::from_millis(2));
            }
        });
    real.test.run_steps(3);
    real.test.get_by_label("Backing up Alpha");
    real.click("Cancel");
    wait(&mut real.test, "cancelled", |app| app.tasks.is_empty());
    real.test.get_by_label("Cancelled.");
}

#[test]
fn quitting_cancels_and_waits_for_running_work() {
    let mut real = Real::new([900.0, 600.0], &["Alpha"]);
    let ended = Arc::new(Mutex::new(false));
    let flag = ended.clone();
    real.test
        .state_mut()
        .start("x", Some("Work".into()), move |control| {
            while control.check().is_ok() {
                thread::sleep(Duration::from_millis(2));
            }
            thread::sleep(Duration::from_millis(60));
            *flag.lock().unwrap() = true;
            control.check()?;
            done(|_| {})
        });
    real.test.state_mut().quit();
    real.test.run_steps(2);
    assert!(!*ended.lock().unwrap());
    real.test.get_by_label("Finishing running work");
    wait(&mut real.test, "quit", |app| app.tasks.is_empty());
    assert!(*ended.lock().unwrap());
}

#[test]
fn narrow_window_opens_and_closes_the_panel() {
    let mut real = Real::new([900.0, 600.0], &["Alpha"]);
    assert!(real.test.query_by_label("Back up").is_none());
    real.test.get_by_label("Alpha, UE 5.7").focus();
    real.test.run_steps(2);
    real.test.key_press(egui::Key::Enter);
    real.test.run_steps(3);
    assert!(real.test.state().sheet);
    real.test.get_by_role_and_label(Kind::Button, "Back up");
    real.test.key_press(egui::Key::Escape);
    real.test.run_steps(3);
    assert!(!real.test.state().sheet);
}

#[test]
fn an_idle_window_does_not_repaint() {
    let mut demo = demo([1440.0, 860.0], "en", 12);
    let item = demo.state().projects[0].clone();
    for screen in [
        Screen::Projects,
        Screen::Engines,
        Screen::Settings,
        Screen::Board,
        Screen::History,
        Screen::Config,
        Screen::Market,
    ] {
        demo.state_mut().open_page(screen, &item);
        demo.run();
        let root = &demo.output().viewport_output[&egui::ViewportId::ROOT];
        assert_eq!(root.repaint_delay, Duration::MAX, "{screen:?}");
    }
}

#[test]
fn every_text_key_exists_in_every_language() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut keys: Vec<String> = [
        "projects.count",
        "projects.changes",
        "engines.count",
        "git.conflicts",
        "config.unsaved",
        "marketplace.count",
        "marketplace.kept",
    ]
    .map(|key| format!("{key}One"))
    .into();
    keys.extend(theme::ACCENTS.map(|accent| format!("settings.colors.{}", accent.code)));
    for entry in fs::read_dir(root.join("src/ui")).unwrap() {
        let path = entry.unwrap().path();
        if path.ends_with("tests.rs") {
            continue;
        }
        let code = fs::read_to_string(path).unwrap();
        keys.extend(
            code.split('"')
                .filter(|word| {
                    word.split_once('.').is_some_and(|(group, name)| {
                        !group.is_empty()
                            && !name.is_empty()
                            && group.chars().all(|letter| letter.is_ascii_alphabetic())
                            && name
                                .chars()
                                .all(|letter| letter.is_ascii_alphanumeric() || letter == '.')
                            && !matches!(name, "png" | "ron" | "json" | "ttf")
                    })
                })
                .map(str::to_string),
        );
    }
    assert!(keys.len() > 150);
    for entry in fs::read_dir(root.join("locales")).unwrap() {
        let path = entry.unwrap().path();
        let json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        for key in &keys {
            let pointer = format!("/{}", key.replace('.', "/"));
            let value = json.pointer(&pointer);
            assert!(
                value.is_some_and(|value| value.is_string()),
                "{key} {path:?}"
            );
        }
    }
}

fn scene(seed: u32) -> Thumbnail {
    let colors: [[[f32; 3]; 3]; 6] = [
        [
            [36.0, 52.0, 102.0],
            [244.0, 150.0, 98.0],
            [20.0, 24.0, 48.0],
        ],
        [
            [60.0, 110.0, 160.0],
            [190.0, 220.0, 232.0],
            [30.0, 62.0, 66.0],
        ],
        [[18.0, 22.0, 50.0], [92.0, 70.0, 160.0], [12.0, 14.0, 32.0]],
        [
            [94.0, 60.0, 60.0],
            [236.0, 190.0, 120.0],
            [58.0, 34.0, 36.0],
        ],
        [
            [18.0, 70.0, 80.0],
            [120.0, 200.0, 170.0],
            [10.0, 40.0, 44.0],
        ],
        [
            [70.0, 78.0, 96.0],
            [200.0, 204.0, 214.0],
            [36.0, 40.0, 54.0],
        ],
    ];
    let [top, low, ground] = colors[seed as usize % colors.len()];
    let shift = seed as f32 * 1.7;
    let image = RgbImage::from_fn(320, 175, |x, y| {
        let (x, y) = (x as f32 / 320.0, y as f32 / 175.0);
        let far = 0.62 + 0.07 * (x * 9.0 + shift).sin() + 0.03 * (x * 23.0 + shift).sin();
        let near = 0.8 + 0.06 * (x * 6.0 - shift).sin();
        let sun = ((x - 0.68).powi(2) * 3.3 + (y - 0.42).powi(2)).sqrt();
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| {
            [0, 1, 2].map(|index| a[index] + (b[index] - a[index]) * t)
        };
        let color = if y > near {
            ground
        } else if y > far {
            mix(ground, low, 0.35)
        } else if sun < 0.09 {
            mix(low, [255.0; 3], 0.6)
        } else {
            mix(top, low, (y / 0.62).min(1.0))
        };
        Rgb(color.map(|value| value as u8))
    });
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let data = BASE64_STANDARD.encode(bytes.into_inner());
    Thumbnail::Data(format!("data:image/png;base64,{data}"))
}

const NAMES: [&str; 12] = [
    "Nightbus",
    "CoralDrift",
    "KuzeyFeneri",
    "Saltmarsh",
    "TinyFoundry",
    "Gölge Vadisi",
    "OrbitalPost",
    "PaperKingdom",
    "RustAndRain",
    "Lanternfall",
    "StoneCircle",
    "Yankı",
];

fn demo_data(language: &str, count: usize) -> Prelude {
    const HOUR: f64 = 3_600_000.0;
    let mut data = Data::default();
    let mut projects = Vec::new();
    for index in 0..count {
        let name = match NAMES.get(index) {
            Some(name) => name.to_string(),
            None => format!("{} {}", NAMES[index % NAMES.len()], index / NAMES.len() + 1),
        };
        let folder = name.replace(' ', "");
        let version = ["5.7", "5.7", "5.6", "5.7", "5.5", "5.6"][index % 6];
        let project = Project {
            path: format!(r"D:\Projeler\{folder}\{folder}.uproject").into(),
            name,
            version: version.into(),
            engine_version: (index % 12 != 10).then(|| version.into()),
            last_modified: now() - HOUR * (0.4 + 25.0 * index as f64),
            thumbnail: (index % 12 != 7).then(|| scene(index as u32)),
            launch_profiles: vec![LaunchProfile {
                id: "1".into(),
                name: "Windowed".into(),
                args: "-game -windowed".into(),
                ..LaunchProfile::default()
            }],
        };
        let item = Item::new(project.clone());
        let size = (1 + index as u64 * 7 % 40) * 1_310_000_000;
        data.sizes
            .insert(item.key.clone(), (size, project.last_modified));
        let tags: &[&str] = [
            &["RPG", "Prototip"][..],
            &["Multiplayer"],
            &[],
            &["RPG"],
            &["Arşiv"],
            &[],
        ][index % 6];
        if !tags.is_empty() {
            let tags = tags.iter().map(|tag| tag.to_string()).collect();
            data.tags.insert(item.key.clone(), tags);
        }
        if index % 12 == 0 || index % 12 == 4 {
            data.favorites.insert(item.key.clone());
        }
        if index == 0 {
            let card = |title: &str, description: &str| KanbanCard {
                id: title.into(),
                title: title.into(),
                description: Some(description.to_string()).filter(|text| !text.is_empty()),
                ..KanbanCard::default()
            };
            let list = |id: &str, title: &str, cards| KanbanList {
                id: id.into(),
                title: title.into(),
                cards,
                ..KanbanList::default()
            };
            let cards = vec![
                card("Bus engine sound", "Engine and brakes are separate sounds."),
                card("Rain material", ""),
                card("Stop signs", "Large enough to read at night."),
            ];
            let active = vec![
                card("Passenger AI", "Finds an empty seat and sits down."),
                card("Door animation", ""),
            ];
            let review = vec![card("Night exposure", "Try it on all three maps.")];
            let finished = vec![
                card("Bake the stop lights", ""),
                card("First playable route", "From the centre to the harbour."),
                card("Ambient sound", ""),
            ];
            let lists = vec![
                list("a", "To Do", cards),
                list("b", "In Progress", active),
                list("c", "Review", review),
                list("d", "Done", finished),
            ];
            let board = KanbanBoard {
                lists,
                ..KanbanBoard::default()
            };
            data.boards.insert(item.key.clone(), board);
            let note = "Cook the depot map before Friday. Ask for the new bus sounds.";
            data.notes.insert(item.key, note.into());
        }
        projects.push(project);
    }
    let engine = |folder: &str, version: &str, kind, source| Engine {
        path: folder.into(),
        version: Version::parse(version).unwrap(),
        kind,
        editor: Some(Path::new(folder).join("UnrealEditor.exe")),
        sources: vec![source],
        incomplete: false,
        needs_repair: false,
    };
    let (installed, launcher) = (EngineKind::Installed, Source::LauncherV2);
    let mut engines = vec![
        engine(r"D:\Epic\UE_5.7", "5.7.4", installed, launcher),
        engine(r"D:\Epic\UE_5.6", "5.6.1", installed, launcher),
        engine(r"D:\Epic\UE_5.5", "5.5.4", installed, launcher),
        engine(
            r"E:\Kaynak\UnrealEngine",
            "5.8.0",
            EngineKind::Source,
            Source::UserRegistry,
        ),
    ];
    engines[2].needs_repair = true;
    let sizes = [58u64, 54, 49, 214];
    let engine_sizes = engines
        .iter()
        .zip(sizes)
        .map(|(engine, size)| (size_key(engine), size << 30))
        .collect();
    data.config.project_paths = vec![r"D:\Projeler".into()];
    data.config.engine_paths = vec![r"D:\Epic".into(), r"E:\Kaynak".into()];
    data.hidden = vec![r"D:\Projeler\EskiDeneme\EskiDeneme.uproject".into()];
    Prelude {
        settings: Settings {
            language: Some(language.into()),
            ..Settings::default()
        },
        cache: ScanCache {
            scanned_at: now() - 60_000.0,
            projects,
            engines,
            engine_sizes,
        },
        data,
    }
}

fn demo_with(builder: HarnessBuilder<App>, prelude: Prelude) -> Test {
    let environment = Environment {
        locations: Locations::default,
        scan: false,
        custom_frame: true,
    };
    let store = Store::new(std::env::temp_dir().join("unreal-hub-demo"));
    let mut test = open(builder, store, prelude, environment);
    let app = test.state_mut();
    let items = app.projects.clone();
    for (index, item) in items.iter().enumerate() {
        let status = if index % 3 == 2 {
            Err(Error::new(Code::GitNotRepository, &item.path, ""))
        } else {
            Ok(git::Status {
                branch: Some("main".into()),
                changes: if index == 0 { 0 } else { 4 },
                ..git::Status::default()
            })
        };
        app.git.insert(item.key.clone(), status);
    }
    let status = |source, state, found| SourceStatus {
        source,
        state,
        found,
        stale: 0,
        errors: Vec::new(),
    };
    *app.engine_sources.lock().unwrap() = vec![
        status(Source::LauncherV2, SourceState::Ok, 3),
        status(Source::UserRegistry, SourceState::Ok, 1),
        status(Source::MachineRegistry, SourceState::Ok, 3),
        status(Source::LegacyLauncher, SourceState::Missing, 0),
        status(Source::Folders, SourceState::Ok, 0),
    ];
    test.run_steps(3);
    test
}

fn demo(size: [f32; 2], language: &str, count: usize) -> Test {
    let builder = Harness::builder().with_size(size);
    demo_with(builder, demo_data(language, count))
}

fn draw(test: &mut Test, folder: &Path, name: &str) {
    for _ in 0..40 {
        thread::sleep(Duration::from_millis(5));
        test.step();
    }
    let image = test.render().unwrap();
    image.save(folder.join(format!("{name}.png"))).unwrap();
}

fn screens_folder() -> PathBuf {
    let folder = std::env::var_os("UNREAL_HUB_SCREENS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/screens"),
        PathBuf::from,
    );
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn wgpu(size: [f32; 2], scale: f32) -> HarnessBuilder<App> {
    Harness::builder()
        .with_size(Vec2::from(size))
        .with_pixels_per_point(scale)
        .wgpu()
}

const WIDE_WINDOW: [f32; 2] = [1440.0, 860.0];
const SMALL_WINDOW: [f32; 2] = [900.0, 600.0];
const VIEWS: [(&str, [f32; 2], f32); 6] = [
    ("tr", WIDE_WINDOW, 1.0),
    ("en", WIDE_WINDOW, 1.0),
    ("zh-CN", WIDE_WINDOW, 1.0),
    ("tr", SMALL_WINDOW, 1.0),
    ("zh-CN", SMALL_WINDOW, 1.0),
    ("en", WIDE_WINDOW, 2.0),
];

fn view_name(name: &str, (language, size, scale): (&str, [f32; 2], f32)) -> String {
    let narrow = if size == SMALL_WINDOW { "-narrow" } else { "" };
    let large = if scale > 1.0 { "-200" } else { "" };
    format!("{name}{narrow}{large}-{language}")
}

#[test]
#[ignore = "writes PNG files"]
fn render_screens_board() {
    let folder = screens_folder();
    for view in VIEWS {
        let mut test = demo_with(wgpu(view.1, view.2), demo_data(view.0, 12));
        let items = test.state().projects.clone();
        test.state_mut().open_page(Screen::Board, &items[0]);
        draw(&mut test, &folder, &view_name("board", view));
        let app = test.state_mut();
        let card = app.data.boards[&items[0].key].lists[0].cards[0].clone();
        let body = dialogs::Body::card(Some(&card), "a");
        app.dialog = Some(Dialog::new(&items[0], body));
        draw(&mut test, &folder, &view_name("board-card", view));
        test.state_mut().open_page(Screen::Board, &items[1]);
        test.state_mut().dialog = None;
        draw(&mut test, &folder, &view_name("board-empty", view));
    }
}

fn demo_commits() -> Vec<git::Commit> {
    let commit = |(hash, parents, author, hours, refs, message): (
        &str,
        &[&str],
        &str,
        i64,
        &[&str],
        &str,
    )| git::Commit {
        hash: format!("{hash}4c1ae07"),
        parents: parents
            .iter()
            .map(|name| format!("{name}4c1ae07"))
            .collect(),
        author: author.into(),
        email: String::new(),
        date: (chrono::Utc::now() - chrono::TimeDelta::hours(hours)).to_rfc3339(),
        refs: refs.iter().map(|name| name.to_string()).collect(),
        message: message.into(),
        body: String::new(),
    };
    [
        (
            "a1",
            &["a2"][..],
            "Deniz",
            2,
            &["HEAD -> lighting"][..],
            "Bake the stop lights again",
        ),
        (
            "a2",
            &["b1"],
            "Deniz",
            25,
            &[],
            "Fix the night sky exposure",
        ),
        (
            "b1",
            &["b2"],
            "Arda",
            30,
            &["origin/main", "main", "tag: v0.3"],
            "Bus door animation",
        ),
        (
            "b2",
            &["b3", "c1"],
            "Arda",
            74,
            &[],
            "Merge branch 'rain-test'",
        ),
        (
            "c1",
            &["b3"],
            "Deniz",
            99,
            &["rain-test"],
            "Wet asphalt material",
        ),
        (
            "b3",
            &["b4"],
            "Mira",
            124,
            &[],
            "Make the stop signs larger",
        ),
        (
            "b4",
            &["b5"],
            "Arda",
            150,
            &[],
            "Passenger seat points for every bus in the depot, including the two spare ones",
        ),
        ("b5", &["b6"], "Mira", 170, &[], "Split the map light zones"),
        (
            "b6",
            &["b7"],
            "Deniz",
            340,
            &[],
            "Ambient sound: night traffic",
        ),
        ("b7", &[], "Arda", 9000, &[], "First playable route"),
    ]
    .map(commit)
    .into()
}

fn demo_status(changes: usize) -> git::Status {
    use git::ChangeKind::*;
    let files = [
        (Modified, "Content/Maps/Depot.umap"),
        (Added, "Content/Audio/BusDoor.uasset"),
        (Renamed, "Source/Nightbus/PassengerSeat.cpp"),
        (Deleted, "Content/Old/TestSky.uasset"),
        (Conflict, "Config/DefaultEngine.ini"),
    ];
    let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
    git::Status {
        branch: Some("lighting".into()),
        commit: Some("a1".into()),
        upstream: Some("origin/lighting".into()),
        ahead: 2,
        changes,
        files: files
            .into_iter()
            .take(changes)
            .map(|(kind, path)| git::Change {
                kind,
                path: path.into(),
            })
            .collect(),
        branches: names(&["lighting", "main", "rain-test"]),
        remotes: names(&["origin/lighting", "origin/main"]),
        ..git::Status::default()
    }
}

#[test]
#[ignore = "writes PNG files"]
fn render_screens_history() {
    let folder = screens_folder();
    for view in VIEWS {
        let mut test = demo_with(wgpu(view.1, view.2), demo_data(view.0, 12));
        let item = test.state().projects[0].clone();
        let key = item.key.clone();
        let mut show = |status: Result<git::Status, Code>, name: &str, sheet: bool| {
            let app = test.state_mut();
            let found = status.is_ok();
            let status = status.map_err(|code| Error::new(code, &item.path, ""));
            app.git.insert(key.clone(), status);
            app.open_page(Screen::History, &item);
            if found {
                app.history.add(demo_commits());
            }
            app.sheet = sheet;
            draw(&mut test, &folder, &view_name(name, view));
        };
        show(Ok(demo_status(0)), "git", false);
        show(Ok(demo_status(4)), "git-changes", true);
        let unfinished = git::Status {
            unfinished: true,
            conflicts: 1,
            ..demo_status(5)
        };
        show(Ok(unfinished), "git-unfinished", false);
        show(Err(Code::GitNotRepository), "git-none", false);
        show(Err(Code::GitMissing), "git-missing", false);
        let app = test.state_mut();
        app.dialog = Some(Dialog::new(&item, dialogs::Body::Init(true)));
        draw(&mut test, &folder, &view_name("git-init", view));
    }
}

const DEMO_INI: &str = "[/Script/EngineSettings.GameMapsSettings]
GameDefaultMap=/Game/Maps/Depot.Depot
EditorStartupMap=/Game/Maps/Depot.Depot
bUseSplitscreen=False

[/Script/Engine.RendererSettings]
r.Lumen.DiffuseIndirect.Allow=1
r.Nanite=1
r.RayTracing=True
r.Shadow.Virtual.Enable=1
r.AntiAliasingMethod=2
r.DefaultFeature.AutoExposure=False

[/Script/WindowsTargetPlatform.WindowsTargetSettings]
DefaultGraphicsRHI=DefaultGraphicsRHI_DX12
+D3D12TargetedShaderFormats=PCD3D_SM6

[/Script/Engine.CollisionProfile]
+Profiles=(Name=\"Passenger\",CollisionEnabled=QueryAndPhysics,ObjectTypeName=\"Pawn\")
";

fn demo_config(folder: &Path) -> config::View {
    let project = folder.join("Nightbus.uproject");
    fs::write(&project, "{}").unwrap();
    fs::create_dir_all(folder.join("Config")).unwrap();
    fs::write(folder.join("Config/DefaultEngine.ini"), DEMO_INI).unwrap();
    let dir = crate::files::ProjectDir::open(&project).unwrap();
    let file = crate::ini::ConfigFile::open(&dir, "DefaultEngine.ini").unwrap();
    let mut ini = file.ini.clone();
    let section = "/Script/Engine.RendererSettings";
    ini.set(section, "r.RayTracing", "False").unwrap();
    ini.set(section, "r.AntiAliasingMethod", "4").unwrap();
    let plugin = |name: &str, title: &str, description: &str, default, project| Plugin {
        name: name.into(),
        friendly_name: title.into(),
        description: description.into(),
        category: String::new(),
        version: "1.0".into(),
        created_by: String::new(),
        enabled_by_default: default,
        experimental: name == "Mover",
        beta: name == "Water",
        can_contain_content: true,
        modules: Vec::new(),
        path: name.into(),
        icon: None,
        source: if project {
            PluginSource::Project
        } else {
            PluginSource::Engine
        },
    };
    let names = [
        "DefaultEngine.ini",
        "DefaultGame.ini",
        "DefaultInput.ini",
        "DefaultEditor.ini",
    ];
    let plugins = vec![
        plugin(
            "BusRoutes",
            "Bus Routes",
            "Draws the stops and the timetable on the map.",
            true,
            true,
        ),
        plugin(
            "EnhancedInput",
            "Enhanced Input",
            "Input handling with contexts and modifiers.",
            true,
            false,
        ),
        plugin(
            "Mover",
            "Mover",
            "Movement for characters and vehicles, with rollback support for network games.",
            false,
            false,
        ),
        plugin("Niagara", "Niagara", "Visual effects system.", true, false),
        plugin(
            "Water",
            "Water",
            "Oceans, lakes, rivers and islands with landscape support.",
            false,
            false,
        ),
    ];
    config::View::demo(&names, vec![("DefaultEngine.ini", file, ini)], plugins)
}

#[test]
#[ignore = "writes PNG files"]
fn render_screens_config() {
    let folder = screens_folder();
    let work = tempfile::tempdir().unwrap();
    for view in VIEWS {
        let mut test = demo_with(wgpu(view.1, view.2), demo_data(view.0, 12));
        let item = test.state().projects[0].clone();
        test.state_mut().open_page(Screen::Config, &item);
        test.state_mut().config = demo_config(work.path());
        draw(&mut test, &folder, &view_name("config", view));
        test.state_mut().go(Screen::Projects);
        draw(&mut test, &folder, &view_name("config-leave", view));
        test.state_mut().dialog = None;
        test.state_mut().config.show_raw("GameDefaultMap");
        draw(&mut test, &folder, &view_name("config-raw", view));
        test.state_mut().config.show_conflict();
        draw(&mut test, &folder, &view_name("config-conflict", view));
        test.state_mut().config.show_plugins("Niagara");
        draw(&mut test, &folder, &view_name("plugins", view));
    }
}

#[test]
#[ignore = "writes PNG files"]
fn render_screens() {
    let folder = screens_folder();
    let wide = WIDE_WINDOW;
    let small = SMALL_WINDOW;
    let screens = [
        (Screen::Projects, "projects"),
        (Screen::Engines, "engines"),
        (Screen::Settings, "settings"),
    ];
    for language in ["tr", "en", "zh-CN"] {
        for (size, suffix) in [(wide, ""), (small, "-narrow")] {
            let mut test = demo_with(wgpu(size, 1.0), demo_data(language, 12));
            for (screen, name) in screens {
                test.state_mut().go(screen);
                draw(&mut test, &folder, &format!("{name}{suffix}-{language}"));
            }
        }
        let mut test = demo_with(wgpu([1440.0, 2100.0], 1.0), demo_data(language, 12));
        test.state_mut().go(Screen::Settings);
        draw(&mut test, &folder, &format!("settings-all-{language}"));
    }

    let mut test = demo_with(wgpu(wide, 1.0), demo_data("tr", 300));
    draw(&mut test, &folder, "projects-300");
    test.state_mut().settings.sort = Sort::Engine;
    draw(&mut test, &folder, "projects-by-engine");
    test.state_mut().settings.list_view = true;
    draw(&mut test, &folder, "projects-list");
    test.state_mut().view.search = "zzz".into();
    draw(&mut test, &folder, "projects-no-match");

    for scanning in [false, true] {
        let mut prelude = demo_data("tr", 0);
        prelude.cache.engines.clear();
        prelude.cache.scanned_at = 0.0;
        let mut test = demo_with(wgpu(wide, 1.0), prelude);
        test.state_mut().engine_sources.lock().unwrap().clear();
        let state = if scanning { "loading" } else { "empty" };
        if scanning {
            let app = test.state_mut();
            app.scanning = true;
            app.growing = true;
            app.project_scan.request("demo", true, |reporter| {
                reporter.progress(1240, Path::new(r"D:\Projeler"));
                thread::sleep(Duration::from_secs(5));
                (Vec::new(), Vec::new())
            });
        }
        for (screen, name) in &screens[..2] {
            test.state_mut().go(*screen);
            draw(&mut test, &folder, &format!("{name}-{state}"));
        }
    }

    let mut test = demo_with(wgpu(wide, 1.0), demo_data("tr", 12));
    let app = test.state_mut();
    app.scan_errors = vec![
        Error::new(Code::ScanDirectory, r"E:\Arşiv", ""),
        Error::new(Code::SourceRead, r"D:\Epic\UE_5.4", ""),
    ];
    app.fail(&Error::new(
        Code::EngineMissing,
        r"D:\Projeler\Saltmarsh\Saltmarsh.uproject",
        "",
    ));
    app.start("demo", Some("CoralDrift yedekleniyor".into()), |control| {
        loop {
            control.check()?;
            thread::sleep(Duration::from_millis(5));
        }
    });
    draw(&mut test, &folder, "projects-error");

    let dialogs = [
        (Action::Edit, "edit"),
        (Action::Tags, "tags"),
        (Action::Notes, "note"),
        (Action::Clone, "clone"),
        (Action::Switch, "engine"),
        (Action::Commit, "commit"),
        (Action::Clean, "clean"),
        (Action::Remove, "remove"),
        (Action::Delete, "delete"),
    ];
    for (language, size) in [("tr", wide), ("en", small), ("zh-CN", small)] {
        let mut test = demo_with(wgpu(size, 1.0), demo_data(language, 12));
        for (action, name) in dialogs {
            let app = test.state_mut();
            let item = app.projects[0].clone();
            let status = app.git[&item.key].clone();
            app.dialog = Some(Dialog::open(app, action, &item));
            app.git.insert(item.key, status);
            draw(&mut test, &folder, &format!("dialog-{name}-{language}"));
        }
        test.state_mut().dialog = None;
        test.run_steps(2);
        if size == small {
            test.get_by_label("CoralDrift, UE 5.7").click();
            draw(&mut test, &folder, &format!("panel-narrow-{language}"));
        } else {
            let card = test.get_by_label("CoralDrift, UE 5.7");
            card.click_secondary();
            draw(&mut test, &folder, "context-menu");
        }
    }

    let mut test = demo_with(wgpu(wide, 2.0), demo_data("tr", 12));
    draw(&mut test, &folder, "projects-200");
    let mut test = demo_with(wgpu([2560.0, 1400.0], 1.0), demo_data("en", 40));
    draw(&mut test, &folder, "projects-large");
    let mut prelude = demo_data("tr", 12);
    prelude.settings.font_size = 2;
    let mut test = demo_with(wgpu(small, 1.0), prelude);
    draw(&mut test, &folder, "projects-font-narrow");
    test.state_mut().go(Screen::Settings);
    draw(&mut test, &folder, "settings-font-narrow");
}

#[test]
fn a_card_is_added_dragged_moved_and_deleted() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    let item = real.test.state().projects[0].clone();
    real.act(Action::Board, "Alpha");
    real.click("Create the four lists");
    real.click("Add task to To Do");
    real.test
        .get_by_role_and_label(Kind::TextInput, "Title")
        .type_text("Fix the door");
    real.test.run_steps(3);
    real.click("Add");
    let lists = |real: &Real| -> Vec<Vec<String>> {
        let board = &real.test.state().data.boards[&item.key];
        let titles = |list: &KanbanList| list.cards.iter().map(|card| card.title.clone()).collect();
        board.lists.iter().map(titles).collect()
    };
    let door = || vec!["Fix the door".to_string()];
    assert_eq!(lists(&real), [door(), vec![], vec![], vec![]]);

    let from = real.test.get_by_label("Fix the door, To Do").rect();
    let to = real.test.get_by_label("Add task to Review").rect();
    real.test.drag_at(from.center());
    real.test.run_steps(2);
    real.test.hover_at(to.center());
    real.test.run_steps(3);
    real.test.drop_at(to.center());
    real.test.run_steps(3);
    assert_eq!(lists(&real), [vec![], vec![], door(), vec![]]);

    real.test.get_by_label("Fix the door, Review").focus();
    real.test.run_steps(2);
    for _ in 0..2 {
        let command = egui::Modifiers::COMMAND;
        real.test.key_press_modifiers(command, egui::Key::ArrowLeft);
        real.test.run_steps(3);
    }
    assert_eq!(lists(&real), [door(), vec![], vec![], vec![]]);
    real.click("Options for Fix the door");
    real.click("Move to Done");
    assert_eq!(lists(&real), [vec![], vec![], vec![], door()]);

    for (answer, left) in [("Cancel", 1), ("Delete", 0)] {
        real.test.get_by_label("Fix the door, Done").focus();
        real.test.run_steps(2);
        real.click("Options for Fix the door");
        real.click("Delete task");
        real.click(answer);
        assert_eq!(lists(&real)[3].len(), left);
    }
    real.click("Back to projects");
    assert_eq!(real.test.state().screen, Screen::Projects);
    real.settle();
    let saved = real.store().board(&item.path).unwrap();
    assert_eq!(saved, real.test.state().data.boards[&item.key]);
    assert_eq!(saved.lists[0].title, "To Do");
}

#[test]
fn a_repository_is_created_and_committed() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    real.act(Action::History, "Alpha");
    real.settle();
    real.test.run_steps(3);
    real.test
        .get_by_label("This project is not in a Git repository.");
    real.click("Create Git repository");
    real.click("Create");
    real.settle();
    let dir = real.project("Alpha").parent().unwrap().to_path_buf();
    assert!(dir.join(".gitignore").exists());
    let git = |arguments: &[&str]| {
        let done = std::process::Command::new("git")
            .args(arguments)
            .current_dir(&dir)
            .output();
        done.unwrap().status.success()
    };
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
    ] {
        assert!(git(&["config", "--local", key, value]));
    }
    real.test.run_steps(3);
    real.settle();
    real.test.run_steps(3);
    real.test.get_by_label("2 changed files, Not committed yet");
    real.test.get_by_label("New: Alpha.uproject");
    real.click("Commit with Git");
    wait(&mut real.test, "status", |app| !app.git.is_empty());
    real.click("Commit");
    real.settle();
    real.test.run_steps(3);
    wait(&mut real.test, "history", |app| {
        app.tasks.is_empty() && !app.git.is_empty()
    });
    let commits = |real: &Real| {
        let nodes = real.test.query_all_by_role(Kind::Button);
        let names = nodes.filter_map(|node| node.accesskit_node().label());
        names
            .filter(|name| name.starts_with("Auto-Backup: "))
            .count()
    };
    assert_eq!(commits(&real), 1);

    assert!(git(&["checkout", "-q", "-b", "other"]));
    fs::write(dir.join("a.txt"), "1").unwrap();
    assert!(git(&["add", "."]) && git(&["commit", "-q", "-m", "one"]));
    assert!(git(&["checkout", "-q", "-"]));
    fs::write(dir.join("a.txt"), "2").unwrap();
    assert!(git(&["add", "."]) && git(&["commit", "-q", "-m", "two"]));
    assert!(!git(&["merge", "-q", "other"]));
    real.test.key_press(egui::Key::F5);
    real.test.run_steps(3);
    real.settle();
    real.test.run_steps(3);
    real.settle();
    real.test.run_steps(3);
    let message = "1 file has conflicts. A merge, rebase or similar operation is not finished.";
    real.test.get_by(|node| {
        let text = node.value().or_else(|| node.label());
        text.is_some_and(|text| text.starts_with(message))
    });
    real.test
        .get_by_role_and_label(Kind::ComboBox, "Branches")
        .click();
    real.test.run_steps(2);
    real.test
        .get_by_role_and_label(Kind::RadioButton, "other")
        .click();
    real.test.run_steps(3);
    real.settle();
    real.test.run_steps(3);
    assert_eq!(commits(&real), 1);
    real.test.get_by(|node| {
        let text = node.label();
        text.is_some_and(|text| text.starts_with("one, Test"))
    });
    assert!(real.test.query_by_label("two").is_none());
}

#[test]
fn settings_files_are_saved_only_when_asked() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    let dir = real.project("Alpha").parent().unwrap().to_path_buf();
    let file = dir.join("Config").join("DefaultEngine.ini");
    let before = "[/Script/Engine.RendererSettings]\r\nr.Nanite=1\r\n; note\r\nName=old\r\n";
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, before).unwrap();
    let read = || fs::read_to_string(&file).unwrap();
    let toggle = |real: &mut Real, name: &str| {
        let switch = real.test.get_by_role_and_label(Kind::Switch, name);
        switch.click();
        real.test.run_steps(3);
    };
    let open = |real: &mut Real| {
        real.act(Action::Config, "Alpha");
        real.settle();
        real.test.run_steps(3);
        real.settle();
        real.test.run_steps(3);
    };
    open(&mut real);
    toggle(&mut real, "Nanite");
    real.test
        .get_by_role_and_label(Kind::TextInput, "Name")
        .focus();
    real.test.run_steps(3);
    real.test
        .get_by_role_and_label(Kind::TextInput, "Name")
        .type_text(" door ");
    real.test.run_steps(3);
    real.test.get_by_label("2 unsaved changes");
    assert_eq!(read(), before);

    real.click("Back to projects");
    real.test.get_by_label("Save your changes?");
    let dialog_cancel = |real: &mut Real| {
        let buttons = real.test.get_all_by_role_and_label(Kind::Button, "Cancel");
        let top = buttons.min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
        top.unwrap().click();
        real.test.run_steps(3);
    };
    dialog_cancel(&mut real);
    assert_eq!(real.test.state().screen, Screen::Config);
    real.click("Save");
    real.settle();
    let saved = before.replace("r.Nanite=1", "r.Nanite=0");
    let written = read();
    assert!(written.contains("r.Nanite=0\r\n; note\r\nName="));
    assert!(written.contains("door") && written != saved);
    assert_eq!(real.test.state().config.unsaved(), 0);

    toggle(&mut real, "Nanite");
    fs::write(&file, before).unwrap();
    real.click("Save");
    real.settle();
    real.test.run_steps(3);
    assert_eq!(read(), before);
    real.test
        .get_by_label("Another program changed the file. Reload it and try again.");
    real.click("Reload and drop my changes");
    real.settle();
    real.test.run_steps(3);
    assert_eq!(real.test.state().config.unsaved(), 0);

    toggle(&mut real, "Nanite");
    real.click("Back to projects");
    real.click("Discard");
    assert_eq!(real.test.state().screen, Screen::Projects);
    assert_eq!(read(), before);
    open(&mut real);
    toggle(&mut real, "Nanite");
    real.test.state_mut().leave(App::quit);
    real.test.run_steps(3);
    assert!(!real.test.state().quitting);
}

#[test]
fn a_plugin_is_switched_in_the_project_file() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    let project = real.project("Alpha");
    let plugin = project.with_file_name("Plugins").join("Doors");
    fs::create_dir_all(&plugin).unwrap();
    let text = r#"{"FriendlyName": "Bus Doors", "Description": "Opens doors"}"#;
    fs::write(plugin.join("Doors.uplugin"), text).unwrap();
    let before = fs::read_to_string(&project).unwrap();
    real.act(Action::Config, "Alpha");
    for _ in 0..3 {
        real.settle();
        real.test.run_steps(3);
    }
    real.test
        .get_by_role_and_label(Kind::Switch, "Bus Doors")
        .click();
    real.test.run_steps(3);
    assert_eq!(fs::read_to_string(&project).unwrap(), before);
    real.click("Save");
    real.settle();
    let references = || crate::plugins::plugin_references(&project).unwrap();
    assert_eq!(references()[0].name, "Doors");
    assert!(!references()[0].enabled);

    let command = egui::Modifiers::COMMAND;
    real.test.key_press_modifiers(command, egui::Key::F);
    real.test.run_steps(3);
    real.test.get_by_role(Kind::TextInput).type_text("Water");
    real.test.run_steps(3);
    real.click("Enable a plugin named Water");
    real.test.get_by_role_and_label(Kind::Switch, "Water");
    real.click("Save");
    real.settle();
    assert!(
        references()
            .iter()
            .any(|item| item.name == "Water" && item.enabled)
    );
}

fn demo_market(folder: &Path) -> market::Demo {
    let packs = [
        (
            "Coastal Cliffs",
            "Harbor Assets",
            "asset-pack",
            &["5.4", "5.5", "5.6", "5.7"][..],
        ),
        ("Rainy Streets", "North Light", "asset-pack", &["5.6"]),
        (
            "Dialogue Graph",
            "Quill Tools",
            "code-plugin",
            &["5.6", "5.7"],
        ),
        (
            "Old Harbor",
            "Harbor Assets",
            "complete-project",
            &["5.5", "5.6"],
        ),
        (
            "Desert Outpost",
            "Mesa Works",
            "asset-pack",
            &["4.27", "5.0"],
        ),
        ("Bus Interior Kit", "North Light", "asset-pack", &["5.7"]),
        ("Weather Control", "Quill Tools", "code-plugin", &["5.7"]),
        (
            "Stylized Forest",
            "Paperleaf",
            "asset-pack",
            &["5.3", "5.4"],
        ),
        ("City Sounds", "Evening Audio", "asset-pack", &["4.27"]),
        (
            "Unreal Engine 5.8 Preview",
            "Epic Games",
            "engine",
            &["5.8"],
        ),
    ];
    let pictures = folder.join("store-images");
    fs::create_dir_all(&pictures).unwrap();
    let assets: Vec<_> = packs
        .iter()
        .enumerate()
        .map(|(index, (title, seller, kind, engines))| {
            let url = format!("https://media.fab.com/{index}.png");
            let Thumbnail::Data(data) = scene(index as u32 + 1) else {
                unreachable!()
            };
            let data = data.split_once(',').unwrap().1;
            let bytes = BASE64_STANDARD.decode(data).unwrap();
            let name = mock::hex(&mock::sha1(url.as_bytes()));
            fs::write(pictures.join(name), bytes).unwrap();
            let (mut versions, half) = (Vec::new(), engines.len().div_ceil(2));
            for (part, engines) in engines.chunks(half).enumerate() {
                let id = format!("art{index}-{part}");
                versions.push(serde_json::json!({"artifactId": id, "engines": engines}));
            }
            serde_json::json!({
                "id": format!("item{index}"), "namespace": "ns", "title": title,
                "shop": "fab", "kind": kind, "seller": seller, "thumbnail": url,
                "listing": (index == 0).then_some("uid0"), "versions": versions,
            })
        })
        .collect();
    let fetched = now() - 26.0 * 3_600_000.0;
    let library = serde_json::json!({"assets": assets, "fetchedAt": fetched});
    let item = |id: &str, title: Option<&str>, complete, size: u64| VaultItem {
        id: id.into(),
        path: Path::new(r"D:\Epic\VaultCache").join(id),
        title: title.map(str::to_string),
        kind: None,
        complete,
        size: Some(size * 1_000_000),
    };
    let store = Arc::new(Store::new(folder));
    market::Demo {
        epic: Some(Arc::new(Epic::new(store, Endpoints::local(9)))),
        account: Some("Deniz"),
        library: serde_json::from_value(library).unwrap(),
        vault: vec![
            item("art0-1", None, true, 2_340),
            item("art2-0", None, true, 18),
            item("art3-0", None, true, 5_120),
            item("art4-0", None, false, 640),
            item("OldPack427", Some("Wooden Crates"), true, 310),
        ],
        listing: Some((
            "uid0".into(),
            Listing {
                description: "<p>Cliffs, rocks and sea foam for coastal maps.</p>\
                    <ul><li>42 meshes with Nanite</li><li>6 landscape materials</li></ul>"
                    .into(),
                ..Listing::default()
            },
        )),
        error: None,
    }
}

#[test]
#[ignore = "writes PNG files"]
fn render_screens_store() {
    let folder = screens_folder();
    let pictures = tempfile::tempdir().unwrap();
    for view in VIEWS {
        let mut test = demo_with(wgpu(view.1, view.2), demo_data(view.0, 12));
        test.state_mut().go(Screen::Market);
        let mut show = |demo: market::Demo, name: &str, change: &dyn Fn(&mut App)| {
            let app = test.state_mut();
            app.dialog = None;
            app.notices.clear();
            app.sheet = false;
            app.market = market::Market::demo(demo);
            change(app);
            draw(&mut test, &folder, &view_name(name, view));
        };
        let full = || demo_market(pictures.path());
        let without = |error| market::Demo {
            error,
            ..market::Demo::default()
        };
        let host = || Error::new(Code::HostRefused, "cdn.example.com", "");
        show(full(), "store", &|app| app.market.select("Coastal Cliffs"));
        show(full(), "store-panel", &|app| {
            app.market.select("Desert Outpost");
            app.sheet = !app.wide();
        });
        show(full(), "store-vault", &|app| app.market.show_tab(1));
        show(full(), "store-downloads", &|app| {
            app.market.demo_downloads();
            app.market.show_tab(2);
        });
        show(full(), "store-progress", &|app| {
            app.market.demo_downloads();
            app.market.select("Rainy Streets");
            app.sheet = !app.wide();
        });
        show(full(), "store-install", &|app| {
            app.demo_install("Coastal Cliffs", Some(0));
        });
        show(full(), "store-install-other", &|app| {
            app.demo_install("Dialogue Graph", Some(4));
        });
        show(full(), "store-create", &|app| {
            app.demo_install("Old Harbor", None);
        });
        show(full(), "store-conflict", &|app| app.demo_conflict());
        let offline = market::Demo {
            error: Some(Error::new(Code::NetworkFailed, "www.fab.com", "")),
            ..full()
        };
        show(offline, "store-offline", &|_| {});
        show(full(), "store-no-match", &|app| app.market.search("zzz"));
        let signed = |error| market::Demo {
            account: Some("Deniz"),
            ..without(error)
        };
        show(signed(None), "store-loading", &|_| {});
        show(signed(Some(host())), "store-refused", &|_| {});
        let empty = market::Demo {
            library: Some(Library::default()),
            ..signed(None)
        };
        show(empty, "store-empty", &|app| {
            let path = app.store.dir().join(FAVORITES.name);
            app.fail(&Error::new(Code::StoreCorrupt, path, ""));
        });
        show(without(None), "store-sign-in", &|_| {});
        let failed = Error::new(Code::EpicLoginFailed, "", "");
        show(without(Some(failed)), "store-sign-in-error", &|_| {});
    }
}

fn store_server() -> (mock::Server, Arc<Mutex<u64>>) {
    let delay = Arc::new(Mutex::new(15));
    let slow = delay.clone();
    let package = mock::Package::new(&[
        ("Content/Pack/A.uasset", mock::noise(1, 400_000)),
        ("Content/Pack/small.txt", b"small".to_vec()),
    ]);
    let manifest = package.binary(true);
    let urls = &["/Builds/x.manifest"];
    let special = move |call: &mock::Call, _: &[u8]| {
        if call.path.starts_with("/e/accounts/") {
            return Some(mock::Answer::json(serde_json::json!({
                "results": [{
                    "assetId": "item1", "assetNamespace": "ns1", "title": "Pack",
                    "distributionMethod": "ASSET_PACK", "seller": "Mira",
                    "projectVersions": [
                        {"artifactId": "art1", "engineVersions": ["UE_5.6"]},
                        {"artifactId": "art2", "engineVersions": ["UE_5.5"]},
                    ],
                }],
                "cursors": {"next": null},
            })));
        }
        if call.path.starts_with("/library/") {
            return Some(mock::Answer::json(serde_json::json!({"records": []})));
        }
        let wait = *slow.lock().unwrap();
        thread::sleep(Duration::from_millis(wait));
        None
    };
    let server = mock::package_server(package, manifest, urls, "/Builds/ChunksV4", special);
    (server, delay)
}

#[test]
fn an_asset_is_downloaded_and_installed() {
    let (server, delay) = store_server();
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    let vault = real.folder.path().join("vault");
    let project = real.project("Alpha").parent().unwrap().to_path_buf();
    let epic = Epic::new(Arc::new(real.store()), Endpoints::local(server.port));
    epic.set_vault_dir(&vault).unwrap();
    real.test.state_mut().market.epic = Some(Arc::new(epic));
    real.click("Marketplace");
    real.settle();
    real.test.run_steps(3);

    real.test.get_by_role(Kind::PasswordInput).focus();
    real.test.run_steps(2);
    let field = real.test.get_by_role(Kind::PasswordInput);
    field.type_text(mock::LOGIN_CODE);
    real.test.run_steps(3);
    assert_eq!(real.test.state().market.code(), mock::LOGIN_CODE);
    real.test
        .get_all_by_role_and_label(Kind::Button, "Sign in")
        .last()
        .unwrap()
        .click();
    real.test.run_steps(1);
    assert_eq!(real.test.state().market.code(), "");
    wait(&mut real.test, "library", |app| {
        app.tasks.is_empty() && app.market.owned() == 1
    });

    real.click("Download");
    real.test
        .get_by_role_and_label(Kind::RadioButton, "UE 5.6")
        .click();
    real.test.run_steps(2);
    wait(&mut real.test, "started", |app| app.market.working());
    let library = real.test.state().market.epic.as_ref().unwrap();
    let asset: Asset = library.cached_library().unwrap().assets[0].clone();
    assert_eq!(asset.kind, Some(Package::AssetPack));
    real.test.state_mut().download(&asset, "art2");
    real.test.run_steps(2);
    assert_eq!(real.test.state().market.waiting(), 2);
    let marker = vault.join("art1");
    wait(&mut real.test, "some pieces", |_| {
        server.count(".chunk") > 5 && marker.exists()
    });
    real.click("Pause");
    wait(&mut real.test, "paused", |app| app.market.paused());
    assert!(!epic_item(&vault, "art1").is_some_and(|item| item.complete));

    real.test
        .get_by_role_and_label(Kind::Tab, "Downloads 2")
        .click();
    real.test.run_steps(3);
    let before = server.count(".chunk");
    wait(&mut real.test, "second", |_| {
        server.count(".chunk") > before + 3 && vault.join("art2").exists()
    });
    let cancel = real.test.get_all_by_role_and_label(Kind::Button, "Cancel");
    let lowest = cancel.max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    lowest.unwrap().click();
    real.test.run_steps(2);
    wait(&mut real.test, "cancelled", |app| {
        app.market.waiting() == 1 && app.tasks.is_empty()
    });
    assert!(!vault.join("art2").exists());

    *delay.lock().unwrap() = 0;
    real.click("Resume");
    wait(&mut real.test, "downloaded", |app| {
        app.market.waiting() == 0 && app.tasks.is_empty()
    });
    assert!(epic_item(&vault, "art1").unwrap().complete);

    real.test
        .get_by_role_and_label(Kind::Tab, "My library")
        .click();
    real.test.run_steps(3);
    let install = |real: &mut Real| {
        real.click("Install into a project");
        let target = real
            .test
            .get_by_role_and_label(Kind::RadioButton, "Alpha   UE 5.7");
        target.click();
        real.test.run_steps(3);
        let version = "UE 5.6, Downloaded";
        real.test
            .get_by_role_and_label(Kind::RadioButton, version)
            .click();
        real.test.run_steps(3);
        real.click("Install");
        real.settle();
        real.test.run_steps(3);
    };
    let file = project.join("Content/Pack/small.txt");
    install(&mut real);
    assert_eq!(fs::read_to_string(&file).unwrap(), "small");
    for (answer, left) in [
        ("Cancel", "mine"),
        ("Keep my files", "mine"),
        ("Overwrite", "small"),
    ] {
        fs::write(&file, "mine").unwrap();
        install(&mut real);
        real.test.get_by_label("Some files already exist");
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
        real.click(answer);
        real.settle();
        real.test.run_steps(3);
        assert_eq!(fs::read_to_string(&file).unwrap(), left, "{answer}");
    }
    real.test
        .get_by_role_and_label(Kind::Button, "Open the backup");
    let notice = real.test.state().notices.last().unwrap();
    let backup = notice.detail.rsplit(": ").next().unwrap().to_string();
    assert!(Path::new(&backup).is_dir(), "{backup}");

    real.click("Account and vault folder");
    real.test.get_by_label("Signed in as Ada");
    real.click("Sign out");
    real.settle();
    real.test.run_steps(3);
    real.test.get_by_label("Connect your Epic account");
    assert!(
        real.store()
            .dir()
            .join("epic_token.dat")
            .metadata()
            .is_err()
    );
}

fn epic_item(vault: &Path, id: &str) -> Option<VaultItem> {
    crate::epic::vault_item(vault, id).ok()
}

#[test]
fn a_damaged_data_file_is_set_aside() {
    let mut real = Real::new([900.0, 600.0], &["Alpha"]);
    let file = real.store().dir().join(FAVORITES.name);
    fs::write(&file, "{broken").unwrap();
    real.test.state_mut().writer.reload();
    wait(&mut real.test, "notice", |app| !app.notices.is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{broken");
    real.click("Set the file aside");
    real.settle();
    real.test.run_steps(3);
    real.test
        .get_by_label("The damaged file was kept under this name:");
    let name = real.test.state().notices[0].detail.clone();
    let kept = real.store().dir().join(name);
    assert_eq!(fs::read_to_string(kept).unwrap(), "{broken");
    assert!(real.store().read(&FAVORITES).unwrap().is_empty());
}

fn update_server() -> mock::Server {
    let port = Arc::new(Mutex::new(0));
    let own = port.clone();
    let server = mock::Server::start(move |call| {
        if call.path == "/setup" {
            return mock::Answer(200, b"not a program".into(), Vec::new());
        }
        let url = format!("http://127.0.0.1:{}/setup", own.lock().unwrap());
        mock::Answer::json(serde_json::json!([{
            "tag_name": "v2.1.0",
            "body": "## Changes\n\n- **Faster** scan",
            "assets": [{
                "name": "UnrealHub-Setup-2.1.0.exe",
                "size": 13,
                "digest": "sha256:677c93aa613cf4ca6ad3b1083a7bbec27e691668a5eecb02e08a93ff55049589",
                "browser_download_url": url,
            }],
        }]))
    });
    *port.lock().unwrap() = server.port;
    server
}

#[test]
fn an_update_is_downloaded_only_after_approval() {
    let server = update_server();
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    let updates = &mut real.test.state_mut().updates;
    updates.source = crate::update::Updates::local(server.port, "2.0.0");
    updates.installed = true;
    real.test.state_mut().check_daily();
    wait(&mut real.test, "check", |app| app.tasks.is_empty());
    assert!(real.test.state().dialog.is_none());
    real.test.get_by_label("UnrealHub 2.1.0 is available.");
    real.test.state_mut().check_daily();
    real.test.run_steps(3);
    assert_eq!(server.count("/releases"), 1);

    real.click("Show update");
    let asked = |test: &Test| {
        test.query_by_label_contains("Changes\n- Faster scan")
            .is_some()
    };
    assert!(asked(&real.test));
    real.click("Cancel");
    assert_eq!(server.count("/setup"), 0);

    real.click("Settings");
    real.test.get_by_role_and_label(Kind::Tab, "About").click();
    real.test.run_steps(30);
    real.click("Show update");
    assert!(asked(&real.test));
    real.click("Download");
    wait(&mut real.test, "download", |app| {
        app.tasks.is_empty() && app.dialog.is_some()
    });
    assert_eq!(server.count("/setup"), 1);
    real.test
        .get_all_by_role_and_label(Kind::Button, "Restart and install")
        .last()
        .unwrap()
        .click();
    real.test.run_steps(5);
    assert!(!real.test.state().quitting);
    real.test.get_by_label("It could not be opened.");
}

#[test]
fn a_portable_copy_only_links_to_the_release() {
    let server = update_server();
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    let updates = &mut real.test.state_mut().updates;
    updates.source = crate::update::Updates::local(server.port, "2.0.0");
    updates.installed = false;
    real.test.state_mut().check_updates(true);
    wait(&mut real.test, "check", |app| app.dialog.is_some());
    assert!(real.test.query_by_label("Download").is_none());
    real.test.get_by_label("Open download page");
}

#[test]
fn card_size_changes_the_columns() {
    let names = ["A", "B", "C", "D", "E", "F"];
    let mut real = Real::new([1440.0, 860.0], &names);
    let mut columns = |size| {
        real.test
            .state_mut()
            .change_settings(|settings| settings.card_size = size);
        real.test.run_steps(5);
        let tops: Vec<_> = names
            .iter()
            .map(|name| {
                let label = format!("{name}, UE 5.7");
                real.test.get_by_label(&label).rect().top() as i32
            })
            .collect();
        let first = tops.iter().min().unwrap();
        tops.iter().filter(|top| *top == first).count()
    };
    let (small, medium, large) = (columns(0), columns(1), columns(2));
    assert!(small > medium && medium > large, "{small} {medium} {large}");
}

#[test]
fn checking_a_task_moves_the_card() {
    let mut real = Real::new([1440.0, 860.0], &["Alpha"]);
    let path = real.project("Alpha").display().to_string();
    let list = |id: &str, title: &str| KanbanList {
        id: id.into(),
        title: title.into(),
        ..KanbanList::default()
    };
    real.store()
        .edit_board(&path, |board| {
            board.lists = vec![list("a", "To Do"), list("b", "Done")];
            board.lists[0].cards.push(KanbanCard {
                id: "1".into(),
                title: "Fix the door".into(),
                ..KanbanCard::default()
            });
        })
        .unwrap();
    real.test.state_mut().writer.reload();
    wait(&mut real.test, "board", |app| !app.data.boards.is_empty());
    real.test
        .get_by_role_and_label(Kind::CheckBox, "Fix the door")
        .click();
    real.test.run_steps(3);
    real.settle();
    let boards = real.store().read(&KANBAN).unwrap();
    let board = boards.into_values().next().unwrap();
    assert!(board.lists[0].cards.is_empty());
    assert_eq!(board.lists[1].cards[0].title, "Fix the door");
}
