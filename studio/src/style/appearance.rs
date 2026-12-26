//! Shared RES Producer appearance and language preferences.
use super::labels::{controls, languages, set_language, tr};
use crate::library;
use eframe::egui::{Align2, ComboBox, Context, Id, Sense, ThemePreference, Ui, vec2};
use serde::{Deserialize, Serialize};
const FILE: &str = "appearance.json";

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
    System,
    Dark,
    Light,
}
impl Mode {
    fn title(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System => "System",
        }
    }
    fn preference(self) -> ThemePreference {
        match self {
            Self::Dark => ThemePreference::Dark,
            Self::Light => ThemePreference::Light,
            Self::System => ThemePreference::System,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(super) struct Appearance {
    theme: Mode,
    pub language: String,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Mode::System,
            language: "en".into(),
        }
    }
}
impl Appearance {
    fn load() -> Self {
        let mut value: Self = library::load(FILE);
        if cfg!(any(test, feature = "screenshots")) {
            value.theme = Mode::Dark;
        }
        #[cfg(all(feature = "screenshots", not(test)))]
        {
            if let Ok(s) = std::env::var("STUDIO_THEME") {
                value.theme = match s.as_str() {
                    "light" => Mode::Light,
                    "system" => Mode::System,
                    _ => Mode::Dark,
                };
            }
            if let Ok(s) = std::env::var("STUDIO_LANGUAGE") {
                value.language = s;
            }
        }
        value.language = languages().nth(value.index()).unwrap().0.into();
        value
    }
    fn index(&self) -> usize {
        languages()
            .position(|(code, _)| code.eq_ignore_ascii_case(&self.language))
            .unwrap_or(0)
    }
    fn apply(&self, ctx: &Context, fonts: bool) {
        ctx.set_theme(self.theme.preference());
        if fonts {
            super::fonts(ctx, &self.language);
        }
        set_language(self.index());
        ctx.data_mut(|d| d.insert_temp(Id::new(FILE), self.clone()));
        ctx.request_repaint();
    }
}
pub(super) fn init(ctx: &Context) {
    Appearance::load().apply(ctx, true);
}
pub fn appearance(ui: &mut Ui) {
    let before = ui
        .data(|d| d.get_temp::<Appearance>(Id::new(FILE)))
        .unwrap_or_default();
    let mut pref = before.clone();
    ui.horizontal(|ui| {
        let width = ui.available_width().min(510.);
        let field = (width - 3. * ui.spacing().item_spacing.x) * 0.30;
        let label = field * 2. / 3.;
        let (r, _) = ui.allocate_exact_size(vec2(label, 36.), Sense::hover());
        super::title_in(
            ui,
            r,
            Align2::LEFT_CENTER,
            tr("Theme"),
            14.,
            super::colors(ui).soft,
        );
        ComboBox::from_id_salt("theme")
            .selected_text(tr(pref.theme.title()))
            .width(field - 9.)
            .truncate()
            .show_ui(ui, |ui| {
                for mode in [Mode::System, Mode::Light, Mode::Dark] {
                    ui.selectable_value(&mut pref.theme, mode, tr(mode.title()));
                }
            });
        let (r, _) = ui.allocate_exact_size(vec2(label, 36.), Sense::hover());
        super::title_in(
            ui,
            r,
            Align2::LEFT_CENTER,
            tr("Language"),
            14.,
            super::colors(ui).soft,
        );
        ComboBox::from_id_salt("language")
            .selected_text(languages().nth(pref.index()).unwrap().1)
            .width(field + 9.)
            .truncate()
            .show_ui(ui, |ui| {
                for (code, name) in languages() {
                    ui.selectable_value(&mut pref.language, code.to_owned(), name);
                }
            });
    });
    controls(ui, pref.index());
    if before != pref {
        match library::store(FILE, &pref) {
            Ok(()) => pref.apply(ui.ctx(), before.language != pref.language),
            Err(error) => {
                ui.colored_label(super::colors(ui).red, error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn appearance_uses_native_fields_only() {
        let p: Appearance =
            serde_json::from_value(serde_json::json!({"language":"ko","theme":"light","other":1}))
                .unwrap();
        assert_eq!(p.theme, Mode::Light);
        assert_eq!(languages().nth(p.index()).unwrap().0, "ko");
        assert_eq!(
            serde_json::to_value(p).unwrap(),
            serde_json::json!({"language":"ko","theme":"light"})
        );
        let bad: Appearance =
            serde_json::from_value(serde_json::json!({"language":"unknown"})).unwrap();
        assert_eq!(bad.index(), 0);
        assert_eq!(bad.theme, Mode::System);
    }
}
