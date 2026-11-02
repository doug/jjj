---
title: Review User Journey
description: End-to-end walkthrough of a code review between two developers
---

# Code Review User Journey

This guide walks through a complete code review scenario with two developers: Alice (author) and Bob (reviewer).

## The Scenario

Alice is implementing a feature to add user authentication. She wants Bob to review her work before it's approved.

## Prerequisites

Both Alice and Bob have:
- A clone of the same repository with jj and jjj initialized
- Their git identity configured (`git config user.name`)
- A shared remote (`origin`) that both clones push to and fetch from

One rule runs through the whole walkthrough: **nothing syncs itself**. Every
jjj command writes to the `jjj` bookmark in your own clone and stops there.
The other person sees your critique, reply or sign-off only after you run
`jjj push` and they run `jjj fetch`. `jjj sync` does both in one command, so
the habit is: sync after you write, sync before you read.

## Step 1: Alice Creates the Problem

Alice identifies what needs to be built and creates a problem to track it.

```bash
# Alice's terminal
$ jjj problem new "Add user authentication"
Created problem 01957d: Add user authentication
```

## Step 2: Alice Creates a Solution and Requests Bob's Review

Alice proposes a solution and requests Bob's review in one command.

```bash
# Alice's terminal
$ jjj solution new "JWT-based authentication" --problem "user auth" --reviewer bob
Created solution 01958a: JWT-based authentication
  Addresses: 01957d - Add user authentication
  Awaiting review: @bob
```

This automatically creates an "Awaiting review from @bob" critique that blocks acceptance until Bob addresses it.

Alice can verify what was created:

```bash
$ jjj critique list --solution "JWT"
ID       STATUS       SEVERITY   SOLUTION   TITLE
--------------------------------------------------------------------------------
01958b   open         low        01958a     Awaiting review from @bob
```

Nothing has left Alice's clone yet. She publishes the problem, the solution and
the review request:

```bash
$ jjj sync
Fetching from origin...
Fetched from origin.
  No jjj bookmark on the remote yet.
Validating metadata...
  ✓ All checks passed
Pushing jjj...
Pushed to origin.
```

## Step 3: Bob Checks His Review Queue

Bob pulls in Alice's changes, then runs `jjj status` to see what needs his attention.

```bash
# Bob's terminal
$ jjj sync
Fetching from origin...
Fetched from origin.
  1 solution(s) added/updated
  1 critique(s) added/updated
...

$ jjj status
Next actions:

1. [REVIEW] c/01958b: Awaiting review from @bob -- Review requested on s/01958a
   -> jjj critique show "review"
```

Bob sees he has a review request. He examines the solution:

```bash
$ jjj solution show "JWT"
# Solution 01958a: JWT-based authentication

Status: proposed
Problem: 01957d (Add user authentication)
Assignee: alice

## Approach

(Alice's description of the approach would appear here)

## Open Critiques

- 01958b: Awaiting review from @bob [low]
```

## Step 4: Bob Reviews and Finds an Issue

Bob examines Alice's code and finds a security concern. He creates a critique:

```bash
# Bob's terminal
$ jjj critique new "JWT" "Token expiration is too long" --severity high
Created critique 01958c: Token expiration is too long on solution 01958a
  Severity: high
```

Bob keeps his review critique open because he's not done reviewing yet - he wants to see the fix before signing off.

He pushes the critique so Alice can see it:

```bash
$ jjj sync
```

## Step 5: Alice Sees the Critique and Responds

Alice syncs to pick up Bob's critique, then checks her status:

```bash
# Alice's terminal
$ jjj sync
$ jjj status
Next actions:

1. [BLOCKED] s/01958a: JWT-based authentication -- 2 open critique(s)
   c/01958b: Awaiting review from @bob [low]
   c/01958c: Token expiration is too long [high]
   -> jjj critique show "expiration"
```

She views the critique details:

```bash
$ jjj critique show "expiration"
# Critique 01958c: Token expiration is too long

Solution: 01958a (JWT-based authentication)
Status: open
Severity: high
Author: bob

## Argument

(Bob's critique text would appear here)
```

Alice fixes the code and marks the critique as addressed:

```bash
# Alice fixes the token expiration in her code, then:
$ jjj critique address "expiration"
Critique 01958c marked as addressed

$ jjj sync
```

The code fix travels on Alice's normal jj bookmark; the `jjj sync` carries the
addressed critique. Bob needs both.

## Step 6: Bob Verifies the Fix

After syncing, Bob's status shows he needs to verify Alice's fix:

```bash
# Bob's terminal
$ jjj sync
$ jjj status
Next actions:

1. [REVIEW] c/01958b: Awaiting review from @bob -- Review requested on s/01958a
   -> jjj critique show "review"

2. [VERIFY] c/01958c: Token expiration is too long -- was addressed
   -> jjj critique show "expiration"
```

Bob checks that Alice's fix is good. If satisfied, he can dismiss his original critique (the expiration critique was addressed by Alice, but Bob raised it so he might want to validate):

```bash
# Bob checks the fix looks good
$ jjj critique show "expiration"
# Shows the addressed critique

# Bob is satisfied with the fix
```

## Step 7: Bob Completes His Review (LGTM)

Bob is now satisfied with the solution. He signs off with LGTM:

```bash
# Bob's terminal
$ jjj solution lgtm "JWT"
Review sign-off recorded for @bob

$ jjj sync
```

The `lgtm` command addresses Bob's review critique, recording his approval. The
sync publishes it.

## Step 8: Alice Approves the Solution

Alice syncs to receive Bob's sign-off, then checks her status:

```bash
# Alice's terminal
$ jjj sync
$ jjj status
Next actions:

1. [READY] s/01958a: JWT-based authentication -- All critiques resolved
   -> jjj solution approve "JWT"
```

All critiques are resolved:
- 01958b (review request): addressed by Bob (LGTM)
- 01958c (token expiration): addressed by Alice

Alice approves the solution:

```bash
$ jjj solution approve "JWT"
Solution 01958a approved
Solution approved. Mark problem 01957d as solved? [y/N] y
Problem 01957d marked as solved

$ jjj sync
```

## Summary: The Complete Flow

```
Alice                              Bob
─────                              ───
1. problem new "Auth"
2. solution new --reviewer bob
   → creates solution, review req
3. sync ─────────────────────────▶
                                   4. sync
                                   5. status → sees review request
                                   6. critique new "JWT" "Issue"
                                      → creates critique
                                   7. sync
8. sync ◀─────────────────────────
9. status → sees critiques
10. (fixes code)
11. critique address "Issue"
12. sync ────────────────────────▶
                                   13. sync
                                   14. status → verify fix
                                   15. (checks fix is good)
                                   16. solution lgtm "JWT" (sign-off)
                                   17. sync
18. sync ◀────────────────────────
19. status → ready
20. solution approve "JWT"
21. sync
```

Every arrow is a `jjj sync` on both sides. Skip one and the other person's
`jjj status` shows nothing new.

## Key Concepts

### Nothing Syncs Itself

jjj has no server. Metadata lives in the `jjj` bookmark of each clone, and no
command pushes it for you. `jjj push` sends your bookmark to the remote,
`jjj fetch` merges the remote's into yours, and `jjj sync` does both. The
`auto_push` setting in `config.toml` is about GitHub issues and pull requests,
not about this bookmark.

### Review Requests are Critiques

When you use `--reviewer bob`, jjj creates an "Awaiting review from @bob" critique. This critique:
- Has `reviewer: bob` set
- Blocks solution approval until resolved
- Is resolved when Bob dismisses it (LGTM) or addresses it

### Multiple Reviewers

You can request multiple reviewers:

```bash
jjj solution new "Feature" --problem "auth" --reviewer alice --reviewer bob --reviewer carol
```

Each reviewer gets their own review critique. All must be resolved before approval.

### Reviewer Severity

Specify severity for review requests:

```bash
jjj solution new "Critical fix" --problem "security issue" --reviewer bob:critical
```

This creates a critical-severity review critique, useful for signaling urgency.

### Multi-Round Review

Bob can raise multiple critiques during his review while keeping his review critique open. Only when fully satisfied does he dismiss it. This prevents the "forgot to sign off" problem.

### Viewing Your Queue

```bash
# What needs my attention?
jjj status

# Reviews assigned to me
jjj critique list --reviewer @me --status open

# Critiques I raised that are addressed (need verification)
jjj critique list --author @me --status addressed
```

## Next Steps

- [Code Review Workflow](code-review.md) - Full workflow documentation
- [Critique Guidelines](critique-guidelines.md) - How to write effective critiques
