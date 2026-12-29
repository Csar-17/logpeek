//! Una espera interrumpible por pestaña activa. Al soltar el observador termina su hilo.
use super::mmap_reader::{MmapReader, Stamp};
use std::{io, path::PathBuf, sync::mpsc, thread, time::Duration};

pub struct TailWatcher {
    _stop: mpsc::Sender<()>,
}

impl TailWatcher {
    pub fn start(
        path: PathBuf,
        initial: Option<Stamp>,
        notify: impl Fn(io::Result<Stamp>) + Send + 'static,
    ) -> io::Result<Self> {
        let (stop, rx) = mpsc::channel();
        thread::Builder::new().name("tail".into()).spawn(move || {
            let mut previous = initial;
            let mut failure = None;
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                rx.recv_timeout(Duration::from_millis(450))
            {
                // Una ruta puede seguir teniendo metadatos aunque exista un bloqueo exclusivo.
                match MmapReader::open(&path, true) {
                    Ok(file) => {
                        let next = file.stamp();
                        if failure.take().is_some() || previous != Some(next) {
                            previous = Some(next);
                            notify(Ok(next));
                        }
                    }
                    Err(err) if failure != Some(err.kind()) => {
                        failure = Some(err.kind());
                        notify(Err(err));
                    }
                    Err(_) => {}
                }
            }
        })?;
        Ok(Self { _stop: stop })
    }
}
