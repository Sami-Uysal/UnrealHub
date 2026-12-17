use super::{
    App, SCROLL, Screen,
    dialogs::{Ask, Body, Dialog},
    format, page, project_header, scroll,
    state::Item,
    theme::{self, Weight, font},
    widgets::{Kind, button, empty, focus_ring, icon_at, icon_button_at, menu_item, text_at},
};
use crate::{
    i18n::{I18n, languages},
    store::{KanbanBoard, KanbanCard, KanbanList},
};
use eframe::egui::{
    Align2, Color32, CursorIcon, DragAndDrop, Galley, Id, Key, LayerId, Modifiers, Order, Popup,
    Pos2, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use egui_phosphor::regular as icon;
use std::sync::{Arc, OnceLock};

const HEADER: f32 = 54.0;
const FOOTER: f32 = 50.0;
const CARD_SPACE: f32 = 10.0;
const STANDARD: [&str; 4] = [
    "kanban.todo",
    "kanban.inProgress",
    "kanban.review",
    "kanban.done",
];
const COLORS: [Color32; 4] = [
    theme::TEXT_MUTED,
    Color32::from_rgb(96, 165, 250),
    theme::FAVORITE,
    theme::SUCCESS,
];

enum Dragged {
    Card(String, Vec2),
    List(String),
}

struct Place<'a> {
    item: &'a Item,
    board: &'a KanbanBoard,
    list: &'a KanbanList,
    index: usize,
    text: &'a I18n,
}

fn standard(title: &str) -> Option<usize> {
    static TITLES: OnceLock<Vec<(String, usize)>> = OnceLock::new();
    let plain = |title: &str| format::searchable(title).replace(' ', "");
    let titles = TITLES.get_or_init(|| {
        languages()
            .iter()
            .flat_map(|language| {
                let text = I18n::new(language.code);
                STANDARD.map(|key| plain(text.t(key)))
            })
            .zip((0..STANDARD.len()).cycle())
            .collect()
    });
    let title = plain(title);
    titles
        .iter()
        .find(|(known, _)| *known == title)
        .map(|(_, index)| *index)
}

pub fn done_list(board: &KanbanBoard) -> Option<&str> {
    board
        .lists
        .iter()
        .find(|list| standard(&list.title) == Some(3))
        .map(|list| list.id.as_str())
}

pub fn list_title<'a>(text: &'a I18n, list: &'a KanbanList) -> &'a str {
    standard(&list.title).map_or(&list.title, |index| text.t(STANDARD[index]))
}

impl App {
    pub(super) fn change_board(&mut self, item: &Item, change: impl FnOnce(&mut KanbanBoard)) {
        let board = self.data.boards.entry(item.key.clone()).or_default();
        let before = board.clone();
        change(board);
        if *board == before {
            return;
        }
        let (path, board) = (item.path.clone(), board.clone());
        self.writer
            .write(move |store| store.edit_board(&path, |saved| *saved = board).map(drop));
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(item) = app.project.clone() else {
        return app.go(Screen::Projects);
    };
    let text = app.text.clone();
    let board = app.data.boards.get(&item.key).cloned().unwrap_or_default();
    page(app.page_margin(), ui, |ui| {
        let title = text.t("kanban.title");
        let back = project_header(ui, &text, &item, title, |ui| {
            let name = text.t("kanban.addList");
            let size = vec2(0.0, 40.0);
            if button(ui, Kind::Secondary, Some(icon::PLUS), name, size).clicked() {
                app.dialog = Some(Dialog::new(&item, Body::List(String::new())));
            }
        });
        if back {
            app.go(Screen::Projects);
        }
        if board.lists.is_empty() {
            let description = text.t("kanban.emptyDesc");
            empty(ui, icon::KANBAN, text.t("kanban.empty"), description);
            ui.vertical_centered(|ui| {
                let name = text.t("kanban.create");
                if button(ui, Kind::Primary, None, name, vec2(0.0, 40.0)).clicked() {
                    let english = I18n::new("en");
                    app.change_board(&item, |board| {
                        for key in STANDARD {
                            board.add_list(english.t(key));
                        }
                    });
                }
            });
        } else {
            columns(app, ui, &item, &board, &text);
        }
    });
}

fn columns(app: &mut App, ui: &mut Ui, item: &Item, board: &KanbanBoard, text: &I18n) {
    let gap = theme::CARD_GAP;
    let count = board.lists.len() as f32;
    let share = (ui.available_width() - SCROLL - gap * (count - 1.0)) / count;
    let width = if share < 240.0 {
        260.0
    } else {
        share.min(320.0)
    };
    let height = ui.available_height() - 20.0;
    let pointer = ui.input(|input| input.pointer.interact_pos());
    let released = ui.input(|input| input.pointer.any_released());
    let dragged = DragAndDrop::payload::<Dragged>(ui.ctx());
    let dragged = dragged.as_deref().zip(pointer);
    ScrollArea::horizontal()
        .id_salt("board")
        .auto_shrink(false)
        .show(ui, |ui| {
            let total = count * width + gap * (count - 1.0) + 2.0;
            let (space, _) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
            let left = |index: usize| space.left() + 1.0 + index as f32 * (width + gap);
            if let Some((_, pointer)) = dragged {
                let seen = ui.clip_rect();
                let delta = edge(pointer.x, seen.left(), seen.right());
                if delta != 0.0 && total > seen.width() {
                    ui.scroll_with_delta(vec2(delta, 0.0));
                    ui.ctx().request_repaint();
                }
            }
            for (index, list) in board.lists.iter().enumerate() {
                let size = vec2(width, height - 2.0);
                let rect = Rect::from_min_size(pos2(left(index), space.top() + 1.0), size);
                let place = Place {
                    item,
                    board,
                    list,
                    index,
                    text,
                };
                let card = match dragged {
                    Some((Dragged::Card(id, _), pointer)) => Some((id.as_str(), pointer)),
                    _ => None,
                };
                let drop = column(app, ui, rect, &place, card);
                if released && let (Some(target), Some((card, _))) = (drop, card) {
                    app.change_board(item, |board| {
                        board.move_card(card, &list.id, target);
                    });
                }
            }
            if let Some((Dragged::List(id), pointer)) = dragged {
                let target = (0..board.lists.len())
                    .filter(|index| board.lists[*index].id != *id)
                    .filter(|index| left(*index) + width / 2.0 < pointer.x)
                    .count();
                let from = board.lists.iter().position(|list| list.id == *id);
                let shown = target + usize::from(from.is_some_and(|from| from < target));
                let x = (left(shown) - gap / 2.0).max(space.left() + 1.0);
                let line = ui.visuals().selection.stroke;
                let bottom = space.bottom().min(space.top() + 240.0);
                ui.painter().vline(x, space.top()..=bottom, line);
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                if released {
                    app.change_board(item, |board| board.move_list(id, target));
                }
            }
        });
    let Some((Dragged::Card(id, size), pointer)) = dragged else {
        return;
    };
    let mut cards = board.lists.iter().flat_map(|list| &list.cards);
    if let Some(card) = cards.find(|card| card.id == *id) {
        let layer = LayerId::new(Order::Tooltip, Id::unique("dragged-card"));
        let rect = Rect::from_min_size(pointer - vec2(size.x / 2.0, 20.0), *size);
        let mut top = ui.new_child(UiBuilder::new().layer_id(layer).max_rect(rect));
        top.set_clip_rect(ui.ctx().content_rect());
        Face::new(ui, card, size.x).paint(&top, rect, theme::RAISED_HOVER);
        let line = ui.visuals().selection.stroke;
        top.painter()
            .rect_stroke(rect, theme::RADIUS_BUTTON, line, StrokeKind::Inside);
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
}

fn edge(at: f32, low: f32, high: f32) -> f32 {
    const NEAR: f32 = 36.0;
    if at < low + NEAR {
        8.0
    } else if at > high - NEAR {
        -8.0
    } else {
        0.0
    }
}

struct Face {
    title: Arc<Galley>,
    detail: Option<Arc<Galley>>,
    height: f32,
}

impl Face {
    fn new(ui: &Ui, card: &KanbanCard, width: f32) -> Self {
        let wrapped = |text: &str, weight, size, color| {
            let mut job = LayoutJob::simple(text.to_string(), font(size, weight), color, 0.0);
            job.wrap = TextWrapping {
                max_width: width - 28.0,
                max_rows: 3,
                ..TextWrapping::default()
            };
            ui.painter().layout_job(job)
        };
        let title = wrapped(&card.title, Weight::Semibold, theme::BODY, theme::TEXT);
        let detail = card
            .description
            .as_ref()
            .map(|text| wrapped(text, Weight::Regular, theme::SMALL, theme::TEXT_MID));
        let extra = detail.as_ref().map_or(0.0, |text| text.size().y + 8.0);
        Self {
            height: (title.size().y + extra + 32.0).ceil(),
            title,
            detail,
        }
    }

    fn paint(&self, ui: &Ui, rect: Rect, fill: Color32) {
        let painter = ui.painter();
        painter.rect_filled(rect, theme::RADIUS_BUTTON, fill);
        let at = rect.min + vec2(14.0, 16.0);
        painter.galley(at, self.title.clone(), theme::TEXT);
        if let Some(detail) = &self.detail {
            let at = at + vec2(0.0, self.title.size().y + 8.0);
            painter.galley(at, detail.clone(), theme::TEXT_MID);
        }
    }
}

fn column(
    app: &mut App,
    ui: &mut Ui,
    space: Rect,
    place: &Place,
    dragged: Option<(&str, Pos2)>,
) -> Option<usize> {
    let (list, text) = (place.list, place.text);
    let title = list_title(text, list);
    let faces: Vec<_> = list
        .cards
        .iter()
        .map(|card| Face::new(ui, card, space.width() - 24.0))
        .collect();
    let content: f32 = faces.iter().map(|face| face.height + CARD_SPACE).sum();
    let height = (HEADER + content + FOOTER).min(space.height());
    let rect = Rect::from_min_size(space.min, vec2(space.width(), height));
    let line = Stroke::new(1.0, theme::LINE);
    let radius = theme::RADIUS_CARD;
    ui.painter()
        .rect(rect, radius, theme::CARD, line, StrokeKind::Inside);

    let head = Rect::from_min_size(rect.min, vec2(rect.width() - 44.0, HEADER));
    let handle = ui.interact(head, Id::unique(("list", &list.id)), Sense::drag());
    handle.widget_info(|| WidgetInfo::labeled(Role::Heading, true, title));
    if handle.drag_started() {
        DragAndDrop::set_payload(ui.ctx(), Dragged::List(list.id.clone()));
    }
    handle.on_hover_cursor(CursorIcon::Grab);
    let y = rect.top() + 27.0;
    let color = match standard(&list.title) {
        Some(index) => COLORS[index],
        None => theme::tag_color(&list.title),
    };
    ui.painter()
        .circle_filled(pos2(rect.left() + 20.0, y), 5.0, color);
    let count = text_at(
        ui,
        pos2(rect.right() - 44.0, y),
        Align2::RIGHT_CENTER,
        &list.cards.len().to_string(),
        font(theme::SMALL, Weight::Regular),
        theme::TEXT_MUTED,
        60.0,
    );
    let left = rect.left() + 34.0;
    text_at(
        ui,
        pos2(left, y),
        Align2::LEFT_CENTER,
        title,
        font(15.0, Weight::Semibold),
        theme::TEXT,
        count.left() - left - 8.0,
    );
    let menu = Rect::from_center_size(pos2(rect.right() - 24.0, y), Vec2::splat(30.0));
    let name = text.tf("kanban.listMenu", &[("name", &title)]);
    let id = Id::unique(("list-menu", &list.id));
    let more = icon_button_at(ui, menu, id, icon::DOTS_THREE, &name, theme::TEXT_MUTED);
    Popup::menu(&more).show(|ui| list_menu(app, ui, place));

    let body = Rect::from_min_max(
        pos2(rect.left(), rect.top() + HEADER),
        pos2(rect.right(), rect.bottom() - FOOTER),
    );
    let mut inner = ui.new_child(UiBuilder::new().id_salt(&list.id).max_rect(body));
    let reach = space.expand2(vec2(theme::CARD_GAP / 2.0, 0.0));
    let target = dragged.filter(|(_, pointer)| reach.contains(*pointer));
    let mut position = 0;
    scroll("cards").show(&mut inner, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut mark = ui.cursor().top() - CARD_SPACE / 2.0;
        for (card, face) in list.cards.iter().zip(&faces) {
            let size = vec2(ui.available_width(), face.height + CARD_SPACE);
            let (_, row) = ui.allocate_space(size);
            let size = vec2(rect.width() - 24.0, face.height);
            let spot = Rect::from_min_size(row.min + vec2(12.0, 0.0), size);
            let held = dragged.is_some_and(|(id, _)| id == card.id);
            card_face(app, ui, spot, place, card, face, held);
            if !held && target.is_some_and(|(_, pointer)| pointer.y > spot.center().y) {
                position += 1;
                mark = spot.bottom() + CARD_SPACE / 2.0;
            }
        }
        if let Some((_, pointer)) = target {
            let seen = ui.clip_rect();
            let delta = edge(pointer.y, seen.top(), seen.bottom());
            if delta != 0.0 && content > seen.height() {
                ui.scroll_with_delta(vec2(0.0, delta));
                ui.ctx().request_repaint();
            }
            let line = ui.visuals().selection.stroke;
            let x = rect.left() + 14.0..=rect.right() - 14.0;
            ui.painter().hline(x, mark.max(seen.top() + 1.0), line);
        }
    });

    let add = Rect::from_min_max(
        pos2(rect.left() + 12.0, rect.bottom() - FOOTER + 4.0),
        pos2(rect.right() - 12.0, rect.bottom() - 8.0),
    );
    let response = ui.interact(add, Id::unique(("add-card", &list.id)), Sense::click());
    let name = text.tf("kanban.addTo", &[("name", &title)]);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    let color = if response.hovered() {
        ui.painter().rect_filled(add, 8, theme::RAISED);
        theme::TEXT
    } else {
        theme::TEXT_MUTED
    };
    let y = add.center().y;
    icon_at(ui, pos2(add.left() + 12.0, y), icon::PLUS, 16.0, color);
    text_at(
        ui,
        pos2(add.left() + 28.0, y),
        Align2::LEFT_CENTER,
        text.t("kanban.addCard"),
        font(theme::BODY, Weight::Regular),
        color,
        add.width() - 32.0,
    );
    focus_ring(ui, &response, 8);
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.dialog = Some(Dialog::new(place.item, Body::card(None, &list.id)));
    }
    target.map(|_| position)
}

fn card_face(
    app: &mut App,
    ui: &mut Ui,
    rect: Rect,
    place: &Place,
    card: &KanbanCard,
    face: &Face,
    held: bool,
) {
    let text = place.text;
    let id = Id::unique(("card", &card.id));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let name = format!("{}, {}", card.title, list_title(text, place.list));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    if response.drag_started() {
        let payload = Dragged::Card(card.id.clone(), rect.size());
        DragAndDrop::set_payload(ui.ctx(), payload);
    }
    if response.clicked() {
        app.dialog = Some(Dialog::new(
            place.item,
            Body::card(Some(card), &place.list.id),
        ));
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if response.has_focus() {
        move_by_keys(app, ui, place, card);
    }
    Popup::context_menu(&response).show(|ui| card_menu(app, ui, place, card));
    let over = ui.rect_contains_pointer(rect);
    let fill = if over && !held {
        theme::RAISED_HOVER
    } else {
        theme::RAISED
    };
    face.paint(ui, rect, fill);
    if held {
        let cover = theme::CARD.gamma_multiply(0.65);
        ui.painter().rect_filled(rect, theme::RADIUS_BUTTON, cover);
        return;
    }
    focus_ring(ui, &response, theme::RADIUS_BUTTON);
    let menu = id.with("menu");
    let open = Popup::is_id_open(ui.ctx(), menu.with("popup"));
    let focused = ui.memory(|memory| memory.has_focus(id) || memory.has_focus(menu));
    if over || open || focused {
        let center = pos2(rect.right() - 20.0, rect.top() + 24.0);
        let spot = Rect::from_center_size(center, Vec2::splat(28.0));
        ui.painter().rect_filled(spot, 8, fill);
        let name = text.tf("kanban.cardMenu", &[("name", &card.title)]);
        let more = icon_button_at(ui, spot, menu, icon::DOTS_THREE, &name, theme::TEXT_MID);
        Popup::menu(&more).show(|ui| card_menu(app, ui, place, card));
    }
}

fn move_by_keys(app: &mut App, ui: &Ui, place: &Place, card: &KanbanCard) {
    let pressed = |key| ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, key));
    let (lists, index) = (&place.board.lists, place.index);
    let at = position(place.list, card);
    let (list, at) = if pressed(Key::ArrowLeft) && index > 0 {
        (index - 1, at)
    } else if pressed(Key::ArrowRight) && index + 1 < lists.len() {
        (index + 1, at)
    } else if pressed(Key::ArrowUp) && at > 0 {
        (index, at - 1)
    } else if pressed(Key::ArrowDown) {
        (index, at + 1)
    } else {
        return;
    };
    app.change_board(place.item, |board| {
        board.move_card(&card.id, &lists[list].id, at);
    });
}

fn position(list: &KanbanList, card: &KanbanCard) -> usize {
    let mut cards = list.cards.iter();
    cards
        .position(|other| other.id == card.id)
        .unwrap_or_default()
}

fn card_menu(app: &mut App, ui: &mut Ui, place: &Place, card: &KanbanCard) {
    let (list, text, item) = (place.list, place.text, place.item);
    ui.set_width(250.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let color = theme::TEXT_MID;
    if menu_item(ui, icon::PENCIL_SIMPLE, text.t("kanban.editCard"), color) {
        app.dialog = Some(Dialog::new(item, Body::card(Some(card), &list.id)));
    }
    let at = position(list, card);
    let mut target = None;
    if at > 0 && menu_item(ui, icon::ARROW_UP, text.t("kanban.moveUp"), color) {
        target = Some((&list.id, at - 1));
    }
    let last = at + 1 >= list.cards.len();
    if !last && menu_item(ui, icon::ARROW_DOWN, text.t("kanban.moveDown"), color) {
        target = Some((&list.id, at + 1));
    }
    let others = place.board.lists.iter();
    for other in others.filter(|other| other.id != list.id) {
        let title = list_title(text, other);
        let name = text.tf("kanban.moveTo", &[("name", &title)]);
        if menu_item(ui, icon::ARROW_RIGHT, &name, color) {
            target = Some((&other.id, usize::MAX));
        }
    }
    if let Some((list, index)) = target {
        app.change_board(item, |board| {
            board.move_card(&card.id, list, index);
        });
    }
    let name = text.t("kanban.deleteCardTitle");
    if menu_item(ui, icon::TRASH, name, theme::DANGER_TEXT) {
        let message = text.tf("kanban.deleteCardConfirm", &[("name", &card.title)]);
        let (item, id) = (item.clone(), card.id.clone());
        let remove = move |app: &mut App| {
            app.change_board(&item, |board| drop(board.remove_card(&id)));
        };
        app.ask(Ask::delete("kanban.deleteCardTitle", message, remove));
    }
}

fn list_menu(app: &mut App, ui: &mut Ui, place: &Place) {
    let (list, text, index) = (place.list, place.text, place.index);
    ui.set_width(220.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut target = None;
    let color = theme::TEXT_MID;
    if index > 0 && menu_item(ui, icon::ARROW_LEFT, text.t("kanban.moveLeft"), color) {
        target = Some(index - 1);
    }
    let last = index + 1 >= place.board.lists.len();
    if !last && menu_item(ui, icon::ARROW_RIGHT, text.t("kanban.moveRight"), color) {
        target = Some(index + 1);
    }
    if let Some(target) = target {
        app.change_board(place.item, |board| board.move_list(&list.id, target));
    }
    let name = text.t("kanban.deleteListTitle");
    if menu_item(ui, icon::TRASH, name, theme::DANGER_TEXT) {
        let (item, id) = (place.item.clone(), list.id.clone());
        let remove = move |app: &mut App| app.change_board(&item, |board| board.remove_list(&id));
        if list.cards.is_empty() {
            return remove(app);
        }
        let title = list_title(text, list);
        let message = text.tf("kanban.deleteListConfirm", &[("name", &title)]);
        app.ask(Ask::delete("kanban.deleteListTitle", message, remove));
    }
}
