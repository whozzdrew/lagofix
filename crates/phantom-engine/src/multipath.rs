use phantom_proto::{MultipathStrategy, ReplayWindow, RouteMetrics};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const CRITICAL_PACKET_MAX_BYTES: usize = 256;
const LOSS_REDUNDANCY_THRESHOLD_PCT: f64 = 0.5;

#[derive(Debug, Clone)]
pub struct ScheduledSend {
    pub path_index: usize,
    pub route_id: String,
    pub mp_seq: u32,
}

pub struct MultipathScheduler {
    next_seq: u32,
    split_counter: u64,
}

impl MultipathScheduler {
    pub fn new() -> Self {
        Self {
            next_seq: 1,
            split_counter: 0,
        }
    }

    pub fn schedule(
        &mut self,
        strategy: MultipathStrategy,
        routes: &[RouteMetrics],
        payload_len: usize,
    ) -> Vec<ScheduledSend> {
        let healthy: Vec<(usize, &RouteMetrics)> = routes
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.is_degraded && r.is_tunneled)
            .collect();

        if healthy.is_empty() {
            return Vec::new();
        }

        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);

        match strategy {
            MultipathStrategy::SingleBest => {
                let (idx, r) = healthy[0];
                vec![ScheduledSend {
                    path_index: idx,
                    route_id: r.route_id.clone(),
                    mp_seq: seq,
                }]
            }
            MultipathStrategy::RedundantCritical => {
                let (p_idx, primary) = healthy[0];
                let mut out = vec![ScheduledSend {
                    path_index: p_idx,
                    route_id: primary.route_id.clone(),
                    mp_seq: seq,
                }];

                let should_duplicate = payload_len <= CRITICAL_PACKET_MAX_BYTES
                    && healthy.len() >= 2
                    && (primary.packet_loss_pct >= LOSS_REDUNDANCY_THRESHOLD_PCT
                        || primary.jitter_ms >= 8.0);

                if should_duplicate {
                    let (s_idx, secondary) = healthy[1];
                    out.push(ScheduledSend {
                        path_index: s_idx,
                        route_id: secondary.route_id.clone(),
                        mp_seq: seq,
                    });
                }
                out
            }
            MultipathStrategy::AdaptiveSplit => {
                if healthy.len() == 1 {
                    let (idx, r) = healthy[0];
                    return vec![ScheduledSend {
                        path_index: idx,
                        route_id: r.route_id.clone(),
                        mp_seq: seq,
                    }];
                }

                // Weighted round-robin between top 2 routes based on stability_score
                let (idx0, r0) = healthy[0];
                let (idx1, r1) = healthy[1];
                let total = (r0.stability_score + r1.stability_score).max(1.0);
                let primary_ratio = ((r0.stability_score / total) * 10.0).round() as u64;
                let slot = self.split_counter % 10;
                self.split_counter = self.split_counter.wrapping_add(1);

                let (chosen_idx, chosen) = if slot < primary_ratio.max(1) {
                    (idx0, r0)
                } else {
                    (idx1, r1)
                };

                vec![ScheduledSend {
                    path_index: chosen_idx,
                    route_id: chosen.route_id.clone(),
                    mp_seq: seq,
                }]
            }
        }
    }
}

impl Default for MultipathScheduler {
    fn default() -> Self {
        Self::new()
    }
}

/// Receiver-side deduplication and bounded-holdback packet reorder buffer.
pub struct ReorderBuffer {
    expected_seq: u32,
    initialized: bool,
    dedup: ReplayWindow,
    pending: BTreeMap<u32, (Instant, Vec<u8>)>,
    max_holdback: Duration,
    pub deduplicated_count: u64,
}

impl ReorderBuffer {
    pub fn new(max_holdback: Duration) -> Self {
        Self {
            expected_seq: 1,
            initialized: false,
            dedup: ReplayWindow::new(),
            pending: BTreeMap::new(),
            max_holdback,
            deduplicated_count: 0,
        }
    }

    /// Inserts a packet with `mp_seq` and returns any packets ready for in-order delivery.
    pub fn insert(&mut self, mp_seq: u32, payload: Vec<u8>) -> Vec<Vec<u8>> {
        if mp_seq == 0 {
            return vec![payload];
        }

        if self.dedup.check_and_update(mp_seq as u64).is_err() {
            self.deduplicated_count += 1;
            return Vec::new();
        }

        if !self.initialized {
            self.initialized = true;
            self.expected_seq = mp_seq;
        }

        if mp_seq < self.expected_seq {
            // Arrived late after holdback flush; deliver immediately rather than dropping
            return vec![payload];
        }

        self.pending.insert(mp_seq, (Instant::now(), payload));
        self.drain_ready()
    }

    /// Flushes any contiguous packets or packets whose holdback deadline expired.
    pub fn drain_ready(&mut self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let now = Instant::now();

        // Advance expected_seq if oldest pending packet exceeded max_holdback
        if let Some((&oldest_seq, (ts, _))) = self.pending.iter().next() {
            if oldest_seq > self.expected_seq && now.duration_since(*ts) >= self.max_holdback {
                self.expected_seq = oldest_seq;
            }
        }

        while let Some((_, pkt)) = self.pending.remove(&self.expected_seq) {
            out.push(pkt);
            self.expected_seq = self.expected_seq.wrapping_add(1).max(1);
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn mock_route(id: &str, score: f64, loss: f64) -> RouteMetrics {
        RouteMetrics {
            route_id: id.into(),
            label: id.into(),
            node_id: Some(id.into()),
            region: "us-east".into(),
            rtt_ms: 25.0,
            min_rtt_ms: 23.0,
            p95_rtt_ms: 28.0,
            jitter_ms: 1.5,
            packet_loss_pct: loss,
            stability_score: score,
            is_active: false,
            is_degraded: false,
            is_tunneled: true,
            last_updated: Utc::now(),
        }
    }

    #[test]
    fn redundant_critical_duplicates_only_small_packets_when_lossy() {
        let mut sched = MultipathScheduler::new();
        let routes = vec![mock_route("r1", 88.0, 1.2), mock_route("r2", 85.0, 0.0)];

        // Small critical packet -> duplicated on both paths with same mp_seq
        let small = sched.schedule(MultipathStrategy::RedundantCritical, &routes, 64);
        assert_eq!(small.len(), 2);
        assert_eq!(small[0].mp_seq, small[1].mp_seq);

        // Bulk packet -> not duplicated
        let bulk = sched.schedule(MultipathStrategy::RedundantCritical, &routes, 1200);
        assert_eq!(bulk.len(), 1);
    }

    #[test]
    fn reorder_buffer_dedups_and_orders() {
        let mut buf = ReorderBuffer::new(Duration::from_millis(50));
        assert!(buf.insert(1, b"p1".to_vec()) == vec![b"p1".to_vec()]);
        // Packet 3 arrives before 2
        assert!(buf.insert(3, b"p3".to_vec()).is_empty());
        // Duplicate 3 is dropped
        assert!(buf.insert(3, b"p3".to_vec()).is_empty());
        assert_eq!(buf.deduplicated_count, 1);
        // Packet 2 arrives -> flushes 2 and 3 in order!
        let ready = buf.insert(2, b"p2".to_vec());
        assert_eq!(ready, vec![b"p2".to_vec(), b"p3".to_vec()]);
    }
}
