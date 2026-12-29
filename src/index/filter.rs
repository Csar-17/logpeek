//! Los niveles seleccionados se combinan con OR. La consulta se aplica dentro de esa selección.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

impl Level {
    pub const ALL: [Self; 4] = [Self::Error, Self::Warn, Self::Info, Self::Debug];

    pub fn name(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        let aliases: &[(&str, Self)] = &[
            ("ERR", Self::Error),
            ("FATAL", Self::Error),
            ("FAIL", Self::Error),
            ("FAILED", Self::Error),
            ("WARNING", Self::Warn),
            ("TRACE", Self::Debug),
        ];
        Self::ALL
            .into_iter()
            .find(|level| word.eq_ignore_ascii_case(level.name()))
            .or_else(|| {
                aliases
                    .iter()
                    .find_map(|&(name, level)| word.eq_ignore_ascii_case(name).then_some(level))
            })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Levels(u8);

impl Levels {
    pub fn toggle(&mut self, level: Level) {
        self.0 ^= 1 << level as u8;
    }
    pub fn contains(self, level: Level) -> bool {
        self.0 & (1 << level as u8) != 0
    }
    pub fn active(self) -> bool {
        self.0 != 0
    }

    pub fn accepts(self, text: &str) -> bool {
        !self.active()
            || text
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .filter_map(Level::parse)
                .any(|level| self.contains(level))
    }
}
