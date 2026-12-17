use super::theme::{self, Weight, font};
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Galley, Id, Key, Label,
    Margin, Pos2, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, TextEdit,
    TextureHandle, Ui, UiBuilder, Vec2, WidgetInfo,
    epaint::RectShape,
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use egui_phosphor::{fill, regular as icon};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Light,
    Secondary,
    Danger,
}

pub fn galley(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

pub fn text_at(
    ui: &Ui,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Rect {
    let galley = galley(ui, text, font, color, width);
    let rect = anchor.anchor_size(pos, galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}

pub fn icon_at(ui: &Ui, center: Pos2, icon: &str, size: f32, color: Color32) {
    glyph_at(ui, center, icon, font(size, Weight::Icon), color);
}

pub fn filled_icon_at(ui: &Ui, center: Pos2, icon: &str, size: f32, color: Color32) {
    glyph_at(ui, center, icon, font(size, Weight::Filled), color);
}

fn glyph_at(ui: &Ui, center: Pos2, icon: &str, font: FontId, color: Color32) {
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(icon.to_owned(), font, color);
    painter.galley(
        center - galley.mesh_bounds.center().to_vec2(),
        galley,
        color,
    );
}

pub fn label(ui: &mut Ui, text: &str, size: f32, weight: Weight, color: Color32) -> Response {
    ui.add(Label::new(RichText::new(text).font(font(size, weight)).color(color)).wrap())
}

pub fn focus_ring(ui: &Ui, response: &Response, radius: u8) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect,
            CornerRadius::same(radius),
            ui.visuals().selection.stroke,
            StrokeKind::Outside,
        );
    }
}

pub fn button(ui: &mut Ui, kind: Kind, icon: Option<&str>, text: &str, size: Vec2) -> Response {
    let enabled = ui.is_enabled();
    let accent = ui.visuals().selection.bg_fill;
    let (base, color) = match kind {
        Kind::Primary => (accent, Color32::WHITE),
        Kind::Light => (theme::TEXT, theme::BG),
        Kind::Secondary => (theme::RAISED, theme::TEXT),
        Kind::Danger => (theme::DANGER, Color32::WHITE),
    };
    let icon_width = match icon {
        Some(_) if text.is_empty() => 16.0,
        Some(_) => 24.0,
        None => 0.0,
    };
    let space = if size.x > 0.0 {
        size.x - 20.0 - icon_width
    } else {
        f32::INFINITY
    };
    let galley = galley(ui, text, font(theme::BODY, Weight::Semibold), color, space);
    let content = galley.size().x + icon_width;
    let width = if size.x > 0.0 { size.x } else { content + 32.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, size.y), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    let fill = if !enabled {
        base.gamma_multiply(0.6)
    } else if response.is_pointer_button_down_on() {
        base.lerp_to_gamma(Color32::BLACK, 0.15)
    } else if response.hovered() {
        match kind {
            Kind::Secondary => theme::RAISED_HOVER,
            Kind::Light => base.lerp_to_gamma(Color32::BLACK, 0.1),
            _ => base.lerp_to_gamma(Color32::BLACK, 0.12),
        }
    } else {
        base
    };
    ui.painter().rect_filled(rect, theme::RADIUS_BUTTON, fill);
    let left = rect.center().x - content / 2.0;
    if let Some(icon) = icon {
        let center = pos2(left + 8.0, rect.center().y);
        if icon == fill::PLAY {
            filled_icon_at(ui, center, icon, 16.0, color);
        } else {
            icon_at(ui, center, icon, 17.0, color);
        }
    }
    let top = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(pos2(left + icon_width, top), galley, color);
    focus_ring(ui, &response, theme::RADIUS_BUTTON);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn icon_button(ui: &mut Ui, icon: &str, name: &str, size: Vec2, fill: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_icon_button(ui, rect, response, icon, name, fill, theme::TEXT_MID)
}

pub fn icon_button_at(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    icon: &str,
    name: &str,
    color: Color32,
) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    paint_icon_button(ui, rect, response, icon, name, Color32::TRANSPARENT, color)
}

fn paint_icon_button(
    ui: &Ui,
    rect: Rect,
    response: Response,
    icon: &str,
    name: &str,
    fill: Color32,
    color: Color32,
) -> Response {
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    let (fill, color) = if response.hovered() {
        (theme::RAISED_HOVER, theme::TEXT)
    } else {
        (fill, color)
    };
    ui.painter().rect_filled(rect, 8, fill);
    icon_at(ui, rect.center(), icon, 18.0, color);
    focus_ring(ui, &response, 8);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(name)
}

pub fn star(ui: &mut Ui, rect: Rect, id: Id, on: bool, name: &str, badge: bool) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, name));
    if badge {
        ui.painter()
            .circle_filled(rect.center(), 14.0, Color32::from_black_alpha(190));
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 8, theme::RAISED);
    }
    if on {
        filled_icon_at(ui, rect.center(), fill::STAR, 18.0, theme::FAVORITE);
    } else {
        icon_at(ui, rect.center(), icon::STAR, 18.0, theme::TEXT_MID);
    }
    focus_ring(ui, &response, 14);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(name)
}

pub fn action_row(ui: &mut Ui, icon: &str, text: &str, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect.expand2(vec2(8.0, 0.0)), 8, theme::RAISED);
    }
    let y = rect.center().y;
    icon_at(ui, pos2(rect.left() + 9.0, y), icon, 18.0, color);
    text_at(
        ui,
        pos2(rect.left() + 30.0, y),
        Align2::LEFT_CENTER,
        text,
        font(theme::BODY, Weight::Regular),
        color,
        rect.width() - 30.0,
    );
    focus_ring(ui, &response, 8);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn menu_item(ui: &mut Ui, icon: &str, text: &str, color: Color32) -> bool {
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            Frame::new()
                .inner_margin(Margin::symmetric(8, 0))
                .show(ui, |ui| action_row(ui, icon, text, color))
                .inner
        })
        .inner;
    if response.clicked() {
        ui.close();
    }
    response.clicked()
}

pub fn choice(ui: &mut Ui, selected: bool, text: &str) -> bool {
    choice_row(ui, selected, text, None, false)
}

pub fn marked(ui: &mut Ui, selected: bool, text: &str, mark: Option<&str>) -> bool {
    choice_row(ui, selected, text, mark, true)
}

pub fn noted(ui: &mut Ui, selected: bool, text: &str, note: Option<&str>) -> bool {
    choice_row(ui, selected, text, note, false)
}

fn choice_row(ui: &mut Ui, selected: bool, text: &str, mark: Option<&str>, dot: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let enabled = ui.is_enabled();
    let name = mark.map_or(text.to_string(), |mark| format!("{text}, {mark}"));
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, selected, &name));
    let fill = if selected {
        theme::CARD_SELECTED
    } else if response.hovered() {
        theme::RAISED
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 8, fill);
    let (weight, color) = if selected {
        (Weight::Semibold, theme::TEXT)
    } else {
        (Weight::Regular, theme::TEXT_MID)
    };
    let mut width = rect.width() - 44.0;
    let center = pos2(rect.right() - 18.0, rect.center().y);
    if let Some(note) = mark.filter(|_| !dot) {
        let at = pos2(rect.right() - 12.0, center.y);
        let small = font(theme::SMALL, Weight::Regular);
        let anchor = Align2::RIGHT_CENTER;
        width =
            text_at(ui, at, anchor, note, small, theme::SUCCESS, 140.0).left() - rect.left() - 24.0;
    }
    text_at(
        ui,
        pos2(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font(theme::BODY, weight),
        color,
        width,
    );
    if mark.is_some() {
        if dot {
            ui.painter().circle_filled(center, 4.0, theme::FAVORITE);
        }
    } else if selected {
        icon_at(ui, center, icon::CHECK, 16.0, ui.visuals().hyperlink_color);
    }
    focus_ring(ui, &response, 8);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub fn check_row(ui: &mut Ui, checked: bool, text: &str) -> bool {
    let width = ui.available_width() - 30.0;
    let color = if checked {
        theme::TEXT_MUTED
    } else {
        theme::TEXT_MID
    };
    let galley = galley(ui, text, font(theme::BODY, Weight::Regular), color, width);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, text));
    let square =
        Rect::from_center_size(pos2(rect.left() + 9.0, rect.center().y), Vec2::splat(18.0));
    if checked {
        ui.painter()
            .rect_filled(square, 5, ui.visuals().selection.bg_fill);
        icon_at(ui, square.center(), icon::CHECK, 13.0, Color32::WHITE);
    } else {
        let line = Stroke::new(1.5, theme::CONTROL_LINE);
        ui.painter()
            .rect_stroke(square, 5, line, StrokeKind::Inside);
    }
    let top = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(pos2(rect.left() + 30.0, top), galley, color);
    focus_ring(ui, &response, 6);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let (enabled, state) = (ui.is_enabled(), *on);
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, state, name));
    let place = ui.ctx().animate_bool_responsive(response.id, *on);
    let fill = theme::CONTROL_LINE.lerp_to_gamma(ui.visuals().selection.bg_fill, place);
    ui.painter().rect_filled(rect, 11, fill);
    let x = rect.left() + 11.0 + place * 18.0;
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 8.0, Color32::WHITE);
    focus_ring(ui, &response, 11);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn chip(ui: &mut Ui, color: Color32, text: &str, icon: Option<&str>) -> Response {
    let galley = galley(
        ui,
        text,
        font(theme::SMALL, Weight::Regular),
        theme::TEXT,
        180.0,
    );
    let tail = if icon.is_some() { 22.0 } else { 0.0 };
    let sense = if icon.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let size = vec2(galley.size().x + 36.0 + tail, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if icon.is_some() {
        let enabled = ui.is_enabled();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    }
    let fill = if icon.is_some() && response.hovered() {
        theme::RAISED_HOVER
    } else {
        theme::RAISED
    };
    ui.painter().rect_filled(rect, 14, fill);
    let y = rect.center().y;
    ui.painter()
        .circle_filled(pos2(rect.left() + 14.0, y), 4.0, color);
    let top = y - galley.size().y / 2.0;
    ui.painter()
        .galley(pos2(rect.left() + 24.0, top), galley, theme::TEXT);
    if let Some(icon) = icon {
        icon_at(
            ui,
            pos2(rect.right() - 16.0, y),
            icon,
            13.0,
            theme::TEXT_MID,
        );
    }
    focus_ring(ui, &response, 14);
    response
}

pub fn input(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    field(ui, TextEdit::singleline(value), hint, width)
}

pub fn named_input(ui: &mut Ui, id: Id, value: &mut String, name: &str, width: f32) -> Response {
    field(ui, TextEdit::singleline(value).id(id), "", width).accessible_name(name)
}

pub fn secret_input(ui: &mut Ui, id: Id, value: &mut String, name: &str, width: f32) -> Response {
    let edit = TextEdit::singleline(value).id(id).password(true);
    field(ui, edit, "", width).accessible_name(name)
}

pub fn input_area(ui: &mut Ui, value: &mut String, hint: &str, rows: usize) -> Response {
    let width = ui.available_width();
    let edit = TextEdit::multiline(value).desired_rows(rows);
    field(ui, edit, hint, width)
}

fn field(ui: &mut Ui, edit: TextEdit<'_>, hint: &str, width: f32) -> Response {
    let frame = Frame::new()
        .fill(theme::BG)
        .stroke(Stroke::new(1.0, theme::CONTROL_LINE))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 9));
    let response = ui.add(
        edit.frame(frame)
            .hint_text(RichText::new(hint).color(theme::TEXT_MUTED))
            .desired_width(width)
            .text_color(theme::TEXT),
    );
    focus_ring(ui, &response, 8);
    response.accessible_name(hint)
}

pub struct Search<'a> {
    pub id: &'a str,
    pub hint: &'a str,
    pub keys: &'a str,
    pub clear: &'a str,
}

impl Search<'_> {
    pub fn show(self, ui: &mut Ui, value: &mut String, width: f32, focus: &mut bool) -> bool {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
        let id = Id::unique(self.id);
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
        let empty = value.is_empty();
        let tail = if empty && !focused && width >= 200.0 {
            let place = pos2(rect.right() - 12.0, y);
            let hint_font = font(12.0, Weight::Regular);
            let anchor = Align2::RIGHT_CENTER;
            let color = theme::TEXT_MUTED;
            text_at(ui, place, anchor, self.keys, hint_font, color, 80.0).width() + 18.0
        } else if empty {
            12.0
        } else {
            38.0
        };
        let inner = Rect::from_min_max(
            pos2(rect.left() + 40.0, rect.top() + 4.0),
            pos2(rect.right() - tail, rect.bottom() - 4.0),
        );
        let edit = TextEdit::singleline(value)
            .id(id)
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .align(Align2::LEFT_CENTER)
            .hint_text(RichText::new(self.hint).color(theme::TEXT_MUTED))
            .text_color(theme::TEXT);
        let response = ui
            .new_child(UiBuilder::new().max_rect(inner))
            .put(inner, edit.desired_width(inner.width()))
            .accessible_name(self.hint);
        if std::mem::take(focus) {
            response.request_focus();
        }
        let pressed = |key| response.lost_focus() && ui.input(|input| input.key_pressed(key));
        let entered = pressed(Key::Enter);
        if entered {
            response.request_focus();
        }
        if pressed(Key::Escape) {
            value.clear();
        }
        if !empty {
            let place = Rect::from_center_size(pos2(rect.right() - 20.0, y), Vec2::splat(28.0));
            let id = id.with("clear");
            let clear = icon_button_at(ui, place, id, icon::X, self.clear, theme::TEXT_MUTED);
            if clear.clicked() {
                value.clear();
                response.request_focus();
            }
        }
        entered
    }
}

pub fn combo(ui: &mut Ui, name: &str, value: &str, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ComboBox, enabled, name);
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

pub fn segments(ui: &mut Ui, names: &[&str], selected: usize) -> Option<usize> {
    let shown: Vec<_> = names
        .iter()
        .map(|name| {
            let font = font(theme::BODY, Weight::Medium);
            galley(ui, name, font, Color32::PLACEHOLDER, 220.0)
        })
        .collect();
    let width: f32 = shown.iter().map(|name| name.size().x + 28.0).sum();
    let (rect, _) = ui.allocate_exact_size(vec2(width + 8.0, 40.0), Sense::hover());
    let line = Stroke::new(1.0, theme::LINE);
    let radius = theme::RADIUS_BUTTON;
    ui.painter()
        .rect(rect, radius, theme::CARD, line, StrokeKind::Inside);
    let mut left = rect.left() + 4.0;
    let mut chosen = None;
    for (index, (name, galley)) in names.iter().zip(shown).enumerate() {
        let size = vec2(galley.size().x + 28.0, 32.0);
        let place = Rect::from_min_size(pos2(left, rect.top() + 4.0), size);
        left = place.right();
        let on = index == selected;
        let id = ui.scope_id().with(("segment", name));
        let response = ui.interact(place, id, Sense::click());
        response.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, *name));
        let color = if on {
            ui.painter().rect_filled(place, 8, theme::RAISED);
            theme::TEXT
        } else if response.hovered() {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        };
        let at = place.center() - galley.size() / 2.0;
        ui.painter().galley(at, galley, color);
        focus_ring(ui, &response, 8);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
            chosen = Some(index);
        }
    }
    chosen
}

pub fn picture(ui: &Ui, rect: Rect, texture: Option<&TextureHandle>, radius: CornerRadius) {
    let Some(texture) = texture else {
        ui.painter().rect_filled(rect, radius, theme::RAISED);
        let size = (rect.height() * 0.24).clamp(16.0, 40.0);
        icon_at(ui, rect.center(), icon::IMAGE, size, theme::CONTROL_LINE);
        return;
    };
    let size = texture.resolution_vec2();
    let scale = (rect.width() / size.x).max(rect.height() / size.y);
    let shown = rect.size() / (size * scale);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), shown);
    ui.painter()
        .add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(texture.id(), uv));
}

pub fn separator(ui: &mut Ui, space: f32) {
    ui.add_space(space);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, theme::LINE);
    ui.add_space(space);
}

pub fn fact(ui: &mut Ui, icon: Option<&str>, name: &str, value: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let y = rect.center().y;
    let mut left = rect.left();
    if let Some(icon) = icon {
        icon_at(ui, pos2(left + 8.0, y), icon, 16.0, theme::TEXT_MUTED);
        left += 26.0;
    }
    let name_font = font(theme::BODY, Weight::Regular);
    let drawn = text_at(
        ui,
        pos2(left, y),
        Align2::LEFT_CENTER,
        name,
        name_font,
        theme::TEXT_MUTED,
        rect.width() * 0.5,
    );
    let response = ui.interact(rect, ui.next_auto_id().with(name), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{name}: {value}")));
    let space = rect.right() - drawn.right() - 12.0;
    let value_font = font(theme::BODY, Weight::Medium);
    let full = ui
        .painter()
        .layout_no_wrap(value.to_string(), value_font.clone(), theme::TEXT)
        .size()
        .x;
    text_at(
        ui,
        pos2(rect.right(), y),
        Align2::RIGHT_CENTER,
        value,
        value_font,
        theme::TEXT,
        space,
    );
    if full > space {
        response.on_hover_text(value);
    }
}

pub fn card_frame() -> Frame {
    Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::LINE))
        .corner_radius(theme::RADIUS_CARD)
        .inner_margin(Margin::symmetric(24, 20))
}

pub fn empty(ui: &mut Ui, icon: &str, title: &str, description: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).max(24.0));
        ui.label(
            RichText::new(icon)
                .font(font(44.0, Weight::Icon))
                .color(theme::CONTROL_LINE),
        );
        ui.add_space(8.0);
        label(ui, title, 18.0, Weight::Semibold, theme::TEXT);
        ui.set_max_width(ui.available_width().min(460.0));
        ui.add(
            Label::new(RichText::new(description).color(theme::TEXT_MUTED))
                .wrap()
                .halign(Align::Center),
        );
        ui.add_space(12.0);
    });
}
