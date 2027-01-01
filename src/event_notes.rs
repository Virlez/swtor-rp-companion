use crate::{
    notebook::{EventNote, Notebook},
    theme,
};
use anyhow::Result;
use eframe::egui::{self, RichText};

pub(crate) struct EventNotes {
    saved: Vec<EventNote>,
    draft: EventNote,
    dirty: bool,
    pub(crate) error: Option<String>,
}

impl EventNotes {
    pub(crate) fn load(book: &Notebook) -> Result<Self> {
        let saved = book.event_notes()?;
        Ok(Self {
            draft: saved.first().cloned().unwrap_or_default(),
            saved,
            dirty: false,
            error: None,
        })
    }

    pub(crate) fn save_pending(&mut self, book: &Notebook) -> bool {
        if !self.dirty {
            return true;
        }
        if self.draft.id.is_none()
            && self.draft.title.trim().is_empty()
            && self.draft.body.trim().is_empty()
        {
            self.dirty = false;
            self.error = None;
            return true;
        }
        match book.save_event_note(&self.draft) {
            Ok(note) => {
                self.saved.retain(|saved| saved.id != note.id);
                self.saved.insert(0, note.clone());
                self.draft = note;
                self.dirty = false;
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(error.to_string());
                false
            }
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, book: &Notebook) {
        ui.heading("Notes d’événement");
        let compact = ui.available_height() < 300. || ui.available_width() < 740.;
        if compact {
            let mut next = None;
            ui.horizontal(|ui| {
                if ui.button("Nouvelle note").clicked() {
                    next = Some(EventNote::default());
                }
                egui::ComboBox::from_id_salt("notes_selection")
                    .width(200.)
                    .truncate()
                    .selected_text(if self.draft.title.trim().is_empty() {
                        "Choisir une note"
                    } else {
                        self.draft.title.as_str()
                    })
                    .show_ui(ui, |ui| {
                        for note in &self.saved {
                            if ui
                                .selectable_label(self.draft.id == note.id, &note.title)
                                .clicked()
                                && self.draft.id != note.id
                            {
                                next = Some(note.clone());
                            }
                        }
                    });
            });
            if let Some(note) = next.filter(|_| self.save_pending(book)) {
                self.draft = note;
            }
            self.editor_ui(ui, book, ui.available_height());
        } else {
            ui.label(RichText::new("Tes notes RP, enregistrées sur ce PC.").color(theme::MUTED));
            let height = ui.available_height();
            let list_width = 225.;
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(list_width, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.list_ui(ui, book, list_width, height),
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.editor_ui(ui, book, height),
                );
            });
        }
    }

    fn list_ui(&mut self, ui: &mut egui::Ui, book: &Notebook, width: f32, height: f32) {
        let mut next = None;
        theme::card().inner_margin(12).show(ui, |ui| {
            ui.set_width(width - 26.);
            ui.set_min_height(height - 26.);
            if ui.button("Nouvelle note").clicked() {
                next = Some(EventNote::default());
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((height - 84.).max(50.))
                .show(ui, |ui| {
                    if self.saved.is_empty() {
                        ui.weak("Aucune note enregistrée.");
                    }
                    for note in &self.saved {
                        let selected = self.draft.id == note.id;
                        if ui
                            .add_sized(
                                [ui.available_width(), 31.],
                                egui::Button::new(&note.title).selected(selected).truncate(),
                            )
                            .on_hover_text(&note.title)
                            .clicked()
                            && !selected
                        {
                            next = Some(note.clone());
                        }
                    }
                });
        });
        if let Some(note) = next.filter(|_| self.save_pending(book)) {
            self.draft = note;
        }
    }

    fn editor_ui(&mut self, ui: &mut egui::Ui, book: &Notebook, _height: f32) {
        let width = ui.available_width();
        theme::card().inner_margin(10).show(ui, |ui| {
            ui.set_width((width - 22.).max(0.));
            ui.push_id(self.draft.id, |ui| {
                ui.label("Titre de l’événement");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.draft.title)
                            .hint_text("Nom de l’événement")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    self.dirty = true;
                    self.error = None;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            self.dirty,
                            egui::Button::new(RichText::new("Enregistrer").color(theme::TEAL)),
                        )
                        .clicked()
                    {
                        self.save_pending(book);
                    }
                    if self.dirty && ui.button("Annuler les modifications").clicked() {
                        self.draft = self
                            .saved
                            .iter()
                            .find(|note| note.id == self.draft.id)
                            .cloned()
                            .unwrap_or_default();
                        self.dirty = false;
                        self.error = None;
                    }
                    ui.small(format!("{} / 160", self.draft.title.chars().count()));
                });
                if let Some(error) = &self.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                } else if self.dirty {
                    ui.label(
                        RichText::new("Modifications à enregistrer")
                            .size(12.)
                            .color(theme::MUTED),
                    );
                } else if self.draft.id.is_some() {
                    ui.label(
                        RichText::new("Note enregistrée sur ce PC")
                            .size(12.)
                            .color(theme::TEAL),
                    );
                }
                ui.label("Notes");
                let available = ui.available_height().max(0.);
                egui::ScrollArea::vertical()
                    .max_height(available)
                    .min_scrolled_height(0.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if ui
                            .add_sized(
                                [ui.available_width(), available.max(70.)],
                                egui::TextEdit::multiline(&mut self.draft.body)
                                    .hint_text("Ajoute tes notes ici…")
                                    .desired_width(f32::INFINITY),
                            )
                            .changed()
                        {
                            self.dirty = true;
                            self.error = None;
                        }
                    });
            });
        });
    }
}

#[cfg(test)]
mod ux_tests {
    use super::*;
    #[test]
    fn invalid_event_title_remains_visible_in_short_pane() {
        let dir = tempfile::tempdir().unwrap();
        let db = Notebook::new(dir.path().join("notes.sqlite")).unwrap();
        let mut notes = EventNotes::load(&db).unwrap();
        notes.draft.body = "Sans titre".into();
        notes.dirty = true;
        assert!(!notes.save_pending(&db));
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::Appearance::default());
        let mut visible = false;
        for _ in 0..3 {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(614., 292.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| notes.show(ui, &db));
                },
            );
            visible = out.shapes.iter().any(|s| match &s.shape {
                egui::epaint::Shape::Text(t) => {
                    t.galley.text().contains("titre de 160")
                        && s.clip_rect
                            .expand(1.)
                            .contains_rect(t.visual_bounding_rect())
                }
                _ => false,
            });
        }
        assert!(visible, "validation message clipped");
    }
}
