//! Only compiled for screenshot fixtures. No capture device or script file.
use super::*;

pub fn sample_view() -> bool {
    matches!(
        std::env::var("STUDIO_VIEW").as_deref(),
        Ok("script" | "reader" | "mirror" | "armed" | "blank-script")
    )
}

pub fn sample(ctx: &Context) -> Box<dyn eframe::App> {
    crate::style::setup(ctx);
    let view = std::env::var("STUDIO_VIEW").unwrap_or_default();
    let mut sample = Prompter::default();
    if view != "blank-script" {
        sample.script.text = "Thanks for joining me today. Let’s make our first recording together.\n\nBefore we start, move this window just below your camera. Look at the lens, take a breath, and speak at your own pace.\n\nYou can pause at any time. When you’re ready, pick up right where you left off.".into();
        sample.script.changed(true);
        sample.play.follow = view == "armed" || view == "script";
        if view != "script" {
            sample.reading = true;
            sample.mirror = view == "mirror";
            sample.play.position = 12.;
        }
    }
    Box::new(Sample(sample))
}

struct Sample(Prompter);

impl eframe::App for Sample {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.0.panel(ctx, false, false, true);
    }
}
