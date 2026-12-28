//! Clean-room JOAAT, FNV-1a 64, and MurmurHash3 x64 name hashing for VISE Studio.

mod dict;
mod hash64;
mod joaat;

pub use dict::NameDict;
pub use hash64::{hash64_ascii_lower, murmur3_x64_128_low64};
pub use joaat::{format_hash32, joaat32, joaat32_bytes};
pub use vise_studio_api::{StudioError, StudioResult};

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn joaat_known_vehicles_and_props() {
        assert_eq!(joaat32("adder"), 0xB779_A091);
        assert_eq!(joaat32("ADDER"), 0xB779_A091);
        assert_eq!(joaat32("comet"), 0x3F63_7729);
        assert_eq!(joaat32("prop_cone"), 0x1D5B_6299);
        assert_eq!(joaat32(""), 0);
        assert_eq!(joaat32_bytes(b"adder"), joaat32("adder"));
        assert_ne!(joaat32_bytes(b"ADDER"), joaat32("ADDER"));
        assert_eq!(format_hash32(0xB779_A091), "0xB779A091");
        assert_eq!(format_hash32(0), "0x00000000");
    }

    #[test]
    fn fnv64_ascii_lower_and_murmur_seed0() {
        assert_eq!(hash64_ascii_lower(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash64_ascii_lower("adder"), 0x235d_ecfd_fd54_3243);
        assert_eq!(hash64_ascii_lower("ADDER"), hash64_ascii_lower("adder"));

        assert_eq!(murmur3_x64_128_low64(""), 0);
        assert_eq!(murmur3_x64_128_low64("hello"), 0xcbd8_a7b3_41bd_9b02);
        assert_eq!(murmur3_x64_128_low64("Hello"), 0x35b9_74ff_55d4_c41c);
        assert_ne!(murmur3_x64_128_low64("Hello"), murmur3_x64_128_low64("hello"));
        assert_eq!(
            murmur3_x64_128_low64("The quick brown fox jumps over the lazy dog"),
            0xe34b_bc7b_bc07_1b6c
        );
        // Deterministic across calls (TTPF pool key).
        let key = murmur3_x64_128_low64("platform:/textures/water.dds");
        assert_eq!(key, murmur3_x64_128_low64("platform:/textures/water.dds"));
    }

    #[test]
    fn tsv_load_resolves_and_search_ranks() {
        let mut dict = NameDict::new();
        let n = dict.load_tsv_str(
            "\
# comment
\n
adder
0x3F637729\tcomet
prop_cone\n
DEADBEEF\tcustom_alias
",
        );
        assert_eq!(n, 4);
        assert_eq!(dict.resolve32(joaat32("adder")), Some("adder"));
        assert_eq!(dict.resolve32(0x3F63_7729), Some("comet"));
        assert_eq!(dict.resolve32(0xDEAD_BEEF), Some("custom_alias"));
        assert_eq!(dict.resolve64(hash64_ascii_lower("prop_cone")), Some("prop_cone"));
        assert_eq!(
            dict.resolve64(murmur3_x64_128_low64("prop_cone")),
            Some("prop_cone")
        );

        let exact = dict.search("Comet", 10);
        assert_eq!(exact.first().map(|(_, n)| *n), Some("comet"));

        let prefix = dict.search("prop", 10);
        assert_eq!(prefix.first().map(|(_, n)| *n), Some("prop_cone"));

        let by_hex = dict.search("0xB779A091", 10);
        assert_eq!(by_hex.first().map(|(_, n)| *n), Some("adder"));

        let sub = dict.search("alias", 10);
        assert_eq!(sub, vec![(joaat32("custom_alias"), "custom_alias")]);

        // exact outranks a longer name that only contains the query
        dict.insert_name("adder_sport");
        let ranked = dict.search("adder", 10);
        assert_eq!(ranked[0].1, "adder");
        assert_eq!(ranked[1].1, "adder_sport");
        assert_eq!(dict.search("adder", 1).len(), 1);
        assert!(dict.search("", 5).is_empty());
    }

    #[test]
    fn tsv_file_roundtrip() {
        let dir = std::env::temp_dir().join("vise-hash-w1-tsv");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("names.tsv");
        {
            let mut file = std::fs::File::create(&path).unwrap();
            writeln!(file, "# names").unwrap();
            writeln!(file, "adder").unwrap();
            writeln!(file, "0x1D5B6299\tprop_cone").unwrap();
        }
        let mut dict = NameDict::new();
        let n = dict.load_tsv_file(&path).unwrap();
        assert_eq!(n, 2);
        assert_eq!(dict.resolve32(joaat32("adder")), Some("adder"));
        assert_eq!(dict.resolve32(joaat32("prop_cone")), Some("prop_cone"));
        let missing = dir.join("nope.tsv");
        let err = dict.load_tsv_file(&missing).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::Io);
    }
}
