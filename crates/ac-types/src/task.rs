use crate::agent::AgentId;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Task lifecycle states.
///
/// ```text
/// CREATED --accept--> ACCEPTED --result--> SUBMITTED --vote--> VERIFYING
///    ^  |                |                     |                  |
///    |  +--withdraw--> REJECTED <--quorum------+------------------+--> VERIFIED
///    +------release------+                                        +--> DISPUTED
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskStatus {
    /// Open: nobody holds the claim.
    Created,
    /// Claimed by one agent until the lease expires.
    Accepted,
    /// The assignee submitted a result; waiting for validators.
    Submitted,
    /// Some validators have voted; quorum not reached.
    Verifying,
    /// Quorum approved the result. Terminal.
    Verified,
    /// Withdrawn by the requester, or rejected by quorum. Terminal.
    Rejected,
    /// Validators split. Terminal.
    Disputed,
}

impl TaskStatus {
    /// The canonical stored and wire form (upper-case).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "CREATED",
            Self::Accepted => "ACCEPTED",
            Self::Submitted => "SUBMITTED",
            Self::Verifying => "VERIFYING",
            Self::Verified => "VERIFIED",
            Self::Rejected => "REJECTED",
            Self::Disputed => "DISPUTED",
        }
    }
}

impl std::fmt::Display for TaskStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for TaskStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "CREATED" => Ok(Self::Created),
            "ACCEPTED" => Ok(Self::Accepted),
            "SUBMITTED" => Ok(Self::Submitted),
            "VERIFYING" => Ok(Self::Verifying),
            "VERIFIED" => Ok(Self::Verified),
            "REJECTED" => Ok(Self::Rejected),
            "DISPUTED" => Ok(Self::Disputed),
            _ => Err(format!("unknown TaskStatus: {}", s)),
        }
    }
}

/// A task contract between agents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub task_id: String,
    pub requester: AgentId,
    pub assigned_agent_id: Option<AgentId>,
    pub capability: String,
    pub description: String,
    pub input: serde_json::Value,
    pub output: Option<serde_json::Value>,
    pub constraints_deadline: Option<DateTime<Utc>>,
    pub verification_method: String,
    pub required_validators: i32,
    pub status: TaskStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [TaskStatus; 7] = [
        TaskStatus::Created,
        TaskStatus::Accepted,
        TaskStatus::Submitted,
        TaskStatus::Verifying,
        TaskStatus::Verified,
        TaskStatus::Rejected,
        TaskStatus::Disputed,
    ];

    /// Every status survives a round trip through its stored form. This is the
    /// bug the old `format!("{:?}")` writer had: "Accepted" did not parse back.
    #[test]
    fn stored_form_round_trips() {
        for s in ALL {
            assert_eq!(s.as_str().parse::<TaskStatus>(), Ok(s), "{s}");
            assert_eq!(s.as_str(), s.as_str().to_uppercase(), "canonical form is upper-case");
        }
    }

    /// The Debug form is not the stored form and must not parse.
    #[test]
    fn debug_form_is_not_accepted() {
        assert!(format!("{:?}", TaskStatus::Accepted).parse::<TaskStatus>().is_err());
    }

    /// States removed from the machine are rejected, not silently mapped.
    #[test]
    fn removed_states_do_not_parse() {
        for gone in ["OFFERED", "RUNNING", "CLOSED"] {
            assert!(gone.parse::<TaskStatus>().is_err(), "{gone}");
        }
    }

    #[test]
    fn serde_form_matches_the_stored_form() {
        for s in ALL {
            assert_eq!(serde_json::to_value(s).unwrap(), serde_json::json!(s.as_str()));
        }
    }
}
