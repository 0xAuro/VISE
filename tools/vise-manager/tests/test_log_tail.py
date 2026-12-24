"""Tests for vise_manager.log_tail (Contract 3)."""

from __future__ import annotations

from pathlib import Path

import pytest

from vise_manager.log_tail import (
    LogTailer,
    filter_lines,
    log_summary,
    parse_log_line,
)
from vise_manager.models import LogLine, LogTailError


# ---------------------------------------------------------------------------
# parse_log_line
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("raw", "level", "message"),
    [
        ("[ERROR] boom", "ERROR", "boom"),
        ("[warn] careful", "WARN", "careful"),
        ("[Info] hello  ", "INFO", "hello"),
        ("[debug] x", "DEBUG", "x"),
        ("[TRACE] y", "TRACE", "y"),
        ("[  INFO  ] spaced", "INFO", "spaced"),
        ("  [WARN] indented", "WARN", "indented"),
    ],
)
def test_parse_levels_case_insensitive(raw: str, level: str, message: str) -> None:
    line = parse_log_line(raw, 7)
    assert line.number == 7
    assert line.raw == raw
    assert line.level == level
    assert line.plugin == ""
    assert line.message == message


@pytest.mark.parametrize(
    ("raw", "message"),
    [
        ("[FATAL] boom", "[FATAL] boom"),
        ("[WARNING] dun dun", "[WARNING] dun dun"),
        ("plain text without level", "plain text without level"),
        ("", ""),
        ("[VISE INFO] fallback line", "[VISE INFO] fallback line"),
    ],
)
def test_parse_unknown_or_missing_level_is_other(raw: str, message: str) -> None:
    line = parse_log_line(raw, 3)
    assert line.number == 3
    assert line.raw == raw
    assert line.level == "OTHER"
    assert line.plugin == ""
    assert line.message == message


def test_parse_plugin_tags() -> None:
    vfs = parse_log_line("[INFO] [vise-vfs] rescan complete: 3 patches")
    assert vfs.level == "INFO"
    assert vfs.plugin == "vise-vfs"
    assert vfs.message == "rescan complete: 3 patches"

    menu = parse_log_line("[ERROR] [vise-menu] sample failure near C:")
    assert menu.plugin == "vise-menu"
    assert menu.message == "sample failure near C:"

    stream = parse_log_line("[INFO] [stream:registered_addon] my_cam.zdr")
    assert stream.plugin == "stream:registered_addon"
    assert stream.message == "my_cam.zdr"

    nested = parse_log_line("[INFO] [vise-vfs][stream] hooked")
    assert nested.plugin == "vise-vfs"
    assert nested.message == "[stream] hooked"

    no_tag = parse_log_line("[INFO] loaded plugin 'vise-menu.asi'")
    assert no_tag.plugin == ""
    assert no_tag.message == "loaded plugin 'vise-menu.asi'"

    spaced_tag = parse_log_line("[INFO] [not a tag] message")
    assert spaced_tag.plugin == ""
    assert spaced_tag.message == "[not a tag] message"

    level_like_tag = parse_log_line("[INFO] [warn] not a plugin")
    assert level_like_tag.plugin == ""
    assert level_like_tag.message == "[warn] not a plugin"

    uppercase_word = parse_log_line("[INFO] [FATAL] not a plugin")
    assert uppercase_word.plugin == ""
    assert uppercase_word.message == "[FATAL] not a plugin"


def test_parse_plugin_tag_without_level() -> None:
    line = parse_log_line("[vise-textures] textures folder: mods\\textures")
    assert line.level == "OTHER"
    assert line.plugin == "vise-textures"
    assert line.message == "textures folder: mods\\textures"


@pytest.mark.parametrize(
    ("raw", "level", "message"),
    [
        ("[INFO", "OTHER", "[INFO"),
        ("][", "OTHER", "]["),
        ("   ", "OTHER", ""),
        ("[INFO]   ", "INFO", ""),
        ("[INFO] [unclosed tag", "INFO", "[unclosed tag"),
    ],
)
def test_parse_malformed_lines_never_crash(
    raw: str, level: str, message: str
) -> None:
    line = parse_log_line(raw)
    assert line.raw == raw
    assert line.level == level
    assert line.message == message


def test_parse_raw_untouched_and_bom() -> None:
    raw = "  [INFO] [vise-vfs] hi  "
    line = parse_log_line(raw, 5)
    assert line.raw == raw
    assert line.number == 5
    assert line.message == "hi"

    bom = parse_log_line("\ufeff[INFO] hello")
    assert bom.level == "INFO"
    assert bom.raw == "\ufeff[INFO] hello"
    assert bom.message == "hello"

    cr = parse_log_line("[WARN] trailing\r")
    assert cr.raw == "[WARN] trailing\r"
    assert cr.message == "trailing"


# ---------------------------------------------------------------------------
# LogTailer
# ---------------------------------------------------------------------------


def test_tailer_missing_file(tmp_path: Path) -> None:
    path = tmp_path / "missing.log"
    tailer = LogTailer(path)
    assert tailer.path == path
    assert tailer.poll() == []
    assert tailer.read_tail() == []


def test_tailer_incremental_append(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] first\n[WARN] second\n")
    tailer = LogTailer(path)

    first = tailer.poll()
    assert [line.raw for line in first] == ["[INFO] first", "[WARN] second"]
    assert [line.number for line in first] == [1, 2]
    assert [line.level for line in first] == ["INFO", "WARN"]
    assert tailer.poll() == []

    with path.open("ab") as handle:
        handle.write(b"[ERROR] third\n")
    second = tailer.poll()
    assert len(second) == 1
    assert second[0].number == 3
    assert second[0].level == "ERROR"
    assert second[0].raw == "[ERROR] third"
    assert tailer.poll() == []


def test_tailer_missing_then_created(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    tailer = LogTailer(path)
    assert tailer.poll() == []

    path.write_bytes(b"[INFO] appeared\n")
    lines = tailer.poll()
    assert [(line.number, line.raw) for line in lines] == [(1, "[INFO] appeared")]


def test_tailer_partial_line_buffered(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] complete\n[INFO] partial")
    tailer = LogTailer(path)

    first = tailer.poll()
    assert [(line.number, line.raw) for line in first] == [(1, "[INFO] complete")]

    with path.open("ab") as handle:
        handle.write(b" tail\n")
    second = tailer.poll()
    assert [(line.number, line.raw) for line in second] == [
        (2, "[INFO] partial tail")
    ]
    assert tailer.poll() == []


def test_tailer_multibyte_split_across_polls(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] caf\xc3")
    tailer = LogTailer(path)
    assert tailer.poll() == []

    with path.open("ab") as handle:
        handle.write(b"\xa9\n")
    lines = tailer.poll()
    assert len(lines) == 1
    assert lines[0].raw == "[INFO] café"
    assert lines[0].message == "café"


def test_tailer_crlf_lines(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] one\r\n[ERROR] two\r\n")
    tailer = LogTailer(path)
    lines = tailer.poll()
    assert [line.raw for line in lines] == ["[INFO] one", "[ERROR] two"]
    assert [line.level for line in lines] == ["INFO", "ERROR"]


def test_tailer_truncation_resets(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] old one\n[INFO] old two\n")
    tailer = LogTailer(path)
    assert len(tailer.poll()) == 2

    path.write_bytes(b"[WARN] fresh\n")
    lines = tailer.poll()
    assert len(lines) == 1
    assert lines[0].number == 1
    assert lines[0].level == "WARN"
    assert lines[0].raw == "[WARN] fresh"


def test_tailer_rotation_resets(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] old\n")
    tailer = LogTailer(path)
    assert len(tailer.poll()) == 1

    rotated = tmp_path / "vise.log.new"
    rotated.write_bytes(b"[ERROR] rotated one\n[INFO] rotated two\n")
    rotated.replace(path)

    lines = tailer.poll()
    assert [(line.number, line.raw) for line in lines] == [
        (1, "[ERROR] rotated one"),
        (2, "[INFO] rotated two"),
    ]


def test_tailer_encoding_errors_replaced(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] bad \xff\xfe bytes\n[WARN] ok\n")
    tailer = LogTailer(path)
    lines = tailer.poll()
    assert len(lines) == 2
    assert lines[0].level == "INFO"
    assert "\ufffd" in lines[0].raw
    assert lines[1].raw == "[WARN] ok"


def test_tailer_custom_encoding(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] caf\xe9\n")
    tailer = LogTailer(path, encoding="cp1252")
    lines = tailer.poll()
    assert lines[0].raw == "[INFO] café"


def test_tailer_unknown_encoding_raises(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] hi\n")
    tailer = LogTailer(path, encoding="definitely-not-a-codec")
    with pytest.raises(LogTailError):
        tailer.poll()


def test_tailer_reset_replays_from_start(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] a\n[INFO] b\n")
    tailer = LogTailer(path)
    first = tailer.poll()
    assert [line.number for line in first] == [1, 2]
    assert tailer.poll() == []

    tailer.reset()
    replayed = tailer.poll()
    assert [(line.number, line.raw) for line in replayed] == [
        (1, "[INFO] a"),
        (2, "[INFO] b"),
    ]


def test_tailer_read_tail_independent_of_poll(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(
        b"\n".join(f"[INFO] line {i}".encode() for i in range(1, 6)) + b"\n"
    )
    tailer = LogTailer(path)

    tail = tailer.read_tail(2)
    assert [(line.number, line.raw) for line in tail] == [
        (4, "[INFO] line 4"),
        (5, "[INFO] line 5"),
    ]
    # poll position was not consumed by read_tail
    polled = tailer.poll()
    assert [line.raw for line in polled] == [f"[INFO] line {i}" for i in range(1, 6)]

    all_lines = tailer.read_tail(500)
    assert [line.number for line in all_lines] == [1, 2, 3, 4, 5]
    assert tailer.read_tail(0) == []
    assert tailer.read_tail(1)[-1].raw == "[INFO] line 5"


def test_tailer_read_tail_includes_partial_trailing_line(tmp_path: Path) -> None:
    path = tmp_path / "vise.log"
    path.write_bytes(b"[INFO] a\n[INFO] partial")
    tailer = LogTailer(path)
    tail = tailer.read_tail(5)
    assert [(line.number, line.raw) for line in tail] == [
        (1, "[INFO] a"),
        (2, "[INFO] partial"),
    ]


# ---------------------------------------------------------------------------
# filter_lines / log_summary
# ---------------------------------------------------------------------------


@pytest.fixture()
def sample_lines() -> list[LogLine]:
    return [
        parse_log_line("[INFO] [vise-vfs] rescan complete: 3 patches", 1),
        parse_log_line("[WARN] [vise-vfs] patch 'wanted.vpatch.json' missing", 2),
        parse_log_line("[ERROR] [vise-menu] boom near C:\\Users\\Aryan", 3),
        parse_log_line("[DEBUG] config loaded", 4),
        parse_log_line("no level here", 5),
    ]


def test_filter_levels_case_insensitive(sample_lines: list[LogLine]) -> None:
    assert [l.number for l in filter_lines(sample_lines, levels={"error", "WARN"})] == [2, 3]
    assert [l.number for l in filter_lines(sample_lines, levels={"OTHER"})] == [5]
    assert filter_lines(sample_lines, levels=set()) == []
    assert [l.number for l in filter_lines(sample_lines, levels=None)] == [1, 2, 3, 4, 5]


def test_filter_plugins_exact_case_insensitive(sample_lines: list[LogLine]) -> None:
    assert [l.number for l in filter_lines(sample_lines, plugins={"VISE-VFS"})] == [1, 2]
    assert [
        l.number for l in filter_lines(sample_lines, plugins={"vise-vfs", "VISE-MENU"})
    ] == [1, 2, 3]
    assert [l.number for l in filter_lines(sample_lines, plugins={""})] == [4, 5]
    assert filter_lines(sample_lines, plugins={"vise"}) == []


def test_filter_search_substring_case_insensitive(sample_lines: list[LogLine]) -> None:
    assert [l.number for l in filter_lines(sample_lines, search="rescan")] == [1]
    assert [l.number for l in filter_lines(sample_lines, search="WANTED.VPATCH")] == [2]
    assert [l.number for l in filter_lines(sample_lines, search="vise-vfs")] == [1, 2]
    assert filter_lines(sample_lines, search="") == sample_lines


def test_filter_search_regex_and_invalid(sample_lines: list[LogLine]) -> None:
    assert [
        l.number for l in filter_lines(sample_lines, search=r"^\[(ERROR|WARN)\]", regex=True)
    ] == [2, 3]
    assert [
        l.number for l in filter_lines(sample_lines, search=r"vise-(vfs|menu)", regex=True)
    ] == [1, 2, 3]
    # invalid regex never crashes, it simply matches nothing
    assert filter_lines(sample_lines, search="[", regex=True) == []


def test_filter_combines_all_criteria_in_order(sample_lines: list[LogLine]) -> None:
    result = filter_lines(
        sample_lines,
        levels={"info", "warn", "error"},
        plugins={"vise-vfs", "vise-menu"},
        search="patch",
        regex=False,
    )
    assert [l.number for l in result] == [1, 2]

    result = filter_lines(
        sample_lines,
        levels={"INFO", "WARN"},
        plugins={"vise-vfs"},
        search=r"missing$",
        regex=True,
    )
    assert [l.number for l in result] == [2]


def test_filter_unknown_level_matches_other() -> None:
    line = LogLine(number=1, raw="[FATAL] x", level="fatal", plugin="", message="x")
    assert filter_lines([line], levels={"other"}) == [line]
    assert filter_lines([line], levels={"fatal"}) == []


def test_log_summary(sample_lines: list[LogLine]) -> None:
    summary = log_summary(sample_lines)
    assert list(summary.keys()) == [
        "total",
        "ERROR",
        "WARN",
        "INFO",
        "DEBUG",
        "TRACE",
        "OTHER",
    ]
    assert summary == {
        "total": 5,
        "ERROR": 1,
        "WARN": 1,
        "INFO": 1,
        "DEBUG": 1,
        "TRACE": 0,
        "OTHER": 1,
    }


def test_log_summary_empty_and_unknown_level() -> None:
    empty = log_summary([])
    assert empty["total"] == 0
    assert all(value == 0 for value in empty.values())

    lines = [
        parse_log_line("[ERROR] e", 1),
        parse_log_line("[error] e2", 2),
        parse_log_line("garbage", 3),
        LogLine(number=4, raw="x", level="FATAL", plugin="", message="x"),
    ]
    summary = log_summary(lines)
    assert summary["total"] == 4
    assert summary["ERROR"] == 2
    assert summary["OTHER"] == 2
