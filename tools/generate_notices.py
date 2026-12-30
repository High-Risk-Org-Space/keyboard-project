#!/usr/bin/env python3
"""Generate THIRD-PARTY-NOTICES.txt for inclusion inside shipped packages.

Source of truth is ASSETS_ATTRIBUTION.md (attribution registry) plus the
licence texts fetched as pinned inputs into data/raw/external/licenses/
(see scripts/dict-inputs.tsv) and licenses/GPL-3.0.txt. Deterministic:
no timestamps, stable ordering, so identical inputs give identical output.

Usage:
    python3 tools/generate_notices.py [--out PATH] [--gpl | --no-gpl]

--gpl (default) states the separable GPL-3.0 rime-ice fill layer is
included and appends the GPL-3.0 text. --no-gpl is for --clean dictionary
builds, which exclude that layer. Packaging fallbacks that do not know
which dictionary they carry should keep the default: including the GPL
text when the layer is absent is harmless, omitting it when present is not.
"""

import argparse
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def parse_attribution(text):
    """Return (code_deps, assets) rows from ASSETS_ATTRIBUTION.md tables.

    code_deps: list of (crate, license, use)
    assets: list of dicts with id/creator/source/license/usage
    Only table rows are parsed; prose is ignored. Malformed rows are
    skipped rather than failing packaging.
    """
    code_deps = []
    assets = []
    section = None
    for line in text.splitlines():
        if line.startswith("## "):
            section = line[3:].strip().lower()
            continue
        if not line.startswith("|") or "---" in line:
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if not cells or cells[0].lower() in ("crate", "asset identifier"):
            continue
        if section and section.startswith("code dependencies") and len(cells) >= 3:
            code_deps.append((cells[0], cells[1], cells[2]))
        elif section and section.startswith("active assets") and len(cells) >= 5:
            assets.append(
                {
                    "id": cells[0].strip("`"),
                    "creator": cells[1],
                    "source": cells[2],
                    "license": cells[3],
                    "usage": cells[4],
                }
            )
    return code_deps, assets


def licence_texts(root, include_gpl):
    """Yield (title, text) for each licence text available on disk."""
    ext_lic = root / "data" / "raw" / "external" / "licenses"
    if ext_lic.is_dir():
        for path in sorted(ext_lic.iterdir()):
            if path.is_file():
                yield path.name, path.read_text(encoding="utf-8", errors="replace")
    rime_lic = root / "data" / "raw" / "external" / "rime-ice" / "LICENSE"
    if include_gpl and rime_lic.is_file():
        yield "rime-ice LICENSE", rime_lic.read_text(
            encoding="utf-8", errors="replace"
        )
    lic_dir = root / "licenses"
    if lic_dir.is_dir():
        for path in sorted(lic_dir.iterdir()):
            if not path.is_file():
                continue
            if path.name == "GPL-3.0.txt" and not include_gpl:
                continue
            yield path.name, path.read_text(encoding="utf-8", errors="replace")


def render(root, include_gpl=True):
    attribution = (root / "ASSETS_ATTRIBUTION.md").read_text(encoding="utf-8")
    code_deps, assets = parse_attribution(attribution)

    out = []
    out.append("Third-party notices")
    out.append("===================")
    out.append("")
    out.append(
        "This package contains in-house data compiled "
        "together with the third-party data and code listed below. "
        "Dictionary inputs are pinned to exact upstream revisions with "
        "SHA-256 hashes; see dict-inputs-manifest.tsv where shipped, and "
        "scripts/dict-inputs.tsv in the source repository."
    )
    out.append("")
    if include_gpl:
        out.append(
            "The default dictionary additionally contains a separable "
            "GPL-3.0 fill layer derived from rime-ice (cn_dicts/8105 + "
            "cn_dicts/base). The full GPL-3.0 text is included below. "
            "Corresponding source for the exact release is the tagged "
            "source in the project repository plus the pinned inputs "
            "listed in the manifest."
        )
    else:
        out.append(
            "This dictionary was built with the GPL layer excluded "
            "(--clean); it contains no rime-ice data."
        )
    out.append("")
    out.append("Data assets")
    out.append("-----------")
    out.append("")
    for asset in assets:
        if asset["id"] == "rime-ice" and not include_gpl:
            continue
        out.append(f"* {asset['id']}")
        out.append(f"  Creator/origin: {asset['creator']}")
        out.append(f"  Source: {asset['source']}")
        out.append(f"  License: {asset['license']}")
        out.append(f"  Usage: {asset['usage']}")
        out.append("")
    if code_deps:
        out.append("Code dependencies")
        out.append("-----------------")
        out.append("")
        for crate, lic, use in code_deps:
            out.append(f"* {crate}")
            out.append(f"  License: {lic}")
            out.append(f"  Usage: {use}")
            out.append("")
    texts = list(licence_texts(root, include_gpl))
    if texts:
        out.append("Licence texts")
        out.append("-------------")
        out.append("")
        out.append(
            "Texts fetched as pinned inputs at dictionary build time. "
            "Sources without a separate licence file in their pinned "
            "revision (Hugging Face datasets/model) are covered by the "
            "attribution entries above."
        )
        out.append("")
        for title, text in texts:
            out.append(f"----- {title} -----")
            out.append("")
            out.append(text.rstrip("\n"))
            out.append("")
    return "\n".join(out).rstrip("\n") + "\n"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out",
        default=str(ROOT / "data" / "THIRD-PARTY-NOTICES.txt"),
        help="output path (default: data/THIRD-PARTY-NOTICES.txt)",
    )
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--gpl", dest="gpl", action="store_true", default=True)
    group.add_argument("--no-gpl", dest="gpl", action="store_false")
    args = parser.parse_args(argv)

    out_path = pathlib.Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(render(ROOT, include_gpl=args.gpl), encoding="utf-8")
    print(f"generate_notices: wrote {out_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
