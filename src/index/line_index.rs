//! Un offset de 64 bits por línea real. Un LF final no crea una línea fantasma.
use crate::io::{
    encoding::{BinaryProbe, Eol, Format},
    mmap_reader::{MmapReader, Window},
};
use memchr::memchr_iter;
use std::{
    io::{self, Error, ErrorKind},
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

const BLOCK: u64 = 4 * 1024 * 1024;
const PREVIEW: u64 = 4096;
const MAX_TEXT: u64 = 32 * 1024 * 1024;

#[derive(Debug)]
pub struct LineIndex {
    pub reader: MmapReader,
    pub format: Format,
    pub eol: Eol,
    pub possible_binary: bool,
    starts: Vec<u64>,
}

impl LineIndex {
    pub fn build(
        reader: MmapReader,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u8),
    ) -> io::Result<Self> {
        let size = reader.size();
        let format = reader.format()?;
        let mut binary = BinaryProbe::new(format);
        let (cr, lf) = format.newline();
        let width = format.unit();
        let shift = usize::from(lf[0] == 0);
        let mut starts = Vec::new();
        let mut pos = format.bom as u64;
        if pos < size {
            starts.push(pos);
        }
        let (mut crlf, mut breaks, mut last_percent) = (0, 0, 0);
        let mut prev_cr = false;
        let mut bytes = Vec::new();
        while pos < size {
            check_cancelled(cancelled)?;
            let end = (pos + BLOCK).min(size);
            reader.read_into(pos..end, &mut bytes)?;
            binary.observe(&bytes, end == size);
            for at in memchr_iter(b'\n', &bytes) {
                let Some(i) = at.checked_sub(shift) else {
                    continue;
                };
                if width == 2 && (i % 2 != 0 || bytes.get(i..i + 2) != Some(lf)) {
                    continue;
                }
                breaks += 1;
                if (i == 0 && prev_cr) || (i >= width && &bytes[i - width..i] == cr) {
                    crlf += 1;
                }
                let next = pos + (i + width) as u64;
                if next < size {
                    if starts.len() == starts.capacity() {
                        starts.try_reserve(1).map_err(Error::other)?;
                    }
                    starts.push(next);
                }
            }
            prev_cr = bytes.ends_with(cr);
            pos = end;
            let percent = (pos as f64 * 100.0 / size as f64) as u8;
            if size > BLOCK && percent != last_percent {
                progress(percent);
                last_percent = percent;
            }
        }
        Ok(Self {
            reader,
            format,
            eol: Eol::predominant(crlf, breaks),
            possible_binary: binary.is_binary(),
            starts,
        })
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    pub fn range(&self, line: usize) -> io::Result<Range<u64>> {
        let start = *self
            .starts
            .get(line)
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Línea fuera de rango"))?;
        Ok(start
            ..self
                .starts
                .get(line + 1)
                .copied()
                .unwrap_or(self.reader.size()))
    }

    pub fn text<'a>(
        &self,
        line: usize,
        window: &'a mut Window,
    ) -> io::Result<std::borrow::Cow<'a, str>> {
        let range = self.range(line)?;
        if range.end - range.start > MAX_TEXT {
            return Err(Error::new(
                ErrorKind::FileTooLarge,
                "Línea de más de 32 MiB para buscar o copiar",
            ));
        }
        Ok(self.format.line(window.slice(&self.reader, range)?))
    }

    pub fn preview(&self, line: usize, window: &mut Window) -> io::Result<String> {
        let range = self.range(line)?;
        if range.end - range.start <= PREVIEW {
            return Ok(self
                .format
                .line(window.slice(&self.reader, range)?)
                .into_owned());
        }
        let bytes = window.slice(&self.reader, range.start..range.start + PREVIEW)?;
        let mut text = self
            .format
            .decode(self.format.prefix(bytes, bytes.len()))
            .into_owned();
        text.push_str(" …");
        Ok(text)
    }
}

pub fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        Err(Error::new(ErrorKind::Interrupted, "Operación cancelada"))
    } else {
        Ok(())
    }
}
