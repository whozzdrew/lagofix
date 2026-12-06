use chrono::Utc;
use phantom_proto::RouteMetrics;
use std::collections::{HashMap, VecDeque};

const MAX_SAMPLES: usize = 60;
const SWITCH_HYSTERESIS_POINTS: f64 = 6.0;
const DEGRADED_LOSS_PCT: f64 = 3.0;
const DEGRADED_JITTER_MS: f64 = 25.0;
const MAX_CONSECUTIVE_TIMEOUTS: u32 = 3;

#[derive(Debug, Clone)]
struct RouteStats {
    route_id: String,
    label: String,
    node_id: Option<String>,
    region: String,
    is_tunneled: bool,
    rtt_samples: VecDeque<f64>,
    outcomes: VecDeque<bool>, // true = acked, false = lost
    jitter_ms: f64,
    last_rtt_ms: Option<f64>,
    consecutive_timeouts: u32,
}

impl RouteStats {
    fn new(
        route_id: String,
        label: String,
        node_id: Option<String>,
        region: String,
        is_tunneled: bool,
    ) -> Self {
        Self {
            route_id,
            label,
            node_id,
            region,
            is_tunneled,
            rtt_samples: VecDeque::with_capacity(MAX_SAMPLES),
            outcomes: VecDeque::with_capacity(MAX_SAMPLES),
            jitter_ms: 0.0,
            last_rtt_ms: None,
            consecutive_timeouts: 0,
        }
    }

    fn record_rtt(&mut self, rtt_ms: f64) {
        if let Some(prev) = self.last_rtt_ms {
            let diff = (rtt_ms - prev).abs();
            // RFC 3550 smoothed jitter estimator
            self.jitter_ms += (diff - self.jitter_ms) / 16.0;
        }
        self.last_rtt_ms = Some(rtt_ms);
        self.consecutive_timeouts = 0;

        if self.rtt_samples.len() >= MAX_SAMPLES {
            self.rtt_samples.pop_front();
        }
        self.rtt_samples.push_back(rtt_ms);

        if self.outcomes.len() >= MAX_SAMPLES {
            self.outcomes.pop_front();
        }
        self.outcomes.push_back(true);
    }

    fn record_loss(&mut self) {
        self.consecutive_timeouts = self.consecutive_timeouts.saturating_add(1);
        if self.outcomes.len() >= MAX_SAMPLES {
            self.outcomes.pop_front();
        }
        self.outcomes.push_back(false);
    }

    fn packet_loss_pct(&self) -> f64 {
        if self.outcomes.is_empty() {
            return 0.0;
        }
        let lost = self.outcomes.iter().filter(|&&ok| !ok).count();
        (lost as f64 / self.outcomes.len() as f64) * 100.0
    }

    fn mean_rtt_ms(&self) -> f64 {
        if self.rtt_samples.is_empty() {
            return 999.0;
        }
        self.rtt_samples.iter().sum::<f64>() / self.rtt_samples.len() as f64
    }

    fn min_rtt_ms(&self) -> f64 {
        self.rtt_samples
            .iter()
            .copied()
            .reduce(f64::min)
            .unwrap_or(999.0)
    }

    fn p95_rtt_ms(&self) -> f64 {
        if self.rtt_samples.is_empty() {
            return 999.0;
        }
        let mut sorted: Vec<f64> = self.rtt_samples.iter().copied().collect();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let idx = ((sorted.len() as f64) * 0.95).ceil() as usize;
        sorted[idx.saturating_sub(1).min(sorted.len() - 1)]
    }

    fn is_degraded(&self) -> bool {
        self.consecutive_timeouts >= MAX_CONSECUTIVE_TIMEOUTS
            || self.packet_loss_pct() > DEGRADED_LOSS_PCT
            || self.jitter_ms > DEGRADED_JITTER_MS
    }

    /// Composite stability score (0..100).
    /// Explicitly values consistency, low loss, and low jitter—not just lowest initial ping.
    fn stability_score(&self) -> f64 {
        if self.rtt_samples.is_empty() {
            return 0.0;
        }
        let mean_rtt = self.mean_rtt_ms();
        let min_rtt = self.min_rtt_ms();
        let p95_rtt = self.p95_rtt_ms();
        let loss = self.packet_loss_pct();
        let spike_spread = (p95_rtt - min_rtt).max(0.0);

        let mut score = 100.0;
        // Packet loss is the #1 killer of real-time gaming quality
        score -= loss * 12.0;
        // Jitter penalty
        score -= self.jitter_ms * 1.6;
        // Latency spike spread penalty (p95 - min)
        score -= spike_spread * 0.5;
        // Base latency penalty (gentle, so 28ms rock-solid beats 22ms spiky/lossy)
        score -= (mean_rtt / 8.0).min(30.0);

        if self.consecutive_timeouts >= MAX_CONSECUTIVE_TIMEOUTS {
            score = 0.0;
        }
        score.clamp(0.0, 100.0)
    }

    fn to_metrics(&self, is_active: bool) -> RouteMetrics {
        RouteMetrics {
            route_id: self.route_id.clone(),
            label: self.label.clone(),
            node_id: self.node_id.clone(),
            region: self.region.clone(),
            rtt_ms: (self.mean_rtt_ms() * 100.0).round() / 100.0,
            min_rtt_ms: (self.min_rtt_ms() * 100.0).round() / 100.0,
            p95_rtt_ms: (self.p95_rtt_ms() * 100.0).round() / 100.0,
            jitter_ms: (self.jitter_ms * 100.0).round() / 100.0,
            packet_loss_pct: (self.packet_loss_pct() * 100.0).round() / 100.0,
            stability_score: (self.stability_score() * 10.0).round() / 10.0,
            is_active,
            is_degraded: self.is_degraded(),
            is_tunneled: self.is_tunneled,
            last_updated: Utc::now(),
        }
    }
}

pub struct RouteOptimizer {
    routes: HashMap<String, RouteStats>,
    active_route_id: Option<String>,
    pub route_switches: u64,
}

impl RouteOptimizer {
    pub fn new() -> Self {
        Self {
            routes: HashMap::new(),
            active_route_id: None,
            route_switches: 0,
        }
    }

    pub fn register_route(
        &mut self,
        route_id: impl Into<String>,
        label: impl Into<String>,
        node_id: Option<String>,
        region: impl Into<String>,
        is_tunneled: bool,
    ) {
        let id = route_id.into();
        self.routes.entry(id.clone()).or_insert_with(|| {
            RouteStats::new(id, label.into(), node_id, region.into(), is_tunneled)
        });
    }

    pub fn remove_route(&mut self, route_id: &str) {
        self.routes.remove(route_id);
        if self.active_route_id.as_deref() == Some(route_id) {
            self.active_route_id = None;
        }
    }

    pub fn record_sample(&mut self, route_id: &str, rtt_ms: Option<f64>) {
        if let Some(stats) = self.routes.get_mut(route_id) {
            match rtt_ms {
                Some(ms) => stats.record_rtt(ms),
                None => stats.record_loss(),
            }
        }
    }

    /// Evaluates all routes and returns `Some(new_route_id)` if the active route changed.
    pub fn evaluate_and_select(&mut self, preferred_region: Option<&str>) -> Option<String> {
        let mut candidates: Vec<&RouteStats> = self.routes.values().collect();
        if let Some(region) = preferred_region {
            if region != "auto" && !region.is_empty() {
                let filtered: Vec<&RouteStats> = candidates
                    .iter()
                    .copied()
                    .filter(|r| r.region.eq_ignore_ascii_case(region) || !r.is_tunneled)
                    .collect();
                if !filtered.is_empty() {
                    candidates = filtered;
                }
            }
        }

        // Prefer tunneled routes when they are healthy & competitive, otherwise best overall
        candidates.sort_by(|a, b| {
            let sa = a.stability_score();
            let sb = b.stability_score();
            sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
        });

        let best = candidates.first().copied()?;
        let best_id = best.route_id.clone();
        let best_score = best.stability_score();

        match &self.active_route_id {
            None => {
                if best_score > 0.0 {
                    self.active_route_id = Some(best_id.clone());
                    return Some(best_id);
                }
                None
            }
            Some(current_id) if current_id == &best_id => None,
            Some(current_id) => {
                let current_stats = self.routes.get(current_id);
                let should_switch = match current_stats {
                    None => true,
                    Some(cur) => {
                        cur.is_degraded()
                            || (best_score - cur.stability_score()) >= SWITCH_HYSTERESIS_POINTS
                    }
                };
                if should_switch && best_score > 0.0 {
                    self.active_route_id = Some(best_id.clone());
                    self.route_switches += 1;
                    Some(best_id)
                } else {
                    None
                }
            }
        }
    }

    pub fn active_route(&self) -> Option<RouteMetrics> {
        self.active_route_id
            .as_ref()
            .and_then(|id| self.routes.get(id))
            .map(|r| r.to_metrics(true))
    }

    pub fn top_routes(&self, count: usize) -> Vec<RouteMetrics> {
        let mut all = self.all_metrics();
        all.truncate(count);
        all
    }

    pub fn all_metrics(&self) -> Vec<RouteMetrics> {
        let mut list: Vec<RouteMetrics> = self
            .routes
            .values()
            .map(|r| r.to_metrics(self.active_route_id.as_deref() == Some(&r.route_id)))
            .collect();
        list.sort_by(|a, b| {
            b.stability_score
                .partial_cmp(&a.stability_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        list
    }
}

impl Default for RouteOptimizer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_stable_route_over_spiky_lower_min_ping() {
        let mut opt = RouteOptimizer::new();
        opt.register_route("spiky", "Spiky Route", Some("n1".into()), "us-east", true);
        opt.register_route("stable", "Stable Route", Some("n2".into()), "us-east", true);

        // Spiky has 18ms min ping, but wild spikes + 10% packet loss
        for i in 0..20 {
            if i % 10 == 0 {
                opt.record_sample("spiky", None);
            } else if i % 3 == 0 {
                opt.record_sample("spiky", Some(68.0));
            } else {
                opt.record_sample("spiky", Some(18.0));
            }
        }

        // Stable has 26ms consistent ping, 0% loss
        for _ in 0..20 {
            opt.record_sample("stable", Some(26.0));
        }

        let selected = opt.evaluate_and_select(None).unwrap();
        assert_eq!(selected, "stable");
    }

    #[test]
    fn fails_over_when_active_route_degrades() {
        let mut opt = RouteOptimizer::new();
        opt.register_route("r1", "Node 1", Some("n1".into()), "eu-west", true);
        opt.register_route("r2", "Node 2", Some("n2".into()), "eu-west", true);

        for _ in 0..10 {
            opt.record_sample("r1", Some(20.0));
            opt.record_sample("r2", Some(28.0));
        }
        assert_eq!(opt.evaluate_and_select(None).as_deref(), Some("r1"));

        // Now r1 suffers consecutive timeouts
        for _ in 0..4 {
            opt.record_sample("r1", None);
            opt.record_sample("r2", Some(28.0));
        }
        assert_eq!(opt.evaluate_and_select(None).as_deref(), Some("r2"));
        assert_eq!(opt.route_switches, 1);
    }
}
