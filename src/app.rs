use crate::{
    task::{Result, Task},
    ui::{self, search_bar::SearchBar, status_bar, tab_bar, virtual_view::View},
};
use eframe::egui::{self, Context, Key, Modifiers, Ui};
use logpeek::{
    highlight::syntax::Syntax,
    index::line_index::LineIndex,
    io::{
        mmap_reader::{MmapReader, Window},
        tail_watcher::TailWatcher,
    },
};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
};

enum Loading {
    Progress(u8),
    Ready(Arc<LineIndex>),
}

type Watch = (TailWatcher, mpsc::Receiver<Result<()>>);

pub struct Tab {
    id: u64,
    pub path: PathBuf,
    pub index: Option<Arc<LineIndex>>,
    pub progress: Option<u8>,
    pub search: SearchBar,
    pub view: View,
    pub highlight: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    load: Option<Task<Loading>>,
    watch: Option<Watch>,
    dirty: bool,
    copy: Option<Task<String>>,
}

impl Tab {
    fn new(ctx: &Context, id: u64, path: PathBuf) -> Self {
        let mut tab = Self {
            id,
            path,
            index: None,
            progress: None,
            search: SearchBar::default(),
            view: View::default(),
            highlight: true,
            error: None,
            notice: None,
            load: None,
            watch: None,
            dirty: false,
            copy: None,
        };
        tab.load(ctx);
        tab
    }

    pub fn tail_on(&self) -> bool {
        self.watch.is_some()
    }

    fn load(&mut self, ctx: &Context) {
        self.dirty = false;
        self.error = None;
        self.notice = None;
        let path = self.path.clone();
        let live = self.tail_on();
        match Task::start(ctx, "índice", move |cancel, send| {
            let reader = MmapReader::open(path, live).map_err(|e| e.to_string())?;
            let index = LineIndex::build(reader, cancel, |n| send(Loading::Progress(n)))
                .map_err(|e| e.to_string())?;
            Ok(Loading::Ready(Arc::new(index)))
        }) {
            Ok(task) => {
                self.load = Some(task);
                self.progress = Some(0);
            }
            Err(e) => {
                self.error = Some(e);
                self.progress = None;
            }
        }
    }

    fn toggle_tail(&mut self, ctx: &Context) -> Result<()> {
        if self.watch.take().is_some() {
            self.dirty = false;
            return Ok(());
        }
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let stamp = self.index.as_ref().map(|idx| idx.reader.stamp());
        let watcher = TailWatcher::start(self.path.clone(), stamp, move |event| {
            if tx
                .send(event.map(|_| ()).map_err(|e| e.to_string()))
                .is_ok()
            {
                wake.request_repaint();
            }
        })
        .map_err(|e| e.to_string())?;
        self.watch = Some((watcher, rx));
        self.load(ctx);
        Ok(())
    }

    fn poll(&mut self, ctx: &Context) {
        if let Some((_, rx)) = &self.watch {
            for event in rx.try_iter() {
                match event {
                    Ok(()) => self.dirty = true,
                    Err(e) => self.error = Some(e),
                }
            }
        }
        while let Some(event) = self.load.as_ref().and_then(Task::poll) {
            match event {
                Ok(Loading::Progress(n)) => self.progress = Some(n),
                result => {
                    self.load = None;
                    self.progress = None;
                    match result {
                        Ok(Loading::Ready(index)) => {
                            let follow = self.tail_on();
                            if let Some(old) = &self.index
                                && index.reader.size() < old.reader.size()
                            {
                                self.notice = Some("Archivo truncado · índice actualizado".into());
                            }
                            self.view = View::default();
                            if follow && !index.is_empty() {
                                self.view.go(index.len() - 1, index.len() - 1);
                            }
                            self.search
                                .restart(ctx, Some(&index), &mut self.view, follow);
                            self.index = Some(index);
                        }
                        Err(e) => self.error = Some(e),
                        _ => {}
                    }
                }
            }
        }
        // Agrupar los cambios mientras haya un índice o una búsqueda en curso.
        if self.dirty && self.load.is_none() && !self.search.searching() {
            self.load(ctx);
        }
        self.search.poll(&mut self.view);
        if let Some(result) = self.copy.as_ref().and_then(Task::poll) {
            self.copy = None;
            match result {
                Ok(message) => self.notice = Some(message),
                Err(e) => self.error = Some(e),
            }
        }
    }

    fn jump(&mut self, line: usize) -> Result<()> {
        if self.index.as_ref().is_none_or(|idx| line >= idx.len()) {
            return Err("Número de línea fuera de rango".into());
        }
        let row = if self.search.filtered() {
            self.search
                .hits
                .binary_search(&line)
                .map_err(|_| "La línea está oculta por el filtro")?
        } else {
            line
        };
        self.view.go(line, row);
        if let Ok(n) = self.search.hits.binary_search(&line) {
            self.search.current = n;
        }
        Ok(())
    }

    fn copy(&mut self, ctx: &Context, path: bool) -> Result<()> {
        let filename = self.path.to_string_lossy().into_owned();
        let lines = if path {
            None
        } else {
            let index = self.index.clone().ok_or("Sin archivo")?;
            let (lo, hi) = self
                .view
                .selected()
                .ok_or("Selecciona una línea para copiar")?;
            let rows = self.search.selected_rows(lo, hi)?;
            if rows.is_empty() {
                return Err("Selecciona una línea visible".into());
            }
            Some((index, rows))
        };
        self.copy = Some(Task::start(ctx, "copiar", move |cancel, _| {
            let (text, message) = if let Some((index, rows)) = lines {
                let mut window = Window::default();
                let mut output = String::new();
                for (j, i) in rows.iter().enumerate() {
                    logpeek::index::line_index::check_cancelled(cancel)
                        .map_err(|e| e.to_string())?;
                    let text = index.text(*i, &mut window).map_err(|e| e.to_string())?;
                    if output.len() + text.len() > 32 * 1024 * 1024 {
                        return Err("Selección de más de 32 MiB".into());
                    }
                    if j != 0 {
                        output.push_str("\r\n");
                    }
                    output.push_str(&text);
                }
                (output, format!("Copiadas {} líneas", rows.len()))
            } else {
                (filename, "Ruta copiada".into())
            };
            arboard::Clipboard::new()
                .and_then(|mut clipboard| clipboard.set_text(text))
                .map_err(|e| e.to_string())?;
            Ok(message)
        })?);
        Ok(())
    }
}

pub enum Command {
    Open,
    Switch(usize),
    Close(usize),
    Find,
    Tail,
    Syntax,
    Go,
    Step(bool),
    Edge(bool),
    Copy(bool),
    Escape,
}

#[derive(Default)]
pub struct LogPeek {
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    reveal: bool,
    goto: Option<String>,
}

impl LogPeek {
    pub fn new(ctx: &Context, paths: impl Iterator<Item = PathBuf>) -> Self {
        ui::style(ctx);
        let mut app = Self::default();
        for path in paths {
            app.open(ctx, path);
        }
        app
    }

    fn open(&mut self, ctx: &Context, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        self.next_id += 1;
        self.active = self.tabs.len();
        self.tabs.push(Tab::new(ctx, self.next_id, path));
        self.reveal = true;
        self.goto = None;
    }

    fn shortcut(&self, ctx: &Context) -> Option<Command> {
        if self.goto.is_some() {
            return None;
        }
        let editing = ctx.egui_wants_keyboard_input();
        ctx.input_mut(|i| {
            let ctrl = Modifiers::CTRL;
            if i.consume_key(ctrl, Key::O) {
                return Some(Command::Open);
            }
            if self.tabs.is_empty() {
                return None;
            }
            if i.consume_key(ctrl, Key::W) {
                return Some(Command::Close(self.active));
            }
            if i.consume_key(ctrl, Key::F) {
                return Some(Command::Find);
            }
            if i.consume_key(ctrl, Key::G) {
                return Some(Command::Go);
            }
            if i.consume_key(Modifiers::ALT, Key::T) {
                return Some(Command::Tail);
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                return Some(Command::Escape);
            }
            if i.consume_key(ctrl | Modifiers::SHIFT, Key::C) {
                return Some(Command::Copy(true));
            }
            if !editing && (i.consume_key(ctrl, Key::C) || i.events.contains(&egui::Event::Copy)) {
                return Some(Command::Copy(false));
            }
            for key in [Key::F3, Key::Enter] {
                if i.consume_key(Modifiers::SHIFT, key) {
                    return Some(Command::Step(true));
                }
                if i.consume_key(Modifiers::NONE, key) {
                    return Some(Command::Step(false));
                }
            }
            for key in [Key::Home, Key::End] {
                if i.consume_key(ctrl, key) || (!editing && i.consume_key(Modifiers::NONE, key)) {
                    return Some(Command::Edge(key == Key::End));
                }
            }
            None
        })
    }

    fn command(&mut self, ctx: &Context, command: Command) {
        match command {
            Command::Open => {
                let files = rfd::FileDialog::new()
                    .add_filter("Todos los archivos", &["*"])
                    .add_filter(
                        "Logs y configuración",
                        &[
                            "log", "txt", "json", "toml", "yaml", "yml", "ini", "env", "xml",
                            "cfg", "conf", "previous", "old", "out", "trace", "bak", "err",
                            "stdout", "stderr",
                        ],
                    )
                    .pick_files();
                for file in files.into_iter().flatten() {
                    self.open(ctx, file);
                }
            }
            Command::Close(i) => {
                if i >= self.tabs.len() {
                    return;
                }
                self.tabs.remove(i);
                if i < self.active || self.active == self.tabs.len() {
                    self.active = self.active.saturating_sub(1);
                }
                self.reveal = true;
            }
            Command::Switch(i) => {
                self.active = i;
                self.reveal = true;
            }
            _ => {
                let Some(tab) = self.tabs.get_mut(self.active) else {
                    return;
                };
                tab.notice = None;
                let result = match command {
                    Command::Find => {
                        tab.search.open = true;
                        tab.search.focus = true;
                        Ok(())
                    }
                    Command::Go => {
                        self.goto = Some(String::new());
                        Ok(())
                    }
                    Command::Tail => tab.toggle_tail(ctx),
                    Command::Syntax => {
                        tab.highlight = !tab.highlight;
                        tab.view.invalidate();
                        Ok(())
                    }
                    Command::Step(prev) => {
                        tab.search.step(prev, &mut tab.view);
                        Ok(())
                    }
                    Command::Copy(path) => tab.copy(ctx, path),
                    Command::Escape => {
                        tab.search.close(&mut tab.view);
                        Ok(())
                    }
                    Command::Edge(end) => {
                        let line = if tab.search.filtered() {
                            if end {
                                tab.search.hits.last()
                            } else {
                                tab.search.hits.first()
                            }
                            .copied()
                        } else {
                            tab.index
                                .as_ref()
                                .filter(|idx| !idx.is_empty())
                                .map(|idx| if end { idx.len() - 1 } else { 0 })
                        };
                        if let Some(line) = line {
                            tab.jump(line)
                        } else {
                            Ok(())
                        }
                    }
                    _ => Ok(()),
                };
                if let Err(e) = result {
                    tab.error = Some(e);
                } else if tab.index.is_some() {
                    tab.error = None;
                }
            }
        }
    }

    fn go_dialog(&mut self, ctx: &Context) {
        let (Some(input), Some(tab)) = (&mut self.goto, self.tabs.get_mut(self.active)) else {
            return;
        };
        let mut submit = false;
        let dialog = egui::Modal::new(egui::Id::unique("go")).show(ctx, |ui| {
            ui.heading("Ir a línea");
            ui.horizontal(|ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(input)
                        .char_limit(20)
                        .desired_width(180.0),
                );
                edit.request_focus();
                submit = ui.button("Ir").clicked() || ui.input(|i| i.key_pressed(Key::Enter));
                if ui.button("Cancelar").clicked() {
                    ui.close();
                }
            });
        });
        if submit {
            let result = input
                .trim()
                .parse::<usize>()
                .ok()
                .and_then(|i| i.checked_sub(1))
                .ok_or_else(|| "Escribe un número de línea positivo".to_owned())
                .and_then(|n| tab.jump(n));
            tab.error = result.err();
        }
        if submit || dialog.should_close() {
            self.goto = None;
        }
    }

    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        for tab in &mut self.tabs {
            tab.poll(&ctx);
        }
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        for path in dropped.into_iter().map(|f| f.path().to_owned()) {
            self.open(&ctx, path);
        }
        if let Some(command) = self.shortcut(&ctx) {
            self.command(&ctx, command);
        }
        if let Some(command) = tab_bar::show(
            ui,
            &self.tabs,
            self.active,
            std::mem::take(&mut self.reveal),
        ) {
            self.command(&ctx, command);
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.search
                .show(ui, tab.id, tab.index.as_ref(), &mut tab.view);
        }
        status_bar::show(ui, self.tabs.get(self.active));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(ui::BG))
            .show(ui, |ui| {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    if let Some(index) = &tab.index {
                        let syntax = if tab.highlight && !index.possible_binary {
                            Syntax::for_path(&tab.path)
                        } else {
                            Syntax::Plain
                        };
                        tab.view.show(ui, index, &mut tab.search, syntax);
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.colored_label(
                                ui::MUTED,
                                if tab.load.is_some() {
                                    "Leyendo archivo…"
                                } else {
                                    "No se pudo abrir el archivo"
                                },
                            );
                        });
                    }
                } else if tab_bar::empty(ui) {
                    self.command(&ctx, Command::Open);
                }
            });
        self.go_dialog(&ctx);
    }
}

impl eframe::App for LogPeek {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, RawInput, Rect, pos2, vec2};
    use std::time::{Duration, Instant};

    fn frame(ctx: &Context, app: &mut LogPeek, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 500.))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.draw(ui));
        out.textures_delta.clear();
        out
    }

    fn press(ctx: &Context, app: &mut LogPeek, key: Key, modifiers: Modifiers) {
        frame(
            ctx,
            app,
            vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers,
            }],
        );
    }

    #[derive(Debug)]
    struct DroppedPath(PathBuf);

    impl egui::DroppedFile for DroppedPath {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>> {
            panic!("El visor debe abrir la ruta sin cargar el archivo completo")
        }
    }

    fn rendered_text(ctx: &Context, app: &mut LogPeek, expected: &str) -> egui::text::LayoutJob {
        let start = Instant::now();
        loop {
            let out = frame(ctx, app, vec![]);
            for shape in out.shapes {
                if let egui::Shape::Text(text) = shape.shape
                    && text.galley.text() == expected
                {
                    return (*text.galley.job).clone();
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "No se dibujó {expected}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn dropped_files_show_binary_warning_and_switchable_log_colors() {
        const STEAM: &str = "[2026-10-07 17:33:25] UpdatesJob: finished OK, apps updated 0 (0 KB)";
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let steam = dir.join("cef_log.previous.txt");
        let binary = dir.join("sin_extension");
        std::fs::write(&steam, format!("\n\n{STEAM}\n")).unwrap();
        std::fs::write(&binary, [0; 2048]).unwrap();
        let ctx = Context::default();
        let mut app = LogPeek::new(&ctx, std::iter::empty());
        let input = RawInput {
            dropped_files: vec![
                Arc::new(DroppedPath(steam.clone())),
                Arc::new(DroppedPath(binary.clone())),
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.draw(ui));
        out.textures_delta.clear();
        assert_eq!(app.tabs.len(), 2);
        rendered_text(
            &ctx,
            &mut app,
            "Posible archivo binario — puede no ser legible",
        );
        app.command(&ctx, Command::Switch(0));
        let colored = rendered_text(&ctx, &mut app, STEAM);
        assert!(
            colored
                .sections
                .iter()
                .filter(|s| s.format.color != ui::TEXT)
                .count()
                >= 3
        );
        app.command(&ctx, Command::Syntax);
        let plain = rendered_text(&ctx, &mut app, STEAM);
        assert!(plain.sections.iter().all(|s| s.format.color == ui::TEXT));
        drop(app);
        std::fs::remove_file(binary).unwrap();
        std::fs::remove_file(steam).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn tabs_search_navigation_and_idle() {
        let ctx = Context::default();
        let mut app = LogPeek::new(
            &ctx,
            ["Cargo.toml", "src/main.rs"].into_iter().map(PathBuf::from),
        );
        let start = Instant::now();
        while app.tabs.iter().any(|t| t.load.is_some()) {
            frame(&ctx, &mut app, vec![]);
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        press(&ctx, &mut app, Key::W, ctrl);
        assert_eq!(app.tabs.len(), 1);
        press(&ctx, &mut app, Key::End, ctrl);
        assert_eq!(
            app.tabs[0].view.selection,
            Some(app.tabs[0].index.as_ref().unwrap().len() - 1)
        );
        press(&ctx, &mut app, Key::Home, Modifiers::NONE);
        assert_eq!(app.tabs[0].view.selection, Some(0));
        press(&ctx, &mut app, Key::F, ctrl);
        frame(&ctx, &mut app, vec![Event::Text("version".into())]);
        while app.tabs[0].search.searching() {
            frame(&ctx, &mut app, vec![]);
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        assert!(app.tabs[0].search.hits.len() >= 2);
        press(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        assert_eq!(app.tabs[0].search.current, 1);
        press(&ctx, &mut app, Key::F3, Modifiers::SHIFT);
        assert_eq!(app.tabs[0].search.current, 0);
        press(&ctx, &mut app, Key::Enter, Modifiers::SHIFT);
        assert_eq!(
            app.tabs[0].search.current,
            app.tabs[0].search.hits.len() - 1
        );
        press(&ctx, &mut app, Key::F3, Modifiers::NONE);
        assert_eq!(app.tabs[0].search.current, 0);
        press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(!app.tabs[0].search.open);
        press(&ctx, &mut app, Key::G, ctrl);
        frame(&ctx, &mut app, vec![Event::Text("2".into())]);
        press(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        assert_eq!(app.tabs[0].view.selection, Some(1));
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(10));
            frame(&ctx, &mut app, vec![]);
        }
        let out = frame(&ctx, &mut app, vec![]);
        assert!(
            out.viewport_output
                .values()
                .all(|v| v.repaint_delay == Duration::MAX)
        );
    }
}
