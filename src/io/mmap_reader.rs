//! Ventanas acotadas sobre un archivo compartido, sin vistas persistentes de un log mutable.
use super::encoding::Format;
use std::{
    fs::{File, OpenOptions},
    io::{self, Error, ErrorKind},
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    pub modified: Option<SystemTime>,
}

impl Stamp {
    pub fn from_metadata(meta: &std::fs::Metadata) -> Self {
        Self {
            size: meta.len(),
            modified: meta.modified().ok(),
        }
    }
}

#[derive(Debug)]
pub struct MmapReader {
    generation: u64,
    path: PathBuf,
    file: File,
    stamp: Stamp,
    live: bool,
}

impl MmapReader {
    pub fn open(path: impl AsRef<Path>, live: bool) -> io::Result<Self> {
        let path = path.as_ref().to_owned();
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const SHARE_READ_WRITE_DELETE: u32 = 1 | 2 | 4;
            options.share_mode(SHARE_READ_WRITE_DELETE);
        }
        let file = options.open(&path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(Error::other("La ruta no es un archivo regular"));
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Ok(Self {
            generation: NEXT.fetch_add(1, Ordering::Relaxed),
            path,
            file,
            stamp: Stamp::from_metadata(&meta),
            live,
        })
    }

    pub fn reload(&self) -> io::Result<Self> {
        Self::open(&self.path, self.live)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn stamp(&self) -> Stamp {
        self.stamp
    }
    pub fn size(&self) -> u64 {
        self.stamp.size
    }

    pub fn format(&self) -> io::Result<Format> {
        let sample = self.read(0..self.size().min(64 * 1024))?;
        Ok(Format::detect(&sample))
    }

    pub fn read(&self, range: Range<u64>) -> io::Result<Vec<u8>> {
        let mut buffer = Vec::new();
        self.read_into(range, &mut buffer)?;
        Ok(buffer)
    }

    pub fn read_into(&self, range: Range<u64>, buffer: &mut Vec<u8>) -> io::Result<()> {
        let len = checked_len(&range, self.size())?;
        if len == 0 {
            buffer.clear();
            return Ok(());
        }
        buffer
            .try_reserve(len.saturating_sub(buffer.len()))
            .map_err(Error::other)?;
        buffer.resize(len, 0);

        #[cfg(windows)]
        if !self.live {
            // Windows impide truncar mientras existe la vista. Soltarla en cuanto
            // se copie el bloque. No crear &[u8] sobre memoria que otro proceso escribe.
            let map = memmap2::MmapOptions::new()
                .offset(range.start)
                .len(len)
                .map_raw_read_only(&self.file)?;
            if self.file.metadata()?.len() < range.end {
                return Err(changed());
            }
            // SAFETY: la vista de solo lectura mantiene los len bytes mapeados
            // hasta el final de la copia y el destino es una asignación independiente.
            unsafe {
                std::ptr::copy_nonoverlapping(map.as_ptr(), buffer.as_mut_ptr(), len);
            }
            return Ok(());
        }

        // En Tail no impedir ni brevemente SetEndOfFile. En Unix un mapa de un
        // archivo truncado puede causar SIGBUS, por lo que se usa pread también.
        let mut pos = 0;
        while pos < len {
            #[cfg(windows)]
            let n = std::os::windows::fs::FileExt::seek_read(
                &self.file,
                &mut buffer[pos..],
                range.start + pos as u64,
            )?;
            #[cfg(unix)]
            let n = std::os::unix::fs::FileExt::read_at(
                &self.file,
                &mut buffer[pos..],
                range.start + pos as u64,
            )?;
            if n == 0 {
                return Err(changed());
            }
            pos += n;
        }
        Ok(())
    }
}

fn changed() -> Error {
    Error::new(
        ErrorKind::UnexpectedEof,
        "El archivo cambió durante la lectura",
    )
}

fn checked_len(range: &Range<u64>, size: u64) -> io::Result<usize> {
    if range.end > size {
        return Err(changed());
    }
    range
        .end
        .checked_sub(range.start)
        .and_then(|n| n.try_into().ok())
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Rango inválido"))
}

/// Caché local a cada tarea. Muchas líneas cortas comparten la misma lectura.
#[derive(Default)]
pub struct Window {
    generation: u64,
    start: u64,
    bytes: Vec<u8>,
}

impl Window {
    pub fn slice(&mut self, reader: &MmapReader, range: Range<u64>) -> io::Result<&[u8]> {
        let len = checked_len(&range, reader.size())?;
        if self.generation != reader.generation
            || range.start < self.start
            || range.end > self.start + self.bytes.len() as u64
        {
            // Ni una reapertura de la misma ruta ni una lectura fallida pueden reutilizar datos.
            self.generation = 0;
            self.start = range.start;
            let end = range
                .end
                .max(self.start.saturating_add(256 * 1024))
                .min(reader.size());
            reader.read_into(self.start..end, &mut self.bytes)?;
            self.generation = reader.generation;
        }
        let pos = (range.start - self.start) as usize;
        self.bytes.get(pos..pos + len).ok_or_else(changed)
    }
}
