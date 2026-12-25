"""Per-user Windows deep links and single-instance IPC for VISE Manager."""

from __future__ import annotations

import hmac
import json
import os
import re
import secrets
import socket
import subprocess
import sys
import threading
from pathlib import Path
from typing import Callable, Mapping

from .hub import HubError, validate_slug
from .settings import default_settings_path

_URI_RE = re.compile(r"^vise://install/([^/]+)/?$", re.IGNORECASE)
_IPC_FILENAME = "manager-ipc.json"
_MAX_IPC_BYTES = 4096


def parse_vise_uri(uri: str) -> str:
    if not isinstance(uri, str):
        raise ValueError("Expected an install link.")
    match = _URI_RE.fullmatch(uri)
    if not match:
        raise ValueError("Expected vise://install/<slug>")
    try:
        return validate_slug(match[1])
    except HubError as exc:
        raise ValueError("Invalid install slug.") from exc


def protocol_command() -> str:
    """Return the Windows shell command line registered for ``vise://``."""
    exe = sys.executable
    if not getattr(sys, "frozen", False):
        if sys.platform == "win32":
            pythonw = Path(exe).with_name("pythonw.exe")
            if pythonw.is_file():
                exe = str(pythonw)
        args = [exe, str(Path(__file__).with_name("__main__.py").resolve())]
    else:
        args = [exe]
    return subprocess.list2cmdline(args) + ' "%1"'


def register_protocol_handler(icon_path: Path | None = None) -> None:
    if sys.platform != "win32":
        raise OSError("Protocol registration requires Windows.")
    import winreg

    command = protocol_command()
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, r"Software\Classes\vise") as key:
        winreg.SetValueEx(key, "", 0, winreg.REG_SZ, "URL:VISE Manager")
        winreg.SetValueEx(key, "URL Protocol", 0, winreg.REG_SZ, "")
        if icon_path is not None and icon_path.is_file():
            with winreg.CreateKey(key, "DefaultIcon") as icon_key:
                winreg.SetValueEx(icon_key, "", 0, winreg.REG_SZ, f'"{icon_path}"')
        elif getattr(sys, "frozen", False):
            with winreg.CreateKey(key, "DefaultIcon") as icon_key:
                winreg.SetValueEx(icon_key, "", 0, winreg.REG_SZ, f'"{sys.executable}",0')
        with winreg.CreateKey(key, r"shell\open\command") as action:
            winreg.SetValueEx(action, "", 0, winreg.REG_SZ, command)


def is_protocol_registered() -> bool:
    """Return True if HKCU ``vise://`` points at the current executable."""
    if sys.platform != "win32":
        return False
    import winreg

    try:
        with winreg.OpenKey(
            winreg.HKEY_CURRENT_USER, r"Software\Classes\vise\shell\open\command"
        ) as key:
            value, _ = winreg.QueryValueEx(key, "")
        return isinstance(value, str) and value.strip().lower() == protocol_command().strip().lower()
    except OSError:
        return False


def ensure_protocol_handler(icon_path: Path | None = None) -> bool:
    """Best-effort idempotent registration on Windows startup."""
    if sys.platform != "win32":
        return False
    try:
        if not is_protocol_registered():
            register_protocol_handler(icon_path=icon_path)
        return True
    except OSError:
        return False


def ipc_state_path(env: Mapping[str, str] | None = None) -> Path:
    """Path storing loopback IPC port and auth token for the running Manager."""
    return default_settings_path(env).parent / _IPC_FILENAME


def _atomic_write_json(path: Path, payload: dict[str, object]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f"{path.name}.{os.getpid()}.tmp")
    data = json.dumps(payload, separators=(",", ":")).encode("utf-8")
    try:
        tmp.write_bytes(data)
        os.replace(tmp, path)
    except Exception:
        try:
            tmp.unlink()
        except OSError:
            pass
        raise


class SingleInstanceServer:
    """Loopback TCP listener so browser ``vise://`` clicks reuse an open window."""

    def __init__(
        self,
        *,
        on_install: Callable[[str], None],
        on_focus: Callable[[], None] | None = None,
        ipc_path: Path | None = None,
        env: Mapping[str, str] | None = None,
    ) -> None:
        self._on_install = on_install
        self._on_focus = on_focus
        self._ipc_path = ipc_path or ipc_state_path(env)
        self.token = secrets.token_hex(32)
        self._closed = threading.Event()
        self._sock: socket.socket | None = None
        self._thread: threading.Thread | None = None
        self.port = 0

    def start(self) -> int:
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            sock.bind(("127.0.0.1", 0))
            sock.listen(8)
            sock.settimeout(0.25)
            self.port = int(sock.getsockname()[1])
            self._sock = sock
            _atomic_write_json(
                self._ipc_path,
                {"port": self.port, "token": self.token, "pid": os.getpid()},
            )
            self._thread = threading.Thread(
                target=self._serve, name="vise-ipc", daemon=True
            )
            self._thread.start()
            return self.port
        except Exception:
            sock.close()
            self._sock = None
            raise

    def _serve(self) -> None:
        sock = self._sock
        if sock is None:
            return
        while not self._closed.is_set():
            try:
                conn, _addr = sock.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            self._handle_client(conn)

    def _handle_client(self, conn: socket.socket) -> None:
        with conn:
            conn.settimeout(2.0)
            chunks: list[bytes] = []
            total = 0
            while total < _MAX_IPC_BYTES:
                try:
                    data = conn.recv(min(1024, _MAX_IPC_BYTES - total))
                except OSError:
                    return
                if not data:
                    break
                chunks.append(data)
                total += len(data)
                if b"\n" in data:
                    break
            raw = b"".join(chunks).split(b"\n", 1)[0]
            ok = False
            try:
                msg = json.loads(raw.decode("utf-8"))
                if (
                    isinstance(msg, dict)
                    and isinstance(msg.get("token"), str)
                    and hmac.compare_digest(msg["token"], self.token)
                ):
                    action = msg.get("action")
                    if action == "install":
                        slug = validate_slug(str(msg.get("slug", "")))
                        self._on_install(slug)
                        ok = True
                    elif action == "focus":
                        if self._on_focus is not None:
                            self._on_focus()
                        ok = True
            except Exception:
                ok = False
            try:
                conn.sendall((json.dumps({"ok": ok}) + "\n").encode("utf-8"))
            except OSError:
                pass

    def close(self) -> None:
        if self._closed.is_set():
            return
        self._closed.set()
        sock = self._sock
        self._sock = None
        if sock is not None:
            try:
                sock.close()
            except OSError:
                pass
        if self._thread is not None and self._thread.is_alive():
            self._thread.join(timeout=1.0)
        try:
            current = json.loads(self._ipc_path.read_text(encoding="utf-8"))
            if isinstance(current, dict) and current.get("token") == self.token:
                self._ipc_path.unlink(missing_ok=True)
        except OSError:
            pass
        except ValueError:
            pass


def try_forward_deep_link(
    slug: str | None = None,
    *,
    env: Mapping[str, str] | None = None,
    ipc_path: Path | None = None,
    timeout: float = 0.5,
) -> bool:
    """Forward an install slug (or focus request) to an already-running Manager."""
    target = ipc_path or ipc_state_path(env)
    try:
        state = json.loads(target.read_text(encoding="utf-8"))
        port = int(state["port"])
        token = str(state["token"])
    except (OSError, ValueError, TypeError, KeyError):
        return False
    if not (1 <= port <= 65535) or not token:
        return False

    payload: dict[str, object] = {
        "token": token,
        "action": "install" if slug else "focus",
    }
    if slug:
        payload["slug"] = validate_slug(slug)

    try:
        with socket.create_connection(("127.0.0.1", port), timeout=timeout) as conn:
            conn.settimeout(timeout)
            conn.sendall((json.dumps(payload, separators=(",", ":")) + "\n").encode("utf-8"))
            reply = b""
            while len(reply) < 512:
                chunk = conn.recv(256)
                if not chunk:
                    break
                reply += chunk
                if b"\n" in chunk:
                    break
        decoded = json.loads(reply.split(b"\n", 1)[0].decode("utf-8"))
        return isinstance(decoded, dict) and decoded.get("ok") is True
    except (OSError, ValueError, TypeError):
        return False
