//! Tokenizador sin estado. Los rangos se refieren al UTF-8 ya decodificado de una sola línea.
use crate::index::filter::Level;
use std::{ops::Range, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Auto,
    Plain,
    Log,
    Config,
    Xml,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Level(Level),
    Timestamp,
    Success,
    Component,
    Field,
    Key,
    String,
    Number,
    Boolean,
    Tag,
    Comment,
}

pub type Token = (Range<usize>, Kind);

impl Syntax {
    pub fn for_path(path: &Path) -> Self {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let extension = name.rsplit_once('.').map(|(_, ext)| ext);
        match extension {
            Some("json" | "toml" | "yaml" | "yml" | "ini" | "env" | "cfg" | "conf") => Self::Config,
            Some("xml") => Self::Xml,
            Some("log") => Self::Log,
            _ if name.contains(".log.") => Self::Log,
            _ => Self::Auto,
        }
    }

    /// Examina solo las filas de la vista. Los campos aislados no bastan para
    /// clasificar texto común o fragmentos de configuración como un log.
    pub fn resolve<'a>(self, lines: impl IntoIterator<Item = &'a str>) -> Self {
        if self != Self::Auto {
            return self;
        }
        let is_log = lines
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .any(|line| {
                log_tokens(line).any(|(_, kind)| {
                    matches!(kind, Kind::Timestamp | Kind::Level(_) | Kind::Success)
                })
            });
        if is_log { Self::Log } else { Self::Plain }
    }

    pub fn tokens(self, line: &str) -> Vec<Token> {
        match self {
            Self::Plain => return Vec::new(),
            Self::Log => return log_tokens(line).collect(),
            Self::Auto => return self.resolve([line]).tokens(line),
            Self::Config | Self::Xml => {}
        }
        let mut tokens = Vec::new();
        let bytes = line.as_bytes();
        let mut pos = 0;
        while let Some(&b) = bytes.get(pos) {
            let start = pos;
            let kind = match b {
                b'#' | b';' if self == Self::Config => {
                    pos = bytes.len();
                    Kind::Comment
                }
                b'<' if self == Self::Xml => {
                    pos += 1;
                    while pos < bytes.len()
                        && !bytes[pos].is_ascii_whitespace()
                        && bytes[pos] != b'>'
                    {
                        pos += 1;
                    }
                    if bytes.get(pos) == Some(&b'>') {
                        pos += 1;
                    }
                    Kind::Tag
                }
                b'>' if self == Self::Xml => {
                    pos += 1;
                    Kind::Tag
                }
                b'"' | b'\'' => {
                    pos += 1;
                    while let Some(&next) = bytes.get(pos) {
                        pos += 1;
                        if next == b {
                            break;
                        }
                        if next == b'\\' && pos < bytes.len() {
                            pos += 1;
                        }
                    }
                    if is_key(&line[pos..]) {
                        Kind::Key
                    } else {
                        Kind::String
                    }
                }
                _ if b.is_ascii_alphanumeric() || b"_-+.".contains(&b) || b >= 128 => {
                    pos += bytes[pos..]
                        .iter()
                        .take_while(|c| {
                            c.is_ascii_alphanumeric() || b"_-+.".contains(c) || **c >= 128
                        })
                        .count();
                    let word = &line[start..pos];
                    if is_key(&line[pos..]) {
                        Kind::Key
                    } else if ["true", "false", "null", "yes", "no"]
                        .iter()
                        .any(|s| word.eq_ignore_ascii_case(s))
                    {
                        Kind::Boolean
                    } else if word.parse::<f64>().is_ok() {
                        Kind::Number
                    } else {
                        continue;
                    }
                }
                _ => {
                    pos += 1;
                    continue;
                }
            };
            tokens.push((start..pos, kind));
        }
        tokens
    }
}

/// ISO 8601, fecha y hora separadas por espacio, o solo la hora.
fn timestamp_len(bytes: &[u8]) -> Option<usize> {
    fn digits(bytes: &[u8], mask: &[u8]) -> bool {
        bytes.len() >= mask.len()
            && bytes.iter().zip(mask).all(|(&b, &m)| {
                if m == b'#' {
                    b.is_ascii_digit()
                } else {
                    b == m
                }
            })
    }

    let time = if (digits(bytes, b"####-##-##") || digits(bytes, b"####/##/##"))
        && matches!(bytes.get(10), Some(b' ' | b'T'))
    {
        11
    } else {
        0
    };
    if !digits(&bytes[time..], b"##:##:##") {
        return None;
    }
    let mut end = time + 8;
    if matches!(bytes.get(end), Some(b'.' | b','))
        && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)
    {
        end += 1;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
    }
    if bytes.get(end) == Some(&b'Z') {
        end += 1;
    }
    Some(end)
}

fn log_tokens(line: &str) -> impl Iterator<Item = Token> + '_ {
    let bytes = line.as_bytes();
    let mut pos = 0;
    std::iter::from_fn(move || {
        while let Some(&first) = bytes.get(pos) {
            let mut start = pos;
            let kind = if first.is_ascii_digit()
                && let Some(len) = timestamp_len(&bytes[pos..])
            {
                pos += len;
                Kind::Timestamp
            } else if first.is_ascii_alphanumeric() || first == b'_' || first >= 128 {
                // Mantener cada secuencia UTF-8 completa y no marcar subcadenas como "noERROR".
                while bytes
                    .get(pos)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b >= 128)
                {
                    pos += 1;
                }
                let word = &line[start..pos];
                if let Some(level) = Level::parse(word) {
                    Kind::Level(level)
                } else if word.eq_ignore_ascii_case("OK") {
                    Kind::Success
                } else if bytes.get(pos) == Some(&b'=') {
                    pos += 1;
                    let rest = &line[pos..];
                    let len = field_len(rest);
                    let value = &rest[..len];
                    // Conservar el color propio de "status=FAILED" o "time=17:33:25".
                    if Level::parse(value).is_none()
                        && !value.eq_ignore_ascii_case("OK")
                        && timestamp_len(value.as_bytes()).is_none()
                    {
                        pos += len;
                    }
                    Kind::Field
                } else if bytes.get(pos) == Some(&b':') && first.is_ascii_alphabetic() {
                    pos += 1;
                    Kind::Component
                } else if word.eq_ignore_ascii_case("worker")
                    && bytes.get(pos) == Some(&b'-')
                    && bytes.get(pos + 1).is_some_and(u8::is_ascii_digit)
                {
                    pos += 1;
                    while bytes.get(pos).is_some_and(u8::is_ascii_digit) {
                        pos += 1;
                    }
                    Kind::Component
                } else {
                    continue;
                }
            } else {
                pos += 1;
                continue;
            };
            if start > 0 && bytes[start - 1] == b'[' && bytes.get(pos) == Some(&b']') {
                start -= 1;
                pos += 1;
            }
            return Some((start..pos, kind));
        }
        None
    })
}

fn field_len(rest: &str) -> usize {
    if let Some(quote @ ('"' | '\'')) = rest.chars().next() {
        return rest[1..].find(quote).map_or(rest.len(), |end| end + 2);
    }
    rest.find(|c: char| c.is_whitespace() || ",;[]".contains(c))
        .unwrap_or(rest.len())
}

fn is_key(rest: &str) -> bool {
    rest.trim_start().starts_with([':', '='])
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEAM: &str = "[2026-10-07 17:33:25] UpdatesJob: finished OK, apps updated 0 (0 KB)";

    #[test]
    fn auto_detects_steam_and_rotated_logs_only_with_evidence() {
        for filename in [
            "appinfo_log.txt",
            "cef_log.previous.txt",
            "connection_log_7777.TXT",
            "log.previous",
            "log.old",
            "log.out",
            "log.err",
            "stdout",
            "log.trace",
            "log.bak",
            "log.stderr",
        ] {
            let syntax = Syntax::for_path(Path::new(filename));
            assert_eq!(
                syntax.resolve(["", "   ", "cabecera", STEAM]),
                Syntax::Log,
                "{filename}"
            );
            assert_eq!(
                syntax.resolve(["Texto normal", "worker-00 clave=valor", "noERROR INFORME"]),
                Syntax::Plain
            );
        }
        assert_eq!(Syntax::for_path(Path::new("server.log.1")), Syntax::Log);
        assert_eq!(
            Syntax::for_path(Path::new("app.json")).resolve([STEAM]),
            Syntax::Config
        );
        assert_eq!(Syntax::Plain.resolve([STEAM]), Syntax::Plain);
    }

    #[test]
    fn steam_timestamp_component_and_success() {
        let tokens: Vec<_> = Syntax::for_path(Path::new("appinfo_log.txt"))
            .tokens(STEAM)
            .into_iter()
            .map(|(range, kind)| (&STEAM[range], kind))
            .collect();
        assert_eq!(
            tokens,
            [
                ("[2026-10-07 17:33:25]", Kind::Timestamp),
                ("UpdatesJob:", Kind::Component),
                ("OK", Kind::Success),
            ]
        );
    }

    #[test]
    fn timestamps_and_levels_work_with_and_without_brackets() {
        for time in [
            "2026-10-07 17:33:25",
            "2026-10-07 17:33:25.123",
            "17:33:25.456",
            "2026-10-07T17:33:25Z",
        ] {
            for text in [time.to_owned(), format!("[{time}]")] {
                assert_eq!(
                    Syntax::Auto.tokens(&text),
                    [(0..text.len(), Kind::Timestamp)]
                );
            }
        }
        for (words, kind) in [
            ("ERROR ERR FATAL FAIL FAILED", Kind::Level(Level::Error)),
            ("WARN WARNING", Kind::Level(Level::Warn)),
            ("INFO", Kind::Level(Level::Info)),
            ("TRACE DEBUG", Kind::Level(Level::Debug)),
            ("OK", Kind::Success),
        ] {
            for word in words.split_whitespace() {
                for text in [word.to_owned(), format!("[{word}]")] {
                    assert_eq!(
                        Syntax::Auto.tokens(&text),
                        [(0..text.len(), kind)],
                        "{text}"
                    );
                }
            }
        }
    }

    #[test]
    fn log_fields_are_disjoint_utf8_ranges() {
        let text = "worker-00 tamaño=12.5 ruta=\"C:/á a\" status=FAILED";
        let parts: Vec<_> = Syntax::Log
            .tokens(text)
            .into_iter()
            .map(|(r, k)| (&text[r], k))
            .collect();
        assert_eq!(
            parts,
            [
                ("worker-00", Kind::Component),
                ("tamaño=12.5", Kind::Field),
                ("ruta=\"C:/á a\"", Kind::Field),
                ("status=", Kind::Field),
                ("FAILED", Kind::Level(Level::Error)),
            ]
        );
    }

    #[test]
    fn handles_non_ascii_and_incomplete_lines() {
        let input = r#"{"tamaño": -2.1e+3, "activo": true, "a": "🙌"#;
        let tokens = Syntax::Config.tokens(input);
        assert_eq!(&input[tokens[0].0.clone()], r#""tamaño""#);
        assert_eq!(tokens[1].1, Kind::Number);
        assert_eq!(tokens[3].1, Kind::Boolean);
        assert_eq!(tokens[5].1, Kind::String);
        assert_eq!(Syntax::Xml.tokens("<ñ x=\"1\">")[0].1, Kind::Tag);
        assert_eq!(
            Syntax::Log.tokens("2026-01-01T12:00:00 [ERROR]")[1].1,
            Kind::Level(Level::Error)
        );
        assert_eq!(Syntax::for_path(Path::new(".env")), Syntax::Config);
        assert!(Syntax::Plain.tokens("INFO").is_empty());
    }
}
