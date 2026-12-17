use super::{
    detail::Action,
    dialogs::Dialog,
    state::{Data, Item, Prelude, ScanCache, Settings, Sort, size_key},
    *,
};
use crate::{
    detect::{EngineKind, Source, SourceState, Thumbnail, Version},
    library::Folders,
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
    let mut keys: Vec<String> = ["projects.count", "projects.changes", "engines.count"]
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
    let store = Store::new(r"D:\Veri\unreal-hub");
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
