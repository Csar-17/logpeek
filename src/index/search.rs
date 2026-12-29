//! Una coincidencia navegable por línea, con publicación progresiva de lotes.
use super::{
    filter::Levels,
    line_index::{LineIndex, check_cancelled},
};
use crate::io::mmap_reader::Window;
use regex::{Regex, RegexBuilder};
use std::{
    io,
    ops::Range,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub case_sensitive: bool,
    pub regex: bool,
    pub levels: Levels,
}

impl Query {
    pub fn active(&self) -> bool {
        !self.text.is_empty() || self.levels.active()
    }
}

#[derive(Clone, Debug)]
pub struct Matcher {
    pattern: Option<Regex>,
    levels: Levels,
}

impl Matcher {
    pub fn compile(query: &Query) -> Result<Self, regex::Error> {
        let pattern = if query.text.is_empty() {
            None
        } else {
            let source = if query.regex {
                query.text.clone()
            } else {
                regex::escape(&query.text)
            };
            Some(
                RegexBuilder::new(&source)
                    .case_insensitive(!query.case_sensitive)
                    .build()?,
            )
        };
        Ok(Self {
            pattern,
            levels: query.levels,
        })
    }

    pub fn matches(&self, line: &str) -> bool {
        self.levels.accepts(line) && self.pattern.as_ref().is_none_or(|re| re.is_match(line))
    }

    pub fn spans(&self, text: &str) -> Vec<Range<usize>> {
        self.pattern
            .iter()
            .flat_map(|re| re.find_iter(text))
            .filter(|m| !m.is_empty())
            .map(|m| m.range())
            .collect()
    }

    pub fn scan(
        &self,
        index: &LineIndex,
        cancelled: &AtomicBool,
        mut emit: impl FnMut(Vec<usize>),
    ) -> io::Result<usize> {
        let mut window = Window::default();
        let mut batch = Vec::new();
        let mut last = Instant::now();
        let mut skipped = 0;
        for i in 0..index.len() {
            check_cancelled(cancelled)?;
            let text = match index.text(i, &mut window) {
                Err(e) if e.kind() == io::ErrorKind::FileTooLarge => {
                    skipped += 1;
                    continue;
                }
                other => other?,
            };
            if self.matches(&text) {
                batch.push(i);
            }
            if i % 1024 == 0 && !batch.is_empty() && last.elapsed() >= Duration::from_millis(75) {
                emit(std::mem::take(&mut batch));
                last = Instant::now();
            }
        }
        if !batch.is_empty() {
            emit(batch);
        }
        Ok(skipped)
    }
}
