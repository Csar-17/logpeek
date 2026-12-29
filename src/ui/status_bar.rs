use super::{ACCENT, MUTED, WARNING, frame};
use crate::app::Tab;
use eframe::egui::{self, RichText, Ui};

fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "B";
    for suffix in ["KiB", "MiB", "GiB", "TiB"] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = suffix;
    }
    if unit == "B" {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {unit}")
    }
}

pub fn show(ui: &mut Ui, tab: Option<&Tab>) {
    egui::Panel::bottom("status").frame(frame()).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("SOLO LECTURA")
                    .size(11.0)
                    .strong()
                    .color(ACCENT),
            );
            let Some(tab) = tab else {
                return;
            };
            ui.separator();
            if let Some(index) = &tab.index {
                let totals = if tab.search.filtered() {
                    format!("{} / {} líneas", tab.search.hits.len(), index.len())
                } else {
                    format!("{} líneas", index.len())
                };
                let line = tab
                    .view
                    .selection
                    .map(|i| (i + 1).to_string())
                    .unwrap_or_else(|| "–".into());
                let details = format!(
                    "{}   ·   {}   ·   {}   ·   {totals}   ·   Ln {line}",
                    index.format.encoding.name(),
                    index.eol.name(),
                    size(index.reader.size())
                );
                ui.label(RichText::new(details).color(MUTED));
                ui.separator();
            }
            let tail = tab.tail_on();
            ui.label(
                RichText::new(if tail { "Tail ON" } else { "Tail OFF" }).color(if tail {
                    ACCENT
                } else {
                    MUTED
                }),
            );
            if tab
                .index
                .as_ref()
                .is_some_and(|index| index.possible_binary)
            {
                ui.colored_label(WARNING, "Posible archivo binario — puede no ser legible");
            }
            if let Some(progress) = tab.progress {
                ui.colored_label(ACCENT, format!("Indexando {progress} %"));
            }
            if tab.search.searching() {
                ui.colored_label(ACCENT, "Buscando…");
            }
            if let Some(message) = tab
                .error
                .as_ref()
                .or(tab.search.error.as_ref())
                .or(tab.view.error.as_ref())
            {
                ui.add(egui::Label::new(RichText::new(message).color(WARNING)).truncate())
                    .on_hover_text(message);
            } else if let Some(notice) = &tab.notice {
                ui.colored_label(ACCENT, notice);
            }
        });
    });
}
