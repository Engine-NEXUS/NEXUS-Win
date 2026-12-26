# Change 284: the pull request panel is narrower

Date: 2026-12-26. Asked by the owner: the height is right, the width is too much.

- The panel for pull requests and GitHub alerts (view `coderabbit`) is 460 logical px wide, was 595. Height, position and
  every other sidebar are unchanged. The owner chose 460 from a live comparison of 595, 520, 460 and 400.
- `frontend/dev-coderabbit.html` (dev only) now shows the real panel in the sidebar's frame, with buttons for those widths.

## Tested

- In the preview, one pull request and the list: nothing is cut off and nothing scrolls sideways at any of the four widths.
- A Rust test for the width, the unchanged height and a very small screen.
- In the daily copy since 2026-12-26 (identity 722cf1e74118055f), after 259 related Rust tests.

## Not tested

- The CodeRabbit report view with a real review of a large pull request.
