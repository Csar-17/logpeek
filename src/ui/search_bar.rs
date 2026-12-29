use super::{ACCENT, MUTED, WARNING, frame, virtual_view::View};
use crate::task::{Result, Task};
use eframe::egui::{self, Context, RichText, Ui};
use logpeek::index::{
    filter::Level,
    line_index::LineIndex,
    search::{Matcher, Query},
};
use std::sync::Arc;

enum Update {
    Compiled(Matcher),
    Batch(Vec<usize>),
    Done(usize),
}

#[derive(Default)]
pub struct SearchBar {
    pub open: bool,
    pub focus: bool,
    pub query: Query,
    pub filter: bool,
    pub hits: Vec<usize>,
    pub current: usize,
    pub matcher: Option<Matcher>,
    task: Option<Task<Update>>,
    pub error: Option<String>,
    follow: bool,
}

impl SearchBar {
    pub fn filtered(&self) -> bool {
        self.query.levels.active() || (self.filter && !self.query.text.is_empty())
    }

    pub fn searching(&self) -> bool {
        self.task.is_some()
    }

    pub fn restart(
        &mut self,
        ctx: &Context,
        index: Option<&Arc<LineIndex>>,
        view: &mut View,
        follow: bool,
    ) {
        self.task = None;
        self.error = None;
        self.matcher = None;
        self.hits = Vec::new();
        self.current = 0;
        self.follow = follow;
        view.invalidate();
        if let Some(index) = index
            && self.query.active()
        {
            let index = index.clone();
            let query = self.query.clone();
            match Task::start(ctx, "buscar", move |cancel, send| {
                let matcher = Matcher::compile(&query).map_err(|e| {
                    format!(
                        "Regex · {}",
                        e.to_string().lines().last().unwrap_or("Patrón inválido")
                    )
                })?;
                send(Update::Compiled(matcher.clone()));
                let skipped = matcher
                    .scan(&index, cancel, |batch| send(Update::Batch(batch)))
                    .map_err(|e| e.to_string())?;
                Ok(Update::Done(skipped))
            }) {
                Ok(task) => self.task = Some(task),
                Err(e) => self.error = Some(e),
            }
        }
    }

    pub fn poll(&mut self, view: &mut View) {
        while let Some(event) = self.task.as_ref().and_then(Task::poll) {
            match event {
                Ok(Update::Compiled(matcher)) => {
                    self.matcher = Some(matcher);
                    view.invalidate();
                }
                Ok(Update::Batch(batch)) => {
                    let first = self.hits.is_empty();
                    self.hits.extend(batch);
                    if first || self.follow {
                        self.current = if self.follow { self.hits.len() - 1 } else { 0 };
                        self.jump(view);
                    }
                }
                Ok(Update::Done(skipped)) => {
                    self.task = None;
                    if skipped != 0 {
                        self.error =
                            Some(format!("Se omitieron {skipped} líneas de más de 32 MiB"));
                    }
                }
                Err(e) => {
                    self.error = Some(e);
                    self.task = None;
                }
            }
        }
    }

    fn jump(&self, view: &mut View) {
        if let Some(&line) = self.hits.get(self.current) {
            view.go(line, if self.filtered() { self.current } else { line });
        }
    }

    pub fn step(&mut self, previous: bool, view: &mut View) {
        let count = self.hits.len();
        if count == 0 {
            return;
        }
        self.follow = false;
        self.current = (self.current + if previous { count - 1 } else { 1 }) % count;
        self.jump(view);
    }

    pub fn close(&mut self, view: &mut View) {
        *self = Self::default();
        view.invalidate();
        if let Some(line) = view.selection {
            view.go(line, line);
        }
    }

    pub fn show(&mut self, ui: &mut Ui, id: u64, index: Option<&Arc<LineIndex>>, view: &mut View) {
        if !self.open {
            return;
        }
        let old = self.query.clone();
        let filter = self.filter;
        let mut close = false;
        egui::Panel::top("search").frame(frame()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut self.query.text)
                        .id(egui::Id::unique(("query", id)))
                        .hint_text("Buscar en este archivo")
                        .char_limit(8192)
                        .desired_width((ui.available_width() - 580.0).clamp(140.0, 480.0)),
                );
                if std::mem::take(&mut self.focus) {
                    input.request_focus();
                }
                let count = self.hits.len();
                let pos = if count == 0 { 0 } else { self.current + 1 };
                ui.label(
                    RichText::new(format!("{pos} / {count}"))
                        .monospace()
                        .color(MUTED),
                );
                for (prev, hint) in [(true, "Anterior · Shift+F3"), (false, "Siguiente · F3")] {
                    let button = ui
                        .add_sized([26.0, 25.0], egui::Button::new(""))
                        .on_hover_text(hint);
                    let direction = egui::vec2(0.0, if prev { -13.0 } else { 13.0 });
                    let stroke = egui::Stroke::new(
                        1.6,
                        if button.hovered() {
                            ACCENT
                        } else {
                            super::TEXT
                        },
                    );
                    ui.painter()
                        .arrow(button.rect.center() - direction * 0.5, direction, stroke);
                    if button.clicked() {
                        self.step(prev, view);
                    }
                }
                ui.toggle_value(&mut self.query.case_sensitive, "Aa")
                    .on_hover_text("Distinguir mayúsculas");
                ui.toggle_value(&mut self.query.regex, ".*")
                    .on_hover_text("Expresión regular");
                ui.toggle_value(&mut self.filter, "Filtrar")
                    .on_hover_text("Mostrar solo las líneas coincidentes");
                ui.separator();
                for level in Level::ALL {
                    let selected = self.query.levels.contains(level);
                    let color = match level {
                        Level::Error => egui::Color32::from_rgb(255, 132, 136),
                        Level::Warn => WARNING,
                        Level::Info => ACCENT,
                        Level::Debug => MUTED,
                    };
                    if ui
                        .selectable_label(
                            selected,
                            RichText::new(level.name()).color(color).size(12.0).strong(),
                        )
                        .clicked()
                    {
                        self.query.levels.toggle(level);
                    }
                }
                close = ui
                    .button("×")
                    .on_hover_text("Cerrar búsqueda · Esc")
                    .clicked();
            });
        });
        if close {
            self.close(view);
        } else if self.query != old {
            self.restart(ui.ctx(), index, view, false);
        } else if filter != self.filter {
            self.jump(view);
        }
    }

    pub fn selected_rows(&self, lo: usize, hi: usize) -> Result<Vec<usize>> {
        if self.filtered() {
            let selected = &self.hits
                [self.hits.partition_point(|&n| n < lo)..self.hits.partition_point(|&n| n <= hi)];
            if selected.len() > 100_000 {
                return Err("Selecciona hasta 100 000 líneas".into());
            }
            Ok(selected.to_vec())
        } else if hi - lo < 100_000 {
            Ok((lo..=hi).collect())
        } else {
            Err("Selecciona hasta 100 000 líneas".into())
        }
    }
}
