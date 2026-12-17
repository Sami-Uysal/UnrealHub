use super::{App, Environment, dialogs, done, state::Item};
use crate::{
    backup, detect::Locations, i18n::I18n, library::Folders, store::Store, ui::state::Prelude,
};
use eframe::egui::{Context, ViewportBuilder, ViewportCommand, ViewportId};
use rfd::FileDialog;
use std::{env, fs, path::PathBuf, sync::Arc, thread};

pub use native::{Tray, attach_console};

pub enum Pick {
    Folder(Folders),
    Project,
    Image,
    Backup(Box<Item>),
    Vault,
    NewFolder,
}

pub fn run(store: Store) -> Result<(), String> {
    let Some(instance) = native::only_instance(store.dir()) else {
        return Ok(());
    };
    let store = Arc::new(store);
    let prelude = {
        let store = store.clone();
        thread::spawn(move || Prelude::load(&store))
    };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon.png"));
    let custom_frame = cfg!(windows);
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("UnrealHub")
            .with_app_id("unreal-hub")
            .with_icon(icon.unwrap_or_default())
            .with_decorations(!custom_frame)
            .with_inner_size([1440.0, 860.0])
            .with_min_inner_size([720.0, 480.0]),
        persistence_path: Some(store.dir().join("ui-window.ron")),
        centered: true,
        ..Default::default()
    };
    let create = move |creation: &eframe::CreationContext<'_>| {
        let ctx = &creation.egui_ctx;
        let prelude = prelude.join().map_err(|_| "data could not be loaded")?;
        let environment = Environment {
            locations: Locations::system,
            scan: true,
            custom_frame,
        };
        let mut app = App::new(ctx, store, prelude, environment);
        app.check_daily();
        app.tray = Tray::new(ctx, &app.text);
        app.first_frame = env::var_os("UNREAL_HUB_TIMING").map(PathBuf::from);
        instance.show_when_asked(ctx.clone());
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("UnrealHub", options, Box::new(create)).map_err(|error| error.to_string())
}

fn show_window(ctx: &Context) {
    for command in [
        ViewportCommand::Visible(true),
        ViewportCommand::Minimized(false),
        ViewportCommand::Focus,
    ] {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
    }
    ctx.request_repaint_of(ViewportId::ROOT);
}

pub fn events(app: &mut App, ctx: &Context) {
    if !app.quitting && app.tray.as_ref().is_some_and(Tray::quit_asked) {
        if app.config.unsaved() > 0 {
            show_window(ctx);
        }
        app.leave(App::quit);
    }
    if !app.quitting && ctx.input(|input| input.viewport().close_requested()) {
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        if app.tray.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        } else {
            app.leave(App::quit);
        }
    }
}

pub fn report_first_frame(file: PathBuf) {
    let _ = fs::write(file, super::now().to_string());
}

pub fn open(app: &mut App, frame: &eframe::Frame, pick: Pick) {
    if app.running("pick") {
        return;
    }
    let text = app.text.clone();
    let dialog = FileDialog::new().set_parent(frame);
    match pick {
        Pick::Folder(kind) => app.start("pick", None, move |_| {
            let path = dialog.set_title(text.t("settings.addFolder")).pick_folder();
            done(move |app| {
                if let Some(path) = path {
                    app.change_list(move |store| store.add_folder(kind, &path).map(drop))
                }
            })
        }),
        Pick::Vault => app.start("pick", None, move |_| {
            let title = text.t("marketplace.chooseVault");
            let path = dialog.set_title(title).pick_folder();
            done(move |app| {
                if let Some(path) = path {
                    app.set_vault(path);
                }
            })
        }),
        Pick::NewFolder => app.start("pick", None, move |_| {
            let title = text.t("marketplace.chooseFolder");
            let path = dialog.set_title(title).pick_folder();
            done(move |app| {
                if let (Some(path), Some(dialog)) = (path, &mut app.dialog)
                    && let Some(install) = dialog.install()
                {
                    install.set_folder(path);
                }
            })
        }),
        Pick::Project => app.start("pick", None, move |_| {
            let path = dialog
                .set_title(text.t("projects.addProject"))
                .add_filter("Unreal Engine", &["uproject"])
                .pick_file();
            done(move |app| {
                if let Some(path) = path {
                    app.add_project(path);
                }
            })
        }),
        Pick::Image => app.start("pick", None, move |_| {
            let path = dialog
                .set_title(text.t("projects.selectImage"))
                .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
                .pick_file();
            done(move |app| {
                if let (Some(path), Some(dialog)) = (path, &mut app.dialog) {
                    dialog.set_image(path);
                }
            })
        }),
        Pick::Backup(item) => app.start("pick", None, move |_| {
            let name = backup::backup_name(&item.project.path)?;
            let path = dialog
                .set_title(text.t("contextMenu.smartBackup"))
                .set_file_name(name)
                .add_filter("ZIP", &["zip"])
                .save_file();
            done(move |app| {
                if let Some(path) = path {
                    dialogs::back_up(app, *item, path);
                }
            })
        }),
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        hash::{DefaultHasher, Hash, Hasher},
        path::Path,
        sync::atomic::{AtomicBool, Ordering},
    };
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
        menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    };
    use windows::{
        Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
            System::{
                Console::{ATTACH_PARENT_PROCESS, AttachConsole},
                Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
            },
            UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
        },
        core::HSTRING,
    };

    pub fn attach_console() {
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }

    pub struct Instance(Option<HANDLE>);

    unsafe impl Send for Instance {}

    pub fn only_instance(dir: &Path) -> Option<Instance> {
        let mut hasher = DefaultHasher::new();
        crate::paths::key(dir).hash(&mut hasher);
        let name = HSTRING::from(format!(r"Local\UnrealHub-{:x}", hasher.finish()));
        unsafe {
            let event = CreateEventW(None, false, false, &name).ok();
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            if let Some(event) = event.filter(|_| exists) {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = SetEvent(event);
                return None;
            }
            Some(Instance(event))
        }
    }

    impl Instance {
        pub fn show_when_asked(self, ctx: Context) {
            thread::spawn(move || {
                let instance = self;
                let Some(event) = instance.0 else { return };
                while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
                    show_window(&ctx);
                }
            });
        }
    }

    pub struct Tray {
        _icon: TrayIcon,
        show: MenuItem,
        quit: MenuItem,
        quit_asked: Arc<AtomicBool>,
    }

    impl Tray {
        pub fn new(ctx: &Context, text: &I18n) -> Option<Self> {
            let image = image::load_from_memory(include_bytes!("../../assets/icon.png"))
                .ok()?
                .into_rgba8();
            let (width, height) = image.dimensions();
            let icon = Icon::from_rgba(image.into_raw(), width, height).ok()?;
            let show = MenuItem::new(text.t("tray.show"), true, None);
            let quit = MenuItem::new(text.t("tray.quit"), true, None);
            let menu = Menu::new();
            menu.append_items(&[&show, &PredefinedMenuItem::separator(), &quit])
                .ok()?;
            let icon = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_tooltip("UnrealHub")
                .with_icon(icon)
                .build()
                .ok()?;
            let quit_asked = Arc::new(AtomicBool::new(false));
            let (quit_id, asked, menu_ctx) = (quit.id().clone(), quit_asked.clone(), ctx.clone());
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                if event.id == quit_id {
                    asked.store(true, Ordering::Relaxed);
                    menu_ctx.request_repaint_of(ViewportId::ROOT);
                } else {
                    show_window(&menu_ctx);
                }
            })));
            let icon_ctx = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    show_window(&icon_ctx);
                }
            }));
            Some(Self {
                _icon: icon,
                show,
                quit,
                quit_asked,
            })
        }

        pub fn translate(&self, text: &I18n) {
            self.show.set_text(text.t("tray.show"));
            self.quit.set_text(text.t("tray.quit"));
        }

        pub fn quit_asked(&self) -> bool {
            self.quit_asked.swap(false, Ordering::Relaxed)
        }
    }
}

#[cfg(not(windows))]
mod native {
    use super::*;
    use std::path::Path;

    pub fn attach_console() {}

    pub struct Instance;

    pub fn only_instance(_: &Path) -> Option<Instance> {
        Some(Instance)
    }

    impl Instance {
        pub fn show_when_asked(self, ctx: Context) {
            let _ = (show_window, ctx);
        }
    }

    pub struct Tray;

    impl Tray {
        pub fn new(_: &Context, _: &I18n) -> Option<Self> {
            None
        }

        pub fn translate(&self, _: &I18n) {}

        pub fn quit_asked(&self) -> bool {
            false
        }
    }
}
