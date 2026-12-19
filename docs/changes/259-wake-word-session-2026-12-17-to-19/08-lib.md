# `src-tauri/src/lib.rs`: register the new module

PR 3, commit "on-device check scoring".

## What changed

One line was added, after `mod wake_check;`:

```rust
mod local_wake_check;
```

It is private to the crate (`mod`, not `pub mod`), so `scripts/baselines/external-api.txt` needs no entry. Nothing
outside NEXUS uses it.

## Note on the stacked PRs

Between the session's first commit and the PRs, `main` gained `pub(crate) mod windows_settings;` (PR #108).
`lib.rs` is the only file of this session's set that `main` had also changed. So in PR 3 this one line was added by
hand instead of copying the session's file, which would have dropped `main`'s line. The PR's diff for `lib.rs` is
exactly one line.

## Dead-code note

In the first commit of PR 3 the module is not called yet, so the compiler may warn about unused functions. The
second commit wires it in. The repository's dead-code gate looks at the PR's head, not at each commit.
