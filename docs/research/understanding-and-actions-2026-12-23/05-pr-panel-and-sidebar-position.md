# 05. Failed-PR panel and sidebar position

## What the owner wants

- The panel opens on the **right**, always. After that the arrow keys move it.
- When a pull request fails, only the panel. No second message.

## Why it opens in the middle

`commands.rs` asks for the centre by name:

| Function | Lines | When |
|---|---|---|
| `show_sidebar_with_analysis` | 737 | an analysis that contains findings |
| `show_coderabbit_pr` | 1544, 1547 | **a failed pull request**, or a request for a review |
| `show_coderabbit_hub` | 1560, 1590 | the list of open pull requests |

There is a second reason. `sidebar_geometry` places "coderabbit", "architect" and "maps" in the centre when **no** side is
given. Removing the five words alone would change nothing.

Plan 154 had asked for the centre. The owner has now decided against it, so this is a changed decision and not a slip.

## Why there is a second message

`memcore/github_watch.rs` does three things for one failure:

1. speaks a line (`notify_brain::say`),
2. publishes a notification (`notify_hub::publish_github_extras`),
3. opens the panel (`open_failed_pr_review`, setting `coderabbitAutoOpen`, on by default).

2 and 3 do not know about each other. 3 can also fail quietly: when the repository or the pull request number cannot be
found, nothing opens. Then the message is the only sign, so it must not simply be deleted.

## Design

**Position**

- One function decides the side: the right, unless the caller names another. "No side given" means right for every view.
- The centre stays reachable with the arrow keys and the Settings button. For that, `set_sidebar_dock` must pass "center" on;
  today it turns it into "no side given", which would become "right".
- Every new opening starts at the right again. The last position is not remembered, as the owner asked.
- When the panel is **already open** and only its content changes, it stays where the owner put it.
- Architecture and maps are 960 wide. On a small screen the right side covers most of it. That is what "always right" means;
  look at it once on a 1366 wide screen.

**One failure, one sign**

- Try the panel first. If it opened, write the event to the history only: no banner.
- If it could not open, or the owner is away, in a meeting or in full screen: one native notification
  ([06](06-native-notifications.md)), no panel.
- The spoken line: "any kind of messages" may include speech. Proposal: keep one short sentence only when the panel does
  **not** open. This is a decision for the owner.
- Other failures (deployments, main branch) have no panel, so they keep their notification.

## Tests to change

`commands.rs` l.4533 and the tests in `work_area.rs` fix today's geometry. New tests: every view without a side is at the
right on three screen sizes; "center" still works when asked for; a failure with an open panel makes no banner; a failure
without one makes exactly one.

On Linux the global arrow keys do nothing (`sidebar_keys.rs`), so there the panel must have focus first.
