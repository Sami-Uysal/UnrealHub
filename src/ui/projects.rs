use super::{
    App, SCROLL, Screen,
    desktop::Pick,
    detail, format, page, scroll,
    state::{Item, Sort},
    theme::{self, Weight, font},
    widgets::{
        Kind, button, choice, empty, focus_ring, galley, icon_at, icon_button, icon_button_at,
        menu_item, picture, star, text_at,
    },
};
use crate::{detect::compare_versions, library::Folders, paths};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin, Popup,
    Rect, Response, RichText, Role, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder,
    Vec2, WidgetInfo, emath::GuiRounding as _, pos2, vec2,
};
use egui_phosphor::regular as icon;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

const CARD_MIN: f32 = 220.0;
const CARD_TEXT: f32 = 69.0;
const ROW: f32 = 68.0;
const HEADING: f32 = 40.0;
const SORTS: [(Sort, &str); 3] = [
    (Sort::Date, "projects.sortDate"),
    (Sort::Name, "projects.sortName"),
    (Sort::Engine, "projects.sortEngine"),
];

#[derive(Default)]
pub struct View {
    pub search: String,
    pub group: Option<Option<String>>,
    pub tags: BTreeSet<String>,
    pub selected: Option<String>,
    pub focus_search: bool,
    shown: usize,
}

impl View {
    fn clear(&mut self) {
        self.search.clear();
        self.group = None;
        self.tags.clear();
    }

    fn filtered(&self) -> bool {
        !self.search.trim().is_empty() || self.group.is_some() || !self.tags.is_empty()
    }
}

fn by_version(left: &Option<String>, right: &Option<String>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => compare_versions(right, left),
        (left, right) => right.is_some().cmp(&left.is_some()),
    }
}

fn arrange(app: &App, items: &[Item]) -> Vec<usize> {
    let view = &app.view;
    let wanted = format::searchable(view.search.trim());
    let mut shown: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            let tags = app.data.tags.get(&item.key);
            item.search.contains(&wanted)
                && view.group.as_ref().is_none_or(|group| *group == item.group)
                && view
                    .tags
                    .iter()
                    .all(|tag| tags.is_some_and(|tags| tags.contains(tag)))
        })
        .map(|(index, _)| index)
        .collect();
    let favorite = |item: &Item| app.data.favorites.contains(&item.key);
    let sort = app.settings.sort;
    shown.sort_by(|left, right| {
        let (left, right) = (&items[*left], &items[*right]);
        let group = if sort == Sort::Engine {
            by_version(&left.group, &right.group)
        } else {
            Ordering::Equal
        };
        let (a, b) = (&left.project, &right.project);
        let order = if sort == Sort::Name {
            left.search.cmp(&right.search)
        } else {
            b.last_modified.total_cmp(&a.last_modified)
        };
        group
            .then(favorite(right).cmp(&favorite(left)))
            .then(order)
            .then(a.path.cmp(&b.path))
    });
    shown
}

pub fn filters(app: &mut App, ui: &mut Ui) {
    let items = app.projects.clone();
    let mut groups: BTreeMap<Option<String>, usize> = BTreeMap::new();
    let mut tags: BTreeMap<String, usize> = BTreeMap::new();
    for item in items.iter() {
        *groups.entry(item.group.clone()).or_default() += 1;
        for tag in app.data.tags.get(&item.key).into_iter().flatten() {
            *tags.entry(tag.clone()).or_default() += 1;
        }
    }
    app.view.tags.retain(|tag| tags.contains_key(tag));
    if app
        .view
        .group
        .as_ref()
        .is_some_and(|group| !groups.contains_key(group))
        && !app.scanning
    {
        app.view.group = None;
    }
    if items.is_empty() {
        return;
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by(|left, right| by_version(&left.0, &right.0));
    let text = app.text.clone();
    ScrollArea::vertical()
        .id_salt("filters")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            heading(ui, text.t("projects.engineVersionFilter"));
            let all = text.t("projects.all");
            if filter(ui, None, all, items.len(), app.view.group.is_none()) {
                app.view.group = None;
            }
            for (group, count) in groups {
                let name = group_name(app, &group);
                let on = app.view.group.as_ref() == Some(&group);
                if filter(ui, None, &name, count, on) {
                    app.view.group = if on { None } else { Some(group) };
                }
            }
            if !tags.is_empty() {
                ui.add_space(12.0);
                heading(ui, text.t("projects.tags"));
            }
            for (tag, count) in tags {
                let on = app.view.tags.contains(&tag);
                if filter(ui, Some(theme::tag_color(&tag)), &tag, count, on)
                    && !app.view.tags.remove(&tag)
                {
                    app.view.tags.insert(tag);
                }
            }
            ui.add_space(8.0);
        });
}

fn group_name(app: &App, group: &Option<String>) -> String {
    match group {
        Some(version) => format!("UE {version}"),
        None => app.t("projects.unknownEngineVersion"),
    }
}

fn heading(ui: &mut Ui, text: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    text_at(
        ui,
        pos2(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font(theme::SMALL, Weight::Regular),
        theme::TEXT_MUTED,
        rect.width() - 40.0,
    );
}

fn filter(ui: &mut Ui, dot: Option<Color32>, name: &str, count: usize, on: bool) -> bool {
    let (space, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let rect = space.shrink2(vec2(12.0, 0.0));
    let response = response.with_new_rect(rect);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    if on {
        ui.painter().rect_filled(rect, 8, theme::CARD_SELECTED);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 8, theme::CARD);
    }
    let y = rect.center().y;
    let mut left = rect.left() + 16.0;
    if let Some(color) = dot {
        ui.painter().circle_filled(pos2(left + 6.0, y), 5.0, color);
        left += 22.0;
    }
    let (weight, color) = if on {
        (Weight::Semibold, theme::TEXT)
    } else {
        (Weight::Regular, theme::TEXT_MID)
    };
    text_at(
        ui,
        pos2(left, y),
        Align2::LEFT_CENTER,
        name,
        font(theme::BODY, weight),
        color,
        rect.right() - left - 50.0,
    );
    ui.painter().text(
        pos2(rect.right() - 20.0, y),
        Align2::RIGHT_CENTER,
        count.to_string(),
        font(theme::SMALL, Weight::Regular),
        theme::TEXT_MUTED,
    );
    focus_ring(ui, &response, 8);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let items = app.projects.clone();
    let shown = arrange(app, &items);
    app.view.shown = shown.len();
    let selected = app
        .view
        .selected
        .as_ref()
        .and_then(|key| shown.iter().find(|index| items[**index].key == *key))
        .or(shown.first().filter(|_| app.wide()))
        .map(|index| &items[*index]);
    match selected {
        Some(item) => app.side(ui, |app, ui| detail::show(app, ui, item)),
        None => app.sheet = false,
    }
    let selected = selected.map(|item| item.key.clone());
    page(app.page_margin(), ui, |ui| {
        header(app, ui);
        problems(app, ui);
        if shown.is_empty() {
            nothing(app, ui);
        } else if app.settings.list_view {
            list(app, ui, &items, &shown, selected.as_deref());
        } else {
            grid(app, ui, &items, &shown, selected.as_deref());
        }
    });
}

fn header(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    let title = text.t("sidebar.projects");
    let (total, shown) = (app.projects.len(), app.view.shown);
    let count = if app.view.filtered() {
        let values: &[(&str, &dyn std::fmt::Display)] = &[("count", &shown), ("total", &total)];
        text.tf("projects.filteredCount", values)
    } else {
        plural(app, "projects.count", total)
    };
    super::header(ui, title, &count, |ui| {
        let size = vec2(44.0, 40.0);
        let add = button(ui, Kind::Primary, Some(icon::PLUS), "", size);
        let name = text.t("projects.add");
        add.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        Popup::menu(&add).show(|ui| {
            ui.set_width(250.0);
            let color = theme::TEXT_MID;
            if menu_item(ui, icon::FOLDER_PLUS, text.t("settings.addFolder"), color) {
                app.pick = Some(Pick::Folder(Folders::Projects));
            }
            if menu_item(ui, icon::FILE_PLUS, text.t("projects.addProject"), color) {
                app.pick = Some(Pick::Project);
            }
        });
        let width = (ui.available_width() - 148.0).clamp(130.0, 250.0);
        search(app, ui, width);
        views(app, ui);
        let name = text.t("projects.sortBy");
        let size = Vec2::splat(40.0);
        let sort = icon_button(ui, icon::SORT_ASCENDING, name, size, theme::CARD);
        Popup::menu(&sort).show(|ui| {
            ui.set_width(200.0);
            for (sort, key) in SORTS {
                if choice(ui, app.settings.sort == sort, text.t(key)) {
                    app.change_settings(|settings| settings.sort = sort);
                    ui.close();
                }
            }
        });
    });
}

fn views(app: &mut App, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(80.0, 40.0), Sense::hover());
    let line = Stroke::new(1.0, theme::LINE);
    ui.painter().rect(
        rect,
        theme::RADIUS_BUTTON,
        theme::CARD,
        line,
        StrokeKind::Inside,
    );
    let text = app.text.clone();
    let modes = [
        (false, icon::SQUARES_FOUR, "projects.viewGrid"),
        (true, icon::LIST_BULLETS, "projects.viewList"),
    ];
    for (index, (list, icon, key)) in modes.into_iter().enumerate() {
        let min = rect.min + vec2(4.0 + index as f32 * 36.0, 4.0);
        let place = Rect::from_min_size(min, vec2(36.0, 32.0));
        let on = app.settings.list_view == list;
        let response = ui.interact(place, Id::unique(("view", list)), Sense::click());
        let name = text.t(key);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
        let color = if on {
            ui.painter().rect_filled(place, 8, theme::RAISED);
            ui.visuals().hyperlink_color
        } else if response.hovered() {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        };
        icon_at(ui, place.center(), icon, 18.0, color);
        focus_ring(ui, &response, 8);
        let response = response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(name);
        if response.clicked() {
            app.change_settings(|settings| settings.list_view = list);
        }
    }
}

fn search(app: &mut App, ui: &mut Ui, width: f32) {
    let text = app.text.clone();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let id = Id::unique("project-search");
    let focused = ui.memory(|memory| memory.has_focus(id));
    let line = if focused {
        ui.visuals().selection.stroke
    } else {
        Stroke::new(1.0, theme::LINE)
    };
    ui.painter().rect(
        rect,
        theme::RADIUS_BUTTON,
        theme::CARD,
        line,
        StrokeKind::Inside,
    );
    let y = rect.center().y;
    let glass = pos2(rect.left() + 21.0, y);
    icon_at(ui, glass, icon::MAGNIFYING_GLASS, 17.0, theme::TEXT_MID);
    let empty = app.view.search.is_empty();
    let tail = if empty && !focused && width >= 200.0 {
        let hint = text.t("projects.searchKeys");
        let place = pos2(rect.right() - 12.0, y);
        let hint_font = font(12.0, Weight::Regular);
        let anchor = Align2::RIGHT_CENTER;
        text_at(ui, place, anchor, hint, hint_font, theme::TEXT_MUTED, 80.0).width() + 18.0
    } else if empty {
        12.0
    } else {
        38.0
    };
    let inner = Rect::from_min_max(
        pos2(rect.left() + 40.0, rect.top() + 4.0),
        pos2(rect.right() - tail, rect.bottom() - 4.0),
    );
    let hint = text.t("projects.search");
    let edit = TextEdit::singleline(&mut app.view.search)
        .id(id)
        .frame(Frame::NONE)
        .margin(Margin::ZERO)
        .align(Align2::LEFT_CENTER)
        .hint_text(RichText::new(hint).color(theme::TEXT_MUTED))
        .text_color(theme::TEXT);
    let response = ui
        .new_child(UiBuilder::new().max_rect(inner))
        .put(inner, edit.desired_width(inner.width()))
        .accessible_name(hint);
    if std::mem::take(&mut app.view.focus_search) {
        response.request_focus();
    }
    if response.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape)) {
        app.view.search.clear();
    }
    if !empty {
        let place = Rect::from_center_size(pos2(rect.right() - 20.0, y), Vec2::splat(28.0));
        let id = Id::unique("clear-search");
        let name = text.t("projects.clearSearch");
        let clear = icon_button_at(ui, place, id, icon::X, name, theme::TEXT_MUTED);
        if clear.clicked() {
            app.view.search.clear();
            response.request_focus();
        }
    }
}

fn problems(app: &mut App, ui: &mut Ui) {
    let Some(first) = app.scan_errors.first() else {
        return;
    };
    let text = app.text.clone();
    let message = if app.scan_errors.len() > 1 {
        let more = app.scan_errors.len() - 1;
        text.tf("scan.moreErrors", &[("count", &more)])
    } else {
        String::new()
    };
    let detail = format!(
        "{} {} {message}",
        text.t(&first.code.key()),
        first.path.display()
    );
    let list: Vec<_> = app
        .scan_errors
        .iter()
        .take(12)
        .map(|error| format!("{} {}", text.t(&error.code.key()), error.path.display()))
        .collect();
    let mut dismissed = false;
    let mut settings = false;
    let width = ui.available_width() - SCROLL - 28.0;
    Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::DANGER_TEXT))
        .corner_radius(theme::RADIUS_BUTTON)
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_max_width(width);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(icon::WARNING)
                        .font(font(18.0, Weight::Icon))
                        .color(theme::DANGER_TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let size = Vec2::splat(30.0);
                    let clear = Color32::TRANSPARENT;
                    dismissed =
                        icon_button(ui, icon::X, text.t("common.close"), size, clear).clicked();
                    let name = text.t("sidebar.settings");
                    settings = button(ui, Kind::Secondary, None, name, vec2(0.0, 32.0)).clicked();
                    let width = ui.available_width();
                    ui.allocate_ui_with_layout(
                        vec2(width, 32.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let line =
                                egui::Label::new(RichText::new(detail.trim()).color(theme::TEXT))
                                    .truncate();
                            ui.add(line).on_hover_text(list.join("\n"));
                        },
                    );
                });
            });
        });
    ui.add_space(4.0);
    if dismissed {
        app.scan_errors.clear();
    }
    if settings {
        app.go(Screen::Settings);
    }
}

fn nothing(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    if app.view.filtered() {
        let title = text.t("projects.noMatch");
        empty(
            ui,
            icon::MAGNIFYING_GLASS,
            title,
            text.t("projects.noMatchDesc"),
        );
        ui.vertical_centered(|ui| {
            let name = text.t("projects.clearAll");
            if button(ui, Kind::Secondary, None, name, vec2(0.0, 40.0)).clicked() {
                app.view.clear();
            }
        });
    } else if app.scanning {
        let progress = app.project_scan.poll();
        let (directories, found) = (progress.directories, progress.items.len());
        let values: &[(&str, &dyn std::fmt::Display)] =
            &[("directories", &directories), ("found", &found)];
        let detail = text.tf("scan.progress", values);
        empty(
            ui,
            icon::MAGNIFYING_GLASS,
            text.t("projects.searching"),
            &detail,
        );
    } else {
        empty(
            ui,
            icon::FOLDER_DASHED,
            text.t("projects.noProjects"),
            text.t("projects.noProjectsDesc"),
        );
        ui.vertical_centered(|ui| {
            let name = text.t("settings.addFolder");
            let size = vec2(0.0, 40.0);
            if button(ui, Kind::Primary, Some(icon::FOLDER_PLUS), name, size).clicked() {
                app.pick = Some(Pick::Folder(Folders::Projects));
            }
        });
    }
}

enum Line<'a> {
    Heading(&'a Option<String>, usize),
    Items(&'a [usize]),
}

fn lines<'a>(
    items: &'a [Item],
    shown: &'a [usize],
    grouped: bool,
    per_line: usize,
) -> Vec<Line<'a>> {
    if !grouped {
        return shown.chunks(per_line).map(Line::Items).collect();
    }
    shown
        .chunk_by(|left, right| items[*left].group == items[*right].group)
        .flat_map(|group| {
            std::iter::once(Line::Heading(&items[group[0]].group, group.len()))
                .chain(group.chunks(per_line).map(Line::Items))
        })
        .collect()
}

fn virtual_lines(
    app: &mut App,
    ui: &mut Ui,
    id: &str,
    lines: &[Line<'_>],
    height: f32,
    gap: f32,
    mut draw: impl FnMut(&mut App, &mut Ui, Rect, &[usize]),
) {
    let size = |line: &Line<'_>| match line {
        Line::Heading(..) => HEADING,
        Line::Items(_) => height + gap,
    };
    let total: f32 = lines.iter().map(size).sum::<f32>() + 12.0;
    scroll(id).show_viewport(ui, |ui, viewport| {
        let width = ui.available_width() - SCROLL;
        let origin = ui.max_rect().min;
        ui.allocate_space(vec2(width, total));
        let seen = viewport.expand2(vec2(0.0, height + gap));
        let mut top = 2.0;
        for line in lines {
            let bottom = top + size(line);
            if bottom >= seen.top() && top <= seen.bottom() {
                let place = Rect::from_min_size(
                    pos2(origin.x, origin.y + top),
                    vec2(width, size(line) - gap),
                );
                match line {
                    Line::Heading(group, count) => {
                        let name = group_name(app, group);
                        let name_font = font(theme::BODY, Weight::Semibold);
                        let at = pos2(place.left(), origin.y + top + 16.0);
                        let anchor = Align2::LEFT_CENTER;
                        let drawn = text_at(
                            ui,
                            at,
                            anchor,
                            &name,
                            name_font,
                            theme::TEXT_MID,
                            width * 0.7,
                        );
                        ui.painter().text(
                            pos2(drawn.right() + 10.0, at.y),
                            anchor,
                            count.to_string(),
                            font(theme::SMALL, Weight::Regular),
                            theme::TEXT_MUTED,
                        );
                    }
                    Line::Items(indices) => draw(app, ui, place, indices),
                }
            }
            top = bottom;
        }
    });
}

fn grid(app: &mut App, ui: &mut Ui, items: &[Item], shown: &[usize], selected: Option<&str>) {
    let gap = theme::CARD_GAP;
    let width = ui.available_width() - SCROLL;
    let columns = ((width + gap) / (CARD_MIN + gap)).floor().max(1.0);
    let card_width = (width - gap * (columns - 1.0)) / columns;
    let height = (card_width * 131.0 / 240.0).round() + CARD_TEXT;
    let grouped = app.settings.sort == Sort::Engine;
    let lines = lines(items, shown, grouped, columns as usize);
    virtual_lines(
        app,
        ui,
        "grid",
        &lines,
        height,
        gap,
        |app, ui, rect, row| {
            for (column, index) in row.iter().enumerate() {
                let left = rect.left() + column as f32 * (card_width + gap);
                let place = Rect::from_min_size(pos2(left, rect.top()), vec2(card_width, height))
                    .round_ui();
                let item = &items[*index];
                card(app, ui, place, item, selected == Some(&item.key));
            }
        },
    );
}

fn list(app: &mut App, ui: &mut Ui, items: &[Item], shown: &[usize], selected: Option<&str>) {
    let grouped = app.settings.sort == Sort::Engine;
    let lines = lines(items, shown, grouped, 1);
    virtual_lines(app, ui, "list", &lines, ROW, 8.0, |app, ui, rect, row| {
        let item = &items[row[0]];
        list_row(app, ui, rect, item, selected == Some(&item.key));
    });
}

fn base(app: &mut App, ui: &mut Ui, rect: Rect, item: &Item, selected: bool) -> Response {
    let response = ui.interact(rect, Id::unique(("project", &item.key)), Sense::click());
    let name = match &item.group {
        Some(group) => format!("{}, UE {group}", item.project.name),
        None => item.project.name.clone(),
    };
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &name));
    if response.clicked() || response.secondary_clicked() {
        app.view.selected = Some(item.key.clone());
    }
    if response.clicked() {
        app.sheet = !app.wide();
    }
    if response.double_clicked() {
        app.sheet = false;
        app.launch(item, Vec::new());
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response.context_menu(|ui| detail::menu(app, ui, item));
    let fill = if selected {
        theme::CARD_SELECTED
    } else if response.hovered() {
        theme::CARD_HOVER
    } else {
        theme::CARD
    };
    ui.painter().rect_filled(rect, theme::RADIUS_CARD, fill);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn outline(ui: &Ui, rect: Rect, response: &Response, selected: bool) {
    let line = if selected {
        ui.visuals().selection.stroke
    } else {
        Stroke::new(1.0, theme::LINE)
    };
    ui.painter()
        .rect_stroke(rect, theme::RADIUS_CARD, line, StrokeKind::Inside);
    if response.has_focus() {
        let line = Stroke::new(2.0, theme::TEXT);
        ui.painter()
            .rect_stroke(rect, theme::RADIUS_CARD, line, StrokeKind::Outside);
    }
}

fn card(app: &mut App, ui: &mut Ui, rect: Rect, item: &Item, selected: bool) {
    let response = base(app, ui, rect, item, selected);
    let image = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - CARD_TEXT));
    let texture = app.thumbs.get(ui.ctx(), &item.project);
    let round = CornerRadius {
        nw: theme::RADIUS_CARD,
        ne: theme::RADIUS_CARD,
        sw: 0,
        se: 0,
    };
    picture(ui, image, texture.as_ref(), round);
    outline(ui, rect, &response, selected);
    let favorite = app.data.favorites.contains(&item.key);
    if favorite || response.hovered() || ui.rect_contains_pointer(rect) {
        let center = pos2(rect.right() - 24.0, rect.top() + 24.0);
        favorite_button(
            app,
            ui,
            Rect::from_center_size(center, Vec2::splat(28.0)),
            item,
            true,
        );
    }
    let left = rect.left() + 14.0;
    let width = rect.width() - 28.0;
    text_at(
        ui,
        pos2(left, image.bottom() + 22.0),
        Align2::LEFT_CENTER,
        &item.project.name,
        font(theme::HEADING, Weight::Semibold),
        theme::TEXT,
        width,
    );
    let y = image.bottom() + 46.0;
    let muted = font(theme::SMALL, Weight::Regular);
    let size = app
        .data
        .size(item)
        .map(|size| format::size(size, &app.text))
        .unwrap_or_default();
    let anchor = Align2::RIGHT_CENTER;
    let right = pos2(rect.right() - 14.0, y);
    let size = text_at(
        ui,
        right,
        anchor,
        &size,
        muted.clone(),
        theme::TEXT_MUTED,
        width,
    );
    let mut left = left;
    if let Some(group) = &item.group {
        let version = format!("UE {group}");
        let bold = font(theme::SMALL, Weight::Semibold);
        let place = pos2(left, y);
        let anchor = Align2::LEFT_CENTER;
        left = text_at(ui, place, anchor, &version, bold, theme::TEXT_MID, width).right() + 12.0;
    }
    let date = format::date(item.project.last_modified, &app.text);
    let space = size.left() - left - 8.0;
    if space > 24.0 {
        let place = pos2(left, y);
        text_at(
            ui,
            place,
            Align2::LEFT_CENTER,
            &date,
            muted,
            theme::TEXT_MUTED,
            space,
        );
    }
}

fn list_row(app: &mut App, ui: &mut Ui, rect: Rect, item: &Item, selected: bool) {
    let response = base(app, ui, rect, item, selected);
    outline(ui, rect, &response, selected);
    let image = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(88.0, 48.0));
    let texture = app.thumbs.get(ui.ctx(), &item.project);
    picture(ui, image, texture.as_ref(), CornerRadius::same(8));
    let y = rect.center().y;
    let center = pos2(rect.right() - 26.0, y);
    favorite_button(
        app,
        ui,
        Rect::from_center_size(center, Vec2::splat(32.0)),
        item,
        false,
    );
    let muted = font(theme::SMALL, Weight::Regular);
    let mut right = rect.right() - 52.0;
    let size = app
        .data
        .size(item)
        .map(|size| format::size(size, &app.text))
        .unwrap_or_default();
    let date = format::date(item.project.last_modified, &app.text);
    for (value, width) in [(size, 80.0), (date, 110.0)] {
        if rect.width() > 560.0 || width < 100.0 {
            let anchor = Align2::RIGHT_CENTER;
            let place = pos2(right, y);
            text_at(
                ui,
                place,
                anchor,
                &value,
                muted.clone(),
                theme::TEXT_MUTED,
                width,
            );
            right -= width + 12.0;
        }
    }
    let left = image.right() + 16.0;
    let width = right - left - 8.0;
    let name = font(15.0, Weight::Semibold);
    let anchor = Align2::LEFT_CENTER;
    text_at(
        ui,
        pos2(left, y - 11.0),
        anchor,
        &item.project.name,
        name,
        theme::TEXT,
        width,
    );
    let version = item
        .group
        .as_ref()
        .map(|group| format!("UE {group}   "))
        .unwrap_or_default();
    let bold = font(theme::SMALL, Weight::Semibold);
    let version = galley(ui, &version, bold, theme::TEXT_MID, width);
    let place = pos2(left, y + 11.0 - version.size().y / 2.0);
    let used = version.size().x;
    ui.painter().galley(place, version, theme::TEXT_MID);
    text_at(
        ui,
        pos2(left + used, y + 11.0),
        anchor,
        &item.folder(),
        muted,
        theme::TEXT_MUTED,
        width - used,
    );
}

pub fn favorite_button(app: &mut App, ui: &mut Ui, rect: Rect, item: &Item, badge: bool) {
    let on = app.data.favorites.contains(&item.key);
    let name = app.text.t(if on {
        "projects.unfavorite"
    } else {
        "projects.favorite"
    });
    let id = ui.scope_id().with(("favorite", &item.key));
    if star(ui, rect, id, on, name, badge).clicked() {
        if !app.data.favorites.remove(&item.key) {
            app.data.favorites.insert(item.key.clone());
        }
        let path = item.path.clone();
        app.writer
            .write(move |store| store.toggle_favorite(&path).map(drop));
    }
}

pub fn plural(app: &App, key: &str, count: usize) -> String {
    let key = if count == 1 {
        format!("{key}One")
    } else {
        key.to_string()
    };
    app.text.tf(&key, &[("count", &count)])
}

pub fn under(folder: &str, path: &str) -> bool {
    std::path::Path::new(path).starts_with(paths::key(folder))
}
