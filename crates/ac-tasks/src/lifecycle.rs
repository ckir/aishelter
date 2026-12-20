//! Task state machine: valid transitions between [`ac_types::task::TaskStatus`] variants.
//!
//! The task lifecycle (§18) is a directed graph.  This module provides the
//! sole authority on which transitions are legal, preventing invalid state
//! changes at both the API and service layers.
//!
//! # Valid transitions
//!
//! ```text
//! CREATED   -> ACCEPTED    a claim (accept)
//! ACCEPTED  -> CREATED     the assignee releases the claim
//! CREATED   -> REJECTED    the requester withdraws an unclaimed task
//! ACCEPTED  -> REJECTED    the requester withdraws after the lease expired
//! ACCEPTED  -> SUBMITTED   the assignee submits a result
//! SUBMITTED -> VERIFYING   first votes, quorum not reached
//! SUBMITTED | VERIFYING -> VERIFIED | REJECTED | DISPUTED   quorum reached
//! ```
//!
//! VERIFIED, REJECTED and DISPUTED are terminal. A takeover after a lease has
//! expired is ACCEPTED -> ACCEPTED with a new assignee; it is not a status
//! change, so it is handled by the service, not by this table.

use ac_types::task::TaskStatus;

/// Check whether a transition from `from` to `to` is valid.
///
/// Returns true only for transitions defined in the task protocol (§18).
pub fn is_valid_transition(from: TaskStatus, to: TaskStatus) -> bool {
    use TaskStatus::*;
    matches!(
        (from, to),
        (Created, Accepted)
            | (Accepted, Created)
            | (Created, Rejected)
            | (Accepted, Rejected)
            | (Accepted, Submitted)
            | (Submitted, Verifying)
            | (Submitted, Verified)
            | (Submitted, Rejected)
            | (Submitted, Disputed)
            | (Verifying, Verified)
            | (Verifying, Rejected)
            | (Verifying, Disputed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use TaskStatus::*;

    const ALL: [TaskStatus; 7] =
        [Created, Accepted, Submitted, Verifying, Verified, Rejected, Disputed];

    /// The complete edge set, spelled out. Any pair not listed here must be
    /// rejected, so adding or dropping an edge in the machine fails this test.
    const EDGES: [(TaskStatus, TaskStatus); 12] = [
        (Created, Accepted),
        (Accepted, Created),
        (Created, Rejected),
        (Accepted, Rejected),
        (Accepted, Submitted),
        (Submitted, Verifying),
        (Submitted, Verified),
        (Submitted, Rejected),
        (Submitted, Disputed),
        (Verifying, Verified),
        (Verifying, Rejected),
        (Verifying, Disputed),
    ];

    #[test]
    fn exactly_the_listed_edges_are_valid() {
        for from in ALL {
            for to in ALL {
                let want = EDGES.contains(&(from, to));
                assert_eq!(is_valid_transition(from, to), want, "{from} -> {to}");
            }
        }
    }

    #[test]
    fn terminal_states_have_no_exit() {
        for from in [Verified, Rejected, Disputed] {
            for to in ALL {
                assert!(!is_valid_transition(from, to), "{from} -> {to}");
            }
        }
    }

    #[test]
    fn no_state_transitions_to_itself() {
        for s in ALL {
            assert!(!is_valid_transition(s, s), "{s}");
        }
    }
}
