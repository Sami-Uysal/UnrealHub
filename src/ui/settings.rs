use super::{
    App,
    desktop::Pick,
    detail::MENU,
    page,
    projects::{plural, under},
    scroll,
    theme::{self, ACCENTS, Weight, font},
    widgets::{
        Kind, button, card_frame, choice, focus_ring, icon_at, icon_button, label, separator,
        text_at, toggle,
    },
};
use crate::{i18n::languages, launch, library::Folders, paths};
use eframe::egui::{
    Align, Align2, Color32, CursorIcon, Id, Layout, Popup, Rect, RectAlign, Response, Role, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;
use std::path::Path;

const NAV: f32 = 200.0;

type Section = (&'static str, fn(&mut App, &mut Ui));

const SECTIONS: [Section; 6] = [
    ("settings.appearance", appearance),
    ("settings.folders", folders),
    ("settings.hiddenProjects", hidden),
    ("settings.contextMenu", context_menu),
    ("settings.git", git),
    ("settings.about", about),
];

#[derive(Default)]
pub struct Sections {
    target: Option<usize>,
    current: usize,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    page(app.page_margin(), ui, |ui| {
        super::header(ui, text.t("settings.title"), "", |_| {});
        let space = ui.available_rect_before_wrap();
        let nav = space.width() >= 760.0;
        let left = if nav { NAV + 28.0 } else { 0.0 };
        if nav {
            let place = Rect::from_min_size(space.min, vec2(NAV, space.height()));
            ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (index, (key, _)) in SECTIONS.iter().enumerate() {
                    if tab(ui, text.t(key), app.sections.current == index) {
                        app.sections.target = Some(index);
                        app.sections.current = index;
                    }
                }
            });
        }
        let place = Rect::from_min_max(pos2(space.left() + left, space.top()), space.max);
        ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
            scroll("settings").show(ui, |ui| {
                ui.set_width((ui.available_width() - super::SCROLL).min(920.0));
                let top = ui.clip_rect().top();
                let target = app.sections.target.take();
                let mut current = None;
                for (index, (_, draw)) in SECTIONS.iter().enumerate() {
                    let card = card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        draw(app, ui);
                    });
                    if target == Some(index) {
                        card.response.scroll_to_me(Some(Align::Min));
                    }
                    if current.is_none() && card.response.rect.bottom() > top + 60.0 {
                        current = Some(index);
                    }
                    ui.add_space(16.0);
                }
                if ui.input(|input| input.smooth_scroll_delta().y != 0.0) {
                    app.sections.current = current.unwrap_or_default();
                }
            });
        });
    });
}

fn tab(ui: &mut Ui, name: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(NAV, 38.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, name));
    let (weight, color) = if selected {
        ui.painter().rect_filled(rect, 8, theme::RAISED);
        (Weight::Semibold, theme::TEXT)
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 8, theme::CARD);
        (Weight::Medium, theme::TEXT)
    } else {
        (Weight::Medium, theme::TEXT_MUTED)
    };
    text_at(
        ui,
        pos2(rect.left() + 16.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        font(theme::BODY, weight),
        color,
        NAV - 24.0,
    );
    focus_ring(ui, &response, 8);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn title(ui: &mut Ui, name: &str, description: &str) {
    label(ui, name, theme::HEADING, Weight::Semibold, theme::TEXT);
    if !description.is_empty() {
        ui.add_space(3.0);
        label(
            ui,
            description,
            theme::SMALL,
            Weight::Regular,
            theme::TEXT_MUTED,
        );
    }
}

fn row(ui: &mut Ui, name: &str, description: &str, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 276.0).max(140.0));
            label(ui, name, 15.0, Weight::Medium, theme::TEXT);
            if !description.is_empty() {
                ui.add_space(3.0);
                label(
                    ui,
                    description,
                    theme::SMALL,
                    Weight::Regular,
                    theme::TEXT_MUTED,
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

fn combo(ui: &mut Ui, name: &str, value: &str, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ComboBox, true, name);
        info.current_text_value = Some(value.to_string());
        info
    });
    let line = Stroke::new(1.0, theme::CONTROL_LINE);
    ui.painter()
        .rect(rect, 8, theme::BG, line, StrokeKind::Inside);
    let y = rect.center().y;
    text_at(
        ui,
        pos2(rect.left() + 12.0, y),
        Align2::LEFT_CENTER,
        value,
        font(theme::BODY, Weight::Regular),
        theme::TEXT,
        width - 44.0,
    );
    let arrow = pos2(rect.right() - 18.0, y);
    icon_at(ui, arrow, icon::CARET_DOWN, 15.0, theme::TEXT_MID);
    focus_ring(ui, &response, 8);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn appearance(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    let name = text.t("settings.language");
    row(ui, name, text.t("settings.languageDesc"), |ui| {
        let current = text.t("language");
        let combo = combo(ui, name, current, 240.0);
        Popup::menu(&combo).align(RectAlign::BOTTOM_END).show(|ui| {
            ui.set_width(228.0);
            for language in languages() {
                if choice(ui, language.code == text.code(), &language.name) {
                    let code = Some(language.code.to_string());
                    app.change_settings(|settings| settings.language = code);
                    ui.close();
                }
            }
        });
    });
    separator(ui, 16.0);
    let name = text.t("settings.accentColor");
    row(ui, name, text.t("settings.accentDesc"), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for accent in ACCENTS.iter().rev() {
            let on = app.settings.accent == accent.code;
            let key = format!("settings.colors.{}", accent.code);
            let name = text.t(&key).to_string();
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &name));
            let center = rect.center();
            ui.painter().circle_filled(center, 11.0, accent.fill);
            if on {
                let line = Stroke::new(2.0, theme::TEXT);
                ui.painter().circle_stroke(center, 14.5, line);
                icon_at(ui, center, icon::CHECK, 13.0, Color32::WHITE);
            }
            focus_ring(ui, &response, 16);
            let response = response.on_hover_cursor(CursorIcon::PointingHand);
            if response.on_hover_text(&name).clicked() {
                let code = accent.code.to_string();
                app.change_settings(|settings| settings.accent = code);
            }
        }
    });
    separator(ui, 16.0);
    let name = text.t("settings.fontSize");
    row(ui, name, text.t("settings.fontSizeDesc"), |ui| {
        let sizes = [
            "settings.sizes.normal",
            "settings.sizes.large",
            "settings.sizes.xlarge",
        ];
        let current = usize::from(app.settings.font_size.min(2));
        let combo = combo(ui, name, text.t(sizes[current]), 240.0);
        Popup::menu(&combo).align(RectAlign::BOTTOM_END).show(|ui| {
            ui.set_width(228.0);
            for (index, key) in sizes.into_iter().enumerate() {
                if choice(ui, index == current, text.t(key)) {
                    app.change_settings(|settings| settings.font_size = index as u8);
                    ui.close();
                }
            }
        });
    });
    separator(ui, 16.0);
    let name = text.t("settings.reduceAnimations");
    row(ui, name, text.t("settings.reduceAnimationsDesc"), |ui| {
        let mut on = app.settings.reduce_motion;
        if toggle(ui, &mut on, name).changed() {
            app.change_settings(|settings| settings.reduce_motion = on);
        }
    });
}

fn folders(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    title(
        ui,
        text.t("settings.folders"),
        text.t("settings.foldersDesc"),
    );
    for (kind, heading, paths) in [
        (
            Folders::Projects,
            "sidebar.projects",
            app.data.config.project_paths.clone(),
        ),
        (
            Folders::Engines,
            "sidebar.engines",
            app.data.config.engine_paths.clone(),
        ),
    ] {
        separator(ui, 14.0);
        ui.horizontal(|ui| {
            let name = text.t(heading);
            label(ui, name, theme::BODY, Weight::Semibold, theme::TEXT_MID);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.push_id(heading, |ui| {
                    let name = text.t("settings.addFolder");
                    let size = vec2(0.0, 36.0);
                    if button(ui, Kind::Secondary, Some(icon::FOLDER_PLUS), name, size).clicked() {
                        app.pick = Some(Pick::Folder(kind));
                    }
                });
            });
        });
        ui.add_space(4.0);
        if paths.is_empty() {
            let none = text.t("settings.noFolders");
            label(ui, none, theme::BODY, Weight::Regular, theme::TEXT_MUTED);
        }
        for path in paths {
            let count = match kind {
                Folders::Projects => {
                    let items = app.projects.iter();
                    let count = items.filter(|item| under(&path, &item.key)).count();
                    plural(app, "projects.count", count)
                }
                Folders::Engines => {
                    let engines = app.engines.iter();
                    let count = engines
                        .filter(|engine| under(&path, &paths::key(&engine.path)))
                        .count();
                    plural(app, "engines.count", count)
                }
            };
            let name = text.tf("settings.removeFolder", &[("path", &path)]);
            if path_row(ui, &path, &count, icon::TRASH, &name) {
                app.change_list(move |store| store.remove_folder(kind, &path).map(drop));
            }
        }
    }
}

fn path_row(ui: &mut Ui, path: &str, note: &str, icon: &str, action: &str) -> bool {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
    let y = rect.center().y;
    icon_at(
        ui,
        pos2(rect.left() + 9.0, y),
        icon::FOLDER,
        18.0,
        theme::TEXT_MUTED,
    );
    let place = Rect::from_center_size(pos2(rect.right() - 17.0, y), Vec2::splat(34.0));
    let mut end = ui.new_child(UiBuilder::new().id_salt(path).max_rect(place));
    let clicked = icon_button(&mut end, icon, action, place.size(), Color32::TRANSPARENT).clicked();
    let body = font(theme::BODY, Weight::Regular);
    let at = pos2(rect.right() - 50.0, y);
    let anchor = Align2::RIGHT_CENTER;
    let note = text_at(ui, at, anchor, note, body.clone(), theme::TEXT_MUTED, 120.0);
    let space = note.left() - rect.left() - 48.0;
    let at = pos2(rect.left() + 32.0, y);
    let anchor = Align2::LEFT_CENTER;
    let drawn = text_at(ui, at, anchor, path, body, theme::TEXT, space);
    ui.interact(drawn, Id::unique(("path", path)), Sense::hover())
        .on_hover_text(path);
    clicked
}

fn hidden(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    title(
        ui,
        text.t("settings.hiddenProjects"),
        text.t("settings.hiddenProjectsDesc"),
    );
    ui.add_space(12.0);
    if app.data.hidden.is_empty() {
        let none = text.t("settings.noHiddenProjects");
        label(ui, none, theme::BODY, Weight::Regular, theme::TEXT_MUTED);
    }
    for path in app.data.hidden.clone() {
        let stem = Path::new(&path).file_stem().unwrap_or_default();
        let name = text.tf("settings.showProject", &[("name", &stem.to_string_lossy())]);
        if path_row(ui, &path, "", icon::EYE, &name) {
            app.change_list(move |store| store.unhide_project(&path));
        }
    }
}

fn context_menu(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    title(
        ui,
        text.t("settings.contextMenu"),
        text.t("settings.contextMenuDesc"),
    );
    ui.add_space(10.0);
    let columns = if ui.available_width() > 520.0 { 2 } else { 1 };
    let gap = 32.0;
    let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
    for row in MENU.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (index, (_, id, icon, key)) in row.iter().enumerate() {
                if index > 0 {
                    ui.add_space(gap);
                }
                let (rect, _) = ui.allocate_exact_size(vec2(width, 38.0), Sense::hover());
                let y = rect.center().y;
                icon_at(
                    ui,
                    pos2(rect.left() + 9.0, y),
                    icon,
                    17.0,
                    theme::TEXT_MUTED,
                );
                let name = text.t(key);
                text_at(
                    ui,
                    pos2(rect.left() + 32.0, y),
                    Align2::LEFT_CENTER,
                    name,
                    font(theme::BODY, Weight::Regular),
                    theme::TEXT_MID,
                    width - 84.0,
                );
                let mut on = !app.settings.hidden_menu.iter().any(|hidden| hidden == id);
                let place = Rect::from_center_size(pos2(rect.right() - 20.0, y), vec2(40.0, 22.0));
                let builder = UiBuilder::new().id_salt(id).max_rect(place);
                if toggle(&mut ui.new_child(builder), &mut on, name).changed() {
                    app.change_settings(|settings| {
                        settings.hidden_menu.retain(|hidden| hidden != id);
                        if !on {
                            settings.hidden_menu.push(id.to_string());
                        }
                    });
                }
            }
        });
    }
}

fn git(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    let name = text.t("settings.gitIntegration");
    row(ui, name, text.t("settings.gitIntegrationDesc"), |ui| {
        let mut on = app.settings.git;
        if toggle(ui, &mut on, name).changed() {
            app.change_settings(|settings| settings.git = on);
        }
    });
}

fn about(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    let name = concat!("UnrealHub ", env!("CARGO_PKG_VERSION"));
    let folder = app.store.dir().display().to_string();
    let description = text.tf("settings.dataFolder", &[("path", &folder)]);
    row(ui, name, &description, |ui| {
        let name = text.t("settings.openDataFolder");
        let size = vec2(0.0, 40.0);
        if button(ui, Kind::Secondary, Some(icon::FOLDER), name, size).clicked() {
            app.quietly(|store| launch::open(store.dir()));
        }
    });
}
