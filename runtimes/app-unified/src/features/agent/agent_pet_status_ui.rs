use app_agent::{ChatExtensionPetMood, ChatExtensionPetStatus};
use eframe::egui::{self, RichText};

pub(super) fn show(
    ui: &mut egui::Ui,
    theme: app_material::ThemeMode,
    language: crate::language::Language,
    status: &ChatExtensionPetStatus,
) {
    let frame = (ui.ctx().input(|input| input.time) / 0.32).floor() as u64;
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(320));
    let (face, accent, mood_text) = match status.mood {
        ChatExtensionPetMood::Listen => (
            if frame % 25 == 24 { "-.-" } else { "o.o" },
            None,
            crate::language::text(language, "agent_pet_mood_listen"),
        ),
        ChatExtensionPetMood::Think => (
            "-.-",
            None,
            crate::language::text(language, "agent_pet_mood_think"),
        ),
        ChatExtensionPetMood::Speak => (
            if frame % 2 == 0 { "o.o" } else { "oOo" },
            None,
            crate::language::text(language, "agent_pet_mood_speak"),
        ),
        ChatExtensionPetMood::Happy => (
            "^.^",
            None,
            crate::language::text(language, "agent_pet_mood_happy"),
        ),
        ChatExtensionPetMood::Error => (
            ";.;",
            Some(app_material::error()),
            crate::language::text(language, "agent_pet_mood_error"),
        ),
    };
    let animal = match status.animal {
        app_agent::ChatExtensionPetAnimal::Cat => "/\\_/\\",
        app_agent::ChatExtensionPetAnimal::Bunny => "(\\_/) ",
    };

    crate::material_card(ui, theme, |ui| {
        ui.horizontal(|ui| {
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(animal).monospace());
                let face = RichText::new(face).size(22.0);
                ui.label(match accent {
                    Some(color) => face.color(color),
                    None => face,
                });
            });
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.strong(&status.name);
                    ui.weak(if status.auto {
                        crate::language::text(language, "agent_pet_voice_auto")
                    } else {
                        crate::language::text(language, "agent_pet_voice_paused")
                    });
                    ui.weak(mood_text);
                    ui.weak(meter(status, frame));
                });
                if !status.caption.is_empty() {
                    let speaker = if status.speaker_is_user {
                        crate::language::text(language, "agent_pet_speaker_user")
                    } else {
                        status.name.as_str()
                    };
                    ui.label(format!("{speaker} › {}", status.caption));
                }
                let hint = if status.hint.is_empty() {
                    if status.auto {
                        crate::language::text(language, "agent_pet_hint_auto")
                    } else {
                        crate::language::text(language, "agent_pet_hint_paused")
                    }
                } else {
                    &status.hint
                };
                ui.weak(hint);
            });
        });
    });
}

fn meter(status: &ChatExtensionPetStatus, frame: u64) -> &str {
    match status.mood {
        ChatExtensionPetMood::Listen | ChatExtensionPetMood::Speak => {
            if status.meter.is_empty() {
                "·"
            } else {
                &status.meter
            }
        }
        ChatExtensionPetMood::Think => ["·", "· ·", "· · ·"][(frame % 3) as usize],
        ChatExtensionPetMood::Happy => "♡",
        ChatExtensionPetMood::Error => "!",
    }
}
