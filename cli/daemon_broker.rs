//! In-memory daemon broker: monotonic `seq` event ring buffer, connected Edge Node registry,
//! atomic first-writer-wins `ConfirmBroker`, and Mic STT grace cancellation queue.

use std::collections::{HashMap, VecDeque};

use serde::Serialize;
use vayu_core::{EventEnvelope, HudEvent, NodeRegistration};

use crate::sessions::now_ms;

#[derive(Debug, Clone, Serialize)]
pub struct ConnectedNode {
    pub node_id: String,
    pub platform: String,
    pub actuators: Vec<String>,
    pub connected_at_ms: u64,
    pub last_ping_ms: u64,
}

#[derive(Debug, Clone)]
pub struct ConfirmTicket {
    pub confirm_id: String,
    pub req_id: String,
    pub expires_at_ms: u64,
    pub resolved: Option<(bool, String)>, // (approved, resolved_by_device)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmOutcome {
    Resolved { approved: bool, resolved_by_device: String, already_resolved: bool },
    Expired,
    NotFound,
}

#[derive(Debug, Clone)]
pub struct GraceEntry {
    pub job_id: String,
    pub target: String,
    pub expires_at_ms: u64,
    pub canceled: bool,
}

pub struct DaemonBroker {
    next_seq: u64,
    ring_cap: usize,
    ring: VecDeque<EventEnvelope>,
    nodes: HashMap<String, ConnectedNode>,
    confirms: HashMap<String, ConfirmTicket>,
    grace_queue: HashMap<String, GraceEntry>,
}

impl DaemonBroker {
    pub fn new(ring_cap: usize) -> Self {
        Self {
            next_seq: 0,
            ring_cap: ring_cap.max(32),
            ring: VecDeque::new(),
            nodes: HashMap::new(),
            confirms: HashMap::new(),
            grace_queue: HashMap::new(),
        }
    }

    pub fn current_seq(&self) -> u64 {
        self.next_seq
    }

    pub fn record_event(&mut self, event: HudEvent) -> EventEnvelope {
        self.next_seq = self.next_seq.saturating_add(1);
        let env = EventEnvelope { seq: self.next_seq, ts_ms: now_ms(), event };
        if self.ring.len() >= self.ring_cap {
            self.ring.pop_front();
        }
        self.ring.push_back(env.clone());
        env
    }

    /// Returns `(events, evicted)`. If `evicted` is `true`, caller should fetch a full `state` snapshot.
    pub fn events_since(&self, since_seq: u64) -> (Vec<EventEnvelope>, bool) {
        if let Some(first) = self.ring.front()
            && since_seq + 1 < first.seq
        {
            return (self.ring.iter().cloned().collect(), true);
        }
        let missed = self.ring.iter().filter(|e| e.seq > since_seq).cloned().collect();
        (missed, false)
    }

    pub fn register_node(&mut self, reg: NodeRegistration) -> ConnectedNode {
        let now = now_ms();
        let entry = ConnectedNode {
            node_id: reg.node_id.clone(),
            platform: reg.platform,
            actuators: reg.actuators,
            connected_at_ms: now,
            last_ping_ms: now,
        };
        self.nodes.insert(reg.node_id, entry.clone());
        entry
    }

    pub fn touch_node_ping(&mut self, node_id: &str) {
        if let Some(n) = self.nodes.get_mut(node_id) {
            n.last_ping_ms = now_ms();
        }
    }

    pub fn unregister_node(&mut self, node_id: &str) {
        self.nodes.remove(node_id);
    }

    pub fn list_nodes(&self) -> Vec<ConnectedNode> {
        let mut out: Vec<_> = self.nodes.values().cloned().collect();
        out.sort_by(|a, b| a.node_id.cmp(&b.node_id));
        out
    }

    pub fn open_confirm(&mut self, req_id: &str, ttl_sec: u64) -> ConfirmTicket {
        let now = now_ms();
        let confirm_id = format!("cfm_{now}_{}", self.next_seq.saturating_add(1));
        let ticket = ConfirmTicket {
            confirm_id: confirm_id.clone(),
            req_id: req_id.to_string(),
            expires_at_ms: now + ttl_sec.max(5) * 1000,
            resolved: None,
        };
        self.confirms.insert(confirm_id, ticket.clone());
        ticket
    }

    /// Atomic first-writer-wins resolution keyed by `confirm_id` or legacy `req_id`.
    pub fn resolve_confirm(
        &mut self,
        id_or_req: &str,
        approved: bool,
        device: &str,
        now: u64,
    ) -> ConfirmOutcome {
        let key = if self.confirms.contains_key(id_or_req) {
            Some(id_or_req.to_string())
        } else {
            self.confirms.iter().find(|(_, t)| t.req_id == id_or_req).map(|(k, _)| k.clone())
        };
        let Some(k) = key else { return ConfirmOutcome::NotFound; };
        let Some(ticket) = self.confirms.get_mut(&k) else { return ConfirmOutcome::NotFound; };
        if let Some((prev_ok, prev_dev)) = &ticket.resolved {
            return ConfirmOutcome::Resolved {
                approved: *prev_ok,
                resolved_by_device: prev_dev.clone(),
                already_resolved: true,
            };
        }
        if now >= ticket.expires_at_ms {
            ticket.resolved = Some((false, "timeout".into()));
            return ConfirmOutcome::Expired;
        }
        let dev = if device.trim().is_empty() { "unknown" } else { device.trim() };
        ticket.resolved = Some((approved, dev.to_string()));
        ConfirmOutcome::Resolved {
            approved,
            resolved_by_device: dev.to_string(),
            already_resolved: false,
        }
    }

    pub fn register_grace(&mut self, job_id: &str, target: &str, grace_ms: u64) -> GraceEntry {
        let entry = GraceEntry {
            job_id: job_id.to_string(),
            target: target.to_string(),
            expires_at_ms: now_ms() + grace_ms.min(5000),
            canceled: false,
        };
        self.grace_queue.insert(job_id.to_string(), entry.clone());
        entry
    }

    pub fn cancel_grace(&mut self, job_id: &str) -> bool {
        if let Some(e) = self.grace_queue.get_mut(job_id) {
            if e.canceled {
                return true;
            }
            e.canceled = true;
            return true;
        }
        false
    }

    pub fn is_grace_canceled(&self, job_id: &str) -> bool {
        self.grace_queue.get(job_id).is_some_and(|e| e.canceled)
    }

    pub fn finish_grace(&mut self, job_id: &str) {
        self.grace_queue.remove(job_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_ring_replays_and_flags_eviction() {
        let mut b = DaemonBroker::new(32);
        for i in 0..40u64 {
            b.record_event(HudEvent::Level { value: i as f32 });
        }
        assert_eq!(b.current_seq(), 40);
        let (missed, evicted) = b.events_since(35);
        assert!(!evicted);
        assert_eq!(missed.len(), 5);
        assert_eq!(missed[0].seq, 36);
        let (_, evicted_old) = b.events_since(2);
        assert!(evicted_old);
    }

    #[test]
    fn confirm_broker_enforces_first_writer_wins_and_expiry() {
        let mut b = DaemonBroker::new(32);
        let t = b.open_confirm("r1", 60);
        let first = b.resolve_confirm(&t.confirm_id, true, "android", t.expires_at_ms - 10);
        assert_eq!(
            first,
            ConfirmOutcome::Resolved {
                approved: true,
                resolved_by_device: "android".into(),
                already_resolved: false
            }
        );
        let second = b.resolve_confirm(&t.confirm_id, false, "desktop", t.expires_at_ms - 5);
        assert_eq!(
            second,
            ConfirmOutcome::Resolved {
                approved: true,
                resolved_by_device: "android".into(),
                already_resolved: true
            }
        );
        let t2 = b.open_confirm("r2", 10);
        assert_eq!(
            b.resolve_confirm(&t2.confirm_id, true, "desktop", t2.expires_at_ms + 1),
            ConfirmOutcome::Expired
        );
    }

    #[test]
    fn grace_queue_cancels_idempotently() {
        let mut b = DaemonBroker::new(32);
        b.register_grace("j1", "firstmate", 1800);
        assert!(!b.is_grace_canceled("j1"));
        assert!(b.cancel_grace("j1"));
        assert!(b.cancel_grace("j1"));
        assert!(b.is_grace_canceled("j1"));
        b.finish_grace("j1");
        assert!(!b.cancel_grace("j1"));
    }
}
