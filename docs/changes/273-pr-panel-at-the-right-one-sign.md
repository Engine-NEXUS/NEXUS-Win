# 273. Every panel opens at the right, and a failed PR gives one sign

Plan 266, phase 5.

## What was wrong

- The pull request panel, the architecture view and the Maps window opened in the centre.
- The screen kept its own idea of where the panel stood. When the two disagreed, an arrow key did nothing or skipped a place.
- New content in an open panel moved it back.
- A failed PR check gave three signs: a sentence, a notification and the panel.
- With a sidebar already open, the review was sent in a form the page did not recognise, so it was not shown.
- GitHub's failure mail could be read before the watcher saw the failure. The watcher's report then counted as a repeat, and
  neither panel nor notification came.
- A repository whose name exists twice, or was not in the local list, got the sentence but no notification.

## What changed

- **Right, always.** Every view opens there. An open panel stays where it was moved. Closed and opened again, it is at the right.
- **Arrow keys** ask Rust for one step: right, centre, left. Rust alone knows the place. "Center Floating" in Settings now also
  works for Settings itself.
- **Failed PR: the panel is the sign.** No sentence and no notification; the alert goes to the history. The panel names the failed job
  and step at the top, with a button to its page on GitHub.
- **No panel possible: one notification and one short sentence.** That is when the PR is unknown, GitHub does not answer, nobody is at
  the PC, in full screen, a presentation, a focus session or a meeting, while NEXUS types or works in an app, when the sidebar was
  sent behind the windows, or when `coderabbitAutoOpen` is off.
- Two PRs failing at the same time: the first gets the panel, the second a notification.
- The failure mail stays quiet only while the watcher has really been reading that repository for ten minutes.
- A panel opened after one was sent to the back and closed is in front again, with working arrow keys.

Not changed: the stack view of "reverse engineer this" asks for the left, because the page it reads is placed beside it. Failed builds
of the main branch and failed deployments have no panel and keep their notification.

## Tested

- New unit tests: ten views on three screen sizes, the centre on request, an open panel staying, the steps of the arrow keys, panel or
  exactly one notification, each reason against a panel, the mail rule, the name of the failed step.
- The real sidebar page in a browser with a stand-in for Tauri: the review appears in a page that is already open, and each arrow
  key, pressed or forwarded, asks for exactly one step.
- All Rust unit tests on Linux: the same 7 fail as in changes 269 to 272. The integration tests, all 1,435 front-end tests,
  TypeScript and the gates pass.
- Unused code: no new finding in a Linux build. The gate itself compares a Windows build and was not run.

## Not tested

- **Nothing ran on real Windows**, and no real PR check failed. Acceptance tests E1 to E6 are open.
- Real windows on 4K at 150 % and on a second monitor; only the arithmetic was checked.
- On Linux the arrow keys work only while the panel has the focus.
