//! Subsistema de entrada/salida para lectura mapeada en memoria, codificación, tail y guardado seguro.

pub mod atomic_save;
pub mod encoding;
pub mod mmap_reader;
pub mod tail_watcher;
