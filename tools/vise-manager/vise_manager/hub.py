"""Client for browsing and SHA-256-verified installing mods from vise.website."""

from __future__ import annotations

import hashlib
import json
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

from .models import APP_VERSION, ViseManagerError

DEFAULT_HUB_URL = "https://vise.website"
HUB_CATALOG_SCHEMA = "vise.hub_catalog.v1"
MAX_HUB_MOD_BYTES = 200 * 1024 * 1024  # 200 MiB ceiling
USER_AGENT = f"VISE-Manager/{APP_VERSION}"


class HubError(ViseManagerError):
    """Raised when querying or downloading from the VISE Mod Hub fails."""


def normalize_hub_url(raw: str | None) -> str:
    """Validate and normalize a hub base URL, defaulting to ``https://vise.website``."""
    text = (raw or "").strip().rstrip("/")
    if not text:
        return DEFAULT_HUB_URL
    parsed = urllib.parse.urlparse(text)
    if parsed.scheme not in ("https", "http") or not parsed.netloc:
        raise HubError("Mod Hub URL must start with https:// or http:// and include a host.")
    return f"{parsed.scheme}://{parsed.netloc}{parsed.path}".rstrip("/")


def _is_valid_sha256(value: str) -> bool:
    if len(value) != 64:
        return False
    return all(ch in "0123456789abcdefABCDEF" for ch in value)


def fetch_hub_catalog(
    hub_url: str = DEFAULT_HUB_URL,
    *,
    query: str = "",
    category: str = "",
    mod_type: str = "",
    sort: str = "trending",
    page: int = 1,
    limit: int = 24,
    timeout: float = 12.0,
) -> dict[str, Any]:
    """Query ``/api/v1/manager/catalog`` on ``hub_url`` and return normalized catalog JSON."""
    base = normalize_hub_url(hub_url)
    params: dict[str, str] = {
        "sort": (sort or "trending").strip().lower(),
        "page": str(max(1, int(page))),
        "limit": str(min(50, max(1, int(limit)))),
    }
    if query and query.strip():
        params["q"] = query.strip()
    if category and category.strip() and category.strip().lower() != "all":
        params["category"] = category.strip().lower()
    if mod_type and mod_type.strip():
        params["mod_type"] = mod_type.strip().lower()

    url = f"{base}/api/v1/manager/catalog?{urllib.parse.urlencode(params)}"
    req = urllib.request.Request(
        url,
        headers={
            "Accept": "application/json",
            "User-Agent": USER_AGENT,
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read(2 * 1024 * 1024)
    except urllib.error.HTTPError as exc:
        raise HubError(f"Mod Hub returned HTTP {exc.code} from {base}.") from exc
    except urllib.error.URLError as exc:
        raise HubError(f"Could not reach {base}: {exc.reason}") from exc
    except OSError as exc:
        raise HubError(f"Network error contacting {base}: {exc}") from exc

    try:
        payload = json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, ValueError) as exc:
        raise HubError(f"Invalid JSON catalog response from {base}.") from exc

    if not isinstance(payload, dict) or payload.get("schema") != HUB_CATALOG_SCHEMA:
        raise HubError(f"Unexpected catalog schema from {base} (expected {HUB_CATALOG_SCHEMA}).")

    items_raw = payload.get("items")
    if not isinstance(items_raw, list):
        items_raw = []

    items: list[dict[str, Any]] = []
    for entry in items_raw:
        if not isinstance(entry, dict):
            continue
        slug = str(entry.get("slug") or "").strip()
        title = str(entry.get("title") or "").strip()
        download_url = str(entry.get("download_url") or "").strip()
        if not slug or not title or not download_url:
            continue
        if download_url.startswith("/"):
            download_url = f"{base}{download_url}"
        cover_url = str(entry.get("cover_url") or "").strip()
        if cover_url.startswith("/"):
            cover_url = f"{base}{cover_url}"
        page_url = str(entry.get("page_url") or f"{base}/mod/{urllib.parse.quote(slug)}").strip()
        if page_url.startswith("/"):
            page_url = f"{base}{page_url}"

        items.append(
            {
                "slug": slug,
                "title": title,
                "summary": str(entry.get("summary") or "").strip(),
                "category": str(entry.get("category") or "scripts").strip(),
                "mod_type": str(entry.get("mod_type") or "script").strip(),
                "tags": [str(t) for t in entry.get("tags", []) if isinstance(t, str)][:6],
                "featured": bool(entry.get("featured", False)),
                "author": str(entry.get("author") or "").strip(),
                "author_display": str(entry.get("author_display") or entry.get("author") or "").strip(),
                "verified_author": bool(entry.get("verified_author", False)),
                "latest_version": str(entry.get("latest_version") or "").strip(),
                "min_vise_version": str(entry.get("min_vise_version") or "1.0.0").strip(),
                "target_build": str(entry.get("target_build") or "1.0.2.1").strip(),
                "file_name": str(entry.get("file_name") or "").strip(),
                "file_size": int(entry.get("file_size") or 0),
                "sha256": str(entry.get("sha256") or "").strip().lower(),
                "downloads": int(entry.get("downloads") or 0),
                "likes": int(entry.get("likes") or 0),
                "risk_flags": [str(r) for r in entry.get("risk_flags", []) if isinstance(r, str)],
                "cover_url": cover_url,
                "download_url": download_url,
                "page_url": page_url,
                "updated_at": str(entry.get("updated_at") or "").strip(),
            }
        )

    return {
        "schema": HUB_CATALOG_SCHEMA,
        "hub_url": base,
        "page": int(payload.get("page") or 1),
        "pages": max(1, int(payload.get("pages") or 1)),
        "total": int(payload.get("total") or len(items)),
        "items": items,
    }


def download_and_verify_mod(
    download_url: str,
    *,
    expected_sha256: str,
    dest_path: Path,
    max_bytes: int = MAX_HUB_MOD_BYTES,
    timeout: float = 60.0,
) -> Path:
    """Download a mod package to ``dest_path`` and verify its SHA-256 strictly."""
    parsed = urllib.parse.urlparse((download_url or "").strip())
    if parsed.scheme not in ("https", "http") or not parsed.netloc:
        raise HubError("Invalid mod download URL (only http/https URLs are permitted).")

    expected = (expected_sha256 or "").strip().lower()
    if not _is_valid_sha256(expected):
        raise HubError("Missing or malformed expected SHA-256 checksum for mod package.")

    dest_path.parent.mkdir(parents=True, exist_ok=True)
    req = urllib.request.Request(
        download_url.strip(),
        headers={"User-Agent": USER_AGENT},
    )
    hasher = hashlib.sha256()
    total = 0

    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            hdr_sha = (resp.headers.get("X-VISE-SHA256") or "").strip().lower()
            if hdr_sha and hdr_sha != expected:
                raise HubError(
                    "Server SHA-256 header does not match catalog checksum; aborting download."
                )
            with dest_path.open("wb") as out:
                while True:
                    chunk = resp.read(65536)
                    if not chunk:
                        break
                    total += len(chunk)
                    if total > max_bytes:
                        raise HubError(
                            f"Downloaded mod exceeds maximum size limit ({max_bytes // (1024 * 1024)} MB)."
                        )
                    hasher.update(chunk)
                    out.write(chunk)
    except HubError:
        dest_path.unlink(missing_ok=True)
        raise
    except urllib.error.HTTPError as exc:
        dest_path.unlink(missing_ok=True)
        raise HubError(f"Download failed with HTTP {exc.code}.") from exc
    except urllib.error.URLError as exc:
        dest_path.unlink(missing_ok=True)
        raise HubError(f"Download network error: {exc.reason}") from exc
    except OSError as exc:
        dest_path.unlink(missing_ok=True)
        raise HubError(f"Could not download mod file: {exc}") from exc

    actual = hasher.hexdigest().lower()
    if actual != expected:
        dest_path.unlink(missing_ok=True)
        raise HubError(
            f"SHA-256 checksum mismatch (expected {expected[:12]}..., got {actual[:12]}...). Install aborted."
        )
    return dest_path
