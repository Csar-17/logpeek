use super::{ACCENT, BG, MUTED, PANEL, TEXT, frame};
use crate::app::{Command, Tab};
use eframe::egui::{self, Align, Button, Layout, RichText, Ui, vec2};

pub fn show(ui: &mut Ui, tabs: &[Tab], active: usize, reveal: bool) -> Option<Command> {
    let mut command = None;
    egui::Panel::top("tabs").frame(frame()).show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui
                .add(Button::new(RichText::new("+  Abrir").strong().color(BG)).fill(ACCENT))
                .on_hover_text("Abrir archivos · Ctrl+O")
                .clicked()
            {
                command = Some(Command::Open);
            }
            let Some(current) = tabs.get(active) else {
                return;
            };
            ui.separator();
            let area = vec2((ui.available_width() - 258.0).max(90.0), 29.0);
            ui.allocate_ui_with_layout(area, Layout::left_to_right(Align::Center), |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("files")
                    .max_width(area.x)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for (i, tab) in tabs.iter().enumerate() {
                                let selected = i == active;
                                let name =
                                    tab.path.file_name().unwrap_or_default().to_string_lossy();
                                let mut short: String = name.chars().take(32).collect();
                                if short.len() != name.len() {
                                    short.push('…');
                                }
                                let response = ui
                                    .add(
                                        Button::new(RichText::new(short).color(if selected {
                                            ACCENT
                                        } else {
                                            TEXT
                                        }))
                                        .fill(if selected { BG } else { PANEL }),
                                    )
                                    .on_hover_text(tab.path.display().to_string());
                                if selected && reveal {
                                    response.scroll_to_me(Some(Align::Center));
                                }
                                if response.clicked() {
                                    command = Some(Command::Switch(i));
                                }
                                let close = ui
                                    .add(
                                        Button::new(RichText::new("×").color(MUTED).size(16.0))
                                            .frame(false),
                                    )
                                    .on_hover_text("Cerrar pestaña · Ctrl+W");
                                if response.middle_clicked()
                                    || close.middle_clicked()
                                    || close.clicked()
                                {
                                    command = Some(Command::Close(i));
                                }
                                ui.separator();
                            }
                        });
                    });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .selectable_label(current.tail_on(), "Tail")
                    .on_hover_text("Seguir el final · Alt+T")
                    .clicked()
                {
                    command = Some(Command::Tail);
                }
                if ui
                    .selectable_label(current.highlight, "Sintaxis")
                    .on_hover_text("Resaltar según extensión y contenido")
                    .clicked()
                {
                    command = Some(Command::Syntax);
                }
                if ui
                    .button("Ir a")
                    .on_hover_text("Ir a línea · Ctrl+G")
                    .clicked()
                {
                    command = Some(Command::Go);
                }
                if ui
                    .selectable_label(current.search.open, "Buscar")
                    .on_hover_text("Buscar · Ctrl+F")
                    .clicked()
                {
                    command = Some(Command::Find);
                }
            });
        });
    });
    command
}

pub fn empty(ui: &mut Ui) -> bool {
    let mut open = false;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.5 - 85.0).max(10.0));
        ui.label(RichText::new("LogPeek").size(32.0).strong().color(ACCENT));
        ui.add_space(5.0);
        ui.label(
            RichText::new("Arrastra aquí tus logs o archivos de configuración")
                .size(16.0)
                .color(TEXT),
        );
        ui.add_space(16.0);
        open = ui
            .add(
                Button::new(RichText::new("Abrir archivos    Ctrl+O").strong().color(BG))
                    .min_size(vec2(182.0, 36.0))
                    .fill(ACCENT),
            )
            .clicked();
        ui.add_space(13.0);
        ui.label(
            RichText::new("Solo lectura    ·    Búsqueda local    ·    Tail en vivo").color(MUTED),
        );
    });
    open
}
