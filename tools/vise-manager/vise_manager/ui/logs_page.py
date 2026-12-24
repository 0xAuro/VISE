"""Filtered, bounded log display with background tail reads."""
import re
from pathlib import Path

from PyQt5.QtCore import QTimer
from PyQt5.QtGui import QColor, QSyntaxHighlighter, QTextCharFormat
from PyQt5.QtWidgets import QFileDialog, QLineEdit, QPlainTextEdit

from .. import bundle, log_tail
from .components import Page, SegmentedControl, ToggleSwitch, button, label, row


class LogHighlighter(QSyntaxHighlighter):
    def highlightBlock(self, text):
        line = log_tail.parse_log_line(text)
        fmt = QTextCharFormat()
        fmt.setForeground(QColor({"ERROR": "#F28A97", "WARN": "#E9B568", "DEBUG": "#71819A", "TRACE": "#63728A"}.get(line.level, "#BCC7DB")))
        self.setFormat(0, len(text), fmt)
        if line.plugin:
            tag = f"[{line.plugin}]"
            start = text.find(tag)
            if start >= 0:
                fmt.setForeground(QColor("#6CCEF8"))
                self.setFormat(start, len(tag), fmt)


class LogsPage(Page):
    def __init__(self, window):
        super().__init__("Logs", "A clear view of what’s happening under the hood.")
        self.window = window
        self.header.addWidget(button("Export support bundle", "download", self.export_bundle, "primary"))
        self.filters = SegmentedControl(["All", "Error", "Warn", "Info"])
        self.filters.changed.connect(self.render)
        self.search = QLineEdit()
        self.search.setPlaceholderText("Search log…")
        self.search.setClearButtonEnabled(True)
        self.search.textChanged.connect(self.render)
        self.live = ToggleSwitch(True, "Live tail")
        self.layout.addLayout(row(self.filters, self.search, label("Live", "muted"), self.live,
            button("", "refresh", self.reload, "quiet", "Reload log")))
        self.viewer = QPlainTextEdit()
        self.viewer.setReadOnly(True)
        self.viewer.setLineWrapMode(QPlainTextEdit.NoWrap)
        self.viewer.setPlaceholderText("No log entries yet. Launch your runner with VISE enabled to start a log.")
        self.viewer.document().setMaximumBlockCount(3000)
        self.highlighter = LogHighlighter(self.viewer.document())
        self.layout.addWidget(self.viewer, 1)
        self.summary = label("Waiting for a runner", "muted")
        self.layout.addWidget(self.summary)
        self.lines = []
        self.filtered_lines = []
        self.tailer = None
        self.runner = None
        self.generation = 0
        self.reading = False
        self.timer = QTimer(self)
        self.timer.setInterval(1000)
        self.timer.timeout.connect(self.poll)
        self.timer.start()

    def bind_runner(self, runner):
        if self.runner == runner:
            return
        self.runner = runner
        self.reload()

    def reload(self):
        self.generation += 1
        self.lines = []
        self.render()
        self.tailer = log_tail.LogTailer(self.runner.runner_dir / "vise.log") if self.runner else None
        self.poll(force=True)

    def poll(self, force=False):
        if self.reading or not self.tailer or (not force and (not self.live.isChecked() or not self.isVisible())):
            return
        tailer = self.tailer
        generation = self.generation
        self.reading = True

        def done(lines):
            self.reading = False
            if generation != self.generation:
                self.poll(force=True)
                return
            if lines:
                if self.lines and lines[0].number <= self.lines[-1].number:
                    self.lines = []
                self.lines = (self.lines + lines)[-3000:]
                self.render()

        def failed(message):
            self.reading = False
            self.window.report_error(message)

        self.window.tasks.start(lambda progress: tailer.poll(), on_success=done, on_error=failed, label="Read log")

    def render(self, *_):
        index = self.filters.currentIndex()
        levels = None if index == 0 else [{"ERROR"}, {"WARN"}, {"INFO"}][index - 1]
        self.filtered_lines = log_tail.filter_lines(self.lines, levels=levels, search=self.search.text())
        bar = self.viewer.verticalScrollBar()
        position = bar.value()
        at_end = position >= bar.maximum() - 4
        self.viewer.setPlainText("\n".join(line.raw for line in self.filtered_lines))
        bar.setValue(bar.maximum() if at_end else position)
        errors = sum(line.level == "ERROR" for line in self.lines)
        self.summary.setText(f"{len(self.filtered_lines)} entries   ·   {errors} error{'s' if errors != 1 else ''}   ·   Showing up to 3,000 recent lines")

    def export_bundle(self, destination=None):
        runner = self.window.active_runner
        if not runner:
            return
        if destination is None:
            default = Path(self.window.settings.export_dir or str(Path.home())) / bundle.default_report_name(runner.runner_dir)
            destination, _ = QFileDialog.getSaveFileName(self, "Export support bundle", str(default), "ZIP archive (*.zip)")
        if not destination:
            return
        dest = Path(destination)
        self.window.settings.export_dir = str(dest.parent)
        self.window.persist()
        self.window.run_task("Exporting support bundle", lambda progress: bundle.export_bug_report(runner.runner_dir, dest),
                             lambda path: self.window.activity(f"Support bundle saved to {path}"))
