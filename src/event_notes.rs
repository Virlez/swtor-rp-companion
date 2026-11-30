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
        ui.weak("Tes notes RP, enregistrées sur ce PC.");
        let height = ui.available_height().max(170.);
        let list_width = if ui.available_width() < 800. {
            175.
        } else {
            225.
        };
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

    fn editor_ui(&mut self, ui: &mut egui::Ui, book: &Notebook, height: f32) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.push_id(self.draft.id, |ui| {
                ui.label("Titre de l’événement");
                let title = ui.add(
                    egui::TextEdit::singleline(&mut self.draft.title)
                        .hint_text("Nom de l’événement")
                        .desired_width(f32::INFINITY),
                );
                ui.label("Notes");
                let body_height = (height - 183.).max(72.);
                let body_changed = egui::ScrollArea::vertical()
                    .max_height(body_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_sized(
                            [ui.available_width(), body_height],
                            egui::TextEdit::multiline(&mut self.draft.body)
                                .hint_text("Ajoute tes notes ici…")
                                .desired_width(f32::INFINITY),
                        )
                        .changed()
                    })
                    .inner;
                if title.changed() || body_changed {
                    self.dirty = true;
                    self.error = None;
                }
            });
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
            });
            if let Some(error) = &self.error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            } else if self.dirty {
                ui.weak("Modifications à enregistrer");
            } else if self.draft.id.is_some() {
                ui.weak("Note enregistrée sur ce PC");
            }
        });
    }
}
