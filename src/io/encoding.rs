//! Detección a partir de una ventana inicial. Los offsets siempre se expresan en bytes.
use encoding_rs::{Decoder, DecoderResult, Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug)]
pub struct Format {
    pub encoding: &'static Encoding,
    pub bom: usize,
}

impl Format {
    pub fn detect(sample: &[u8]) -> Self {
        if let Some((encoding, bom)) = Encoding::for_bom(sample) {
            return Self { encoding, bom };
        }
        // Texto occidental UTF-16 sin BOM tiene ceros alternos.
        let pairs = sample.len() / 2;
        let zeros = |pos: usize| {
            sample
                .as_chunks::<2>()
                .0
                .iter()
                .filter(|p| p[pos] == 0)
                .count()
        };
        let encoding = if pairs >= 4 && zeros(1) > pairs / 2 && zeros(0) < pairs / 8 + 1 {
            UTF_16LE
        } else if pairs >= 4 && zeros(0) > pairs / 2 && zeros(1) < pairs / 8 + 1 {
            UTF_16BE
        } else if std::str::from_utf8(sample).is_err_and(|e| e.error_len().is_some()) {
            WINDOWS_1252
        } else {
            // La muestra puede terminar dentro de una secuencia UTF-8.
            UTF_8
        };
        Self { encoding, bom: 0 }
    }

    pub fn unit(self) -> usize {
        if self.encoding == UTF_16LE || self.encoding == UTF_16BE {
            2
        } else {
            1
        }
    }

    pub fn newline(self) -> (&'static [u8], &'static [u8]) {
        if self.encoding == UTF_16LE {
            (b"\r\0", b"\n\0")
        } else if self.encoding == UTF_16BE {
            (b"\0\r", b"\0\n")
        } else {
            (b"\r", b"\n")
        }
    }

    pub fn decode<'a>(self, bytes: &'a [u8]) -> Cow<'a, str> {
        self.encoding.decode_without_bom_handling(bytes).0
    }

    pub fn line<'a>(self, bytes: &'a [u8]) -> Cow<'a, str> {
        let (cr, lf) = self.newline();
        let content = bytes
            .strip_suffix(lf)
            .map_or(bytes, |rest| rest.strip_suffix(cr).unwrap_or(rest));
        self.decode(content)
    }

    // No cortar una secuencia válida al abreviar una línea para la pantalla.
    pub fn prefix(self, bytes: &[u8], max: usize) -> &[u8] {
        let end = max.min(bytes.len());
        if self.unit() == 2 {
            let mut n = end & !1;
            if n >= 2 {
                let high = if self.encoding == UTF_16LE {
                    bytes[n - 1]
                } else {
                    bytes[n - 2]
                };
                if (0xd8..=0xdb).contains(&high) {
                    n -= 2;
                }
            }
            return &bytes[..n];
        }
        if self.encoding == UTF_8
            && let Err(err) = std::str::from_utf8(&bytes[..end])
            && err.error_len().is_none()
        {
            return &bytes[..err.valid_up_to()];
        }
        &bytes[..end]
    }
}

/// Comparte los bloques del índice. El decodificador conserva los pares
/// sustitutos UTF-16 que crucen el límite entre dos bloques.
pub struct BinaryProbe {
    utf16: Option<Decoder>,
    many_nuls: bool,
}

impl BinaryProbe {
    pub fn new(format: Format) -> Self {
        Self {
            utf16: (format.unit() == 2).then(|| format.encoding.new_decoder_without_bom_handling()),
            many_nuls: false,
        }
    }

    pub fn observe(&mut self, mut bytes: &[u8], last: bool) {
        if !self.many_nuls {
            let threshold = bytes.len().div_ceil(16).max(4);
            self.many_nuls = memchr::memchr_iter(0, bytes).count() >= threshold;
        }
        if let Some(decoder) = &mut self.utf16 {
            let mut scratch = [0; 8192];
            loop {
                let (result, read, _) =
                    decoder.decode_to_utf8_without_replacement(bytes, &mut scratch, last);
                match result {
                    DecoderResult::InputEmpty => break,
                    DecoderResult::OutputFull => bytes = &bytes[read..],
                    DecoderResult::Malformed(..) => {
                        self.utf16 = None;
                        break;
                    }
                }
            }
        }
    }

    pub fn is_binary(&self) -> bool {
        self.many_nuls && self.utf16.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eol {
    Lf,
    CrLf,
}

impl Eol {
    pub fn predominant(crlf: usize, total: usize) -> Self {
        if crlf > total / 2 {
            Self::CrLf
        } else {
            Self::Lf
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::CrLf => "CRLF",
            Self::Lf => "LF",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_warning_distinguishes_nuls_from_utf16() {
        for (sample, expected) in [
            (&[0; 1024][..], true),
            (&b"header\0\0\0\0\0\0\0\0"[..], true),
            (&b"un\0cero"[..], false),
            (&b"t\0e\0x\0t\0o\0"[..], false),
            (&b"\0t\0e\0x\0t\0o"[..], false),
            (&b"\xff\xfea\0b\0c\0d\0\x00\xd8"[..], true),
            (&b"\xfe\xff\0a\0b\0c\0d\0"[..], true),
        ] {
            let format = Format::detect(sample);
            let mut probe = BinaryProbe::new(format);
            probe.observe(&sample[format.bom..], true);
            assert_eq!(probe.is_binary(), expected, "{sample:?}");
        }
    }

    #[test]
    fn utf16_surrogate_pair_across_blocks_is_valid() {
        let mut probe = BinaryProbe::new(Format::detect(b"\xff\xfe"));
        probe.observe(b"a\0b\0c\0d\0\x3d\xd8", false);
        probe.observe(b"\x00\xde", true);
        assert!(!probe.is_binary());
    }
}
