//! Coordenadas verticales en f64 para conservar el desplazamiento de un píxel en logs gigantes.
use super::{ACCENT, BG, BORDER, MUTED, PANEL, SELECTED, TEXT, WARNING, search_bar::SearchBar};
use crate::task::{Result, Task};
use eframe::egui::{
    Align2, Color32, FontId, Rect, Sense, TextFormat, Ui, pos2, text::LayoutJob, vec2,
};
use logpeek::{
    highlight::syntax::{Kind, Syntax},
    index::{
        filter::Level,
        line_index::{LineIndex, check_cancelled},
        search::Matcher,
    },
    io::mmap_reader::Window,
};
use std::{collections::HashMap, sync::Arc};

const ROW: f64 = 22.0;
const BAR: f32 = 12.0;
struct Page {
    detected_log: bool,
    rows: Vec<(usize, LayoutJob)>,
}

#[derive(Default)]
pub struct View {
    pub selection: Option<usize>,
    anchor: Option<usize>,
    target: Option<usize>,
    scroll: [f64; 2],
    width: f32,
    rows: HashMap<usize, LayoutJob>,
    detected_log: bool,
    pending: Option<Task<Page>>,
    pub error: Option<String>,
}

impl View {
    pub fn invalidate(&mut self) {
        self.rows.clear();
        self.pending = None;
        self.error = None;
        self.width = 0.0;
    }

    pub fn go(&mut self, line: usize, row: usize) {
        self.anchor = Some(line);
        self.selection = Some(line);
        self.target = Some(row);
    }

    pub fn selected(&self) -> Option<(usize, usize)> {
        let (a, b) = (self.anchor?, self.selection?);
        Some((a.min(b), a.max(b)))
    }

    fn prepare(
        &mut self,
        ui: &Ui,
        index: &Arc<LineIndex>,
        visible: &[usize],
        syntax: Syntax,
        matcher: Option<&Matcher>,
    ) -> Result<()> {
        if let Some(result) = self.pending.as_ref().and_then(Task::poll) {
            self.pending = None;
            let page = result?;
            if page.detected_log {
                // Recalcular las filas ya visibles si el encabezado era texto plano.
                self.detected_log = true;
                self.rows.clear();
            }
            self.rows.extend(page.rows);
        }
        if self.pending.is_some() || visible.is_empty() {
            return Ok(());
        }
        self.rows.retain(|i, _| visible.binary_search(i).is_ok());
        let missing: Vec<_> = visible
            .iter()
            .copied()
            .filter(|i| !self.rows.contains_key(i))
            .collect();
        if !missing.is_empty() {
            let index = index.clone();
            let matcher = matcher.cloned();
            let syntax = if self.detected_log && syntax == Syntax::Auto {
                Syntax::Log
            } else {
                syntax
            };
            self.pending = Some(Task::start(ui.ctx(), "vista", move |cancel, _| {
                let mut window = Window::default();
                let mut lines = Vec::with_capacity(missing.len());
                for i in missing {
                    check_cancelled(cancel).map_err(|e| e.to_string())?;
                    let text = index.preview(i, &mut window).map_err(|e| e.to_string())?;
                    lines.push((i, text));
                }
                let resolved = syntax.resolve(lines.iter().map(|(_, text)| text.as_str()));
                let rows = lines
                    .into_iter()
                    .map(|(i, text)| (i, layout(&text, resolved, matcher.as_ref())))
                    .collect();
                Ok(Page {
                    detected_log: syntax == Syntax::Auto && resolved == Syntax::Log,
                    rows,
                })
            })?);
        }
        Ok(())
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        index: &Arc<LineIndex>,
        search: &mut SearchBar,
        syntax: Syntax,
    ) {
        let count = if search.filtered() {
            search.hits.len()
        } else {
            index.len()
        };
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        let body = Rect::from_min_max(rect.min, rect.max - vec2(BAR, BAR));
        if !body.is_positive() {
            return;
        }
        let painter = ui.painter_at(body);
        if count == 0 {
            let label = if index.is_empty() {
                "Archivo vacío"
            } else if search.searching() {
                "Buscando…"
            } else {
                "Sin coincidencias"
            };
            painter.text(
                body.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(16.0),
                MUTED,
            );
            return;
        }
        let gutter = 26.0 + (index.len().to_string().len().max(4) as f32 * 8.0);
        let left = body.left() + gutter;
        let text_painter =
            painter.with_clip_rect(Rect::from_min_max(pos2(left, body.top()), body.max));
        let height = f64::from(body.height());
        let max_y = (count as f64 * ROW - height).max(0.0);
        let max_x = f64::from((self.width + gutter + 32.0 - body.width()).max(0.0));
        if let Some(target) = self.target.take() {
            self.scroll[1] = (target as f64 + 0.5) * ROW - height / 2.0;
        }
        if response.contains_pointer() {
            let wheel = ui.input(|i| i.smooth_scroll_delta);
            self.scroll[0] -= f64::from(wheel.x);
            self.scroll[1] -= f64::from(wheel.y);
        }
        for (axis, limit) in [max_x, max_y].into_iter().enumerate() {
            self.scroll[axis] = self.scroll[axis].clamp(0.0, limit);
            if limit > 0.0 {
                scrollbar(ui, body, axis, &mut self.scroll[axis], limit);
            }
        }
        let old_width = self.width;
        let [x, y] = self.scroll;
        let first = (y / ROW).floor() as usize;
        let end = (((y + height) / ROW).ceil() as usize).min(count);
        let visible: Vec<_> = (first..end)
            .map(|i| if search.filtered() { search.hits[i] } else { i })
            .collect();
        if self.error.is_none()
            && let Err(err) = self.prepare(ui, index, &visible, syntax, search.matcher.as_ref())
        {
            self.error = Some(err);
        }
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
            && body.contains(pos)
            && let Some(&line) =
                visible.get(((y + f64::from(pos.y - body.top())) / ROW) as usize - first)
        {
            if self.anchor.is_none() || !ui.input(|i| i.modifiers.shift) {
                self.anchor = Some(line);
            }
            self.selection = Some(line);
            if let Ok(n) = search.hits.binary_search(&line) {
                search.current = n;
            }
        }
        painter.rect_filled(
            Rect::from_min_max(body.min, pos2(left, body.bottom())),
            0,
            PANEL,
        );
        let selected = self.selected();
        for (offset, line) in visible.into_iter().enumerate() {
            let top = body.top() + ((first + offset) as f64 * ROW - y) as f32;
            let row = Rect::from_min_size(pos2(body.left(), top), vec2(body.width(), ROW as f32));
            let active = selected.is_some_and(|(a, b)| (a..=b).contains(&line));
            if active {
                painter.rect_filled(row, 0, SELECTED);
                painter.rect_filled(
                    Rect::from_min_size(row.min, vec2(3.0, row.height())),
                    0,
                    ACCENT,
                );
            } else if response.hover_pos().is_some_and(|p| row.contains(p)) {
                painter.rect_filled(row, 0, BORDER);
            }
            painter.text(
                pos2(left - 12.0, row.center().y),
                Align2::RIGHT_CENTER,
                (line + 1).to_string(),
                FontId::monospace(13.0),
                if active { ACCENT } else { MUTED },
            );
            if let Some(job) = self.rows.get(&line) {
                let galley = painter.layout_job(job.clone());
                self.width = self.width.max(galley.size().x);
                text_painter.galley(
                    pos2(
                        left + 12.0 - x as f32,
                        row.center().y - galley.size().y / 2.0,
                    ),
                    galley,
                    TEXT,
                );
            }
        }
        // El ancho depende de la maquetación de las filas recién recibidas.
        if self.width > old_width && self.width + gutter + 32.0 > body.width() {
            ui.ctx().request_repaint();
        }
    }
}

fn scrollbar(ui: &mut Ui, body: Rect, axis: usize, offset: &mut f64, max: f64) {
    let track = if axis == 0 {
        Rect::from_min_size(body.left_bottom(), vec2(body.width(), BAR))
    } else {
        Rect::from_min_size(body.right_top(), vec2(BAR, body.height()))
    };
    let response = ui.interact(
        track,
        ui.scope_id().with(("scroll", axis)),
        Sense::click_and_drag(),
    );
    let extent = track.size()[axis];
    let len = ((extent as f64 / (extent as f64 + max)) as f32 * extent)
        .max(25.0)
        .min(extent);
    let travel = extent - len;
    if travel <= 0.0 {
        return;
    }
    if response.dragged() {
        *offset += f64::from(response.drag_delta()[axis] / travel) * max;
    } else if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        *offset = f64::from((p[axis] - track.min[axis] - len / 2.0) / travel) * max;
    }
    *offset = offset.clamp(0.0, max);
    let mut thumb = track;
    thumb.min[axis] += travel * (*offset / max) as f32;
    thumb.max[axis] = thumb.min[axis] + len;
    ui.painter().rect_filled(track, 0, BG);
    ui.painter().rect_filled(
        thumb.shrink(2.0),
        4,
        if response.hovered() || response.dragged() {
            ACCENT
        } else {
            BORDER
        },
    );
}

fn color(kind: Kind) -> Color32 {
    match kind {
        Kind::Level(Level::Error) => Color32::from_rgb(255, 122, 132),
        Kind::Level(Level::Warn) | Kind::Number => WARNING,
        Kind::Key | Kind::Tag | Kind::Level(Level::Info) => ACCENT,
        Kind::Timestamp => Color32::from_rgb(127, 184, 238),
        Kind::Component => Color32::from_rgb(164, 189, 220),
        Kind::Field => Color32::from_rgb(144, 196, 195),
        Kind::Success => Color32::from_rgb(127, 223, 153),
        Kind::Comment => MUTED,
        Kind::String => Color32::from_rgb(181, 224, 149),
        Kind::Boolean | Kind::Level(Level::Debug) => Color32::from_rgb(191, 162, 255),
    }
}

fn layout(text: &str, syntax: Syntax, matcher: Option<&Matcher>) -> LayoutJob {
    // Fusionar dos listas ordenadas de rangos sin volver a recorrer el texto por coincidencia.
    let mut tokens = syntax.tokens(text).into_iter().peekable();
    let mut spans = matcher
        .map(|m| m.spans(text))
        .unwrap_or_default()
        .into_iter()
        .peekable();
    let mut job = LayoutJob {
        break_on_newline: false,
        ..Default::default()
    };
    let mut pos = 0;
    while pos < text.len() {
        let mut end = text.len();
        let mut format = TextFormat::simple(FontId::monospace(14.0), TEXT);
        if let Some((range, kind)) = tokens.peek() {
            if pos >= range.start {
                end = range.end;
                format.color = color(*kind);
            } else {
                end = range.start;
            }
        }
        if let Some(range) = spans.peek() {
            if pos >= range.start {
                end = end.min(range.end);
                format.background = WARNING;
                format.color = BG;
            } else {
                end = end.min(range.start);
            }
        }
        job.append(&text[pos..end], 0.0, format);
        if tokens.peek().is_some_and(|(r, _)| r.end == end) {
            tokens.next();
        }
        if spans.peek().is_some_and(|r| r.end == end) {
            spans.next();
        }
        pos = end;
    }
    job
}
