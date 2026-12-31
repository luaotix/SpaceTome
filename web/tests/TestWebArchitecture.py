#!/usr/bin/env python3
"""Static architecture guard for web/src presentation contracts."""

from pathlib import Path
import os
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / "src"

REQUIRED_SCALE_TOKENS = [
    "--text-micro",
    "--text-caption",
    "--text-label",
    "--text-body",
    "--text-title-sm",
    "--text-title-md",
    "--text-title-lg",
    "--text-metric",
    "--text-hero",
    "--text-display",
]

REQUIRED_THEME_TOKENS = [
    "--bg-canvas",
    "--bg-surface",
    "--bg-inset",
    "--bg-elevated",
    "--bg-hover",
    "--bg-glass",
    "--ink-primary",
    "--ink-secondary",
    "--ink-muted",
    "--ink-inverse",
    "--border-subtle",
    "--border-strong",
    "--focus-ring",
    "--shadow-card",
    "--shadow-popover",
    "--accent",
    "--accent-soft",
    "--accent-ink",
    "--left",
    "--left-soft",
    "--left-ink",
    "--right",
    "--right-soft",
    "--right-ink",
    "--status-ok",
    "--status-warn",
    "--status-error",
    *(f"--chart-{i}" for i in range(1, 11)),
    "--chart-grid",
    "--chart-neutral",
    "--category-english",
    "--tooltip-bg",
    "--tooltip-ink",
    "--font-ui",
    "--font-display",
    "--font-num",
    "--font-mono",
    "--radius-control",
    "--radius-card",
    "--radius-panel",
]

REQUIRED_EXHIBIT_SCORE_TOKENS = [
    "--fs-keys",
    "--fs-writing",
    "--fs-copper",
    "--fs-title",
    "--fs-ink",
    "--fs-muted",
    "--fs-edge",
    "--fs-paper",
    "--fs-base-paper",
    "--fs-paper-shade",
    "--fs-medal-face-bg",
    "--fs-plate-paper-light",
    "--fs-plate-paper-dark",
    "--fs-plate-rim",
    "--fs-plate-ink",
]

DECOUPLED_JS = [
    WEB / "app.js",
    WEB / "shared" / "theme.js",
    WEB / "shared" / "charts.js",
    WEB / "shared" / "navigation.js",
    WEB / "shared" / "header-telemetry.js",
    WEB / "score" / "score-card-view.js",
    WEB / "keyboard" / "hands-view.js",
    WEB / "keyboard" / "keyboard-heatmap-view.js",
    WEB / "space" / "space-view.js",
]

FORBIDDEN_JS_PATTERNS = [
    re.compile(r"['\"](forest|steampunk|tide|observatory)['\"]"),
    re.compile(r"dataset\.theme\s*[!=]==?\s*['\"]light['\"]"),
    re.compile(r"includes\([^)]*['\"]light['\"]"),
    re.compile(r"\bscoreThemes\b"),
]


def parse_registry(registry_path: Path):
    text = registry_path.read_text(encoding="utf-8")
    blocks = re.findall(r"Object\.freeze\(\{([^}]+)\}\)", text)
    themes = []
    for block in blocks:
        fields = dict(re.findall(r"(\w+):\s*'([^']+)'", block))
        if {"id", "scheme", "stylesheet"} <= fields.keys():
            ramp = re.search(r"heatmap:\s*heatmap\(([^)]+)\)", block)
            fields["colors"] = re.findall(r"\[(\d+),\s*(\d+),\s*(\d+)\]", ramp[1]) if ramp else []
            themes.append(fields)
    return themes


def defined_vars(css_text: str) -> set[str]:
    return set(re.findall(r"(--[a-z0-9-]+)\s*:", css_text))


def main() -> int:
    errors: list[str] = []
    checks: list[str] = []

    arch_doc = WEB / "ARCHITECTURE.md"
    if not arch_doc.is_file():
        errors.append("Missing web/src/ARCHITECTURE.md")
    else:
        checks.append("ARCHITECTURE.md present")

    base_css = WEB / "styles" / "base.css"
    if not base_css.is_file():
        errors.append("Missing web/src/styles/base.css")
    else:
        base_text = base_css.read_text(encoding="utf-8")
        if "@layer base, shell, components, domain, theme;" not in base_text:
            errors.append("styles/base.css missing @layer declaration")
        base_vars = defined_vars(base_text)
        missing_scale = [t for t in REQUIRED_SCALE_TOKENS if t not in base_vars]
        if missing_scale:
            errors.append(f"styles/base.css missing 7+3 scale tokens: {missing_scale}")
        missing_fallback = [t for t in REQUIRED_THEME_TOKENS if t not in base_vars]
        if missing_fallback:
            errors.append(f"styles/base.css missing fallback semantic tokens: {missing_fallback}")
        if not missing_scale and not missing_fallback:
            checks.append("styles/base.css @layer + 7+3 scale + fallback tokens complete")

    registry_path = WEB / "themes" / "registry.js"
    if not registry_path.is_file():
        errors.append("Missing web/src/themes/registry.js")
        themes = []
    else:
        themes = parse_registry(registry_path) + parse_registry(registry_path.with_name('showcases.js'))
        registered = {theme["id"] for theme in themes}
        if not {"light", "forest", "steampunk", "tide"} <= registered or len(registered) != len(themes):
            errors.append(f"Missing or duplicate theme registration: {registered}")
        else:
            checks.append(f"themes/registry.js registers {len(themes)} themes ({', '.join(t['id'] for t in themes)})")

    for theme in themes:
        tid = theme["id"]
        if len(theme["colors"]) != 7 or any(int(c) > 255 for rgb in theme["colors"] for c in rgb):
            errors.append(f"Theme '{tid}' needs one ink and six valid sRGB heatmap stops")
        css_rel = theme["stylesheet"].removeprefix("/assets/")
        css_path = WEB / css_rel
        if not css_path.is_file():
            errors.append(f"Theme '{tid}' missing stylesheet {css_path}")
            continue
        css_text = css_path.read_text(encoding="utf-8")
        if f":root[data-theme='{tid}']" not in css_text:
            errors.append(f"Theme '{tid}' stylesheet missing :root[data-theme='{tid}']")
        vars_set = defined_vars(css_text)
        missing = [t for t in REQUIRED_THEME_TOKENS if t not in vars_set]
        if missing:
            errors.append(f"Theme '{tid}' missing semantic tokens: {missing}")
        if theme["scheme"] == "dark" or theme.get("exhibit"):
            missing_score = [t for t in REQUIRED_EXHIBIT_SCORE_TOKENS if t not in vars_set]
            if missing_score:
                errors.append(f"Theme '{tid}' missing score card tokens: {missing_score}")
        if not missing:
            checks.append(f"themes/{tid}/theme.css implements all {len(REQUIRED_THEME_TOKENS)} semantic tokens")

    for js_path in DECOUPLED_JS:
        if not js_path.is_file():
            errors.append(f"Missing decoupled JS file: {js_path}")
            continue
        js_text = js_path.read_text(encoding="utf-8")
        hits = []
        for pattern in FORBIDDEN_JS_PATTERNS:
            for match in pattern.finditer(js_text):
                hits.append(match.group(0))
        if hits:
            errors.append(f"{js_path.relative_to(ROOT)} still contains hardcoded theme names: {hits}")
        else:
            checks.append(f"{js_path.relative_to(WEB)} has zero theme-name hardcoding")

    template_path = WEB / "stats-template.html"
    tpl = template_path.read_text(encoding="utf-8")
    if "/assets/styles/base.css" not in tpl:
        errors.append("stats-template.html missing styles/base.css link")
    if "/assets/styles/visual-polish.css" not in tpl:
        errors.append("stats-template.html missing styles/visual-polish.css link")
    if not (WEB / "styles" / "visual-polish.css").is_file():
        errors.append("Missing web/src/styles/visual-polish.css")
    polish = tpl.find('href="/assets/styles/visual-polish.css"')
    for file in ("details.css", "score.css", "hardware.css", "reading.css"):
        stylesheet = WEB / "themes" / "forest" / file
        ref = f'href="/assets/themes/forest/{file}"'
        if not stylesheet.is_file() or tpl.count(ref) != 1 or tpl.find(ref) <= polish:
            errors.append(f"stats-template.html should load themes/forest/{file} once after visual-polish.css")
    if not any("themes/forest/" in error for error in errors):
        checks.append("Forest detail stylesheets follow the shared controls")
    for field in ("ov-keys", "ov-clicks", "ov-chars", "ov-commits", "ov-combos", "ov-press-count", "ov-writing", "ov-writing-note"):
        if tpl.count(f'id="{field}"') != 1:
            errors.append(f"stats-template.html should have exactly one #{field}")
    if not any("#ov-" in error for error in errors):
        checks.append("Four overview metrics have unique primary and secondary fields")
    for name in ("collection-state", "observatory", "ob-detail", "ob-return", "tide", "tide-return"):
        if tpl.count(f'id="{name}"') != 1:
            errors.append(f"stats-template.html should have exactly one #{name}")
    plates = WEB / "themes" / "steampunk" / "art"
    if any(plates.rglob("*.png")) or "art/compat/" in (plates.parent / "observatory.js").read_text("utf-8"):
        errors.append("Observatory backdrops must use only the five WebP plates")
    for page in ("home", "keyboard", "space", "text", "writing"):
        plate = WEB / "themes" / "steampunk" / "art" / f"{page}.webp"
        header = plate.read_bytes()[:12] if plate.is_file() else b""
        if tpl.count(f'id="{page}-exhibit"') != 1 or tpl.count(f'data-exhibit-page="{page}"') != 1:
            errors.append(f"stats-template.html needs a single shared exhibit route for {page}")
        if header[:4] != b"RIFF" or header[8:] != b"WEBP":
            errors.append(f"Missing observatory entry or WebP plate for {page}")
        still = WEB / "themes" / "tide" / "art" / f"{page}.webp"
        header = still.read_bytes()[:12] if still.is_file() else b""
        if header[:4] != b"RIFF" or header[8:] != b"WEBP":
            errors.append(f"Missing museum fallback for {page}")
    if not any("museum fallback" in error for error in errors):
        checks.append("All five museum rooms have local WebP fallback views")
    if not any("observatory" in error for error in errors):
        checks.append("Five observatory routes and local WebP plates are present")
    for telemetry_id in ("header-clock", "header-score", "header-sync-time"):
        if f'id="{telemetry_id}"' not in tpl:
            errors.append(f"stats-template.html missing #{telemetry_id}")
    if "dataset.scheme" not in tpl:
        errors.append("stats-template.html pre-paint script missing dataset.scheme")
    dist = ROOT / "dist" / "Desktop"
    prepaint = (dist / "index.html").read_text(encoding="utf-8").partition('rel="stylesheet"')[0]
    aggregate = (WEB / "themes.css").read_text(encoding="utf-8")
    hosts = set()
    for theme in themes:
        tid = theme["id"]
        if f'"{tid}":"{theme["scheme"]}"' not in prepaint:
            errors.append(f"stats-template.html pre-paint scheme mismatch for {tid}")
        if tpl.count(f'data-set-theme="{tid}"') != 1 or tpl.count(f'id="{theme.get("faviconSymbol")}"') != 1:
            errors.append(f"stats-template.html missing or duplicate picker/icon for {tid}")
        if f"./themes/{tid}/theme.css" not in aggregate:
            errors.append(f"themes.css missing {tid}")
        expected_href = f"/assets/themes/{theme['id']}/theme.css"
        if expected_href not in tpl:
            errors.append(f"stats-template.html missing {expected_href}")
        if not theme.get("exhibit"):
            continue
        host = theme.get("exhibitHost")
        if not host or host in hosts or tpl.count(f'id="{host}"') != 1:
            errors.append(f"Invalid or duplicate exhibit host for {tid}")
        hosts.add(host)
        module = WEB / "themes" / theme["exhibit"]
        stylesheet = module.with_suffix(".css")
        if not module.is_file() or "export function createExhibit(" not in module.read_text(encoding="utf-8"):
            errors.append(f"Missing exhibit entry for {tid}")
        if not stylesheet.is_file() or stylesheet.relative_to(WEB).as_posix() not in tpl:
            errors.append(f"stats-template.html missing exhibit stylesheet for {tid}")
    if not {"observatory", "tide"} <= hosts:
        errors.append("Both gallery hosts must be registered")
    else:
        checks.append("Two distinct exhibit hosts share five stable routes")
    if not any("stats-template.html" in e for e in errors):
        checks.append("stats-template.html loads base.css, theme stylesheets, visual-polish.css, and data-scheme")

    entry = [WEB / "app.js", WEB / "main.ts"]
    for domain in ("core", "overview", "keyboard", "space", "text", "writing", "monitor", "clipboard", "shared", "score"):
        entry.extend(f for f in (WEB / domain).rglob("*") if f.suffix in {".js", ".ts"})
    for f in entry:
        text = f.read_text(encoding="utf-8")
        if re.search(r"\bfetch\(", text) and f != WEB / "core/api.ts":
            errors.append(f"Requests must use core/api.ts: {f.name}")
        if re.search(r"new (?:window\.)?Chart\(", text) and f != WEB / "shared/chart.ts":
            errors.append(f"Charts must use shared/chart.ts: {f.name}")
        if "externalReportState" in text:
            errors.append(f"Use the versioned store instead of a window global in {f.name}")
    if not errors:
        checks.append("One HTTP and chart entry point, no window snapshot global")
    for line in checks:
        print(f"[PASS] {line}")
    if errors:
        for err in errors:
            print(f"[FAIL] {err}", file=sys.stderr)
        return 1
    print(f"\nAll {len(checks)} web architecture checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
