//! Validated 6-state voice FSM preventing illegal transitions structurally.

use serde::{Deserialize, Serialize};

use crate::{Result, VayuError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum VoiceState {
    #[default]
    Idle,
    Listening,
    Recording,
    Processing,
    Speaking,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VoicePhase {
    #[default]
    Idle,
    Listening,
    Recording,
    Transcribing,
    Thinking,
    ToolRunning,
    Speaking,
    Error,
}

impl VoiceState {
    pub fn default_phase(self) -> VoicePhase {
        match self {
            Self::Idle => VoicePhase::Idle,
            Self::Listening => VoicePhase::Listening,
            Self::Recording => VoicePhase::Recording,
            Self::Processing => VoicePhase::Thinking,
            Self::Speaking => VoicePhase::Speaking,
            Self::Error => VoicePhase::Error,
        }
    }

    pub fn can_transition_to(self, next: Self) -> bool {
        use VoiceState::*;
        matches!(
            (self, next),
            (Idle, Idle | Listening | Error)
                | (Listening, Idle | Listening | Recording | Speaking | Error)
                | (Recording, Idle | Listening | Recording | Processing | Speaking | Error)
                | (Processing, Idle | Listening | Processing | Speaking | Error)
                | (Speaking, Idle | Listening | Processing | Speaking | Error)
                | (Error, Idle | Listening | Error)
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceFsm {
    pub state: VoiceState,
    pub phase: VoicePhase,
    pub ducked: bool,
    pub turn_id: u64,
    pub seq: u64,
    pub text: String,
    pub error: Option<String>,
}

impl Default for VoiceFsm {
    fn default() -> Self {
        Self {
            state: VoiceState::Idle,
            phase: VoicePhase::Idle,
            ducked: false,
            turn_id: 0,
            seq: 0,
            text: String::new(),
            error: None,
        }
    }
}

impl VoiceFsm {
    pub fn transition(
        &mut self,
        next: VoiceState,
        phase: Option<VoicePhase>,
        text: impl Into<String>,
    ) -> Result<()> {
        if !self.state.can_transition_to(next) {
            return Err(VayuError::InvalidArgs(format!(
                "illegal voice transition {:?} -> {:?}",
                self.state, next
            )));
        }
        self.state = next;
        self.phase = phase.unwrap_or_else(|| next.default_phase());
        if matches!(
            next,
            VoiceState::Idle | VoiceState::Listening | VoiceState::Recording | VoiceState::Error
        ) {
            self.ducked = false;
        }
        if matches!(next, VoiceState::Recording | VoiceState::Processing)
            && self.phase == VoicePhase::Recording
        {
            self.turn_id += 1;
        }
        self.seq += 1;
        self.text = text.into();
        if next != VoiceState::Error {
            self.error = None;
        }
        Ok(())
    }

    pub fn fail(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        self.state = VoiceState::Error;
        self.phase = VoicePhase::Error;
        self.ducked = false;
        self.seq += 1;
        self.error = Some(m.clone());
        self.text = m;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_allowed_transitions() {
        let mut fsm = VoiceFsm::default();
        assert!(fsm.transition(VoiceState::Processing, None, "bad").is_err());
        fsm.transition(VoiceState::Listening, None, "").unwrap();
        fsm.transition(VoiceState::Recording, None, "").unwrap();
        assert_eq!(fsm.turn_id, 1);
        fsm.transition(VoiceState::Processing, Some(VoicePhase::Thinking), "hi").unwrap();
        fsm.transition(VoiceState::Speaking, None, "hello").unwrap();
        fsm.transition(VoiceState::Listening, None, "").unwrap();
        assert_eq!(fsm.seq, 5);
    }
}
