use super::{
    App, SCROLL, Screen,
    detail::Action,
    dialogs::{Body, Dialog},
    done, format, page, project_header,
    projects::plural,
    scroll,
    state::Item,
    theme::{self, Weight, font},
    widgets::{
        Kind, Search, action_row, button, choice, empty, fact, focus_ring, galley, icon_at, label,
        separator, text_at,
    },
};
use crate::{
    Code, Error,
    git::{self, Change, ChangeKind, Commit, Status},
    i18n::I18n,
};
use eframe::egui::{
    Align2, Color32, CursorIcon, EventFilter, Frame, Id, Key, Label, Margin, Modifiers, OpenUrl,
    Painter, Popup, Rect, Response, RichText, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    UiBuilder, WidgetInfo, epaint::CubicBezierShape, pos2, style::ScrollAnimation, vec2,
};
use egui_phosphor::regular as icon;

const PAGE: usize = 200;
const ROW: f32 = 58.0;
const LANE: f32 = 20.0;
const SHOWN_LANES: usize = 8;
const LANES: [Color32; 5] = [
    Color32::from_rgb(96, 165, 250),
    Color32::from_rgb(192, 132, 252),
    theme::SUCCESS,
    Color32::from_rgb(251, 146, 60),
    Color32::from_rgb(34, 211, 238),
];

#[derive(Default)]
pub struct View {
    branch: Option<String>,
    pub search: String,
    pub focus: bool,
    commits: Vec<Commit>,
    rows: Vec<Row>,
    lanes: Vec<Option<String>>,
    width: usize,
    ended: bool,
    error: Option<Error>,
    selected: usize,
}

#[derive(Clone)]
struct Row {
    lane: usize,
    passing: Vec<usize>,
    joining: Vec<usize>,
    leaving: Vec<usize>,
    date: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Selection {
    Working,
    Commit(usize),
    None,
}

impl View {
    pub fn add(&mut self, commits: Vec<Commit>) {
        self.ended = commits.len() < PAGE;
        for commit in commits {
            let row = place(&mut self.lanes, &commit);
            self.width = self.width.max(self.lanes.len()).max(row.lane + 1);
            self.rows.push(row);
            self.commits.push(commit);
        }
    }
}

fn place(lanes: &mut Vec<Option<String>>, commit: &Commit) -> Row {
    let free = |lanes: &mut Vec<Option<String>>| {
        lanes.iter().position(Option::is_none).unwrap_or_else(|| {
            lanes.push(None);
            lanes.len() - 1
        })
    };
    let find = |lanes: &[Option<String>], hash: &str| {
        lanes.iter().position(|lane| lane.as_deref() == Some(hash))
    };
    let mut joining = Vec::new();
    while let Some(lane) = find(lanes, &commit.hash) {
        lanes[lane] = None;
        joining.push(lane);
    }
    let lane = joining.first().copied().unwrap_or_else(|| free(lanes));
    let passing = (0..lanes.len())
        .filter(|lane| lanes[*lane].is_some())
        .collect();
    let mut leaving = Vec::new();
    for (index, parent) in commit.parents.iter().enumerate() {
        let target = match find(lanes, parent) {
            _ if index == 0 => lane,
            Some(known) => known,
            None => free(lanes),
        };
        lanes[target] = Some(parent.clone());
        leaving.push(target);
    }
    while lanes.last().is_some_and(Option::is_none) {
        lanes.pop();
    }
    let date = chrono::DateTime::parse_from_rfc3339(&commit.date);
    Row {
        lane,
        passing,
        joining,
        leaving,
        date: date.map_or(0.0, |date| date.timestamp_millis() as f64),
    }
}

fn matches_query(commit: &Commit, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    format::searchable(&commit.message).contains(query)
        || format::searchable(&commit.author).contains(query)
        || commit.hash.to_ascii_lowercase().contains(query)
        || names(&commit.refs).any(|name| format::searchable(name).contains(query))
}

fn filtered_indices(view: &View) -> Vec<usize> {
    let query = format::searchable(view.search.trim());
    (0..view.commits.len())
        .filter(|&index| matches_query(&view.commits[index], &query))
        .collect()
}

fn active_selection(view: &View, status: &Status, filtered: &[usize]) -> Selection {
    if status.changes > 0 && view.selected == 0 {
        return Selection::Working;
    }
    let extra = usize::from(status.changes > 0);
    let wanted = view.selected.saturating_sub(extra);
    if filtered.contains(&wanted) {
        Selection::Commit(wanted)
    } else if let Some(&first) = filtered.first() {
        Selection::Commit(first)
    } else if status.changes > 0 {
        Selection::Working
    } else {
        Selection::None
    }
}

impl App {
    pub(super) fn refresh_git(&mut self, key: &str) {
        self.git.remove(key);
        if self.project.as_ref().is_some_and(|item| item.key == key) {
            self.history = View {
                branch: self.history.branch.take(),
                search: std::mem::take(&mut self.history.search),
                ..View::default()
            };
        }
    }

    fn load_history(&mut self, item: &Item) {
        if !self.environment.scan || self.history.ended || self.running("history") {
            return;
        }
        let (key, path) = (item.key.clone(), item.project.path.clone());
        let (branch, skip) = (self.history.branch.clone(), self.history.commits.len());
        self.start("history", None, move |_| {
            let commits = git::history(&path, branch.as_deref(), skip, PAGE);
            done(move |app| {
                let shown = app.project.as_ref().is_some_and(|item| item.key == key);
                let view = &mut app.history;
                if app.screen != Screen::History
                    || !shown
                    || view.branch != branch
                    || view.commits.len() != skip
                {
                    return;
                }
                match commits {
                    Ok(commits) => view.add(commits),
                    Err(error) => {
                        view.ended = true;
                        view.error = Some(error);
                    }
                }
            })
        });
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(item) = app.project.clone() else {
        return app.go(Screen::Projects);
    };
    let text = app.text.clone();
    app.load_git(&item);
    let status = app.git.get(&item.key).cloned();
    match &status {
        Some(Ok(status)) if status.changes > 0 || status.commit.is_some() => {
            app.side(ui, |app, ui| panel(app, ui, &item, status, &text));
        }
        _ => app.sheet = false,
    }
    page(app.page_margin(), ui, |ui| {
        let title = text.t("git.title");
        let ready = matches!(&status, Some(Ok(status)) if status.changes > 0 && !status.unfinished);
        let ready = ready && !app.busy(&item);
        let back = project_header(ui, &text, &item, title, |ui| {
            let Some(Ok(status)) = &status else {
                return;
            };
            let name = text.t("contextMenu.gitAutoBackup");
            let kind = if ready {
                Kind::Primary
            } else {
                Kind::Secondary
            };
            let (symbol, size) = (Some(icon::ARCHIVE), vec2(0.0, 40.0));
            let response = ui
                .add_enabled_ui(ready, |ui| button(ui, kind, symbol, name, size))
                .inner;
            if response.clicked() {
                app.act(Action::Commit, &item);
            }
            if ui.available_width() > 170.0 {
                branch_pill(ui, status, &text);
            }
        });
        if back {
            app.go(Screen::Projects);
        }
        match status {
            None => loading(ui, &text),
            Some(Ok(status)) => content(app, ui, &item, &status, &text),
            Some(Err(error)) => problem(app, ui, &item, &error, &text),
        }
    });
}

fn branch_pill(ui: &mut Ui, status: &Status, text: &I18n) {
    let branch = status
        .branch
        .as_deref()
        .unwrap_or_else(|| text.t("git.detached"));
    let name_font = font(theme::BODY, Weight::Medium);
    let count_font = font(theme::SMALL, Weight::Medium);
    let branch_galley = galley(ui, branch, name_font, theme::TEXT, 140.0);
    let has_upstream = status.upstream.is_some();
    let ahead = (has_upstream && status.ahead > 0).then(|| {
        galley(
            ui,
            &status.ahead.to_string(),
            count_font.clone(),
            theme::SUCCESS,
            40.0,
        )
    });
    let behind = (has_upstream && status.behind > 0).then(|| {
        galley(
            ui,
            &status.behind.to_string(),
            count_font,
            theme::FAVORITE,
            40.0,
        )
    });
    let mut width = 12.0 + 20.0 + branch_galley.size().x + 12.0;
    if let Some(ref g) = ahead {
        width += 20.0 + g.size().x;
    }
    if let Some(ref g) = behind {
        width += 20.0 + g.size().x;
    }
    let (rect, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let a11y = format!("{}: {branch}", text.t("projects.branch"));
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &a11y));
    ui.painter().rect(
        rect,
        theme::RADIUS_BUTTON,
        theme::CARD,
        Stroke::new(1.0, theme::LINE),
        StrokeKind::Inside,
    );
    let y = rect.center().y;
    let mut x = rect.left() + 12.0;
    icon_at(
        ui,
        pos2(x + 7.0, y),
        icon::GIT_BRANCH,
        15.0,
        ui.visuals().hyperlink_color,
    );
    x += 20.0;
    ui.painter().galley(
        pos2(x, y - branch_galley.size().y / 2.0),
        branch_galley.clone(),
        theme::TEXT,
    );
    x += branch_galley.size().x;
    if let Some(g) = ahead {
        x += 8.0;
        icon_at(ui, pos2(x + 5.0, y), icon::ARROW_UP, 13.0, theme::SUCCESS);
        x += 12.0;
        ui.painter()
            .galley(pos2(x, y - g.size().y / 2.0), g.clone(), theme::SUCCESS);
        x += g.size().x;
    }
    if let Some(g) = behind {
        x += 8.0;
        icon_at(
            ui,
            pos2(x + 5.0, y),
            icon::ARROW_DOWN,
            13.0,
            theme::FAVORITE,
        );
        x += 12.0;
        ui.painter()
            .galley(pos2(x, y - g.size().y / 2.0), g, theme::FAVORITE);
    }
}

fn loading(ui: &mut Ui, text: &I18n) {
    let message = text.t("common.loading");
    let color = theme::TEXT_MUTED;
    label(ui, message, theme::BODY, Weight::Regular, color);
}

fn problem(app: &mut App, ui: &mut Ui, item: &Item, error: &Error, text: &I18n) {
    let title = text.t(&error.code.key()).to_string();
    let detail = error.path.display().to_string();
    let (symbol, description) = match error.code {
        Code::GitNotRepository => (icon::GIT_BRANCH, text.t("git.notRepositoryDesc")),
        Code::GitMissing => (icon::WARNING, text.t("git.missingDesc")),
        _ => (icon::WARNING, detail.as_str()),
    };
    empty(ui, symbol, &title, description);
    let size = vec2(0.0, 40.0);
    ui.vertical_centered(|ui| match error.code {
        Code::GitNotRepository => {
            if button(ui, Kind::Primary, None, text.t("git.init"), size).clicked() {
                app.dialog = Some(Dialog::new(item, Body::Init(false)));
            }
        }
        Code::GitMissing => {
            if button(ui, Kind::Primary, None, text.t("git.download"), size).clicked() {
                let url = OpenUrl::new_tab("https://git-scm.com/downloads");
                app.ctx.open_url(url);
            }
        }
        _ => {
            if button(ui, Kind::Secondary, None, text.t("git.retry"), size).clicked() {
                app.refresh_git(&item.key);
            }
        }
    });
}

fn content(app: &mut App, ui: &mut Ui, item: &Item, status: &Status, text: &I18n) {
    if status.commit.is_none() && status.changes == 0 {
        let description = text.t("git.noCommitsDesc");
        return empty(ui, icon::GIT_COMMIT, text.t("git.noCommits"), description);
    }
    if status.unfinished {
        warning(app, ui, status, text);
    }
    toolbar(app, ui, status, text);
    let filtered = filtered_indices(&app.history);
    let selection = active_selection(&app.history, status, &filtered);
    working_banner(app, ui, status, &filtered, selection, text);
    let size = vec2(
        ui.available_width() - SCROLL,
        (ui.available_height() - 24.0).max(120.0),
    );
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    commits(
        app,
        &mut card(ui, rect),
        item,
        status,
        &filtered,
        selection,
        text,
    );
}

fn toolbar(app: &mut App, ui: &mut Ui, status: &Status, text: &I18n) {
    let bar_width = (ui.available_width() - SCROLL).max(260.0);
    let combo_width = (bar_width * 0.34)
        .clamp(130.0, 220.0)
        .min((bar_width - 130.0).max(120.0));
    let search_width = (bar_width - combo_width - 10.0).max(120.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let shown = match &app.history.branch {
            Some(branch) => branch
                .strip_prefix("heads/")
                .or_else(|| branch.strip_prefix("remotes/"))
                .unwrap_or(branch),
            None => text.t("git.allBranches"),
        }
        .to_string();
        let menu = branch_combo(ui, text.t("git.branches"), &shown, combo_width);
        Popup::menu(&menu).show(|ui| {
            ui.set_width(combo_width.max(200.0) - 12.0);
            scroll("branches")
                .max_height(320.0)
                .auto_shrink([false, true])
                .show(ui, |ui| branches(app, ui, status, text));
        });
        let field = Search {
            id: "git-search",
            hint: text.t("git.search"),
            keys: text.t("projects.searchKeys"),
            clear: text.t("projects.clearSearch"),
        };
        field.show(
            ui,
            &mut app.history.search,
            search_width,
            &mut app.history.focus,
        );
    });
    ui.add_space(6.0);
}

fn branch_combo(ui: &mut Ui, name: &str, value: &str, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ComboBox, enabled, name);
        info.current_text_value = Some(value.to_string());
        info
    });
    let line = Stroke::new(
        1.0,
        if response.hovered() {
            theme::CONTROL_LINE
        } else {
            theme::LINE
        },
    );
    ui.painter().rect(
        rect,
        theme::RADIUS_BUTTON,
        theme::CARD,
        line,
        StrokeKind::Inside,
    );
    let y = rect.center().y;
    icon_at(
        ui,
        pos2(rect.left() + 16.0, y),
        icon::GIT_BRANCH,
        16.0,
        ui.visuals().hyperlink_color,
    );
    text_at(
        ui,
        pos2(rect.left() + 34.0, y),
        Align2::LEFT_CENTER,
        value,
        font(theme::BODY, Weight::Medium),
        theme::TEXT,
        (width - 64.0).max(20.0),
    );
    icon_at(
        ui,
        pos2(rect.right() - 18.0, y),
        icon::CARET_DOWN,
        15.0,
        theme::TEXT_MID,
    );
    focus_ring(ui, &response, theme::RADIUS_BUTTON);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn working_banner(
    app: &mut App,
    ui: &mut Ui,
    status: &Status,
    filtered: &[usize],
    selection: Selection,
    text: &I18n,
) {
    let width = ui.available_width() - SCROLL;
    if status.changes > 0 {
        let id = Id::unique("working-banner");
        let (_, rect) = ui.allocate_space(vec2(width, 44.0));
        let response = ui.interact(rect, id, Sense::click());
        let selected = selection == Selection::Working;
        let title = plural(app, "projects.changes", status.changes);
        let uncommitted = text.t("git.uncommitted");
        let a11y = format!("{title}, {uncommitted}");
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &a11y));
        let fill = if selected {
            theme::CARD_SELECTED
        } else if response.hovered() {
            theme::CARD_HOVER
        } else {
            theme::CARD
        };
        let stroke = if selected {
            ui.visuals().selection.stroke
        } else {
            Stroke::new(1.0, theme::FAVORITE.gamma_multiply(0.5))
        };
        ui.painter()
            .rect(rect, theme::RADIUS_BUTTON, fill, stroke, StrokeKind::Inside);
        let y = rect.center().y;
        icon_at(
            ui,
            pos2(rect.left() + 18.0, y),
            icon::GIT_DIFF,
            17.0,
            theme::FAVORITE,
        );
        icon_at(
            ui,
            pos2(rect.right() - 16.0, y),
            icon::CARET_RIGHT,
            14.0,
            theme::FAVORITE,
        );
        let right_rect = text_at(
            ui,
            pos2(rect.right() - 28.0, y),
            Align2::RIGHT_CENTER,
            uncommitted,
            font(theme::SMALL, Weight::Medium),
            theme::FAVORITE,
            160.0,
        );
        let title_max = (right_rect.left() - rect.left() - 48.0).max(40.0);
        let title_rect = text_at(
            ui,
            pos2(rect.left() + 36.0, y),
            Align2::LEFT_CENTER,
            &title,
            font(theme::BODY, Weight::Semibold),
            theme::TEXT,
            title_max,
        );
        let preview_space = right_rect.left() - title_rect.right() - 24.0;
        if preview_space > 80.0 && !status.files.is_empty() {
            let preview: Vec<&str> = status
                .files
                .iter()
                .take(3)
                .map(|file| {
                    let trimmed = file.path.trim_end_matches('/');
                    trimmed.rsplit('/').next().unwrap_or(trimmed)
                })
                .collect();
            let files_text = preview.join(", ");
            text_at(
                ui,
                pos2(title_rect.right() + 12.0, y),
                Align2::LEFT_CENTER,
                &files_text,
                font(theme::SMALL, Weight::Regular),
                theme::TEXT_MUTED,
                preview_space,
            );
        }
        focus_ring(ui, &response, theme::RADIUS_BUTTON);
        if response.has_focus()
            && !filtered.is_empty()
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown))
        {
            let target = filtered[0];
            app.history.selected = 1 + target;
            ui.memory_mut(|memory| memory.request_focus(Id::unique("commit").with(target)));
        }
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            app.history.selected = 0;
            app.sheet = true;
        }
        ui.add_space(6.0);
    } else if !status.unfinished {
        let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
        let clean = text.t("git.clean");
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, clean));
        ui.painter().rect(
            rect,
            theme::RADIUS_BUTTON,
            theme::PANEL,
            Stroke::new(1.0, theme::LINE),
            StrokeKind::Inside,
        );
        let y = rect.center().y;
        icon_at(
            ui,
            pos2(rect.left() + 18.0, y),
            icon::CHECK_CIRCLE,
            16.0,
            theme::SUCCESS,
        );
        let upstream_width = if status.upstream.is_some() {
            180.0
        } else {
            0.0
        };
        text_at(
            ui,
            pos2(rect.left() + 34.0, y),
            Align2::LEFT_CENTER,
            clean,
            font(theme::SMALL, Weight::Medium),
            theme::SUCCESS,
            (rect.width() - 48.0 - upstream_width).max(40.0),
        );
        if let Some(upstream) = &status.upstream {
            text_at(
                ui,
                pos2(rect.right() - 14.0, y),
                Align2::RIGHT_CENTER,
                upstream,
                font(theme::SMALL, Weight::Regular),
                theme::TEXT_MUTED,
                170.0,
            );
        }
        ui.add_space(6.0);
    }
}

fn card(ui: &mut Ui, rect: Rect) -> Ui {
    let line = Stroke::new(1.0, theme::LINE);
    let radius = theme::RADIUS_CARD;
    ui.painter()
        .rect(rect, radius, theme::CARD, line, StrokeKind::Inside);
    ui.new_child(UiBuilder::new().max_rect(rect.shrink(8.0)))
}

fn warning(app: &App, ui: &mut Ui, status: &Status, text: &I18n) {
    let mut message = text.t("git.unfinished").to_string();
    if status.conflicts > 0 {
        let conflicts = plural(app, "git.conflicts", status.conflicts);
        message = format!("{conflicts} {message}");
    }
    Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::FAVORITE))
        .corner_radius(theme::RADIUS_BUTTON)
        .inner_margin(Margin::symmetric(14, 10))
        .outer_margin(Margin {
            right: SCROLL as i8,
            ..Margin::ZERO
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            label(ui, &message, theme::BODY, Weight::Regular, theme::TEXT);
        });
    ui.add_space(6.0);
}

fn branches(app: &mut App, ui: &mut Ui, status: &Status, text: &I18n) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let mut chosen = None;
    let all = text.t("git.allBranches");
    if choice(ui, app.history.branch.is_none(), all) {
        chosen = Some(None);
    }
    let mut group = None;
    let local = status.branches.iter().map(|name| ("", name.as_str()));
    let remote = status
        .remotes
        .iter()
        .filter_map(|name| name.split_once('/'));
    for (remote, name) in local.chain(remote) {
        let (title, full) = if remote.is_empty() {
            (text.t("git.local"), format!("heads/{name}"))
        } else {
            (remote, format!("remotes/{remote}/{name}"))
        };
        if group != Some(remote) {
            group = Some(remote);
            let margin = Margin {
                left: 12,
                right: 12,
                top: 12,
                bottom: 4,
            };
            Frame::new().inner_margin(margin).show(ui, |ui| {
                let color = theme::TEXT_MUTED;
                label(ui, title, theme::SMALL, Weight::Regular, color);
            });
        }
        let current = remote.is_empty() && status.branch.as_deref() == Some(name);
        let shown = if current {
            text.tf("git.currentBranch", &[("name", &name)])
        } else {
            name.to_string()
        };
        let on = app.history.branch.as_ref() == Some(&full);
        if ui.push_id(&full, |ui| choice(ui, on, &shown)).inner {
            chosen = Some(Some(full));
        }
    }
    if let Some(branch) = chosen {
        app.history = View {
            branch,
            search: std::mem::take(&mut app.history.search),
            ..View::default()
        };
        ui.close();
    }
}

fn commits(
    app: &mut App,
    ui: &mut Ui,
    item: &Item,
    status: &Status,
    filtered: &[usize],
    selection: Selection,
    text: &I18n,
) {
    if let Some(error) = &app.history.error {
        let title = text.t(&error.code.key()).to_string();
        return empty(ui, icon::WARNING, &title, "");
    }
    if app.history.commits.is_empty() && status.commit.is_some() {
        app.load_history(item);
        if !app.history.ended {
            return loading(ui, text);
        }
    }
    let searching = !app.history.search.trim().is_empty();
    if searching && filtered.len() < 40 && !app.history.ended && status.commit.is_some() {
        app.load_history(item);
    }
    if filtered.is_empty() {
        if !app.history.ended && status.commit.is_some() {
            return loading(ui, text);
        }
        if searching {
            return empty(ui, icon::MAGNIFYING_GLASS, text.t("git.noMatch"), "");
        }
        return;
    }
    let extra = usize::from(status.changes > 0);
    let mut last = 0;
    ui.spacing_mut().item_spacing.y = 0.0;
    scroll("commits").show_rows(ui, ROW, filtered.len(), |ui, range| {
        last = range.end;
        for pos in range {
            row(app, ui, pos, filtered, extra, searching, selection, text);
        }
    });
    if last + PAGE / 4 > filtered.len() && status.commit.is_some() {
        app.load_history(item);
    }
}

#[allow(clippy::too_many_arguments)]
fn row(
    app: &mut App,
    ui: &mut Ui,
    pos: usize,
    filtered: &[usize],
    extra: usize,
    searching: bool,
    selection: Selection,
    text: &I18n,
) {
    let commit_index = filtered[pos];
    let width = ui.available_width();
    let (_, rect) = ui.allocate_space(vec2(width, ROW));
    let id = Id::unique("commit").with(commit_index);
    let response = ui.interact(rect, id, Sense::click());
    let selected = selection == Selection::Commit(commit_index);
    let commit = &app.history.commits[commit_index];
    let row = &app.history.rows[commit_index];
    let date = format::date(row.date, text);
    let name = [commit.message.as_str(), &commit.author, &date].join(", ");
    let name = name.trim_end_matches(", ");
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
    let fill = if selected {
        theme::CARD_SELECTED
    } else if response.hovered() {
        theme::CARD_HOVER
    } else {
        Color32::TRANSPARENT
    };
    let back = rect.shrink2(vec2(0.0, 4.0));
    ui.painter().rect_filled(back, theme::RADIUS_BUTTON, fill);

    let lane_color = LANES[row.lane % LANES.len()];
    let left = if searching {
        let dot = pos2(rect.left() + 18.0, rect.center().y);
        ui.painter().circle_filled(dot, 6.0, theme::CARD);
        ui.painter().circle_filled(dot, 4.0, lane_color);
        rect.left() + 36.0
    } else {
        let lanes = app.history.width.clamp(1, SHOWN_LANES) as f32;
        let left = rect.left() + lanes * LANE + 22.0;
        let space = Rect::from_min_max(rect.min, pos2(left - 10.0, rect.bottom()));
        let space = space.intersect(ui.clip_rect());
        graph(&ui.painter().with_clip_rect(space), rect, row);
        left
    };

    let (top, bottom) = (rect.center().y - 10.0, rect.center().y + 11.0);
    let short: String = commit.hash.chars().take(7).collect();
    let hash_rect = text_at(
        ui,
        pos2(rect.right() - 12.0, top),
        Align2::RIGHT_CENTER,
        &short,
        font(12.0, Weight::Medium),
        ui.visuals().hyperlink_color,
        80.0,
    );

    let badge_font = font(12.0, Weight::Medium);
    let badges: Vec<_> = names(&commit.refs)
        .take(2)
        .map(|name| {
            let shown = galley(ui, name, badge_font.clone(), lane_color, 130.0);
            let size = vec2(shown.size().x + 14.0, 20.0);
            (shown, size)
        })
        .collect();
    let badges_width: f32 = badges.iter().map(|(_, size)| size.x + 6.0).sum();
    let title_max = (hash_rect.left() - left - badges_width - 12.0).max(40.0);
    let title_rect = text_at(
        ui,
        pos2(left, top),
        Align2::LEFT_CENTER,
        &commit.message,
        font(theme::BODY, Weight::Medium),
        theme::TEXT,
        title_max,
    );
    let mut x = title_rect.right() + 8.0;
    for (shown, size) in badges {
        if x + size.x > hash_rect.left() - 8.0 {
            break;
        }
        let place = Rect::from_min_size(pos2(x, top - size.y / 2.0), size);
        ui.painter().rect_filled(place, 6, theme::RAISED);
        let at = place.center() - shown.size() / 2.0;
        ui.painter().galley(at, shown, lane_color);
        x = place.right() + 6.0;
    }

    let small = font(theme::SMALL, Weight::Regular);
    let color = theme::TEXT_MUTED;
    let date_rect = text_at(
        ui,
        pos2(rect.right() - 12.0, bottom),
        Align2::RIGHT_CENTER,
        &date,
        small.clone(),
        color,
        140.0,
    );
    let author_space = (date_rect.left() - left - 8.0).max(20.0);
    text_at(
        ui,
        pos2(left, bottom),
        Align2::LEFT_CENTER,
        &commit.author,
        small,
        color,
        author_space,
    );

    if response.has_focus() {
        ui.painter().rect_stroke(
            back,
            theme::RADIUS_BUTTON,
            ui.visuals().selection.stroke,
            StrokeKind::Inside,
        );
        let filter = EventFilter {
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
        let pressed = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        if pressed(Key::ArrowDown) && pos + 1 < filtered.len() {
            let next_commit = filtered[pos + 1];
            app.history.selected = extra + next_commit;
            ui.memory_mut(|memory| memory.request_focus(Id::unique("commit").with(next_commit)));
            let target = rect.translate(vec2(0.0, ROW));
            ui.scroll_to_rect_animation(target, None, ScrollAnimation::none());
        } else if pressed(Key::ArrowUp) {
            if pos > 0 {
                let prev_commit = filtered[pos - 1];
                app.history.selected = extra + prev_commit;
                ui.memory_mut(|memory| {
                    memory.request_focus(Id::unique("commit").with(prev_commit))
                });
                let target = rect.translate(vec2(0.0, -ROW));
                ui.scroll_to_rect_animation(target, None, ScrollAnimation::none());
            } else if extra == 1 {
                app.history.selected = 0;
                ui.memory_mut(|memory| memory.request_focus(Id::unique("working-banner")));
            }
        }
    }
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.history.selected = extra + commit_index;
        app.sheet = true;
    }
}

fn names(refs: &[String]) -> impl Iterator<Item = &str> {
    refs.iter()
        .map(|name| name.strip_prefix("HEAD -> ").unwrap_or(name))
        .map(|name| name.strip_prefix("tag: ").unwrap_or(name))
        .filter(|name| *name != "HEAD" && !name.ends_with("/HEAD"))
}

fn graph(painter: &Painter, rect: Rect, row: &Row) {
    let x = |lane: usize| rect.left() + 18.0 + lane as f32 * LANE;
    let line = |lane: usize| Stroke::new(2.0, LANES[lane % LANES.len()]);
    let dot = pos2(x(row.lane), rect.center().y);
    for lane in &row.passing {
        painter.vline(x(*lane), rect.y_range(), line(*lane));
    }
    let ends = row.joining.iter().map(|lane| (*lane, rect.top()));
    let ends = ends.chain(row.leaving.iter().map(|lane| (*lane, rect.bottom())));
    for (lane, y) in ends {
        let end = pos2(x(lane), y);
        let stroke = line(lane);
        if lane == row.lane {
            painter.line_segment([dot, end], stroke);
            continue;
        }
        let middle = (dot.y + y) / 2.0;
        let points = [dot, pos2(dot.x, middle), pos2(end.x, middle), end];
        let curve =
            CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, stroke);
        painter.add(Shape::CubicBezier(curve));
    }
    painter.circle_filled(dot, 6.0, theme::CARD);
    painter.circle_filled(dot, 4.0, line(row.lane).color);
}

fn panel(app: &mut App, ui: &mut Ui, item: &Item, status: &Status, text: &I18n) {
    let filtered = filtered_indices(&app.history);
    let selection = active_selection(&app.history, status, &filtered);
    let margin = Margin {
        left: 24,
        right: 24,
        top: 72,
        bottom: 18,
    };
    scroll("history-detail").show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        Frame::new().inner_margin(margin).show(ui, |ui| {
            match selection {
                Selection::Commit(index) => {
                    if let (Some(commit), Some(row)) = (
                        app.history.commits.get(index).cloned(),
                        app.history.rows.get(index).cloned(),
                    ) {
                        details(app, ui, &commit, &row, text);
                    }
                }
                Selection::Working => {
                    changes(app, ui, status, text);
                    separator(ui, 14.0);
                }
                Selection::None => {}
            }
            let name = text.t("contextMenu.showInExplorer");
            if action_row(ui, icon::FOLDER, name, theme::TEXT_MID).clicked() {
                app.act(Action::Folder, item);
            }
        });
    });
}

fn heading(ui: &mut Ui, title: &str) {
    let title = RichText::new(title)
        .font(font(22.0, Weight::Bold))
        .color(theme::TEXT);
    ui.add(Label::new(title).wrap());
    ui.add_space(10.0);
}

fn details(app: &mut App, ui: &mut Ui, commit: &Commit, row: &Row, text: &I18n) {
    heading(ui, &commit.message);
    let ref_names: Vec<_> = names(&commit.refs).collect();
    if !ref_names.is_empty() {
        let lane_color = LANES[row.lane % LANES.len()];
        let badge_font = font(12.0, Weight::Medium);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for name in &ref_names {
                let shown = galley(ui, name, badge_font.clone(), lane_color, 260.0);
                let size = vec2(shown.size().x + 14.0, 22.0);
                let (place, _) = ui.allocate_exact_size(size, Sense::hover());
                ui.painter().rect_filled(place, 6, theme::RAISED);
                let at = place.center() - shown.size() / 2.0;
                ui.painter().galley(at, shown, lane_color);
            }
        });
        ui.add_space(8.0);
    }
    if !commit.body.is_empty() {
        let color = theme::TEXT_MID;
        label(ui, &commit.body, theme::BODY, Weight::Regular, color);
        ui.add_space(8.0);
    }
    fact(ui, None, text.t("git.author"), &commit.author);
    let time = format::moment(row.date, text);
    fact(ui, None, text.t("git.date"), &time);
    if !ref_names.is_empty() {
        fact(ui, None, text.t("git.refs"), &ref_names.join(", "));
    }
    let short: String = commit.hash.chars().take(8).collect();
    fact(ui, None, text.t("git.commit"), &short);
    separator(ui, 14.0);
    if action_row(ui, icon::COPY, text.t("git.copy"), theme::TEXT_MID).clicked() {
        app.ctx.copy_text(commit.hash.clone());
        let message = app.t("git.copied");
        app.notify(message, commit.hash.clone(), false);
    }
}

fn changes(app: &App, ui: &mut Ui, status: &Status, text: &I18n) {
    heading(ui, &plural(app, "projects.changes", status.changes));
    let branch = status.branch.as_deref();
    let branch = branch.unwrap_or_else(|| text.t("git.detached"));
    fact(ui, None, text.t("projects.branch"), branch);
    if let Some(upstream) = &status.upstream {
        fact(ui, None, text.t("git.upstream"), upstream);
        let ahead = status.ahead.to_string();
        fact(ui, None, text.t("git.ahead"), &ahead);
        let behind = status.behind.to_string();
        fact(ui, None, text.t("git.behind"), &behind);
    }
    separator(ui, 14.0);
    for change in &status.files {
        changed_file(ui, change, text);
    }
    let hidden = status.changes.saturating_sub(status.files.len());
    if hidden > 0 {
        let more = text.tf("git.moreFiles", &[("count", &hidden)]);
        let color = theme::TEXT_MUTED;
        label(ui, &more, theme::SMALL, Weight::Regular, color);
    }
}

fn changed_file(ui: &mut Ui, change: &Change, text: &I18n) {
    let (symbol, color, key) = match change.kind {
        ChangeKind::Added => (icon::PLUS, theme::SUCCESS, "git.added"),
        ChangeKind::Modified => (icon::PENCIL_SIMPLE, theme::FAVORITE, "git.modified"),
        ChangeKind::Renamed => (icon::ARROW_RIGHT, LANES[0], "git.renamed"),
        ChangeKind::Deleted => (icon::TRASH, theme::DANGER_TEXT, "git.deleted"),
        ChangeKind::Conflict => (icon::WARNING, theme::DANGER_TEXT, "git.conflict"),
    };
    let size = vec2(ui.available_width(), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let name = format!("{}: {}", text.t(key), change.path);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
    let y = rect.center().y;
    icon_at(ui, pos2(rect.left() + 8.0, y), symbol, 15.0, color);
    let cut = change.path.trim_end_matches('/').rfind('/');
    let (folder, file) = change.path.split_at(cut.map_or(0, |cut| cut + 1));
    let anchor = Align2::LEFT_CENTER;
    let at = pos2(rect.left() + 26.0, y);
    let small = font(theme::SMALL, Weight::Regular);
    let space = rect.width() - 26.0;
    let shown = text_at(ui, at, anchor, file, small, theme::TEXT, space);
    let left = shown.right() + 8.0;
    let space = rect.right() - left;
    if space > 40.0 {
        let small = font(12.0, Weight::Regular);
        let at = pos2(left, y);
        text_at(ui, at, anchor, folder, small, theme::TEXT_MUTED, space);
    }
    response.on_hover_text(name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_merge_is_drawn_on_two_lanes() {
        let commit = |hash: &str, parents: &[&str]| Commit {
            hash: hash.into(),
            parents: parents.iter().map(|parent| parent.to_string()).collect(),
            author: String::new(),
            email: String::new(),
            date: "2026-12-16T12:20:00+03:00".into(),
            refs: Vec::new(),
            message: String::new(),
            body: String::new(),
        };
        let mut view = View::default();
        view.add(vec![
            commit("d", &["b", "c"]),
            commit("c", &["a"]),
            commit("b", &["a"]),
            commit("a", &[]),
        ]);
        let lanes = |row: &Row| {
            let lines = [&row.passing, &row.joining, &row.leaving];
            (row.lane, lines.map(Clone::clone))
        };
        let rows: Vec<_> = view.rows.iter().map(lanes).collect();
        assert_eq!(
            rows,
            [
                (0, [vec![], vec![], vec![0, 1]]),
                (1, [vec![0], vec![1], vec![1]]),
                (0, [vec![1], vec![0], vec![0]]),
                (0, [vec![], vec![0, 1], vec![]]),
            ]
        );
        assert_eq!(view.width, 2);
        assert!(view.ended && view.lanes.is_empty());
        assert_eq!(view.rows[0].date, 1_797_412_800_000.0);
    }

    #[test]
    fn search_matches_message_author_hash_and_refs() {
        let commit = Commit {
            hash: "a14c1ae0987654321".into(),
            parents: Vec::new(),
            author: "Işık Deniz".into(),
            email: String::new(),
            date: "2026-12-16T12:20:00+03:00".into(),
            refs: vec!["HEAD -> lighting".into(), "tag: v2.0".into()],
            message: "Bake stop lights".into(),
            body: String::new(),
        };
        assert!(matches_query(&commit, ""));
        assert!(matches_query(&commit, &format::searchable("stop lights")));
        assert!(matches_query(&commit, &format::searchable("ışık")));
        assert!(matches_query(&commit, "a14c1ae"));
        assert!(matches_query(&commit, "lighting"));
        assert!(matches_query(&commit, "v2.0"));
        assert!(!matches_query(&commit, "missing"));
    }
}
