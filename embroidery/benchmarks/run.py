#!/usr/bin/env python3
"""Sews every benchmark picture in a real browser and compares the result with the picture.

    python3 run.py                    compare with baseline.json, exit 1 if anything got worse
    python3 run.py --update           accept the current results as the new baseline
    python3 run.py --extra FOLDER     also run private pictures (never saved to the baseline)
    python3 run.py --site FOLDER      test another copy of the repository

Then LOOK at results/sheet.png: picture on the left, thread on the right. The numbers miss
things that are obvious to the eye. Needs Pillow and Chrome (set CHROME if it isn't found).
"""

import argparse
import base64
import io
import json
import mimetypes
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import uuid
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
RESULTS = HERE / "results"
BASELINE = HERE / "baseline.json"
WIDTHS = [60, 90, 126]  # mm: small, medium, the whole hoop
AT_ONCE = 4
TIMEOUT = 100

# How much worse each number may get before the run fails: (added, multiplied).
ALLOWED = {
    "missing": (1.5, 1.0),
    "extra": (1.5, 1.0),
    "uneven": (0.08, 1.0),
    "denseSpots": (3, 1.15),
    "mostLayers": (0.4, 1.0),
    "jumps": (4, 1.15),
}

mimetypes.add_type("text/javascript", ".js")
mimetypes.add_type("application/wasm", ".wasm")
mimetypes.add_type("image/avif", ".avif")

WINDOWS_CHROME = "/mnt/c/Program Files/Google/Chrome/Application/chrome.exe"  # from WSL


def find_chrome():
    names = ["google-chrome", "chromium", "chromium-browser", "chrome"]
    paths = [os.environ.get("CHROME"), *map(shutil.which, names), WINDOWS_CHROME,
             "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"]
    for path in paths:
        if path and Path(path).exists():
            return path
    sys.exit("Chrome was not found. Set CHROME to its path.")


def powershell(script):
    command = ["powershell.exe", "-NoProfile", "-Command", script]
    return subprocess.run(command, capture_output=True, text=True, stdin=subprocess.DEVNULL).stdout


class Browser:
    """Starts Chrome with a throwaway profile, and stops only what it started."""

    def __init__(self):
        self.path = find_chrome()
        self.is_windows = self.path.endswith(".exe")
        self.name = f"stitch-benchmark-{uuid.uuid4().hex[:8]}"
        if self.is_windows:
            self.profiles = powershell("[IO.Path]::GetTempPath()").strip() + self.name
        else:
            self.profiles = str(Path(tempfile.gettempdir()) / self.name)

    def open(self, url, tag):
        separator = "\\" if self.is_windows else "/"
        return subprocess.Popen(
            [self.path, "--headless=new", "--disable-gpu", "--no-first-run",
             "--window-size=1400,1100", "--remote-debugging-port=0",
             f"--user-data-dir={self.profiles}{separator}{tag}", url],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def close(self):
        if self.is_windows:
            powershell(
                "Get-CimInstance Win32_Process -Filter \"Name='chrome.exe'\" | "
                f"Where-Object {{ $_.CommandLine -like '*{self.name}*' }} | "
                "ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction "
                "SilentlyContinue }; Start-Sleep 1; "
                f"Remove-Item -Recurse -Force '{self.profiles}' -ErrorAction SilentlyContinue")
        else:
            shutil.rmtree(self.profiles, ignore_errors=True)


def sew(browser, site, picture):
    """Open one picture in the page and wait for its measurements."""
    report, done = {}, threading.Event()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            path = self.path.split("?")[0]
            if path == "/benchmark/job":
                body, kind = json.dumps({"picture": picture.name, "widths": WIDTHS}).encode(), "a.json"
            elif path == "/benchmark/picture":
                body, kind = picture.read_bytes(), picture.name
            elif path == "/benchmark/measure.js":
                body, kind = (HERE / "measure.js").read_bytes(), "measure.js"
            else:
                file = (site / path.lstrip("/")).resolve()
                if file.is_dir():
                    file /= "index.html"
                if site not in file.parents or not file.is_file():
                    self.send_error(404)
                    return
                body, kind = file.read_bytes(), file.name
                if path == "/embroidery/":
                    script = b'<script type="module" src="/benchmark/measure.js"></script></body>'
                    body = body.replace(b"</body>", script)
            self.send_response(200)
            self.send_header("Content-Type", mimetypes.guess_type(kind)[0] or "text/plain")
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            report.update(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
            self.send_response(200)
            self.end_headers()
            done.set()

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    process = browser.open(f"http://localhost:{server.server_port}/embroidery/", picture.stem)
    finished = done.wait(TIMEOUT)
    process.terminate()
    server.shutdown()
    return report if finished else {"problems": ["took too long"], "results": {}}


def draw_sheet(reports):
    """Picture and thread side by side, one row per picture, one pair per size."""
    WIDE, HIGH, LABEL = 325, 450, 24
    sheet = Image.new("RGB", (WIDE * 2 * len(WIDTHS), (HIGH + LABEL) * len(reports)), "#444")
    draw = ImageDraw.Draw(sheet)
    for row, (name, report) in enumerate(reports.items()):
        for column, width in enumerate(WIDTHS):
            result = report["results"].get(str(width))
            if not result:
                continue
            left, top = column * 2 * WIDE, row * (HIGH + LABEL)
            numbers = result["numbers"]
            draw.text((left + 6, top + 6), f"{name} {width} mm   missing {numbers['missing']}%   "
                      f"weight {numbers['weight']}   uneven {numbers['uneven']}   "
                      f"dense {numbers['denseSpots']}", fill="white")
            for place, key in enumerate(("source", "thread")):
                data = base64.b64decode(result[key].split(",")[1])
                image = Image.open(io.BytesIO(data)).convert("RGBA")
                paper = Image.new("RGBA", image.size, "#e9ecf1")
                paper.alpha_composite(image)
                paper = paper.convert("RGB").resize((WIDE - 4, HIGH), Image.LANCZOS)
                sheet.paste(paper, (left + place * WIDE, top + LABEL))
    sheet.save(RESULTS / "sheet.png")


def got_worse(new, old):
    for key, (added, multiplied) in ALLOWED.items():
        if new[key] > old[key] * multiplied + added:
            yield f"{key} {old[key]} -> {new[key]}"
    if abs(new["weight"] - 1) > abs(old["weight"] - 1) + 0.12:
        yield f"weight {old['weight']} -> {new['weight']} (1 is as drawn)"
    if new["colors"] != old["colors"]:
        yield f"colors {old['colors']} -> {new['colors']}"


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--update", action="store_true")
    parser.add_argument("--extra", type=Path)
    parser.add_argument("--site", type=Path, default=HERE.parent.parent)
    options = parser.parse_args()

    pictures = sorted((HERE / "pictures").iterdir())
    public = {picture.stem for picture in pictures}
    if options.extra:
        pictures += sorted(p for p in options.extra.iterdir() if p.is_file())
    RESULTS.mkdir(exist_ok=True)
    browser = Browser()
    try:
        with ThreadPoolExecutor(AT_ONCE) as pool:
            site = options.site.resolve()
            found = pool.map(lambda picture: sew(browser, site, picture), pictures)
            reports = dict(zip((picture.stem for picture in pictures), found))
    finally:
        browser.close()
    draw_sheet(reports)

    baseline = json.loads(BASELINE.read_text()) if BASELINE.exists() else {}
    numbers, failures = {}, []
    columns = ["missing", "extra", "weight", "uneven", "denseSpots", "mostLayers", "stitches",
               "jumps", "colors"]
    print(f"{'':24}" + "".join(f"{column:>11}" for column in columns))
    for name, report in reports.items():
        failures += [f"{name}: {problem}" for problem in report["problems"]]
        for width in WIDTHS:
            result = report["results"].get(str(width))
            if not result:
                failures.append(f"{name} {width} mm: no result")
                continue
            new = result["numbers"]
            print(f"{name + ' ' + str(width):24}" + "".join(f"{new[c]:>11}" for c in columns))
            old = baseline.get(name, {}).get(str(width))
            if old and not options.update:
                failures += [f"{name} {width} mm: {worse}" for worse in got_worse(new, old)]
            if name in public:
                numbers.setdefault(name, {})[str(width)] = new
    print(f"\nLook at {RESULTS / 'sheet.png'}")
    if failures:
        print("\nWORSE:\n  " + "\n  ".join(failures))
        sys.exit(1)
    if options.update:
        BASELINE.write_text(json.dumps(numbers, indent=1) + "\n")
        print("Saved as the new baseline.")


if __name__ == "__main__":
    main()
