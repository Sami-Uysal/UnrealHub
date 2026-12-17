use super::{
    App,
    dialogs::Ask,
    done, format, now,
    settings::row,
    widgets::{Kind, button},
};
use crate::update::{self, RUNNING, Release, Updates};
use eframe::egui::{OpenUrl, Ui, vec2};
use egui_phosphor::regular as icon;
use std::path::PathBuf;

const CHECK: &str = "update-check";
const FETCH: &str = "update-download";
const DAY: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

#[derive(Clone, Default)]
pub enum State {
    #[default]
    Unknown,
    Current,
    Found(Release),
    Ready(PathBuf),
}

pub struct View {
    pub source: Updates,
    pub installed: bool,
    pub state: State,
    pub install: Option<PathBuf>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            source: Updates::default(),
            installed: update::installed(),
            state: State::default(),
            install: None,
        }
    }
}

impl App {
    pub(super) fn check_daily(&mut self) {
        self.quietly(|store| {
            update::discard(store.dir());
            Ok(())
        });
        if !(0.0..DAY).contains(&(now() - self.settings.last_update_check)) {
            self.check_updates(false);
        }
    }

    pub(super) fn check_updates(&mut self, asked: bool) {
        if self.running(CHECK) || self.running(FETCH) {
            return;
        }
        let source = self.updates.source.clone();
        self.start(CHECK, None, move |control| {
            let found = match source.check(control) {
                Err(_) if !asked => return done(|_| {}),
                found => found?,
            };
            done(move |app| app.checked(found, asked))
        });
    }

    fn checked(&mut self, found: Option<Release>, asked: bool) {
        let time = now();
        self.change_settings(|settings| settings.last_update_check = time);
        let Some(release) = found else {
            self.updates.state = State::Current;
            return;
        };
        self.updates.state = State::Found(release.clone());
        if asked {
            return self.offer_update(release);
        }
        let values: &[(&str, &dyn std::fmt::Display)] = &[("version", &release.version)];
        let message = self.text.tf("updates.available", values);
        let show = Box::new(move |app: &mut Self| app.offer_update(release));
        self.notify_with(message, String::new(), false, Some(("updates.show", show)));
    }

    fn offer_update(&mut self, release: Release) {
        let Release {
            version,
            notes: body,
            installer,
        } = release;
        let values: &[(&str, &dyn std::fmt::Display)] =
            &[("version", &version), ("running", &RUNNING)];
        let mut message = self.text.tf("updates.offer", values);
        let notes = notes(&body);
        if !notes.is_empty() {
            message += &format!("\n\n{notes}");
        }
        let page = OpenUrl::new_tab(update::page(&version));
        let open = move |app: &mut Self| app.ctx.open_url(page);
        let Some(installer) = installer.filter(|_| self.updates.installed) else {
            message += &format!("\n\n{}", self.t("updates.byHand"));
            let ask = Ask::new("updates.title", message, "updates.openPage", open);
            return self.ask(ask);
        };
        let fetch = move |app: &mut Self| {
            if app.running(FETCH) {
                return;
            }
            let source = app.updates.source.clone();
            let store = app.store.clone();
            let values: &[(&str, &dyn std::fmt::Display)] = &[("version", &version)];
            let label = app.text.tf("updates.downloading", values);
            app.start(FETCH, Some(label), move |control| {
                let file = source.download(&version, &installer, store.dir(), control)?;
                done(move |app| {
                    app.updates.state = State::Ready(file.clone());
                    app.offer_restart(file);
                })
            });
        };
        let ask = Ask::new("updates.title", message, "updates.download", fetch);
        self.ask(ask.or("updates.openPage", open));
    }

    fn offer_restart(&mut self, file: PathBuf) {
        let message = self.t("updates.readyDesc");
        let restart = move |app: &mut Self| {
            app.leave(move |app| {
                app.updates.install = Some(file.clone());
                app.quit();
            });
        };
        let ask = Ask::new("updates.ready", message, "updates.restart", restart);
        self.ask(ask);
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let text = app.text.clone();
    let working = app.running(CHECK) || app.running(FETCH);
    let (description, action) = match &app.updates.state {
        _ if working => (text.t("common.working").to_string(), "updates.check"),
        State::Found(release) => {
            let values: &[(&str, &dyn std::fmt::Display)] = &[("version", &release.version)];
            (text.tf("updates.available", values), "updates.show")
        }
        State::Ready(_) => (text.t("updates.ready").to_string(), "updates.restart"),
        State::Current => (text.t("updates.current").to_string(), "updates.check"),
        State::Unknown if app.settings.last_update_check > 0.0 => {
            let time = format::date(app.settings.last_update_check, &text);
            (text.tf("updates.last", &[("time", &time)]), "updates.check")
        }
        State::Unknown => (text.t("updates.desc").to_string(), "updates.check"),
    };
    row(ui, text.t("updates.title"), &description, |ui| {
        ui.add_enabled_ui(!working, |ui| {
            let size = vec2(0.0, 40.0);
            let icon = Some(icon::ARROWS_CLOCKWISE);
            if button(ui, Kind::Secondary, icon, text.t(action), size).clicked() {
                match app.updates.state.clone() {
                    State::Found(release) => app.offer_update(release),
                    State::Ready(file) => app.offer_restart(file),
                    _ => app.check_updates(true),
                }
            }
        });
    });
}

fn notes(text: &str) -> String {
    let mut lines: Vec<_> = text
        .lines()
        .map(|line| line.trim_start_matches('#').replace(['*', '`'], ""))
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    let long = lines.len() > 10;
    lines.truncate(10);
    let text = lines.join("\n");
    let short: String = text.chars().take(600).collect();
    if long || short.len() < text.len() {
        format!("{}…", short.trim_end())
    } else {
        short
    }
}
