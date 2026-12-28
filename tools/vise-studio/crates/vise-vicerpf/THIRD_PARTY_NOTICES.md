vicerpf and vicerpf-core 0.16.0
Copyright (c) 2026 Ethan Aldrich
MIT License. https://github.com/0x000NULL/vicerpf
Files copied into crates/vise-vicerpf: model.rs, modeledit.rs, texture.rs,
fragment.rs, rbf.rs, psin.rs, pso.rs, ttpf.rs (from vicerpf/src at 0.16.0),
plus the resource reader, joint-limit record and EDUP table those files call.
The MIT name wordlist vicerpf-names.tsv.gz is included (names/LICENSE).
Keys and cipher tables are read at runtime from the user's own executable.
No game archives or key bytes are shipped.

psin.rs is adapted in upstream vicerpf from forge9 (Copyright (c) 2026 nineforge0, MIT).

bcpack-rs rev 95da8ca (Ahmet Dedeler) — MIT OR Apache-2.0.
Gfx10 mip chain in vicerpf-core platform.rs is attributed there.
BC6H decoding in bcpack-rs is adapted from HolyRoses' gta6x (MIT, Copyright (c) 2026 HolyRoses).
