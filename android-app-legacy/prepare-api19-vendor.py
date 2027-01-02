#!/usr/bin/env python3
"""Prepare the user-local combined offline Cargo vendor cache for the Android
API 19 (armeabi-v7a) legacy build.

The legacy native build compiles the Rust standard library from source
(`cargo -Z build-std=std,panic_unwind -Z build-std-features=panic-unwind`), so a
single offline vendor directory must provide BOTH:

  1. the Rust standard library's own crates.io dependencies, as bundled in the
     `rust-src` component of the active nightly toolchain, and
  2. the exact registry packages pinned by `android/Cargo.lock`.

This script builds that directory (default `~/.cache/sc6531-api19-vendor`) and
generates a user-local Cargo configuration (default
`~/.cache/sc6531-api19-cargo-config.toml`) that replaces crates.io with the
vendor directory. `build-legacy-rust.sh` passes that configuration to Cargo via
`cargo --config <file>`, keeping the build itself strictly offline and locked.

Behavior:
  - reads `android/Cargo.lock` read-only; neither lockfile is ever modified;
  - copies the rust-src vendor sources into the vendor directory (first run);
  - reuses packages that are already present with a verified checksum, and
    reuses matching rust-src vendor sources instead of downloading;
  - downloads ONLY missing locked registry crates from static.crates.io,
    verifying each archive against the lockfile SHA-256 before extraction;
  - extracts archives safely (no path traversal, links or device nodes) and
    writes `.cargo-checksum.json` so Cargo accepts the directory source;
  - stages all work in temporary directories INSIDE the vendor directory so the
    final install is a same-filesystem rename, and cleans them up afterwards;
  - never writes anything inside the repository checkout and never deletes a
    verified package, so repeated runs are safe no-ops.

A single directory source can hold two versions of the same crate (Cargo takes
the package identity from each subdirectory's Cargo.toml, not its name); when
the toolchain's bundled version differs from the locked one, the locked version
claims the plain directory name and the other copy gets a `<name>-<version>`
name.

Requires Python 3.11+ (standard library only), an active nightly Rust
toolchain, and the `rust-src` component (`rustup component add rust-src`).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.parse
import urllib.request
from pathlib import Path

CHECKSUM_FILE = ".cargo-checksum.json"
TMP_PREFIX = ".tmp-api19vendor-"
DEFAULT_VENDOR_DIR = Path.home() / ".cache" / "sc6531-api19-vendor"
DEFAULT_CONFIG_PATH = Path.home() / ".cache" / "sc6531-api19-cargo-config.toml"
DOWNLOAD_URL = "https://static.crates.io/crates/{name}/{name}-{version}.crate"
# rust-src layouts, current first.
RUST_VENDOR_CANDIDATES = (
    "lib/rustlib/src/rust/library/vendor",
    "lib/rustlib/src/rust/vendor",
    "lib/rustlib/src/rust-library/vendor",
)
RUST_LIBRARY_CANDIDATES = (
    "lib/rustlib/src/rust/library",
    "lib/rustlib/src/rust-library/library",
)
MIN_FREE_BYTES = 2 * 1024 * 1024 * 1024  # warn below ~2 GiB free


class PrepError(RuntimeError):
    """Fatal, user-facing preparation error."""


def log(msg: str) -> None:
    print(f"[prepare-api19-vendor] {msg}")


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def run_tool(argv: list[str]) -> str:
    try:
        proc = subprocess.run(argv, capture_output=True, text=True)
    except FileNotFoundError:
        raise PrepError(f"required tool not found in PATH: {argv[0]}") from None
    if proc.returncode != 0:
        raise PrepError(
            f"command failed: {' '.join(argv)}\n{proc.stderr.strip()}"
        )
    return proc.stdout.strip()


def first_existing(base: Path, relatives: tuple[str, ...]) -> Path | None:
    for rel in relatives:
        candidate = base / rel
        if candidate.is_dir():
            return candidate
    return None


# --------------------------------------------------------------------------
# Toolchain and lockfile discovery
# --------------------------------------------------------------------------

def resolve_explicit_rust_vendor(rust_vendor_override: Path) -> Path:
    """Validate an explicitly provided rust-src vendor directory."""
    vendor = rust_vendor_override.expanduser().resolve()
    if not vendor.is_dir():
        raise PrepError(f"--rust-vendor directory not found: {vendor}")
    if find_crate_dir(vendor, "libc") is None:
        log(
            f"warning: no libc package found in --rust-vendor {vendor}; "
            "the offline build will likely fail to compile std"
        )
    log("note: --rust-vendor given; skipping nightly/rust-src auto-detection "
        "(build-legacy-rust.sh still requires an active nightly with rust-src)")
    return vendor


def detect_rust_layout(sysroot_override: Path | None) -> tuple[str, Path, Path]:
    """Locate the active nightly sysroot, its std sources and vendor sources."""
    rustc_version = run_tool(["rustc", "--version"])
    if "nightly" not in rustc_version.lower():
        raise PrepError(
            f"active Rust toolchain is not nightly ({rustc_version}); "
            "the API 19 build needs -Z build-std, which requires nightly"
        )
    sysroot = (
        sysroot_override.expanduser()
        if sysroot_override
        else Path(run_tool(["rustc", "--print", "sysroot"]))
    ).resolve()
    library = first_existing(sysroot, RUST_LIBRARY_CANDIDATES)
    if library is None:
        raise PrepError(
            f"Rust standard library sources not found under {sysroot} — "
            "run: rustup component add rust-src"
        )
    vendor = first_existing(sysroot, RUST_VENDOR_CANDIDATES)
    if vendor is None:
        raise PrepError(
            f"rust-src vendor sources not found under {sysroot} — "
            "run: rustup component add rust-src"
        )
    if find_crate_dir(vendor, "libc") is None:
        raise PrepError(
            f"unexpected rust-src vendor layout at {vendor} (no libc package); "
            "pass --rust-vendor with the correct vendor directory"
        )
    return rustc_version, library, vendor


def load_locked_registry_packages(repo_root: Path) -> dict[tuple[str, str], str]:
    """Return {(name, version): sha256} for registry packages in android/Cargo.lock."""
    lock_path = repo_root / "android" / "Cargo.lock"
    if not lock_path.is_file():
        raise PrepError(f"missing {lock_path}")
    with lock_path.open("rb") as fh:
        data = tomllib.load(fh)
    locked: dict[tuple[str, str], str] = {}
    for pkg in data.get("package", []):
        source = pkg.get("source", "")
        if not str(source).startswith("registry+"):
            continue  # path/workspace packages are built from the checkout
        checksum = pkg.get("checksum")
        if not checksum:
            raise PrepError(
                f"locked registry package {pkg.get('name')} {pkg.get('version')} "
                "has no checksum in android/Cargo.lock"
            )
        locked[(str(pkg["name"]), str(pkg["version"]))] = str(checksum).lower()
    if not locked:
        raise PrepError("no registry packages found in android/Cargo.lock")
    return locked


# --------------------------------------------------------------------------
# Vendor directory introspection
# --------------------------------------------------------------------------

def crate_identity(crate_dir: Path) -> tuple[str, str] | None:
    """Return (name, version) from a crate directory's Cargo.toml, or None."""
    manifest = crate_dir / "Cargo.toml"
    if not manifest.is_file():
        return None
    try:
        with manifest.open("rb") as fh:
            data = tomllib.load(fh)
    except (tomllib.TOMLDecodeError, OSError):
        return None
    package = data.get("package")
    if not isinstance(package, dict):
        return None
    name = package.get("name")
    version = package.get("version")
    if not name or not version:
        return None
    return str(name), str(version)


def find_crate_dir(
    vendor_dir: Path,
    name: str,
    version: str | None = None,
) -> Path | None:
    """Find a crate by its Cargo.toml identity, not its directory name."""
    if not vendor_dir.is_dir():
        return None

    matches = []
    for entry in sorted(vendor_dir.iterdir()):
        if not entry.is_dir() or entry.name.startswith("."):
            continue

        identity = crate_identity(entry)
        if identity is None or identity[0] != name:
            continue
        if version is not None and identity[1] != version:
            continue

        matches.append(entry)

    if len(matches) > 1:
        identities = ", ".join(str(p) for p in matches)
        raise PrepError(
            f"multiple vendor directories found for {name}"
            f"{' ' + version if version else ''}: {identities}"
        )

    return matches[0] if matches else None


def checksum_info(crate_dir: Path) -> dict | None:
    """Return the parsed .cargo-checksum.json, or None if missing/unparseable."""
    path = crate_dir / CHECKSUM_FILE
    if not path.is_file():
        return None
    try:
        with path.open("r", encoding="utf-8") as fh:
            data = json.load(fh)
    except (json.JSONDecodeError, OSError, UnicodeDecodeError):
        return None
    return data if isinstance(data, dict) else None


def package_checksum(crate_dir: Path) -> str | None:
    """Return the package-level SHA-256 recorded in .cargo-checksum.json."""
    info = checksum_info(crate_dir)
    package = info.get("package") if info else None
    return str(package).lower() if package else None


def looks_like_crate_dir(path: Path) -> bool:
    return (path / "Cargo.toml").is_file() or (path / CHECKSUM_FILE).is_file()


def scan_vendor_dir(
    vendor_dir: Path,
) -> tuple[dict[tuple[str, str], tuple[str, str | None]], list[str]]:
    """Index a vendor directory.

    Returns ({(name, version): (dir_name, package_sha)}, invalid_dir_names).
    A dir is "invalid" when it looks like a crate but has an unparseable
    manifest or checksum file — Cargo refuses to load the whole directory
    source if a single package is broken, so these must be repaired.
    """
    index: dict[tuple[str, str], tuple[str, str | None]] = {}
    invalid: list[str] = []
    if not vendor_dir.is_dir():
        return index, invalid
    for entry in sorted(vendor_dir.iterdir()):
        if not entry.is_dir() or entry.name.startswith("."):
            continue
        ident = crate_identity(entry)
        info = checksum_info(entry)
        if ident is None or info is None:
            if looks_like_crate_dir(entry):
                invalid.append(entry.name)
            continue
        index[ident] = (entry.name, package_checksum(entry))
    return index, invalid


# --------------------------------------------------------------------------
# Safe archive handling
# --------------------------------------------------------------------------

def safe_extract_crate(archive: Path, dest: Path, name: str, version: str) -> None:
    """Extract a downloaded .crate archive into dest, rejecting unsafe members.

    Every member must live under the archive's single `<name>-<version>/`
    root; absolute paths, `..` traversal, symlinks, hardlinks and device
    nodes are rejected.
    """
    top = f"{name}-{version}"
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar:
            member_name = member.name
            if member_name.startswith("./"):
                member_name = member_name[2:]
            if member_name == top:
                relative = ""
            elif member_name.startswith(top + "/"):
                relative = member_name[len(top) + 1:]
            else:
                raise PrepError(
                    f"refusing to extract {member.name!r}: outside the "
                    f"{top}/ archive root"
                )
            if relative.startswith("/") or relative.startswith("\\"):
                raise PrepError(
                    f"refusing to extract {member.name!r}: absolute path"
                )
            if ".." in relative.split("/"):
                raise PrepError(
                    f"refusing to extract {member.name!r}: path traversal"
                )
            if not (member.isfile() or member.isdir()):
                raise PrepError(
                    f"refusing to extract {member.name!r}: "
                    "links and device nodes are not expected in .crate archives"
                )
            target = dest.joinpath(*relative.split("/")) if relative else dest
            if member.isdir():
                target.mkdir(parents=True, exist_ok=True)
            else:
                target.parent.mkdir(parents=True, exist_ok=True)
                source = tar.extractfile(member)
                if source is None:
                    raise PrepError(f"cannot read archive member {member.name!r}")
                with target.open("wb") as out:
                    shutil.copyfileobj(source, out)
                # .crate archives carry no exec bits for library sources, but
                # preserve the intent if a member is marked executable.
                os.chmod(target, 0o755 if member.mode & 0o111 else 0o644)


def download_crate(name: str, version: str, archive: Path) -> None:
    url = DOWNLOAD_URL.format(
        name=urllib.parse.quote(name, safe=""),
        version=urllib.parse.quote(version, safe=""),
    )
    request = urllib.request.Request(
        url, headers={"User-Agent": "sc6531-emu-android-prepare-api19-vendor/1.0"}
    )
    log(f"downloading {name} {version}")
    try:
        with urllib.request.urlopen(request, timeout=120) as response, \
                archive.open("wb") as out:
            shutil.copyfileobj(response, out)
    except Exception as exc:
        raise PrepError(f"download failed for {url}: {exc}") from exc


# --------------------------------------------------------------------------
# Vendor directory provisioning
# --------------------------------------------------------------------------

class VendorProvisioner:
    def __init__(self, vendor_dir: Path, rust_vendor: Path):
        self.vendor_dir = vendor_dir
        self.rust_vendor = rust_vendor
        self.index: dict[tuple[str, str], tuple[str, str | None]] = {}
        self.invalid: list[str] = []
        self.stats = {"reused": 0, "from_rust_src": 0, "downloaded": 0, "repaired": 0}

    # -- installation ------------------------------------------------------

    def _allocate_target(self, name: str, version: str) -> tuple[Path, bool]:
        """Pick the destination directory for (name, version).

        Returns (target, replace_existing). A plain `<name>` directory is
        preferred; a `<name>-<version>` name is used when the plain name is
        occupied by a different package. Only unparseable crate directories
        or same-identity directories that failed checksum verification are
        replaced — verified packages are never touched.
        """
        for candidate in (name, f"{name}-{version}"):
            target = self.vendor_dir / candidate
            if not target.exists():
                return target, False
            ident = crate_identity(target)
            if ident == (name, version):
                return target, True
            if ident is None and looks_like_crate_dir(target):
                return target, True
        raise PrepError(
            f"cannot place {name} {version}: both '{name}' and "
            f"'{name}-{version}' in {self.vendor_dir} are occupied by other "
            "packages — resolve this manually and re-run"
        )

    def _commit(self, staged: Path, name: str, version: str, sha: str | None) -> None:
        target, replace = self._allocate_target(name, version)
        if replace:
            self.stats["repaired"] += 1
            log(f"replacing unloadable/unverified directory {target.name}")
            shutil.rmtree(target)
        os.replace(staged, target)  # same-filesystem rename
        self.index[(name, version)] = (target.name, sha)

    def _stage_copy(self, source: Path) -> Path:
        tmp_root = Path(tempfile.mkdtemp(prefix=TMP_PREFIX, dir=self.vendor_dir))
        staged = tmp_root / "src"
        shutil.copytree(source, staged)
        return staged

    def _install_from_rust_src(self, source: Path, name: str, version: str) -> None:
        staged = self._stage_copy(source)
        try:
            self._commit(staged, name, version, package_checksum(staged))
            self.stats["from_rust_src"] += 1
        finally:
            shutil.rmtree(staged.parent, ignore_errors=True)

    def _install_download(self, name: str, version: str, sha: str) -> None:
        tmp_root = Path(tempfile.mkdtemp(prefix=TMP_PREFIX, dir=self.vendor_dir))
        try:
            archive = tmp_root / "package.crate"
            download_crate(name, version, archive)
            actual = sha256_file(archive)
            if actual != sha:
                raise PrepError(
                    f"checksum mismatch for {name} {version}: downloaded "
                    f"{actual}, lockfile says {sha}"
                )
            staged = tmp_root / "src"
            staged.mkdir()
            safe_extract_crate(archive, staged, name, version)
            file_checksums = {
                file_path.relative_to(staged).as_posix(): sha256_file(file_path)
                for file_path in sorted(staged.rglob("*"))
                if file_path.is_file()
            }
            with (staged / CHECKSUM_FILE).open("w", encoding="utf-8") as fh:
                json.dump(
                    {"files": file_checksums, "package": sha},
                    fh,
                    sort_keys=True,
                )
                fh.write("\n")
            self._commit(staged, name, version, sha)
            self.stats["downloaded"] += 1
        finally:
            # Removes the downloaded archive together with the staging area.
            shutil.rmtree(tmp_root, ignore_errors=True)

    # -- passes ------------------------------------------------------------

    def provision_locked(self, locked: dict[tuple[str, str], str]) -> None:
        for (name, version), sha in sorted(locked.items()):
            existing = self.index.get((name, version))
            if existing is not None and existing[1] == sha:
                self.stats["reused"] += 1
                continue
            src = find_crate_dir(self.rust_vendor, name, version)
            if src is not None and package_checksum(src) == sha:
                self._install_from_rust_src(src, name, version)
            else:
                self._install_download(name, version, sha)

    def provision_rust_src_deps(self) -> None:
        for entry in sorted(self.rust_vendor.iterdir()):
            if not entry.is_dir() or entry.name.startswith("."):
                continue
            ident = crate_identity(entry)
            if ident is None:
                continue
            name, version = ident
            if (name, version) in self.index:
                existing_sha = self.index[(name, version)][1]
                src_sha = package_checksum(entry)
                if src_sha is not None and existing_sha is not None \
                        and src_sha != existing_sha:
                    log(
                        f"warning: keeping existing {name} {version} "
                        "(its checksum differs from the rust-src copy)"
                    )
                continue
            self._install_from_rust_src(entry, name, version)

    def cleanup_stale_tmp(self) -> None:
        if not self.vendor_dir.is_dir():
            return
        for entry in self.vendor_dir.glob(TMP_PREFIX + "*"):
            if entry.is_dir():
                log(f"removing stale staging directory {entry.name}")
                shutil.rmtree(entry, ignore_errors=True)


# --------------------------------------------------------------------------
# Cargo configuration
# --------------------------------------------------------------------------

def config_text(vendor_dir: Path) -> str:
    return (
        "# Generated by android-app-legacy/prepare-api19-vendor.py — do not edit.\n"
        "# Combined offline vendor directory (rust-src standard library sources\n"
        "# plus the packages locked by android/Cargo.lock) for the API 19\n"
        "# build-std build. Consumed by build-legacy-rust.sh via `cargo --config`.\n"
        "\n"
        "[source.crates-io]\n"
        "replace-with = \"vendored-sources\"\n"
        "\n"
        "[source.vendored-sources]\n"
        f"directory = {json.dumps(str(vendor_dir))}\n"
    )


def configured_vendor_directory(config: dict) -> str | None:
    """Return the directory selected by source.crates-io.replace-with."""
    sources = config.get("source")
    if not isinstance(sources, dict):
        return None

    crates_io = sources.get("crates-io")
    if not isinstance(crates_io, dict):
        return None

    alias = crates_io.get("replace-with")
    if not isinstance(alias, str):
        return None

    selected_source = sources.get(alias)
    if not isinstance(selected_source, dict):
        return None

    directory = selected_source.get("directory")
    return directory if isinstance(directory, str) else None


def ensure_config(config_path: Path, vendor_dir: Path) -> str:
    """Create or refresh the user-local Cargo config; never loses content.

    If the file already points crates.io at exactly this vendor directory, it
    is left untouched (extra keys/comments in it are preserved). If it exists
    but differs, it is backed up to `<file>.bak` before being rewritten.
    """
    text = config_text(vendor_dir)
    if config_path.is_file():
        try:
            with config_path.open("rb") as fh:
                data = tomllib.load(fh)
            configured = configured_vendor_directory(data)
            if (
                configured is not None
                and Path(configured).expanduser().resolve()
                == vendor_dir.expanduser().resolve()
            ):
                return "already correct, left unchanged"
        except (tomllib.TOMLDecodeError, OSError):
            pass
        backup = config_path.with_name(config_path.name + ".bak")
        shutil.copy2(config_path, backup)
        config_path.write_text(text, encoding="utf-8")
        return f"updated (previous version saved as {backup})"
    config_path.parent.mkdir(parents=True, exist_ok=True)
    config_path.write_text(text, encoding="utf-8")
    return "created"


# --------------------------------------------------------------------------
# Main
# --------------------------------------------------------------------------

def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Prepare the combined offline vendor cache for the "
                    "Android API 19 legacy Rust build."
    )
    parser.add_argument(
        "--repo-root", type=Path, default=None,
        help="repository root containing android/Cargo.lock "
             "(default: the parent of this script's directory)",
    )
    parser.add_argument(
        "--vendor-dir", type=Path, default=None,
        help=f"vendor directory to build (default: {DEFAULT_VENDOR_DIR}, or "
             "the directory already named by the existing Cargo config)",
    )
    parser.add_argument(
        "--config", type=Path, default=None,
        help=f"user-local Cargo config to generate "
             f"(default: {DEFAULT_CONFIG_PATH})",
    )
    parser.add_argument(
        "--rust-vendor", type=Path, default=None,
        help="rust-src vendor directory to reuse (default: auto-detect from "
             "the active nightly sysroot)",
    )
    parser.add_argument(
        "--sysroot", type=Path, default=None,
        help="Rust sysroot to use (default: `rustc --print sysroot`)",
    )
    args = parser.parse_args(argv)

    repo_root = (
        args.repo_root if args.repo_root
        else Path(__file__).resolve().parent.parent
    ).expanduser().resolve()

    if args.rust_vendor is not None:
        rustc_version = None
        rust_library = None
        rust_vendor = resolve_explicit_rust_vendor(args.rust_vendor)
    else:
        rustc_version, rust_library, rust_vendor = detect_rust_layout(args.sysroot)
    locked = load_locked_registry_packages(repo_root)

    config_path = (args.config or DEFAULT_CONFIG_PATH).expanduser()
    vendor_from_config = None
    if config_path.is_file():
        try:
            with config_path.open("rb") as fh:
                cfg = tomllib.load(fh)
            vendor_from_config = configured_vendor_directory(cfg)
        except (tomllib.TOMLDecodeError, OSError):
            vendor_from_config = None
    vendor_dir = Path(
        args.vendor_dir or vendor_from_config or DEFAULT_VENDOR_DIR
    ).expanduser().resolve()

    log(f"rust toolchain   : {rustc_version or '(not checked; --rust-vendor given)'}")
    log(f"std sources      : {rust_library or '(not checked; --rust-vendor given)'}")
    log(f"rust-src vendor  : {rust_vendor}")
    log(f"lockfile         : {repo_root / 'android' / 'Cargo.lock'} "
        f"({len(locked)} registry packages)")
    log(f"vendor directory : {vendor_dir}")
    log(f"cargo config     : {config_path}")

    vendor_dir.mkdir(parents=True, exist_ok=True)
    free = shutil.disk_usage(vendor_dir).free
    if free < MIN_FREE_BYTES:
        log(
            f"warning: only {free / (1 << 30):.1f} GiB free on the filesystem "
            f"holding {vendor_dir}; the combined vendor cache can be large"
        )

    provisioner = VendorProvisioner(vendor_dir, rust_vendor)
    provisioner.cleanup_stale_tmp()
    provisioner.index, provisioner.invalid = scan_vendor_dir(vendor_dir)

    provisioner.provision_locked(locked)
    provisioner.provision_rust_src_deps()

    # Final on-disk validation: every locked crate must be present with the
    # exact lockfile checksum, and no unloadable package directory may remain
    # (a single broken one makes Cargo reject the whole directory source).
    index, invalid = scan_vendor_dir(vendor_dir)
    missing = [
        f"{name} {version}"
        for (name, version), sha in sorted(locked.items())
        if index.get((name, version), (None, None))[1] != sha
    ]
    if missing:
        raise PrepError(
            "locked packages missing or unverified after provisioning: "
            + ", ".join(missing)
        )
    if invalid:
        raise PrepError(
            "unloadable package directories remain in the vendor cache "
            "(Cargo would reject the whole directory source): "
            + ", ".join(invalid)
            + " — remove them manually and re-run this script"
        )

    config_action = ensure_config(config_path, vendor_dir)

    total = len(index)
    log(f"vendor cache ready: {total} packages in {vendor_dir}")
    log(
        f"packages: {provisioner.stats['reused']} reused (already verified), "
        f"{provisioner.stats['from_rust_src']} copied from rust-src, "
        f"{provisioner.stats['downloaded']} downloaded+verified, "
        f"{provisioner.stats['repaired']} repaired"
    )
    log(f"cargo config {config_path}: {config_action}")
    log("next step: android-app-legacy/build-legacy-rust.sh")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except PrepError as exc:
        print(f"error: {exc}", file=sys.stderr)
        sys.exit(1)
    except KeyboardInterrupt:
        print("interrupted", file=sys.stderr)
        sys.exit(130)
