//! User-controlled update checks shared by all three Windows interfaces.
//! Network work runs off the UI thread. A download never executes itself.
mod feed;
use crate::{
    edit::Job,
    library,
    style::{colors, tr},
};
use eframe::egui::{self, Context, Ui};
use feed::{Catalog, Release};
use recordbyme::bundle::VERSION;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const PREFS: &str = "updates.json";
const INTERVAL: u64 = 6 * 60 * 60;
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Choices {
    auto: bool,
    preview: bool,
    skipped: String,
    remind: u64,
    dismissed: Vec<String>,
    impressions: Vec<(String, u8)>,
}

impl Choices {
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
    shown: Vec<String>,
}

impl Updates {
    pub fn new(editor: bool) -> Self {
        let choices = library::load::<Option<Choices>>(PREFS).unwrap_or_else(|| {
            let preview = library::legacy()
                .and_then(|root| {
                    crate::edit::project::read_json(&root.join("app-settings.json")).ok()
                })
                .and_then(|data| data["experimentalUpdatesEnabled"].as_bool())
                .unwrap_or(false);
            Choices {
                preview,
                ..Default::default()
            }
        });
        let last = library::load::<u64>("last-update-check.json");
        Self {
            choices,
            editor,
            next: now()
                .saturating_add(15)
                .max(last.min(now()).saturating_add(INTERVAL)),
            job: None,
            results: None,
            installer: None,
            error: None,
            expanded: false,
            shown: Vec::new(),
        }
    }
    fn persist(&mut self) {
        if let Err(e) = library::store(PREFS, &self.choices) {
            self.error = Some(e)
        }
    }
    fn check(&mut self, manual: bool) {
        if self.job.is_some() {
            return;
        }
        self.error = None;
        if manual {
            self.choices.skipped.clear();
            self.choices.remind = 0;
            self.persist();
        }
        let preview = self.choices.preview;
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
        self.results
            .as_ref()?
            .releases
            .first()
            .filter(|r| r.tag != self.choices.skipped && self.choices.remind <= now())
    }
    fn download(&mut self, r: Release) {
        if self.job.is_some() {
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
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else if self.choices.auto && idle && !cfg!(any(test, feature = "screenshots")) {
            if now() >= self.next {
                let last = library::load::<u64>("last-update-check.json").min(now());
                if now() >= last.saturating_add(INTERVAL) {
                    self.check(false)
                } else {
                    self.next = last.saturating_add(INTERVAL);
                }
            }
            ctx.request_repaint_after(Duration::from_secs(self.next.saturating_sub(now()).max(1)));
        }
    }

    pub fn available(&self) -> bool {
        self.latest().is_some()
    }
    pub fn settings_button(&self, ui: &mut Ui, rect: egui::Rect, label: &str) -> bool {
        let release = self.available();
        let unread = self.results.as_ref().is_some_and(|data| {
            data.notices
                .iter()
                .any(|item| !self.shown.contains(&item.id) && self.choices.admits(item))
        });
        let title = if release {
            format!("{label}  ·  {}", tr("Update available"))
        } else {
            label.to_owned()
        };
        let clicked = crate::style::icon_btn(
            ui,
            rect,
            &title,
            egui_phosphor::regular::GEAR_SIX,
            colors(ui).soft,
        );
        if release || unread {
            ui.painter().circle_filled(
                rect.right_top() + egui::vec2(-6., 6.),
                3.5,
                colors(ui).mint,
            );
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
        ui.small(tr("The app and installer contain no Recordly application code, artwork or language files."));
        ui.small("Repository history · Recordly © 2026 webadderall and contributors · OpenScreen © 2025 Siddharth Vaddem");
        ui.small("Modified December 25, 2026 · AGPL-3.0-only · No warranty");
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to(tr("Source code"), "https://github.com/cplymill/recordbyme");
        });
        ui.collapsing(tr("License"), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("agpl")
                .max_height(135.)
                .show(ui, |ui| {
                    ui.label(include_str!("../../../LICENSE.md"));
                });
        });
        let mut changed = false;
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            changed |= ui
                .checkbox(&mut self.choices.auto, tr("Check automatically when idle"))
                .changed();
            if ui
                .checkbox(&mut self.choices.preview, tr("Include preview releases"))
                .changed()
            {
                self.results = None;
                self.installer = None;
                self.choices.skipped.clear();
                self.choices.remind = 0;
                changed = true;
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Check for updates")).clicked() {
                    self.check(true)
                }
                ui.hyperlink_to(tr("Releases"), feed::PAGE);
            });
        });
        if let Some(job) = &self.job {
            let (label, n) = job.progress.status();
            ui.add(egui::ProgressBar::new(n).text(tr(&label)));
            if ui.small_button(tr("Cancel")).clicked() {
                job.progress.cancel();
            }
        } else if let Some(latest) = self.latest().cloned() {
            ui.strong(format!(
                "RES Producer {}  ·  {:.0} MB",
                latest.version,
                latest.size as f64 / 1_000_000.
            ));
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

#[cfg(test)]
impl Updates {
    pub(crate) fn simulate_update(&mut self) {
        let release = Release {
            version: semver::Version::parse("9.0.1").unwrap(),
            tag: "v9.0.1".into(),
            name: String::new(),
            size: 1,
            digest: String::new(),
            notes: String::new(),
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
    fn skipped_release_and_deferred_reminders_do_not_reappear_early() {
        let mut updates = Updates::new(false);
        assert!(!updates.choices.auto && !updates.available());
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
