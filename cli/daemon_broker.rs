//! In-memory daemon broker: monotonic `seq` event ring buffer, connected Edge Node registry,
//! atomic first-writer-wins `ConfirmBroker`, and Mic STT grace cancellation queue.

use std::collections::{HashMap, VecDeque};

use serde::Serialize;
use vayu_core::{EventEnvelope, HudEvent, NodeRegistration};

use crate::sessions::now_ms;

const MAX_CONFIRM_TICKETS: usize = 1024;

#[derive(Debug, Clone, Serialize)]
pub struct ConnectedNode {
    pub node_id: String,
    pub platform: String,
    pub actuators: Vec<String>,
    pub connected_at_ms: u64,
    pub last_ping_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmReply {
    pub approved: bool,
    pub decision: String, // "allow_once" | "allow_always" | "deny" | "answer"
    pub answer: Option<String>,
}

impl ConfirmReply {
    pub fn deny() -> Self {
        Self { approved: false, decision: "deny".into(), answer: None }
    }
}

#[derive(Debug, Clone)]
pub struct ConfirmTicket {
    #[allow(dead_code)]
    pub confirm_id: String,
    pub req_id: String,
    pub expires_at_ms: u64,
    pub tool: Option<String>,
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmOutcome {
    Resolved {
        approved: bool,
        decision: String,
        resolved_by_device: String,
        already_resolved: bool,
        tool: Option<String>,
        target: Option<String>,
    },
    Expired,
    NotFound,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct GraceEntry {
    pub job_id: String,
    pub target: String,
    pub expires_at_ms: u64,
    pub canceled: bool,
}

pub struct DaemonBroker {
    next_seq: u64,
    next_confirm_id: u64,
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
            next_confirm_id: 0,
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
    pub fn touch_node_ping(&mut self, node_id: &str) {
        if let Some(n) = self.nodes.get_mut(node_id) {
            n.last_ping_ms = now_ms();
        }
    }

    #[allow(dead_code)]
    pub fn unregister_node(&mut self, node_id: &str) {
        self.nodes.remove(node_id);
    }

    pub fn list_nodes(&self) -> Vec<ConnectedNode> {
        let mut out: Vec<_> = self.nodes.values().cloned().collect();
        out.sort_by(|a, b| a.node_id.cmp(&b.node_id));
        out
    }

    #[allow(dead_code)]
    pub fn open_confirm(&mut self, req_id: &str, ttl_sec: u64) -> ConfirmTicket {
        self.open_confirm_with_meta(req_id, ttl_sec, None, None)
    }

    pub fn open_confirm_with_meta(
        &mut self,
        req_id: &str,
        ttl_sec: u64,
        tool: Option<String>,
        target: Option<String>,
    ) -> ConfirmTicket {
        let now = now_ms();
        self.prune_confirms(now);
        self.next_confirm_id = self.next_confirm_id.saturating_add(1);
        let confirm_id = format!("cfm_{now}_{}", self.next_confirm_id);
        let ticket = ConfirmTicket {
            confirm_id: confirm_id.clone(),
            req_id: req_id.to_string(),
            expires_at_ms: now + ttl_sec.max(5) * 1000,
            tool,
            target,
        };
        // A caller that never resolves a prompt must not grow this map forever.
        // Keep the nearest-expiring ticket set when the defensive cap is reached.
        if self.confirms.len() >= MAX_CONFIRM_TICKETS {
            if let Some(oldest) = self.confirms
                .iter()
                .min_by_key(|(_, t)| t.expires_at_ms)
                .map(|(id, _)| id.clone())
            {
                self.confirms.remove(&oldest);
            }
        }
        self.confirms.insert(confirm_id, ticket.clone());
        ticket
    }

    fn prune_confirms(&mut self, now: u64) {
        self.confirms.retain(|_, ticket| ticket.expires_at_ms > now);
    }

    /// Atomic first-writer-wins resolution keyed by `confirm_id` or legacy `req_id`.
    #[cfg(test)]
    pub fn resolve_confirm(
        &mut self,
        id_or_req: &str,
        approved: bool,
        device: &str,
        now: u64,
    ) -> ConfirmOutcome {
        let dec = if approved { "allow_once" } else { "deny" };
        self.resolve_confirm_decision(id_or_req, approved, dec, device, now)
    }

    pub fn resolve_confirm_decision(
        &mut self,
        id_or_req: &str,
        approved: bool,
        decision: &str,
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
        if now >= ticket.expires_at_ms {
            self.confirms.remove(&k);
            return ConfirmOutcome::Expired;
        }
        let dev = if device.trim().is_empty() { "unknown" } else { device.trim() };
        let dec = if decision.trim().is_empty() {
            if approved { "allow_once" } else { "deny" }
        } else {
            decision.trim()
        };
        let outcome = ConfirmOutcome::Resolved {
            approved,
            decision: dec.to_string(),
            resolved_by_device: dev.to_string(),
            already_resolved: false,
            tool: ticket.tool.clone(),
            target: ticket.target.clone(),
        };
        // Resolved prompts no longer need to remain in the broker. In particular,
        // completed and timed-out tickets used to accumulate for the daemon lifetime.
        self.confirms.remove(&k);
        outcome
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
    fn confirm_broker_removes_resolved_and_expired_tickets() {
        let mut b = DaemonBroker::new(32);
        let t = b.open_confirm("r1", 60);
        let first = b.resolve_confirm(&t.confirm_id, true, "android", t.expires_at_ms - 10);
        assert_eq!(
            first,
            ConfirmOutcome::Resolved {
                approved: true,
                decision: "allow_once".into(),
                resolved_by_device: "android".into(),
                already_resolved: false,
                tool: None,
                target: None,
            }
        );
        assert_eq!(b.confirms.len(), 0);
        assert_eq!(
            b.resolve_confirm(&t.confirm_id, false, "desktop", t.expires_at_ms - 5),
            ConfirmOutcome::NotFound
        );
        let t2 = b.open_confirm("r2", 10);
        assert_eq!(
            b.resolve_confirm(&t2.confirm_id, true, "desktop", t2.expires_at_ms + 1),
            ConfirmOutcome::Expired
        );
        assert_eq!(b.confirms.len(), 0);
    }

    #[test]
    fn confirm_broker_prunes_expired_tickets_and_enforces_capacity() {
        let mut b = DaemonBroker::new(32);
        let first_id = b.open_confirm("unique-1", 60).confirm_id;
        let second_id = b.open_confirm("unique-2", 60).confirm_id;
        assert_ne!(first_id, second_id);

        b.confirms.insert(
            "expired".into(),
            ConfirmTicket {
                confirm_id: "expired".into(),
                req_id: "old".into(),
                expires_at_ms: 1,
                tool: None,
                target: None,
            },
        );
        let ticket = b.open_confirm("new", 60);
        assert!(!b.confirms.contains_key("expired"));
        assert!(b.confirms.contains_key(&ticket.confirm_id));

        for i in 0..=MAX_CONFIRM_TICKETS {
            b.open_confirm(&format!("bounded-{i}"), 300);
        }
        assert!(b.confirms.len() <= MAX_CONFIRM_TICKETS);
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
