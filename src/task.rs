//! Un canal por ejecución. Sustituir una tarea descarta los resultados antiguos sin esperar al hilo.
use eframe::egui::Context;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

pub type Result<T> = std::result::Result<T, String>;

pub struct Task<T> {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<T>>,
}

impl<T: Send + 'static> Task<T> {
    pub fn start(
        ctx: &Context,
        name: &str,
        work: impl FnOnce(&AtomicBool, &dyn Fn(T)) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let ctx = ctx.clone();
        thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let publish = |event| {
                    if tx.send(event).is_ok() {
                        ctx.request_repaint();
                    }
                };
                let result = work(&flag, &|event| publish(Ok(event)));
                publish(result);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { cancel, rx })
    }

    pub fn poll(&self) -> Option<Result<T>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("La tarea se interrumpió".into())),
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
