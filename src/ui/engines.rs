use super::{
    App,
    desktop::Pick,
    detail::small_picture,
    done, format, page,
    projects::plural,
    scroll,
    state::{Item, size_key},
    theme::{self, Weight, font},
    widgets::{
        Kind, action_row, button, card_frame, empty, fact, icon_at, icon_button_at, label,
        separator, text_at,
    },
};
use crate::{
    detect::{Engine, EngineKind, Source, SourceState, Version},
    launch,
    library::Folders,
};
use eframe::egui::{
    Align, Align2, CursorIcon, Frame, Id, Layout, Margin, Rect, Role, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use egui_phosphor::{fill, regular as icon};
use std::sync::PoisonError;

const HEIGHT: f32 = 104.0;

pub fn engine_of<'a>(item: &Item, engines: &'a [Engine]) -> Option<&'a Engine> {
    let group = item.group.as_ref()?;
    let kind = if Version::parse(&item.project.version).is_some() {
        EngineKind::Installed
    } else {
        EngineKind::Source
    };
    engines
        .iter()
        .filter(|engine| format!("{}.{}", engine.version.major, engine.version.minor) == *group)
        .max_by_key(|engine| (engine.kind == kind, engine.version))
}

fn used_by<'a>(app: &App, items: &'a [Item], engine: &Engine) -> Vec<&'a Item> {
    items
        .iter()
        .filter(|item| engine_of(item, &app.engines).is_some_and(|used| used.path == engine.path))
        .collect()
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let engines = app.engines.clone();
    let selected = engines
        .iter()
        .find(|engine| app.engine.as_ref() == Some(&engine.path))
        .or(engines.first().filter(|_| app.wide()));
    match selected {
        Some(engine) => app.side(ui, |app, ui| detail(app, ui, engine)),
        None => app.sheet = false,
    }
    let text = app.text.clone();
    page(app.page_margin(), ui, |ui| {
        let count = plural(app, "engines.count", engines.len());
        super::header(ui, text.t("sidebar.engines"), &count, |ui| {
            let name = text.t("settings.addFolder");
            let size = vec2(0.0, 40.0);
            if button(ui, Kind::Secondary, Some(icon::FOLDER_PLUS), name, size).clicked() {
                app.pick = Some(Pick::Folder(Folders::Engines));
            }
        });
        scroll("engines").show(ui, |ui| {
            ui.set_width(ui.available_width() - super::SCROLL);
            if engines.is_empty() {
                let (title, detail) = if app.scanning {
                    ("engines.scanning", "scan.waiting")
                } else {
                    ("engines.noEngines", "engines.noEnginesDesc")
                };
                empty(ui, icon::VECTOR_THREE, text.t(title), text.t(detail));
            }
            for (kind, title) in [
                (EngineKind::Installed, "engines.installedBuilds"),
                (EngineKind::Source, "engines.sourceBuilds"),
            ] {
                if !engines.iter().any(|engine| engine.kind == kind) {
                    continue;
                }
                label(
                    ui,
                    text.t(title),
                    theme::BODY,
                    Weight::Semibold,
                    theme::TEXT_MID,
                );
                ui.add_space(2.0);
                for engine in engines.iter().filter(|engine| engine.kind == kind) {
                    let on = selected.is_some_and(|chosen| chosen.path == engine.path);
                    card(app, ui, engine, on);
                    ui.add_space(8.0);
                }
                ui.add_space(14.0);
            }
            sources(app, ui);
            ui.add_space(24.0);
        });
    });
}

impl App {
    fn launch_engine(&mut self, engine: &Engine) {
        let key = format!("launch {}", engine.path.display());
        if self.running(&key) {
            return;
        }
        let path = engine.path.clone();
        let name = format!("Unreal Engine {}", engine.version);
        self.start(key, None, move |_| {
            launch::launch_engine(&path)?;
            done(move |app| {
                let text = app.text.tf("projects.launching", &[("name", &name)]);
                app.notify(text, String::new(), false);
            })
        });
    }
}

fn warning(engine: &Engine) -> Option<&'static str> {
    if engine.incomplete {
        Some("engines.incomplete")
    } else if engine.needs_repair {
        Some("engines.needsRepair")
    } else if engine.editor.is_none() {
        Some("engines.noEditor")
    } else {
        None
    }
}

fn size(app: &App, engine: &Engine) -> String {
    app.engine_sizes
        .get(&size_key(engine))
        .map(|size| format::size(*size, &app.text))
        .unwrap_or_default()
}

fn card(app: &mut App, ui: &mut Ui, engine: &Engine, selected: bool) {
    let text = app.text.clone();
    let name = format!("Unreal Engine {}", engine.version);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &name));
    if response.clicked() {
        app.engine = Some(engine.path.clone());
        app.sheet = !app.wide();
    }
    let (fill, line) = if selected {
        (theme::CARD_SELECTED, ui.visuals().selection.stroke)
    } else if response.hovered() {
        (theme::CARD_HOVER, Stroke::new(1.0, theme::LINE))
    } else {
        (theme::CARD, Stroke::new(1.0, theme::LINE))
    };
    let painter = ui.painter();
    painter.rect(rect, theme::RADIUS_CARD, fill, line, StrokeKind::Inside);
    if response.has_focus() {
        let line = Stroke::new(2.0, theme::TEXT);
        painter.rect_stroke(rect, theme::RADIUS_CARD, line, StrokeKind::Outside);
    }
    let tile = Rect::from_min_size(rect.min + vec2(20.0, 20.0), vec2(64.0, 64.0));
    let fill = if selected {
        ui.visuals()
            .selection
            .bg_fill
            .lerp_to_gamma(theme::BG, 0.45)
    } else {
        theme::RAISED
    };
    painter.rect_filled(tile, 12, fill);
    painter.text(
        tile.center(),
        Align2::CENTER_CENTER,
        format!("{}.{}", engine.version.major, engine.version.minor),
        font(18.0, Weight::Bold),
        theme::TEXT,
    );
    response.on_hover_cursor(CursorIcon::PointingHand);

    let y = rect.center().y;
    let place = Rect::from_min_max(
        pos2(rect.right() - 220.0, y - 20.0),
        pos2(rect.right() - 22.0, y + 20.0),
    );
    let builder = UiBuilder::new()
        .id_salt(&engine.path)
        .max_rect(place)
        .layout(Layout::right_to_left(Align::Center));
    let launch = ui
        .new_child(builder)
        .add_enabled_ui(engine.editor.is_some(), |ui| {
            let kind = if selected { Kind::Primary } else { Kind::Light };
            let name = text.t("engines.launch");
            button(ui, kind, Some(fill::PLAY), name, vec2(0.0, 40.0))
        })
        .inner;
    if launch.clicked() {
        app.launch_engine(engine);
    }
    let right = launch.rect.left() - 28.0;
    let anchor = Align2::RIGHT_CENTER;
    let projects = used_by(app, &app.projects, engine).len();
    let count = plural(app, "projects.count", projects);
    let body = font(theme::BODY, Weight::Regular);
    let small = font(theme::SMALL, Weight::Regular);
    let at = pos2(right, y - 16.0);
    let count = text_at(ui, at, anchor, &count, body, theme::TEXT_MID, 140.0);
    let at = pos2(right, y + 11.0);
    let size = size(app, engine);
    let size = text_at(
        ui,
        at,
        anchor,
        &size,
        small.clone(),
        theme::TEXT_MUTED,
        140.0,
    );
    let left = tile.right() + 20.0;
    let space = count.left().min(size.left()) - left - 16.0;
    let anchor = Align2::LEFT_CENTER;
    let at = pos2(left, y - 16.0);
    let title = font(theme::HEADING, Weight::Semibold);
    text_at(ui, at, anchor, &name, title, theme::TEXT, space);
    let (line, color) = match warning(engine) {
        Some(key) => (text.t(key).to_string(), theme::FAVORITE),
        None => (engine.path.display().to_string(), theme::TEXT_MUTED),
    };
    text_at(ui, pos2(left, y + 11.0), anchor, &line, small, color, space);
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::LauncherV2 => "engines.source.launcherV2",
        Source::UserRegistry => "engines.source.userRegistry",
        Source::MachineRegistry => "engines.source.machineRegistry",
        Source::LegacyLauncher => "engines.source.legacyLauncher",
        Source::Folders => "engines.source.folders",
        Source::Manual => "engines.source.manual",
        Source::EditorSettings => "engines.source.editorSettings",
    }
}

fn sources(app: &App, ui: &mut Ui) {
    let sources = app
        .engine_sources
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if sources.is_empty() {
        return;
    }
    let text = &app.text;
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        label(
            ui,
            text.t("engines.sources"),
            theme::HEADING,
            Weight::Semibold,
            theme::TEXT,
        );
        ui.add_space(6.0);
        for source in sources {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let (icon, color, state) = match source.state {
                SourceState::Ok => (
                    icon::CHECK_CIRCLE,
                    theme::SUCCESS,
                    plural(app, "engines.count", source.found),
                ),
                SourceState::Missing => (
                    icon::MINUS_CIRCLE,
                    theme::TEXT_MUTED,
                    text.t("engines.sourceMissing").to_string(),
                ),
                SourceState::Failed => (
                    icon::WARNING,
                    theme::DANGER_TEXT,
                    source
                        .errors
                        .first()
                        .map(|error| text.t(&error.code.key()).to_string())
                        .unwrap_or_default(),
                ),
            };
            let y = rect.center().y;
            let name = text.t(source_name(source.source));
            response
                .widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{name}: {state}")));
            icon_at(ui, pos2(rect.left() + 9.0, y), icon, 18.0, color);
            let body = font(theme::BODY, Weight::Regular);
            let at = pos2(rect.left() + 32.0, y);
            let anchor = Align2::LEFT_CENTER;
            let space = rect.width() * 0.55;
            let drawn = text_at(ui, at, anchor, name, body.clone(), theme::TEXT_MID, space);
            text_at(
                ui,
                pos2(rect.right(), y),
                Align2::RIGHT_CENTER,
                &state,
                body,
                theme::TEXT_MUTED,
                rect.right() - drawn.right() - 16.0,
            );
            if let Some(error) = source.errors.first() {
                response.on_hover_text(error.path.display().to_string());
            }
        }
    });
}

fn detail(app: &mut App, ui: &mut Ui, engine: &Engine) {
    let text = app.text.clone();
    let items = app.projects.clone();
    let projects = used_by(app, &items, engine);
    scroll("engine-detail").show(ui, |ui| {
        Frame::new()
            .inner_margin(Margin::symmetric(24, 0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(76.0);
                let name = format!("Unreal Engine {}", engine.version);
                label(ui, &name, 24.0, Weight::Bold, theme::TEXT);
                ui.add_space(4.0);
                let path = engine.path.display().to_string();
                label(ui, &path, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
                ui.add_space(14.0);
                ui.add_enabled_ui(engine.editor.is_some(), |ui| {
                    let size = vec2(ui.available_width(), 46.0);
                    let name = text.t("engines.launch");
                    if button(ui, Kind::Primary, Some(fill::PLAY), name, size).clicked() {
                        app.launch_engine(engine);
                    }
                });
                if let Some(key) = warning(engine) {
                    ui.add_space(10.0);
                    label(
                        ui,
                        text.t(key),
                        theme::SMALL,
                        Weight::Regular,
                        theme::FAVORITE,
                    );
                }
                ui.add_space(16.0);
                let kind = match engine.kind {
                    EngineKind::Installed => "engines.installed",
                    EngineKind::Source => "engines.sourceBuild",
                };
                fact(ui, None, text.t("engines.kind"), text.t(kind));
                let size = match size(app, engine) {
                    size if size.is_empty() => text.t("projects.measuring").to_string(),
                    size => size,
                };
                fact(ui, None, text.t("projects.size"), &size);
                let names: Vec<_> = engine
                    .sources
                    .iter()
                    .map(|source| text.t(source_name(*source)))
                    .collect();
                fact(ui, None, text.t("engines.foundIn"), &names.join(", "));
                separator(ui, 14.0);
                label(
                    ui,
                    text.t("engines.usedBy"),
                    theme::BODY,
                    Weight::Semibold,
                    theme::TEXT,
                );
                ui.add_space(10.0);
                if projects.is_empty() {
                    label(
                        ui,
                        text.t("engines.noProjects"),
                        theme::BODY,
                        Weight::Regular,
                        theme::TEXT_MUTED,
                    );
                }
                for item in projects.iter().take(30) {
                    project_row(app, ui, item);
                }
                separator(ui, 14.0);
                let name = text.t("engines.openFolder");
                if action_row(ui, icon::FOLDER, name, theme::TEXT_MID).clicked() {
                    let path = engine.path.clone();
                    app.quietly(move |_| launch::open(&path));
                }
                ui.add_space(24.0);
            });
    });
}

fn project_row(app: &mut App, ui: &mut Ui, item: &Item) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
    let name = &item.project.name;
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect.expand2(vec2(8.0, 0.0)), 8, theme::RAISED);
    }
    super::focus_ring(ui, &response, 8);
    let image = Rect::from_min_size(rect.min + vec2(0.0, 7.0), vec2(72.0, 42.0));
    small_picture(app, ui, image, item);
    let left = image.right() + 14.0;
    let space = rect.right() - left - 44.0;
    let y = rect.center().y;
    let anchor = Align2::LEFT_CENTER;
    let title = font(theme::BODY, Weight::Semibold);
    let at = pos2(left, y - 9.0);
    text_at(ui, at, anchor, name, title, theme::TEXT, space);
    let date = format::date(item.project.last_modified, &app.text);
    let small = font(theme::SMALL, Weight::Regular);
    let at = pos2(left, y + 10.0);
    text_at(ui, at, anchor, &date, small, theme::TEXT_MUTED, space);
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.view = super::projects::View::default();
        app.view.selected = Some(item.key.clone());
        app.go(super::Screen::Projects);
    }
    let place = Rect::from_center_size(pos2(rect.right() - 12.0, y), vec2(34.0, 34.0));
    let id = Id::unique(("play", &item.key));
    let name = app
        .text
        .tf("projects.launchNamed", &[("name", &item.project.name)]);
    if icon_button_at(ui, place, id, icon::PLAY, &name, theme::TEXT_MID).clicked() {
        app.launch(item, Vec::new());
    }
}
