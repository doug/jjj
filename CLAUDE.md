# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

**jjj** (Jujutsu Juggler) is a distributed project management and code review system built for [Jujutsu (jj)](https://github.com/jj-vcs/jj). It implements Popperian epistemology (Problems → Solutions → Critiques) as a Kanban-style workflow with no central server, no database, and offline-first operation.

**Key insight**: jj's stable Change IDs persist across rebases/squashes, allowing metadata to survive history rewrites that would orphan Git commit-based metadata.

## Build Commands

### Rust CLI
```bash
cargo build                    # Debug build
cargo build --release          # Release build
cargo test                     # Run all tests
cargo test <test_name>         # Run specific test
cargo run -- <command>         # Execute jjj command
cargo fmt                      # Format code
cargo clippy                   # Lint
```

### VS Code Extension
```bash
cd vscode
npm install
npm run compile                # TypeScript compilation
npm run watch                  # Watch mode
npm run test                   # Run mocha tests
npm run lint                   # ESLint
npm run package                # Create .vsix
npm run install-ext            # Install locally
```

### Documentation
```bash
cd docs-site && npm run dev    # Serve locally
cd docs-site && npm run build  # Build docs
```

## Architecture

### Core Model
- **Problems**: Things to solve (can form DAG via parent_id). Support tags for categorization.
- **Solutions**: Conjectures attached to jj Change IDs (not commit hashes). Support tags for categorization.
- **Critiques**: Error-elimination feedback that blocks solution approval
- **Findings**: Evidence measured about a problem. No approval state — a measurement is cited or superseded, never accepted. Solutions and critiques cite findings via `--cites`.
- **Milestones**: Time-based goals grouping problems

### Storage: Shadow Graph
All metadata lives in an orphaned `jjj` bookmark, never touching the working copy. Sync via `jj git push -b jjj`.

```
problems/{uuid}.md
solutions/{uuid}.md
critiques/{uuid}.md
findings/{uuid}.md
milestones/{uuid}.md
config.toml
events.jsonl
```

Machine-local files under `.jj/jjj-meta/` that are deliberately **not** synced:
`automation.toml` (executable rules), `.sync_state.json`, `.events_offsets.json`,
`.lamport` (this clone's logical clock), `.telemetry.jsonl` (only written when
`JJJ_TELEMETRY=1`), and `jjj.db`.

Entity files use YAML frontmatter + markdown body. Each entity has one free-form body field:
- **Problem**: body = `description`
- **Solution**: body = `approach`
- **Critique**: body = `argument`
- **Finding**: body = `evidence`
- **Milestone**: body = `description`

Previously separate fields (`context`, `tradeoffs`, `evidence`, `goals`, `success_criteria`) have been removed — all free-form content belongs in the body.

### Concurrent Edits: Causal Order, Not Wall Clock
Every entity carries a `lamport` logical clock, incremented on each substantive
save and **witnessed** on read (observing a higher value advances this clone's
counter). Concurrent edits are resolved by comparing clocks, falling back to
`updated_at` only for entities written before clocks existed.

This replaced ordering by `updated_at`, which made the *fastest* clock the winner
rather than the latest writer: a machine a year fast won every merge on every
entity it touched, permanently — ten honest later edits by another clone all lost
to one year-ahead record, and a single bad NTP sync is enough. Witnessing is
capped at a 1,000,000 jump so one absurd value cannot pin the counter.

Unrecognised frontmatter keys are preserved verbatim in an `extra` map rather
than deleted, so an older client cannot destroy a newer one's fields.

### Ranking & Ordering
Per-user ordering files in `rankings/{milestone_id}/{user}.json` store a problem priority list plus per-item **sized gaps** (intensity). The TUI provides:
- **Nudge/fling** (Shift+K/J or Shift+↑/↓): move the selected item up/down one slot; double-tap within 400ms flings it to top/bottom — fast triage.
- **Gap** (`p`): cycle the sized gap *below* the selected item (none → S → M → L → XL → none). Order (direction) and gap (intensity) are one authored signal — there are no separate votes.
- **Undo** (Ctrl+Z): revert the last ordering change.
- Tier is shown by rank-number color (top/mid/bottom third), not separator rows.

Global ranking aggregates all users as a **budget-normalized, gap-weighted ordering**: walking each user's list top-to-bottom, item `k` sits at cumulative descent `depth_k` (each gap adds 1/2/4/8/16 for none/S/M/L/XL) and gets harmonic weight `1/(1+depth_k)`; weights are scaled so every user's points sum to the budget `B = max(100, 2*problem_count)`, giving equal influence regardless of list length, with the top of the list dominant. With no gaps this is exactly the harmonic sequence `1, 1/2, …, 1/n`, so an un-annotated list is backward-compatible; a large gap (e.g. an `XL` above the bottom item) is the "must not win" signal. Ties break by `problem_id`. (Legacy quadratic-vote data in older ranking files is ignored on load.) See `docs/design/latent-preference-ranking.md` for the rationale.

### Automation Rules
Config-driven automation fires actions on jjj events. Rules live in
`.jj/jjj-meta/automation.toml` — **machine-local, never synced**. `config.toml`
travels through the shared `jjj` bookmark, so a rule there would let any
collaborator run arbitrary shell commands on every clone; rules found in
`config.toml` are reported and ignored (`jjj automation migrate` moves them).
```toml
[[automation]]
on = "solution_submitted"  # EventType (snake_case)
action = "github_pr"       # built-in action or "shell"
command = "echo {{title}}"  # required for shell actions
enabled = true             # optional, default true
```
Built-in actions: `github_issue`, `github_pr`, `github_merge`, `github_close`, `github_sync`.
Shell actions support `{{var}}` template expansion (`{{title}}`, `{{id}}`, `{{user}}`, `{{problem.title}}`, `{{pr_number}}`, etc.).
Each `{{var}}` expands to a double-quoted reference to an environment variable that holds the raw value (e.g. `JJJ_VAR_TITLE`); the value is passed via the process environment, never interpolated into the command text, so untrusted entity titles cannot inject shell commands. **Do not wrap placeholders in your own quotes** — write `echo {{title}}`, not `echo '{{title}}'` (single quotes would suppress the expansion).

### Component Layers
```
CLI (src/commands/)           # Clap-based command handlers
    ↓
Automation (src/automation.rs) # Config-driven event→action dispatch
    ↓
Storage (src/storage.rs)      # MetadataStore: CRUD, YAML parsing (~30KB)
    ↓
JJ Integration (src/jj.rs)    # JjClient: subprocess wrapper
    ↓
TUI (src/tui/)               # Ratatui-based interactive UI
```

### Entity IDs
- All entities use UUID7 identifiers (e.g., "01957d3e-a8b2-7def-8c3a-9f4e5d6c7b8a")
- UUIDs are time-ordered for natural chronological sorting
- Users can reference entities by:
  - Full UUID
  - Truncated hex prefix (minimum 6 chars, e.g., "01957d")
  - Fuzzy title match (e.g., "auth bug")
- Listings show short prefixes auto-extended for uniqueness
- Mixed-type listings use type prefixes: p/, s/, c/, m/, f/
- Change IDs: jj-native opaque strings (e.g., "kpqxywon")

### State Machines
- **Problems**: Open → InProgress → Solved/Dissolved. A problem with unfinished
  sub-problems is *not ready* and `jjj next` will not offer it — the parent is the
  sum of its children. `jjj query waiting` lists those held back.
- **Solutions**: Proposed → Submitted → Approved/Withdrawn
- **Critiques**: Open → Addressed/Valid/Dismissed
- **Findings**: Current → Superseded (no approval path — evidence is not accepted)

## Key Files

- `src/cli.rs` - CLI structure (all commands defined here)
- `src/storage/mod.rs` - Critical storage layer with YAML frontmatter parsing
- `src/commands/*.rs` - Individual command implementations
- `src/models/*.rs` - Data structures with serde derives
- `src/tui/app/mod.rs` - TUI state machine and key handlers
- `src/jj.rs` - Jujutsu subprocess integration

## Adding a New Command

1. Add enum variant in `src/cli.rs` (Commands enum)
2. Create handler in `src/commands/{command}.rs`
3. Add dispatch case in `src/commands/mod.rs::execute()`
4. Add tests in `tests/`

## TUI Navigation

- `Tab`: Switch panes, `q`/`Ctrl+C`: quit
- `j/k` or arrows: navigate tree / scroll detail
- `h/l` or left/right: collapse/expand tree nodes
- `Shift+K/J` or `Shift+Up/Down`: nudge selection up/down one slot (double-tap within 400ms: fling to top/bottom)
- `p`: cycle the sized gap below the selected item (none → S → M → L → XL → none)
- `Ctrl+Z`: undo the last ordering change
- `r`: toggle personal/global ordering view
- `Space`: toggle selection (`✓`), `Ctrl+A`: select all
- `n`: new item, `e`: edit title, `E`: open in editor
- `a/d/s/o/u/v`: entity actions (approve, dismiss, solve, etc.)
- `@`: attach the working-copy change to the selected solution (`jjj solution attach`)
- `c`: cycle RAG confidence

### Events, Insights, and Timeline
```bash
jjj finding new <problem> "title"    # Record evidence (--method, --body -, --ref)
jjj finding list --problem <id>      # Evidence on a problem
jjj finding supersede <old> --by <new>  # A better measurement replaced it
jjj prime                            # Orient in one call: next work, proposals, evidence
jjj query "status:open tag:perf sort:edit"   # One grammar across all five kinds
jjj query waiting                    # Parents held back by unfinished sub-problems
jjj events --event-type conflict_detected    # Refusals are events too:
jjj events --event-type approval_blocked     #   conflict_detected, push_rejected,
jjj events --event-type claim_contested      #   approval_blocked, claim_contested
jjj events                           # Recent events
jjj events --problem 01957d          # Events for a problem (by prefix)
jjj timeline "auth bug"              # Full timeline (by fuzzy title)
jjj insights                         # Aggregate stats (approval rate, cycle times)
jjj overlaps                         # Files touched by multiple solutions
jjj contention                       # Where the fleet is doubled up vs untouched
jjj next --claim                     # Claim top work item (assign + display)
jjj escalate "reason" --about <id>   # Say a person is needed (leads `jjj status`)
jjj escalate --clear <id>            # After a human acted
jjj doctor                           # Environment/repo diagnostics (versions, cache, locks, escalations, automation)
jjj automation list                  # Active rules + any ignored rules in config.toml
jjj automation migrate --force       # Move pre-0.5.1 rules out of the synced config
```
