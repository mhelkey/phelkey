# Embroidery page: notes for agents

Turns pictures into PES files for a Brother PE900. This repository is public and GitHub Pages
serves every committed file as is: there is no build step there. Don't commit private paths,
real logos or stock art.

## Layout
- `engine/src`: the stitch engine in Rust. Run `engine/build.sh` after every change; it writes
  `engine-wasm/`, which is committed because the page loads it.
- `js/`: the page, as plain ES modules. The engine's slow parts run in `worker.js`.
- `benchmarks/`: pictures, a runner and a baseline.
- `../editor/`: shows the miniPaint fork (its own repository) in an iframe. Browsers block file access
  in there, so `editor/index.html` reads and writes files for it, through `poppy-bridge.js` in the fork.

Units: 1 stitch unit = 0.1 mm, 1 picture pixel = 0.2 mm = 2 units.

## Before pushing an engine change
1. `cd engine && cargo fmt && cargo test --release && cargo clippy --release --all-targets && ./build.sh`.
   Check that the build passed. If it fails, the browser silently keeps testing the old engine.
2. `python3 benchmarks/run.py` (about 25 s). If you have the user's own pictures, add them with
   `--extra FOLDER`; keep them out of the repository.
3. **Look at `benchmarks/results/sheet.png`**, zoomed in, at all three sizes. Say what you see
   for each picture: are lines whole, even, and as thick as drawn? Are fills, letters and colors
   all there? The numbers don't catch everything.
4. If the change is meant to alter results, run `python3 benchmarks/run.py --update` and say in
   the commit what changed and why.
5. Push only when the user says so. Browsers may use old files for up to 10 minutes afterwards,
   and the page reopens the last design as saved, so ask the user to paste the picture again.

## Reading the numbers
- `missing`: % of the drawing with no thread within 0.4 mm. `extra`: the reverse.
- `weight`: thread area / drawn area. 1 is as thick as drawn. Small line art can't get to 1,
  because thread is 0.4 mm wide.
- `uneven`: how much `weight` changes from place to place. High means blotchy lines.
- `denseSpots`, `mostLayers`: 2 mm squares with more than 4 layers of thread.
- `dark-badge` and `soft-photo` have high `extra` and `weight` because their background is sewn.
  Only compare them with the baseline.

## Lessons
- Fix the cause for all pictures, not for the one in front of you. Each of these fixed one
  picture and broke another: treating the commonest color as the background (deleted a logo's
  main color on a clear background), splitting wide shapes into satin (chopped up a logo's
  border), and thickening all lines (closed the gaps between them).
- The same logo can go wrong at 60 mm and look fine at 126 mm. Check every size.
- A patch background skips the area under large solid shapes and tucks only 1 mm under the border.
  Filling out to the middle of the border gave 158 dense spots on a poppy patch, now 19.
- Thin lines (under 0.9 mm) are a running stitch out and back, spaced to the drawn width. Satin
  can't be narrower than about 1.2 mm. Choosing Satin for a color forces it.
- Nothing has been checked on a real machine yet. Don't claim that it sews well.
