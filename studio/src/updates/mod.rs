//! User-controlled update checks shared by all three Windows interfaces.
//! Network work runs off the UI thread. A download never executes itself.
mod activity;
mod feed;
use crate::{
    edit::Job,
    library,
    style::{self, colors, tr},
};
use eframe::egui::{self, Context, Ui};
use egui_phosphor::regular as icon;
use feed::{Catalog, Release};
use recordbyme::bundle::VERSION;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const PREFS: &str = "updates.json";

// Keep attribution and license terms in the installed notice, not in the program image.
pub(crate) fn license_text() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| {
        let root = if cfg!(any(test, debug_assertions, feature = "screenshots")) {
            Some(recordbyme::workspace_root())
        } else {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(PathBuf::from))
        };
        root.and_then(|dir| {
            recordbyme::storage::read_small(&dir.join("LICENSE.md"), 1024 * 1024).ok()
        })
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| {
            "See LICENSE.md in the RES Producer installation folder or the source repository."
                .into()
        })
    })
}
const INTERVAL: u64 = 6 * 60 * 60;
const PREVIEW_BUILD: bool = !env!("CARGO_PKG_VERSION_PRE").is_empty();
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Choices {
    auto: bool,
    // Only persist a release channel when the user has chosen one. Checking
    // manually or snoozing a preview must not opt a future stable build in.
    #[serde(skip_serializing_if = "Option::is_none")]
    preview: Option<bool>,
    skipped: String,
    remind: u64,
    dismissed: Vec<String>,
    impressions: Vec<(String, u8)>,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            auto: true,
            preview: None,
            skipped: String::new(),
            remind: 0,
            dismissed: Vec::new(),
            impressions: Vec::new(),
        }
    }
}

impl Choices {
    fn previews(&self, preview_build: bool) -> bool {
        self.preview.unwrap_or(preview_build)
    }

    fn load() -> Self {
        library::load(PREFS)
    }

    fn admits(&self, item: &feed::Notice) -> bool {
        !self.dismissed.contains(&item.id)
            && !self.impressions.iter().any(|(id, count)| {
                *id == item.id && item.max_impressions.is_some_and(|n| *count >= n)
            })
    }
    fn seen(&mut self, item: &feed::Notice) {
        let Some(max) = item.max_impressions else {
            return;
        };
        let count = self
            .impressions
            .iter()
            .find(|(id, _)| *id == item.id)
            .map_or(0, |(_, n)| *n);
        self.impressions.retain(|(id, _)| *id != item.id);
        self.impressions
            .insert(0, (item.id.clone(), count.saturating_add(1).min(max)));
        self.impressions.truncate(128);
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

enum Outcome {
    Checked(Catalog),
    Downloaded(PathBuf),
}
pub struct Updates {
    choices: Choices,
    editor: bool,
    next: u64,
    job: Option<Job<Outcome>>,
    results: Option<Catalog>,
    installer: Option<PathBuf>,
    error: Option<String>,
    expanded: bool,
    focus_update: bool,
    activity: activity::Activity,
    shown: Vec<String>,
}

impl Updates {
    pub fn new(editor: bool) -> Self {
        let last = library::load::<u64>("last-update-check.json");
        let updates = Self {
            choices: Choices::load(),
            editor,
            next: now()
                .saturating_add(15)
                .max(last.min(now()).saturating_add(INTERVAL)),
            job: None,
            results: None,
            installer: None,
            error: None,
            expanded: false,
            focus_update: false,
            activity: activity::Activity::default(),
            shown: Vec::new(),
        };
        #[cfg(all(feature = "screenshots", not(test)))]
        if std::env::var("STUDIO_VIEW").as_deref() == Ok("update") {
            let mut sample = updates;
            sample.simulate_update();
            return sample;
        }
        updates
    }
    fn persist(&mut self) {
        if let Err(e) = library::store(PREFS, &self.choices) {
            self.error = Some(e)
        }
    }
    fn check(&mut self, manual: bool) {
        if self.job.is_some() || self.activity.quiet {
            return;
        }
        self.error = None;
        if manual {
            self.choices.skipped.clear();
            self.choices.remind = 0;
            self.persist();
        }
        let preview = self.choices.previews(PREVIEW_BUILD);
        let editor = self.editor;
        self.next = now().saturating_add(INTERVAL);
        self.job = Some(
            Job::start("Checking for updates", move |p| {
                feed::check(preview, editor, || p.check()).map(Outcome::Checked)
            })
            .read_only(),
        );
    }
    fn latest(&self) -> Option<&Release> {
        if self.activity.quiet {
            return None;
        }
        self.results
            .as_ref()?
            .releases
            .first()
            .filter(|r| r.tag != self.choices.skipped && self.choices.remind <= now())
    }
    fn download(&mut self, r: Release) {
        if self.job.is_some() || self.activity.quiet {
            return;
        }
        self.error = None;
        self.job = Some(Job::start("Downloading installer", move |p| {
            let root = library::local().ok_or("The updates folder is unavailable.")?;
            r.download(&root, |n| {
                p.update("Downloading installer", n as f32 / r.size as f32)
            })
            .map(Outcome::Downloaded)
        }));
    }
    pub fn tick(&mut self, ctx: &Context, idle: bool) {
        let time = now();
        let due = self.choices.auto && time >= self.next;
        let pending = self.job.is_some()
            || self.results.as_ref().is_some_and(|data| {
                data.releases
                    .first()
                    .is_some_and(|r| r.tag != self.choices.skipped)
                    || !data.notices.is_empty()
            });
        self.activity.update(idle, due || pending || self.expanded);
        // A worker can finish just as capture starts. Leave its result queued
        // until idle, including errors and the last-check timestamp write.
        if self.activity.quiet {
            if idle {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
            return;
        }
        if pending {
            // A different RES Producer window can start or stop a recording.
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if let Some(result) = self.job.as_mut().and_then(Job::poll) {
            self.job = None;
            match result {
                Ok(Outcome::Downloaded(path)) => self.installer = Some(path),
                Ok(Outcome::Checked(data)) => {
                    self.results = Some(data);
                    self.installer = None;
                    let _ = library::store("last-update-check.json", &now());
                }
                Err(e) => self.error = Some(e),
            }
        }
        let background = !cfg!(any(test, feature = "screenshots"));
        if self.job.is_none() && due && background {
            // Respect an opt-out or channel change in another open window.
            let saved = Choices::load();
            if saved.previews(PREVIEW_BUILD) != self.choices.previews(PREVIEW_BUILD) {
                self.results = None;
                self.installer = None;
            }
            self.choices = saved;
            if !self.choices.auto {
                return;
            }
            let last = library::load::<u64>("last-update-check.json");
            if last > time || time >= last.saturating_add(INTERVAL) {
                self.check(false)
            } else {
                self.next = last.saturating_add(INTERVAL);
            }
        }
        // In a motionless Quick Record bar or editor a newly started check
        // must wake the UI again without waiting for mouse activity.
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else if self.choices.auto && background {
            ctx.request_repaint_after(Duration::from_secs(self.next.saturating_sub(now()).max(1)));
        }
    }

    pub fn available(&self) -> bool {
        self.latest().is_some()
    }
    pub fn settings_button(
        &mut self,
        ui: &mut Ui,
        rect: egui::Rect,
        label: &str,
        notice: Option<egui::Rect>,
    ) -> bool {
        let c = colors(ui);
        if let Some(release) = self.latest() {
            let message = tr("Update available");
            let target = notice.unwrap_or(rect);
            let action = style::hit(ui, target, "available-update", ui.is_enabled());
            let tip = format!("{message}  ·  RES Producer {}", release.version);
            action.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &tip)
            });
            let (fill, ink) = if action.hovered() {
                (c.mint, c.bg)
            } else {
                (c.select, c.mint)
            };
            style::paint(ui, target, 9, fill, c.mint);
            if let Some(badge) = notice {
                style::text(
                    ui,
                    badge.left_center() + egui::vec2(19., 0.),
                    egui::Align2::CENTER_CENTER,
                    icon::DOWNLOAD_SIMPLE,
                    18.,
                    ink,
                );
                let mut text = badge;
                text.min.x += 32.;
                text.max.x -= 10.;
                style::centered_title(ui, text, message, 14., ink);
            } else {
                // Keep the gear and its original hit area on compact toolbars.
                style::text(
                    ui,
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    icon::GEAR_SIX,
                    20.,
                    ink,
                );
                let corner = rect.right_top() + egui::vec2(-8., 8.);
                ui.painter().circle_filled(corner, 8., c.mint);
                style::text(
                    ui,
                    corner,
                    egui::Align2::CENTER_CENTER,
                    icon::ARROW_DOWN,
                    13.,
                    c.bg,
                );
            }
            if action.on_hover_text(tip).clicked() {
                self.expanded = true;
                self.focus_update = true;
                return true;
            }
            if notice.is_none() {
                return false;
            }
        }
        let unread = !self.activity.quiet
            && self.results.as_ref().is_some_and(|data| {
                data.notices
                    .iter()
                    .any(|item| !self.shown.contains(&item.id) && self.choices.admits(item))
            });
        let clicked = style::icon_btn(ui, rect, label, icon::GEAR_SIX, c.soft);
        if unread {
            ui.painter()
                .circle_filled(rect.right_top() + egui::vec2(-6., 6.), 3.5, c.mint);
        }
        clicked
    }
    pub fn panel(&mut self, ui: &mut Ui, can_download: bool) {
        ui.horizontal_wrapped(|ui| {
            let about = ui.selectable_label(self.expanded, tr("About and updates"));
            if about.clicked() {
                self.expanded = !self.expanded;
                if self.expanded {
                    about.scroll_to_me(Some(egui::Align::TOP));
                }
            }
            ui.weak(format!("RES Producer  {VERSION}"));
            if self.available() {
                ui.strong(tr("Update available"));
            }
        });
        if !self.expanded {
            return;
        }
        ui.strong(tr("RES Producer for Windows is a complete Rust rewrite."));
        ui.small(tr(
            "Stream to YouTube and Twitch together, switch scenes and animate a custom avatar.",
        ));
        ui.small("Modified December 26, 2026 · AGPL-3.0-only · No warranty");
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to(tr("Source code"), feed::REPOSITORY);
        });
        ui.collapsing(tr("License"), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("agpl")
                .max_height(135.)
                .show(ui, |ui| {
                    let text = license_text();
                    if let Some((title, body)) = text.split_once('\n') {
                        ui.strong(title.trim_start_matches('#').trim());
                        ui.label(body);
                    } else {
                        ui.label(text);
                    }
                });
        });
        let mut changed = false;
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            changed |= ui
                .checkbox(&mut self.choices.auto, tr("Check automatically when idle"))
                .changed();
            let mut preview = self.choices.previews(PREVIEW_BUILD);
            if ui
                .checkbox(&mut preview, tr("Include preview releases"))
                .changed()
            {
                self.choices.preview = Some(preview);
                self.results = None;
                self.installer = None;
                self.choices.skipped.clear();
                self.choices.remind = 0;
                changed = true;
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.activity.quiet,
                        egui::Button::new(tr("Check for updates")),
                    )
                    .clicked()
                {
                    self.check(true);
                    ui.ctx().request_repaint();
                }
                ui.hyperlink_to(tr("Releases"), feed::PAGE);
            });
        });
        if self.activity.quiet {
            if changed {
                self.persist();
            }
            return;
        }
        if let Some(job) = &self.job {
            let (label, n) = job.progress.status();
            ui.add(egui::ProgressBar::new(n).text(tr(&label)));
            if ui.small_button(tr("Cancel")).clicked() {
                job.progress.cancel();
            }
        } else if let Some(latest) = self.latest().cloned() {
            let heading = ui.strong(format!(
                "RES Producer {}  ·  {:.0} MB",
                latest.version,
                latest.size as f64 / 1_000_000.
            ));
            if std::mem::take(&mut self.focus_update) {
                heading.scroll_to_me(Some(egui::Align::Center));
            }
            if !latest.notes.is_empty() {
                ui.collapsing(tr("Release notes"), |ui| {
                    ui.label(&latest.notes);
                });
            }
            if let Some(path) = &self.installer {
                ui.label(tr(
                    "Installer verified. Close all RES Producer windows before installing.",
                ));
                if ui.button(tr("Show in folder")).clicked()
                    && let Err(e) = library::reveal(path)
                {
                    self.error = Some(e);
                }
            } else if ui
                .add_enabled(can_download, egui::Button::new(tr("Download installer")))
                .clicked()
            {
                self.download(latest.clone());
            }
            ui.horizontal_wrapped(|ui| {
                if ui.small_button(tr("Remind me later")).clicked() {
                    self.choices.remind = now() + 3 * 3600;
                    changed = true
                }
                if ui.small_button(tr("Skip this version")).clicked() {
                    self.choices.skipped = latest.tag;
                    changed = true
                }
            });
        } else if self.results.is_some() && self.error.is_none() {
            ui.weak(tr("No newer compatible installer found."));
        }
        if let Some(data) = &self.results {
            for item in &data.notices {
                let shown = self.shown.contains(&item.id);
                if self.choices.dismissed.contains(&item.id)
                    || (!shown && !self.choices.admits(item))
                {
                    continue;
                }
                ui.separator();
                let title = ui.strong(&item.title);
                if !shown && ui.is_rect_visible(title.rect) {
                    self.shown.insert(0, item.id.clone());
                    self.shown.truncate(128);
                    self.choices.seen(item);
                    changed |= item.max_impressions.is_some();
                }
                ui.label(&item.body);
                if ui.small_button(tr("Dismiss")).clicked() {
                    self.choices.dismissed.insert(0, item.id.clone());
                    self.choices.dismissed.truncate(128);
                    changed = true;
                }
            }
        }
        if changed {
            self.persist();
        }
        if let Some(e) = &self.error {
            ui.colored_label(colors(ui).gold, tr(e));
        }
    }
}

#[cfg(any(test, feature = "screenshots"))]
impl Updates {
    pub(crate) fn simulate_update(&mut self) {
        let release = Release {
            version: semver::Version::parse("9.0.1").unwrap(),
            tag: "v9.0.1".into(),
            name: String::new(),
            size: 52_500_000,
            digest: String::new(),
            notes: "Sample release for the offline interface check.".into(),
        };
        self.results = Some(Catalog {
            releases: vec![release],
            notices: vec![],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn announcement_limits_count_displays_instead_of_background_checks() {
        let mut prefs = Choices::default();
        let item = feed::Notice {
            id: "sample".into(),
            title: "Headline".into(),
            body: "Text".into(),
            max_impressions: Some(2),
        };
        for _ in 0..2 {
            assert!(prefs.admits(&item));
            assert!(prefs.admits(&item));
            prefs.seen(&item);
        }
        assert!(!prefs.admits(&item));
        let data = serde_json::to_vec(&prefs).unwrap();
        assert!(
            !serde_json::from_slice::<Choices>(&data)
                .unwrap()
                .admits(&item)
        );
        let unlimited = feed::Notice {
            max_impressions: None,
            ..item
        };
        assert!(prefs.admits(&unlimited));
        prefs.dismissed.push(unlimited.id.clone());
        assert!(!prefs.admits(&unlimited));
    }
    #[test]
    fn defaults_follow_the_build_without_overwriting_saved_preferences() {
        let default = Choices::default();
        assert!(default.auto && default.previews(true) && !default.previews(false));
        assert_eq!(
            PREVIEW_BUILD,
            !semver::Version::parse(VERSION).unwrap().pre.is_empty()
        );
        let partial: Choices = serde_json::from_str(r#"{"remind": 42}"#).unwrap();
        assert!(partial.auto && partial.previews(true));
        let saved = serde_json::to_value(&partial).unwrap();
        assert!(saved.get("preview").is_none());
        let on_stable: Choices = serde_json::from_value(saved).unwrap();
        assert!(!on_stable.previews(false));
        for enabled in [false, true] {
            let prior = serde_json::json!({"auto": enabled, "preview": enabled});
            let choices: Choices = serde_json::from_value(prior).unwrap();
            assert_eq!(choices.auto, enabled);
            assert_eq!(choices.previews(false), enabled);
            assert_eq!(choices.previews(true), enabled);
        }
    }

    #[test]
    fn a_finished_check_waits_for_idle_and_never_downloads_on_its_own() {
        let ctx = Context::default();
        let mut updates = Updates::new(false);
        updates.simulate_update();
        let data = updates.results.take().unwrap();
        updates.job = Some(Job::start("Simulated check", move |_| {
            Ok(Outcome::Checked(data))
        }));
        updates.tick(&ctx, false);
        assert!(!updates.available() && updates.job.is_some());
        let start = std::time::Instant::now();
        while updates.job.is_some() {
            assert!(start.elapsed() < Duration::from_secs(5));
            updates.tick(&ctx, true);
            std::thread::yield_now();
        }
        assert!(updates.available() && updates.installer.is_none());
        updates.tick(&ctx, false);
        assert!(!updates.available());
        updates.check(true);
        assert!(updates.job.is_none());
        updates.tick(&ctx, true);
        assert!(updates.available());
    }

    #[test]
    fn skipped_release_and_deferred_reminders_do_not_reappear_early() {
        let mut updates = Updates::new(false);
        assert!(updates.choices.auto && !updates.available());
        updates.simulate_update();
        assert!(updates.available());
        updates.choices.remind = now() + 3600;
        assert!(!updates.available());
        updates.choices.remind = now().saturating_sub(1);
        assert!(updates.available());
        updates.choices.skipped = "v9.0.1".into();
        assert!(!updates.available());
        updates.choices.skipped = "v9.0.0".into();
        assert!(updates.available());
    }
}
