"""Tests for vise_manager.ini_edit (lossless vise.ini parser/editor)."""

from __future__ import annotations

import pytest

from vise_manager.ini_edit import (
    IniDocument,
    parse_ini,
    remove_ini_key,
    set_ini_value,
)
from vise_manager.models import IniEntry, IniError


def test_parse_default_fixture(make_runner):
    runner = make_runner()
    text = (runner / "vise.ini").read_text(encoding="utf-8")
    doc = parse_ini(text)

    assert isinstance(doc, IniDocument)
    assert doc.text == text
    assert doc.sections() == ["vise", "luau", "dev_bridge"]

    entries = doc.entries
    assert len(entries) == 9
    assert entries[0] == IniEntry(
        section="vise",
        key="tick_hz",
        value="60",
        raw_value="60",
        line_no=2,
        raw="tick_hz = 60",
        inline_comment=None,
    )
    overlay = next(e for e in entries if e.key == "enable_overlay")
    assert overlay.inline_comment == "# overlay on by default"
    assert overlay.raw == "enable_overlay = true   # overlay on by default"

    token = next(e for e in entries if e.key == "token")
    assert token.section == "dev_bridge"
    assert token.raw_value == '"ab#cd;ef"'
    assert token.value == "ab#cd;ef"

    # Lookup is ASCII case-insensitive for both section and key.
    assert doc.value("vise", "tick_hz") == "60"
    assert doc.value("VISE", "TICK_HZ") == "60"
    assert doc.value("Dev_Bridge", "TOKEN") == "ab#cd;ef"
    assert doc.raw_value("dev_bridge", "token") == '"ab#cd;ef"'
    assert doc.value("vise", "missing") is None
    assert doc.raw_value("missing", "key") is None


def test_set_value_in_place_preserves_every_other_byte():
    text = (
        "\ufeff# top comment\r\n"
        "[vise]\r\n"
        "TICK_HZ = 60   # keep me\r\n"
        "tick_hz = 30\r\n"
        "\r\n"
        "[dev_bridge]\r\n"
        'token = "ab#cd;ef" # note\r\n'
        "port=19660\r\n"
    )
    doc = parse_ini(text)

    new_text = doc.set_value("vise", "tick_hz", "120")
    expected = text.replace("tick_hz = 30", "tick_hz = 120")
    assert new_text == expected
    assert doc.text == new_text
    # Effective (last) assignment is updated; earlier duplicate untouched.
    assert doc.value("vise", "tick_hz") == "120"
    assert "\ufeff# top comment\r\n" in doc.text

    new_text = doc.set_value("dev_bridge", "token", "new value")
    assert 'token = "new value" # note\r\n' in new_text
    assert new_text.startswith("\ufeff# top comment\r\n[vise]\r\n")

    new_text = doc.set_value("dev_bridge", "port", "19777")
    assert "port=19777\r\n" in new_text
    # No other line changed.
    assert len(new_text) == len(text) + len("120") - len("30") + len("new value") - len("ab#cd;ef") + len("19777") - len("19660")


def test_set_value_preserves_spacing_and_inline_comment():
    text = "[vise]\nkey    =    old     # comment\n"
    out = set_ini_value(text, "vise", "key", "new")
    assert out == "[vise]\nkey    =    new     # comment\n"


def test_set_value_quotes_when_needed_and_roundtrips():
    base = "[vise]\nkey = old\n"
    for value in ("a#b", "a;b", " padded ", "  both  "):
        out = set_ini_value(base, "vise", "key", value)
        assert out.startswith('[vise]\nkey = "')
        assert parse_ini(out).value("vise", "key") == value

    # Existing quoting is kept even when the new value is simple.
    out = set_ini_value('[vise]\nkey = "old"\n', "vise", "key", "new")
    assert out == '[vise]\nkey = "new"\n'
    out = set_ini_value("[vise]\nkey = 'old'\n", "vise", "key", "new")
    assert out == '[vise]\nkey = "new"\n'

    # Backslashes and double quotes are escaped inside quotes.
    value = 'a#b"c\\d'
    out = set_ini_value(base, "vise", "key", value)
    assert out == '[vise]\nkey = "a#b\\"c\\\\d"\n'
    assert parse_ini(out).value("vise", "key") == value

    # Plain values stay unquoted.
    out = set_ini_value(base, "vise", "key", "plain")
    assert out == "[vise]\nkey = plain\n"


def test_set_value_inserts_into_existing_section_after_last_nonblank():
    text = "[vise]\ntick_hz = 60\n\n[luau]\nmax_scripts = 64\n"
    out = set_ini_value(text, "vise", "game_tick", "frame")
    assert out == (
        "[vise]\n"
        "tick_hz = 60\n"
        "game_tick = frame\n"
        "\n"
        "[luau]\n"
        "max_scripts = 64\n"
    )

    out = set_ini_value(text, "luau", "max_source_bytes", "1024")
    assert out == "[vise]\ntick_hz = 60\n\n[luau]\nmax_scripts = 64\nmax_source_bytes = 1024\n"

    # Section lookup is case-insensitive and keeps the original header spelling.
    out = set_ini_value(text, "VISE", "level", "debug")
    assert "[VISE]" not in out
    assert out == "[vise]\ntick_hz = 60\nlevel = debug\n\n[luau]\nmax_scripts = 64\n"


def test_set_value_creates_missing_section_at_eof():
    text = "# c\n[vise]\ntick_hz = 60\n"
    out = set_ini_value(text, "luau", "max_scripts", "64")
    assert out == "# c\n[vise]\ntick_hz = 60\n[luau]\nmax_scripts = 64\n"

    # Absent final newline is preserved.
    out = set_ini_value("[vise]\ntick_hz = 60", "luau", "max_scripts", "64")
    assert out == "[vise]\ntick_hz = 60\n[luau]\nmax_scripts = 64"

    # Existing final newline is preserved.
    out = set_ini_value("[vise]\ntick_hz = 60\n", "luau", "max_scripts", "64")
    assert out == "[vise]\ntick_hz = 60\n[luau]\nmax_scripts = 64\n"

    # CRLF document gets CRLF inserted lines and keeps CRLF elsewhere.
    crlf = "[vise]\r\ntick_hz = 60\r\n"
    out = set_ini_value(crlf, "luau", "max_scripts", "64")
    assert out == "[vise]\r\ntick_hz = 60\r\n[luau]\r\nmax_scripts = 64\r\n"

    # Empty document creates the section (no trailing newline, matching input).
    out = set_ini_value("", "vise", "tick_hz", "60")
    assert out == "[vise]\ntick_hz = 60"
    assert parse_ini(out).value("vise", "tick_hz") == "60"


def test_set_value_insert_absent_final_newline_existing_section():
    out = set_ini_value("[vise]\ntick_hz = 60", "vise", "game_tick", "frame")
    assert out == "[vise]\ntick_hz = 60\ngame_tick = frame"


def test_set_value_preserves_per_line_endings():
    text = "[vise]\r\nkey = old\nother = 1\r\n"
    out = set_ini_value(text, "vise", "key", "new")
    assert out == "[vise]\r\nkey = new\nother = 1\r\n"


def test_set_value_bom_on_first_line():
    text = "\ufeff[vise]\r\nkey = old # hi\r\n"
    out = set_ini_value(text, "vise", "key", "new")
    assert out == "\ufeff[vise]\r\nkey = new # hi\r\n"

    text = "\ufeffkey = old\n"
    doc = parse_ini(text)
    assert doc.value("vise", "key") == "old"
    assert doc.entries[0].raw == "key = old"
    assert doc.set_value("vise", "key", "new") == "\ufeffkey = new\n"


def test_set_value_empty_value_region_with_comment():
    assert set_ini_value("[vise]\nkey = # c\n", "vise", "key", "5") == "[vise]\nkey = 5 # c\n"
    assert set_ini_value("[vise]\nkey =   # c\n", "vise", "key", "5") == "[vise]\nkey = 5  # c\n"
    assert set_ini_value("[vise]\nkey =", "vise", "key", "5") == "[vise]\nkey = 5"


def test_remove_effective_line_only():
    text = (
        "\ufeff# top\r\n"
        "[vise]\r\n"
        "hide_cursor = false\r\n"
        "other = 1\r\n"
        "\r\n"
        "dup = 1\r\n"
        "DUP = 2 # second\r\n"
    )
    doc = parse_ini(text)
    out = doc.remove("vise", "hide_cursor")
    assert out == (
        "\ufeff# top\r\n"
        "[vise]\r\n"
        "other = 1\r\n"
        "\r\n"
        "dup = 1\r\n"
        "DUP = 2 # second\r\n"
    )

    # Only the effective (last) duplicate is removed.
    out = doc.remove("vise", "dup")
    assert out.endswith("dup = 1\r\n")
    assert doc.value("vise", "dup") == "1"

    # Removing a missing key is a no-op and never raises.
    before = doc.text
    assert doc.remove("vise", "nope") == before
    assert doc.text == before


def test_remove_wrapper_and_missing_section():
    text = "[vise]\na = 1\n[luau]\nb = 2\n"
    assert remove_ini_key(text, "luau", "b") == "[vise]\na = 1\n[luau]\n"
    assert remove_ini_key(text, "missing", "b") == text


def test_comment_and_quote_parsing_edges():
    text = (
        "# full line comment\n"
        "; another comment\n"
        "[dev_bridge]\n"
        'token = "ab#cd;ef" # after quoted\n'
        "token2 = 'ab#cd;ef' ; single quoted\n"
        'token3 = "ab\\"#cd" # escaped quote\n'
        "plain = ab#cd\n"
    )
    doc = parse_ini(text)
    entries = {e.key: e for e in doc.entries}
    assert list(entries) == ["token", "token2", "token3", "plain"]

    assert entries["token"].raw_value == '"ab#cd;ef"'
    assert entries["token"].value == "ab#cd;ef"
    assert entries["token"].inline_comment == "# after quoted"

    assert entries["token2"].raw_value == "'ab#cd;ef'"
    assert entries["token2"].value == "ab#cd;ef"
    assert entries["token2"].inline_comment == "; single quoted"

    assert entries["token3"].raw_value == '"ab\\"#cd"'
    assert entries["token3"].value == 'ab"#cd'
    assert entries["token3"].inline_comment == "# escaped quote"

    assert entries["plain"].raw_value == "ab"
    assert entries["plain"].value == "ab"
    assert entries["plain"].inline_comment == "#cd"


def test_quoted_value_edit_preserves_trailing_comment():
    text = '[dev_bridge]\ntoken = "ab#cd;ef"   # note\n'
    out = set_ini_value(text, "dev_bridge", "token", "x#y;z")
    assert out == '[dev_bridge]\ntoken = "x#y;z"   # note\n'
    doc = parse_ini(out)
    assert doc.value("dev_bridge", "token") == "x#y;z"
    assert doc.entries[0].inline_comment == "# note"


def test_keys_before_section_belong_to_vise():
    text = "tick_hz = 60\n[luau]\nmax_scripts = 8\n"
    doc = parse_ini(text)
    assert doc.entries[0].section == "vise"
    assert doc.value("vise", "tick_hz") == "60"
    assert doc.sections() == ["vise", "luau"]
    assert doc.sections() == ["vise", "luau"]
    assert doc.set_value("vise", "tick_hz", "30") == "tick_hz = 30\n[luau]\nmax_scripts = 8\n"

    assert parse_ini("tick_hz = 60\n").sections() == ["vise"]
    assert parse_ini("# only a comment\n").sections() == []


def test_malformed_lines_are_preserved_and_ignored():
    text = (
        "[vise]\n"
        "not a setting\n"
        "= novalue\n"
        "key_without_eq\n"
        "[broken\n"
        "[]\n"
        "valid = 1\n"
    )
    doc = parse_ini(text)
    assert [e.key for e in doc.entries] == ["valid"]
    assert doc.sections() == ["vise"]
    assert doc.value("vise", "valid") == "1"

    out = set_ini_value(text, "vise", "valid", "2")
    assert out == text.replace("valid = 1", "valid = 2")
    assert parse_ini(out).value("vise", "valid") == "2"


def test_control_characters_and_newlines_rejected():
    base = "[vise]\na = 1\n"
    doc = parse_ini(base)
    for bad in ("a\nb", "a\rb", "a\tb", "a\x00b", "a\x7fb", "a\u2028b"):
        with pytest.raises(IniError):
            doc.set_value("vise", "a", bad)
        assert doc.text == base
    with pytest.raises(IniError):
        doc.set_value("vise", "", "x")
    with pytest.raises(IniError):
        doc.set_value("vise", "bad=key", "x")
    with pytest.raises(IniError):
        doc.set_value("vise", "a", 123)  # type: ignore[arg-type]

    # Empty section falls back to the implicit [vise] section.
    assert set_ini_value(base, "", "b", "2") == "[vise]\na = 1\nb = 2\n"


def test_duplicate_key_effective_value_and_set():
    text = "[vise]\nkey = first\nKEY = second\n"
    doc = parse_ini(text)
    assert doc.value("vise", "key") == "second"
    out = doc.set_value("vise", "key", "third")
    assert out == "[vise]\nkey = first\nKEY = third\n"
