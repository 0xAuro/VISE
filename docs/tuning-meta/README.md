# Tuning & meta datasets

Community catalog of GTA VI `1.0.2.1` tuning files: `.meta`, `.xml`, and `.ymt` / PSO structs, fields, enums, and bitsets. The portal reads these files through `scripts/build-docs-site.py` and shows them on the Tuning & Meta tab.

Seed rows come from the binary audits in `docs/re-deep/` and from the loose-file mounts in `docs/vfs-modding-guide.md`. A row with `"verified": false` or `"status": "community_slot"` is an open slot. It is not a live game value.

## Add a decoded file

1. Edit the domain file that matches the system, or add `docs/tuning-meta/<domain>.json`.
2. Keep `"schema": "vise.tuning_meta.v1"`.
3. Copy a real struct out of a dump you can point at. Fill `vi_hash`, `vi_type`, `xpath_root`, and each field.
4. Set `"verified": true` only when the name, type, and value or mask are in a cited source. Leave everything else `false`.
5. Run `python scripts/build-docs-site.py` and `python scripts/build-docs-site.py --check`.
6. Open a pull request. The Pages workflow rebuilds when `docs/tuning-meta/*.json` changes on `main`.

Domain file shape:

```json
{
  "schema": "vise.tuning_meta.v1",
  "domain": "wanted-law",
  "title": "Wanted and law",
  "description": "What this domain covers.",
  "files": []
}
```

Each file entry:

| Key | Meaning |
| --- | --- |
| `id` | Stable slug, unique inside the domain. |
| `vfs_path` | RAGE path such as `common:/data/handling.meta`. Use `""` when the path is unknown. |
| `format` | `xml`, `meta`, or `ymt_pso`. |
| `status` | `verified`, `partial`, `needs_decode`, or `community_slot`. |
| `summary` | One short paragraph. |
| `source_notes` | Which audit or dump the row came from. |
| `structs` | One or more struct objects. |

`verified` on a file means the path and the decoded body are both proven. Use `partial` when the enum or struct is proven in the executable but the loose file is not. Use `community_slot` for a template that has no proven fields yet.

## Structs, fields, bitsets

```json
{
  "name": "WitnessInformation",
  "vi_hash": null,
  "vi_type": null,
  "xpath_root": "WitnessInformation",
  "summary": "Open slot. Replace vi_hash and vi_type from the decoded PSO.",
  "fields": [
    {
      "name": "flags",
      "type": "bitset",
      "attr": "value",
      "description": "Placeholder bitset. Replace every bit from the dump before setting verified to true.",
      "verified": false,
      "bits": [
        {
          "bit": 0,
          "mask": "0x00000001",
          "name": "SLOT_BIT_0",
          "description": "Placeholder. Replace the name and the proof."
        }
      ]
    }
  ]
}
```

Field `type` is one of `float`, `int`, `bool`, `string`, `bitset`, `enum`, `struct`, `array`.

`attr` is the XML attribute that holds the value, usually `"value"`. Use `""` when the value is the element's inner text.

`vi_hash` is a `0x` hex string when the PSO or parEnum name hash is known, otherwise `null`. `vi_type` is the PSO or par type name when it is known (`parEnum` for tables taken from the executable), otherwise `null`.

Hashes and masks use uppercase or lowercase hex with an `0x` prefix. Do not invent RVAs, JOAAT hashes, enum names, or numeric defaults. If the source table has a null name, keep the field unverified and name it `UNRESOLVED_<value>`.

A `community_slot` file cannot contain `"verified": true`. A verified field cannot use a `SLOT_` or `UNRESOLVED_` name.

## Patch snippets

`patch_example` is one declarative op. The portal wraps it as `vise.xml_patch.v1` when someone presses Copy VISE Patch. VISE VFS still installs a whole loose file (`mods/common/data/handling.meta` overrides `common:/data/handling.meta`). The snippet is the exchange format for a future patch tool and for pull requests. It does not rewrite XML by itself.

```json
{
  "schema": "vise.xml_patch.v1",
  "target": "common:/data/handling.meta",
  "ops": [
    {
      "op": "set_attr",
      "xpath": "Item/fInitialDriveMaxFlatVel",
      "attr": "value",
      "value": "{{m/s}}"
    }
  ]
}
```

Ops:

| `op` | Required keys |
| --- | --- |
| `set_attr` | `xpath`, `attr`, `value` (`string`, `number`, or `boolean`) |
| `set_text` | `xpath`, `text` |
| `set_bitset` | `xpath`, `bits` (`name`, `mask`, `enabled`) |
| `set_struct` | `xpath`, `struct` |

`{{...}}` means the contributor still has to fill a real value from a dump.

## Rules

- Cite `docs/re-deep/*.json`, `docs/vfs-modding-guide.md`, or the dump you decoded.
- Do not copy GTA V flag indices or handling defaults in as if `1.0.2.1` proved them.
- Do not put binary RVAs in this dataset unless that exact address is already in the cited audit. Prefer the field name, hash, and range.
- Keep JSON valid. `python scripts/build-docs-site.py --check` rejects a stale `site/data/tuning-meta-index.json` and a document that breaks this schema.

Schema document: `docs/tuning-meta/schema.json`. Portal index: `site/data/tuning-meta-index.json`.
