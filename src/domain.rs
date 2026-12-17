//! Shared domain operations.
//!
//! These functions encode the core business logic for entity lifecycle
//! transitions. Both the CLI command handlers and the TUI action handlers
//! call into this module, ensuring consistent validation, event emission,
//! and automation dispatch regardless of interface.

use crate::error::{JjjError, Result};
use crate::models::{CritiqueStatus, Event, EventExtra, EventType, ProblemStatus, SolutionStatus};
use crate::storage::MetadataStore;

/// Resolve the current user for event attribution.
///
/// Falls back to `"unknown"` rather than an empty string when jj has no
/// `user.name` configured. An empty `by` field in the audit log is
/// indistinguishable from a deliberately anonymous entry; the sentinel makes
/// it greppable.
fn current_user(store: &MetadataStore) -> String {
    match store.get_current_user() {
        Ok(name) if !name.trim().is_empty() => name,
        _ => "unknown".to_string(),
    }
}

// ── Solution operations ────────────────────────────────────────────

/// Attach a jj change to a solution.
///
/// Unless `force` is set, the change must exist in the repository and must not
/// already be attached to a different solution. Shared by `jjj solution attach`
/// and the TUI's `@` key so both validate the same way.
pub fn attach_change(
    store: &MetadataStore,
    solution_id: &str,
    change_id: &str,
    force: bool,
) -> Result<()> {
    if !force {
        if !store.jj_client.change_exists(change_id)? {
            return Err(JjjError::Validation(format!(
                "Change '{}' not found in repository. Use --force to skip validation.",
                change_id
            )));
        }
        for other in store.list_solutions()? {
            if other.id != solution_id && other.change_ids.contains(&change_id.to_string()) {
                return Err(JjjError::Validation(format!(
                    "Change '{}' is already attached to solution {}. Use --force to attach anyway.",
                    change_id, other.id
                )));
            }
        }
    }

    store.with_metadata(
        &format!("Attach change {} to solution {}", change_id, solution_id),
        || {
            let mut solution = store.load_solution(solution_id)?;
            solution.attach_change(change_id.to_string());
            store.save_solution(&solution)
        },
    )
}

/// Approve a solution: check critiques, validate state, emit events,
/// auto-solve parent problem, and fire automation.
///
/// Does NOT merge PRs or squash code — that is the caller's responsibility.
pub fn approve_solution(
    store: &MetadataStore,
    solution_id: &str,
    force: bool,
    rationale: Option<&str>,
) -> Result<()> {
    let solution = store.load_solution(solution_id)?;

    // Already approved — idempotent
    if solution.status == SolutionStatus::Approved {
        return Ok(());
    }

    // Must be Submitted (or force)
    if solution.status != SolutionStatus::Submitted && !force {
        return Err(JjjError::Validation(format!(
            "Solution '{}' is {} — submit it for review first:\n  jjj solution submit {}",
            solution.title, solution.status, solution_id,
        )));
    }

    // Check open critiques
    let critiques = store.list_critiques()?;
    let open_critiques: Vec<_> = critiques
        .iter()
        .filter(|c| {
            c.solution_id == solution_id
                && matches!(c.status, CritiqueStatus::Open | CritiqueStatus::Valid)
        })
        .collect();

    if !open_critiques.is_empty() && !force {
        // Record the refusal. Without this the critique gate's *effectiveness*
        // is unmeasurable: an approval that is blocked changes nothing, so it
        // leaves no entity and no event, and only the caller ever sees the exit
        // code. "The gate held" and "nobody ever tested it" look identical.
        let blocked = Event::new(
            EventType::ApprovalBlocked,
            solution_id.to_string(),
            current_user(store),
        )
        .with_rationale(format!(
            "{} open critique(s) must be addressed first",
            open_critiques.len()
        ))
        .with_refs(open_critiques.iter().map(|c| c.id.clone()).collect());
        store.set_pending_event(blocked);
        // Flush now: the error return below means `with_metadata` never runs, so
        // nothing else would write it.
        let _ = store.commit_changes();

        return Err(JjjError::CannotApproveSolution(format!(
            "{} open critique(s) must be addressed first",
            open_critiques.len()
        )));
    }

    let user = current_user(store);
    let mut event = Event::new(
        EventType::SolutionApproved,
        solution_id.to_string(),
        user.clone(),
    );
    if let Some(r) = rationale {
        event = event.with_rationale(r);
    }

    let problem_id = solution.problem_id.clone();

    store.with_metadata(&format!("Approve solution {}", solution_id), || {
        store.set_pending_event(event.clone());
        let mut sol = store.load_solution(solution_id)?;
        if force {
            sol.force_approved = true;
        }
        sol.approve().map_err(JjjError::Validation)?;
        store.save_solution(&sol)?;

        // Auto-solve parent problem
        let (can_solve, _) = store.can_solve_problem(&sol.problem_id)?;
        if can_solve {
            let mut problem = store.load_problem(&sol.problem_id)?;
            if problem.status != ProblemStatus::Solved {
                problem
                    .try_set_status(ProblemStatus::Solved)
                    .map_err(JjjError::Validation)?;
                store.save_problem(&problem)?;
                let solve_event = Event::new(
                    EventType::ProblemSolved,
                    problem.id.clone(),
                    event.by.clone(),
                );
                store.set_pending_event(solve_event);
            }
        }
        Ok(())
    })?;

    // Fire automation (reuse the event with rationale intact)
    crate::automation::run(store, &event, solution_id);

    // Fire problem-solved automation if auto-solve triggered
    if let Ok(problem) = store.load_problem(&problem_id) {
        if problem.status == ProblemStatus::Solved {
            let solve_event = Event::new(EventType::ProblemSolved, problem.id.clone(), user);
            crate::automation::run(store, &solve_event, &problem.id);
        }
    }

    Ok(())
}

/// Submit a solution for review: validate state, emit events,
/// auto-set parent problem to InProgress, and fire automation.
pub fn submit_solution(store: &MetadataStore, solution_id: &str) -> Result<()> {
    let user = current_user(store);

    // Build event before with_metadata so we can reuse it for automation
    let solution = store.load_solution(solution_id)?;
    let event = Event::new(EventType::SolutionSubmitted, solution_id.to_string(), user).with_extra(
        EventExtra {
            problem: Some(solution.problem_id.clone()),
            ..Default::default()
        },
    );

    store.with_metadata(
        &format!("Submit solution {} for review", solution_id),
        || {
            let mut solution = store.load_solution(solution_id)?;
            solution.submit().map_err(JjjError::Validation)?;
            store.save_solution(&solution)?;

            store.set_pending_event(event.clone());

            // Auto-set problem to InProgress if still Open
            let mut problem = store.load_problem(&solution.problem_id)?;
            if problem.status == ProblemStatus::Open {
                problem
                    .try_set_status(ProblemStatus::InProgress)
                    .map_err(JjjError::Validation)?;
                store.save_problem(&problem)?;
            }
            Ok(())
        },
    )?;

    crate::automation::run(store, &event, solution_id);

    Ok(())
}

/// Withdraw a solution: validate state, emit events, fire automation.
pub fn withdraw_solution(
    store: &MetadataStore,
    solution_id: &str,
    rationale: Option<&str>,
) -> Result<()> {
    let user = current_user(store);
    let mut event = Event::new(EventType::SolutionWithdrawn, solution_id.to_string(), user);
    if let Some(r) = rationale {
        event = event.with_rationale(r);
    }

    store.with_metadata(&format!("Withdraw solution {}", solution_id), || {
        store.set_pending_event(event.clone());
        let mut solution = store.load_solution(solution_id)?;
        solution.withdraw().map_err(JjjError::Validation)?;
        store.save_solution(&solution)?;
        Ok(())
    })?;

    crate::automation::run(store, &event, solution_id);

    Ok(())
}

// ── Problem operations ─────────────────────────────────────────────

/// Solve a problem: check for approved solution, emit events, fire automation.
pub fn solve_problem(store: &MetadataStore, problem_id: &str) -> Result<()> {
    let (can_solve, message) = store.can_solve_problem(problem_id)?;
    let problem = store.load_problem(problem_id)?;

    if !can_solve {
        if problem.status == ProblemStatus::Solved {
            return Ok(()); // idempotent
        }
        return Err(JjjError::CannotSolveProblem(message));
    }

    let user = current_user(store);
    let event = Event::new(EventType::ProblemSolved, problem_id.to_string(), user);

    store.with_metadata(&format!("Solve problem {}", problem_id), || {
        store.set_pending_event(event.clone());
        let mut p = store.load_problem(problem_id)?;
        p.try_set_status(ProblemStatus::Solved)
            .map_err(JjjError::Validation)?;
        store.save_problem(&p)?;
        Ok(())
    })?;

    crate::automation::run(store, &event, problem_id);

    Ok(())
}

/// Dissolve a problem: mark as based on false premises, emit events, fire automation.
pub fn dissolve_problem(
    store: &MetadataStore,
    problem_id: &str,
    reason: Option<&str>,
) -> Result<()> {
    let user = current_user(store);
    let mut event = Event::new(
        EventType::ProblemDissolved,
        problem_id.to_string(),
        user.clone(),
    );
    if let Some(r) = reason {
        event = event.with_rationale(r);
    }

    store.with_metadata(&format!("Dissolve problem {}", problem_id), || {
        store.set_pending_event(event.clone());
        let mut problem = store.load_problem(problem_id)?;
        if let Some(r) = reason {
            problem.dissolve(r);
        } else {
            problem
                .try_set_status(ProblemStatus::Dissolved)
                .map_err(JjjError::Validation)?;
        }
        store.save_problem(&problem)?;
        Ok(())
    })?;

    crate::automation::run(store, &event, problem_id);

    Ok(())
}

/// Reopen a previously solved or dissolved problem, emit events, fire automation.
pub fn reopen_problem(store: &MetadataStore, problem_id: &str) -> Result<()> {
    let user = current_user(store);
    let event = Event::new(
        EventType::ProblemReopened,
        problem_id.to_string(),
        user.clone(),
    );

    store.with_metadata(&format!("Reopen problem {}", problem_id), || {
        store.set_pending_event(event.clone());
        let mut problem = store.load_problem(problem_id)?;
        problem
            .try_set_status(ProblemStatus::Open)
            .map_err(JjjError::Validation)?;
        store.save_problem(&problem)?;
        Ok(())
    })?;

    crate::automation::run(store, &event, problem_id);

    Ok(())
}

// ── Critique operations ────────────────────────────────────────────

/// Address a critique: validate state, emit events, fire automation.
pub fn address_critique(store: &MetadataStore, critique_id: &str) -> Result<()> {
    let user = current_user(store);
    let event = Event::new(EventType::CritiqueAddressed, critique_id.to_string(), user);

    store.with_metadata(&format!("Address critique {}", critique_id), || {
        store.set_pending_event(event.clone());
        let mut critique = store.load_critique(critique_id)?;
        critique.address().map_err(JjjError::Validation)?;
        store.save_critique(&critique)?;
        Ok(())
    })?;

    crate::automation::run(store, &event, critique_id);

    Ok(())
}

/// Validate a critique: confirm it's correct, emit events, fire automation.
pub fn validate_critique(store: &MetadataStore, critique_id: &str) -> Result<()> {
    let user = current_user(store);
    let event = Event::new(EventType::CritiqueValidated, critique_id.to_string(), user);

    store.with_metadata(&format!("Validate critique {}", critique_id), || {
        store.set_pending_event(event.clone());
        let mut critique = store.load_critique(critique_id)?;
        critique.validate().map_err(JjjError::Validation)?;
        store.save_critique(&critique)?;
        Ok(())
    })?;

    crate::automation::run(store, &event, critique_id);

    Ok(())
}

/// Dismiss a critique: mark as incorrect or irrelevant, emit events, fire automation.
pub fn dismiss_critique(store: &MetadataStore, critique_id: &str) -> Result<()> {
    let user = current_user(store);
    let event = Event::new(EventType::CritiqueDismissed, critique_id.to_string(), user);

    store.with_metadata(&format!("Dismiss critique {}", critique_id), || {
        store.set_pending_event(event.clone());
        let mut critique = store.load_critique(critique_id)?;
        critique.dismiss().map_err(JjjError::Validation)?;
        store.save_critique(&critique)?;
        Ok(())
    })?;

    crate::automation::run(store, &event, critique_id);

    Ok(())
}
