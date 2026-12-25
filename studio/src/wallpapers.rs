//! Artwork is versioned separately from project IDs. Map only packaged
//! filenames. Never rewrite a user path or a saved project to apply a theme.
pub const COLLECTION: &[(&str, &str)] = &[
    ("tahoe-dark.jpg", "mint-current.jpg"),
    ("tahoe-light.jpg", "frostline.jpg"),
    ("bluerays.jpeg", "soundings.png"),
    ("sequoia-blue-orange.jpg", "coral-cut.jpg"),
    ("cityscape.jpg", "after-hours.png"),
    ("wispysky.mp4", "northern-current.mp4"),
    ("midnight-8.jpg", "clean-slate.jpg"),
    ("iridescent-9.jpg", "glass-orchard.png"),
    ("mountaintrees.jpg", "cedar-air.png"),
    ("farmvalley.jpg", "high-desert.png"),
    ("sonoma-evening.jpg", "winter-radio.png"),
    ("energy-17.jpg", "ultraviolet.jpg"),
    ("lemonade.jpeg", "apricot-silk.jpg"),
    ("ipad-17-dark.jpg", "dusk-pool.jpg"),
    ("glassmorphism-4.jpg", "sugar-glass.jpg"),
    ("glassmorphism-3.jpg", "crystal-cove.jpg"),
    ("cherrypop.jpg", "pink-noise.jpg"),
    ("sonoma-light.jpg", "first-light.jpg"),
    ("sonoma-dark.jpg", "blue-hour.jpg"),
    ("sonoma-clouds.jpg", "hazy-walk.jpg"),
    ("sonoma-horizon.jpg", "citrine.jpg"),
    ("wallpaper11.jpg", "linen.jpg"),
    ("wallpaper13.jpg", "monsoon.jpg"),
    ("wallpaper9.jpg", "punch-card.jpg"),
    ("wallpaper2.jpg", "circuit.jpg"),
    ("wallpaper4.jpg", "copper-wire.jpg"),
    ("wallpaper3.jpg", "signal-path.jpg"),
    ("ventura-dark.jpg", "graphite.jpg"),
    ("wallpaper12.jpg", "pistachio.jpg"),
    ("wallpaper1.jpg", "sea-foam.jpg"),
    ("sequoia-blue.jpg", "electric-blue.jpg"),
    ("wallpaper7.jpg", "sun-dial.jpg"),
    ("levels.jpg", "oil-ink.jpg"),
    ("energy-19.jpg", "heatwave.jpg"),
    ("luisdelrio.jpg", "garden.jpg"),
    ("wallpaper15.jpg", "helix.jpg"),
    ("ipad-17-light.jpg", "lilac-echo.jpg"),
    ("wallpaper10.jpg", "blueprint.jpg"),
    ("ventura.jpg", "champagne.jpg"),
];
pub fn filename(saved: &str) -> &str {
    COLLECTION
        .iter()
        .find(|(old, _)| saved.eq_ignore_ascii_case(old))
        .map_or(saved, |(_, name)| *name)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    fn every_previous_background_has_a_unique_replacement() {
        let mut old = BTreeSet::new();
        let mut new = BTreeSet::new();
        assert_eq!(COLLECTION.len(), 39);
        let dir = crate::workspace_root().join("studio/assets/wallpapers");
        for &(previous, current) in COLLECTION {
            assert!(old.insert(previous));
            assert!(new.insert(current));
            assert!(dir.join(current).is_file(), "{current}");
            assert_eq!(filename(previous), current);
            assert_eq!(filename(current), current);
            assert_eq!(previous.ends_with(".mp4"), current.ends_with(".mp4"));
            assert!(crate::bundle::allowed(&format!(
                "resources/wallpapers/{current}"
            )));
        }
        assert!(old.is_disjoint(&new));
        assert_eq!(
            filename("C:/photos/tahoe-light.jpg"),
            "C:/photos/tahoe-light.jpg"
        );
    }
}
