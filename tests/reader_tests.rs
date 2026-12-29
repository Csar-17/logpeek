use logpeek::{
    index::{
        filter::Level,
        line_index::LineIndex,
        search::{Matcher, Query},
    },
    io::{
        encoding::{Eol, Format},
        mmap_reader::{MmapReader, Window},
        tail_watcher::TailWatcher,
    },
};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new(data: &[u8]) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("reader-tests");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!(
            "test-{}-{}.log",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, data).unwrap();
        Self(path)
    }

    fn index(&self) -> LineIndex {
        build(MmapReader::open(&self.0, false).unwrap())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn build(reader: MmapReader) -> LineIndex {
    LineIndex::build(reader, &AtomicBool::new(false), |_| {}).unwrap()
}

fn lines(index: &LineIndex) -> Vec<String> {
    let mut window = Window::default();
    (0..index.len())
        .map(|i| index.text(i, &mut window).unwrap().into_owned())
        .collect()
}

#[test]
fn empty_and_invalid_ranges() {
    let fixture = Fixture::new(&[]);
    let index = fixture.index();
    assert_eq!(index.reader.size(), 0);
    assert!(index.reader.read(0..0).unwrap().is_empty());
    assert!(index.reader.read(0..1).is_err());
    assert!(index.range(0).is_err());
    assert!(index.is_empty());
    assert!(Fixture::new(b"\xef\xbb\xbf").index().is_empty());
}

#[test]
fn utf8_mixed_endings_and_invalid_bytes() {
    let fixture = Fixture::new("\u{feff}café\r\n\r\n三\núltima".as_bytes());
    let idx = fixture.index();
    assert_eq!(idx.format.encoding, encoding_rs::UTF_8);
    assert_eq!(idx.eol, Eol::CrLf);
    assert_eq!(idx.range(0).unwrap(), 3..10);
    assert_eq!(lines(&idx), ["café", "", "三", "última"]);
    let bad = Fixture::new(b"\xef\xbb\xbf\xff\n");
    assert_eq!(lines(&bad.index()), ["�"]);
    assert_eq!(Format::detect(b"a\xe2\x82").encoding, encoding_rs::UTF_8);
}

#[test]
fn utf16_both_endians_align_offsets_and_surrogates() {
    for le in [true, false] {
        let mut bytes = Vec::new();
        for unit in "\u{feff}上😀\r\nmañana\r\nβ".encode_utf16() {
            bytes.extend(if le {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        let fixture = Fixture::new(&bytes);
        let idx = fixture.index();
        assert_eq!(
            idx.format.encoding,
            if le {
                encoding_rs::UTF_16LE
            } else {
                encoding_rs::UTF_16BE
            }
        );
        assert_eq!(idx.range(0).unwrap(), 2..12);
        assert_eq!(idx.eol, Eol::CrLf);
        assert_eq!(lines(&idx), ["上😀", "mañana", "β"]);
        assert_eq!(idx.format.prefix(&bytes[2..], 4).len(), 2);
        assert_eq!(Format::detect(&bytes[12..]).encoding, idx.format.encoding);
        bytes.push(42);
        assert!(idx.format.decode(&bytes).ends_with('�'));
    }
}

#[test]
fn latin_text_and_lf() {
    let fixture = Fixture::new(b"acci\xf3n\n\x80\nfin\r\n");
    let idx = fixture.index();
    assert_eq!(idx.format.encoding, encoding_rs::WINDOWS_1252);
    assert_eq!(idx.eol, Eol::Lf);
    assert_eq!(lines(&idx), ["acción", "€", "fin"]);
}

fn hits(idx: &LineIndex, query: &Query) -> Vec<usize> {
    let matcher = Matcher::compile(query).unwrap();
    let mut rows = Vec::new();
    let skipped = matcher
        .scan(idx, &AtomicBool::new(false), |batch| rows.extend(batch))
        .unwrap();
    assert_eq!(skipped, 0);
    rows
}

#[test]
fn query_modes_levels_and_cancellation() {
    let fixture = Fixture::new(b"[INFO] a.b\n[ERROR] A.B\n[warn] acb\n[DEBUG] a.b\nnoERROR a.b");
    let idx = fixture.index();
    let mut query = Query {
        text: "a.b".into(),
        ..Default::default()
    };
    assert_eq!(hits(&idx, &query), [0, 1, 3, 4]);
    query.case_sensitive = true;
    assert_eq!(hits(&idx, &query), [0, 3, 4]);
    query.regex = true;
    assert_eq!(hits(&idx, &query), [0, 2, 3, 4]);
    query.case_sensitive = false;
    query.levels.toggle(Level::Error);
    query.levels.toggle(Level::Warn);
    assert_eq!(hits(&idx, &query), [1, 2]);
    query.text.clear();
    query.levels.toggle(Level::Debug);
    assert_eq!(hits(&idx, &query), [1, 2, 3]);
    let matcher = Matcher::compile(&query).unwrap();
    assert_eq!(
        matcher
            .scan(&idx, &AtomicBool::new(true), |_| unreachable!())
            .unwrap_err()
            .kind(),
        ErrorKind::Interrupted
    );
    query.text = "[".into();
    assert!(Matcher::compile(&query).is_err());
}

#[test]
fn tail_growth_truncate_and_reopen_with_writer() {
    let fixture = Fixture::new(b"uno\n");
    let reader = MmapReader::open(&fixture.0, true).unwrap();
    let (tx, rx) = mpsc::channel();
    let watcher = TailWatcher::start(fixture.0.clone(), Some(reader.stamp()), move |stamp| {
        let _ = tx.send(stamp);
    })
    .unwrap();
    let wait = || {
        rx.recv_timeout(Duration::from_secs(4))
            .unwrap()
            .unwrap()
            .size
    };
    let mut writer = OpenOptions::new().append(true).open(&fixture.0).unwrap();
    writer.write_all(b"dos\n").unwrap();
    assert_eq!(wait(), 8);
    let grown = build(reader.reload().unwrap());
    assert_eq!(lines(&grown), ["uno", "dos"]);
    OpenOptions::new()
        .write(true)
        .open(&fixture.0)
        .unwrap()
        .set_len(0)
        .unwrap();
    assert_eq!(wait(), 0);
    assert!(grown.reader.read(0..8).is_err());
    assert!(build(reader.reload().unwrap()).is_empty());
    writer.write_all(b"tres").unwrap();
    assert_eq!(wait(), 4);
    assert_eq!(lines(&build(reader.reload().unwrap())), ["tres"]);
    drop(watcher);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}

#[cfg(windows)]
#[test]
fn exclusive_lock_and_rotated_path() {
    use std::os::windows::fs::OpenOptionsExt;
    let fixture = Fixture::new(b"original");
    let lock = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&fixture.0)
        .unwrap();
    assert!(MmapReader::open(&fixture.0, false).is_err());
    drop(lock);
    let idx = fixture.index();
    let rotated = Fixture(fixture.0.with_extension("old"));
    fs::rename(&fixture.0, &rotated.0).unwrap();
    fs::write(&fixture.0, b"nuevo").unwrap();
    assert_eq!(lines(&build(idx.reader.reload().unwrap())), ["nuevo"]);
    assert_eq!(lines(&idx), ["original"]);
    let mut window = Window::default();
    assert_eq!(idx.text(0, &mut window).unwrap(), "original");
    let new = build(idx.reader.reload().unwrap());
    assert_eq!(new.text(0, &mut window).unwrap(), "nuevo");
}

#[test]
fn giant_line_preview_and_cross_block_crlf() {
    let mut bytes = vec![b'a'; 4 * 1024 * 1024 - 1];
    bytes.extend(b"\r\nfinal");
    let fixture = Fixture::new(&bytes);
    let idx = fixture.index();
    assert_eq!(idx.eol, Eol::CrLf);
    assert_eq!(idx.len(), 2);
    assert_eq!(idx.range(1).unwrap().start, 4 * 1024 * 1024 + 1);
    let preview = idx.preview(0, &mut Window::default()).unwrap();
    assert!(preview.len() < 4200 && preview.ends_with('…'));
    assert_eq!(
        hits(
            &idx,
            &Query {
                text: "final".into(),
                ..Default::default()
            }
        ),
        [1]
    );
}

#[test]
fn hundred_thousand_exact_offsets() {
    const COUNT: usize = 100_000;
    let row = b"2026-01-01 08:00:00 INFO servicio listo para procesar\n";
    let fixture = Fixture::new(&row.repeat(COUNT));
    let start = Instant::now();
    let mut progress = Vec::new();
    let idx = LineIndex::build(
        MmapReader::open(&fixture.0, false).unwrap(),
        &AtomicBool::new(false),
        |n| progress.push(n),
    )
    .unwrap();
    let elapsed = start.elapsed();
    eprintln!("100 000 líneas en {elapsed:?}");
    assert!(elapsed < Duration::from_secs(5));
    assert_eq!(progress.last(), Some(&100));
    assert_eq!(idx.len(), COUNT);
    for i in 0..COUNT {
        assert_eq!(
            idx.range(i).unwrap(),
            (i * row.len()) as u64..((i + 1) * row.len()) as u64
        );
    }
}

#[cfg(windows)]
#[test]
fn tail_reports_lock_once_and_recovers_without_a_size_change() {
    use std::os::windows::fs::OpenOptionsExt;
    let fixture = Fixture::new(b"data");
    let initial = MmapReader::open(&fixture.0, true).unwrap().stamp();
    let lock = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&fixture.0)
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let _watcher = TailWatcher::start(fixture.0.clone(), Some(initial), move |stamp| {
        let _ = tx.send(stamp);
    })
    .unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(4)).unwrap().is_err());
    assert!(matches!(
        rx.recv_timeout(Duration::from_millis(600)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    drop(lock);
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(4)).unwrap().unwrap(),
        initial
    );
    assert!(matches!(
        rx.recv_timeout(Duration::from_millis(600)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
}

#[cfg(windows)]
#[test]
fn shared_steam_log_opens_while_writer_is_active() {
    use std::os::windows::fs::OpenOptionsExt;
    const STEAM: &str = "[2026-10-07 17:33:25] UpdatesJob: finished OK, apps updated 0 (0 KB)";
    let fixture = Fixture::new(b"");
    // El escritor permite abrir el log exclusivamente para lectura.
    let mut writer = OpenOptions::new()
        .append(true)
        .share_mode(1)
        .open(&fixture.0)
        .unwrap();
    writeln!(writer, "{STEAM}").unwrap();
    let index = fixture.index();
    assert_eq!(lines(&index), [STEAM]);
    assert!(!index.possible_binary);
    writeln!(writer, "[INFO] next").unwrap();
    assert_eq!(
        lines(&build(index.reader.reload().unwrap())),
        [STEAM, "[INFO] next"]
    );
}

#[test]
fn binary_data_after_text_header_is_detected() {
    let mut bytes = vec![b'a'; 65536];
    bytes.extend([0; 16384]);
    let fixture = Fixture::new(&bytes);
    let index = fixture.index();
    assert!(index.possible_binary);
    assert_eq!(index.len(), 1);
    assert!(
        index
            .preview(0, &mut Window::default())
            .unwrap()
            .ends_with('…')
    );
}
