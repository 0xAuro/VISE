//! MIT name wordlist shipped beside this crate (`vicerpf-names.tsv.gz`). Hashes only, no archive bytes.

use flate2::read::GzDecoder;
use std::io::Read;
use std::sync::OnceLock;
use vicerpf_core::names::Names;

const NAMES_GZ: &[u8] = include_bytes!("../vicerpf-names.tsv.gz");

pub fn bundled() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut dec = GzDecoder::new(NAMES_GZ);
        let mut text = String::new();
        if dec.read_to_string(&mut text).is_err() {
            return Names::default();
        }
        let mut names = Names::default();
        for line in text.lines() {
            let name = line.split('\t').next().unwrap_or("").trim();
            if !name.is_empty() && !name.starts_with('#') {
                names.add(name);
            }
        }
        names
    })
}
