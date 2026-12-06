use crate::tunnel::probe_node;
use anyhow::Result;
use phantom_proto::OptimizationNode;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::lookup_host;
use tracing::debug;

pub struct NodeManager {
    nodes: HashMap<String, OptimizationNode>,
    probe_seq: u32,
}

impl NodeManager {
    pub fn new(initial_nodes: Vec<OptimizationNode>) -> Self {
        let mut nodes = HashMap::new();
        for n in initial_nodes {
            nodes.insert(n.id.clone(), n);
        }
        Self {
            nodes,
            probe_seq: 1,
        }
    }

    pub fn list(&self) -> Vec<OptimizationNode> {
        let mut out: Vec<OptimizationNode> = self.nodes.values().cloned().collect();
        out.sort_by(|a, b| {
            let ra = a.rtt_ms.unwrap_or(9999.0);
            let rb = b.rtt_ms.unwrap_or(9999.0);
            ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
        });
        out
    }

    pub fn get(&self, id: &str) -> Option<&OptimizationNode> {
        self.nodes.get(id)
    }

    pub fn upsert(&mut self, node: OptimizationNode) {
        self.nodes.insert(node.id.clone(), node);
    }

    pub fn remove(&mut self, node_id: &str) -> Option<OptimizationNode> {
        self.nodes.remove(node_id)
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Probes all registered optimization nodes with real UDP ProbeReq packets.
    pub async fn probe_all(&mut self) -> Result<()> {
        let ids: Vec<String> = self.nodes.keys().cloned().collect();
        for id in ids {
            let (host, port) = match self.nodes.get(&id) {
                Some(n) => (n.host.clone(), n.port),
                None => continue,
            };

            let addr_opt: Option<SocketAddr> = lookup_host((host.as_str(), port))
                .await
                .ok()
                .and_then(|mut it| it.next());

            let Some(addr) = addr_opt else {
                if let Some(n) = self.nodes.get_mut(&id) {
                    n.healthy = false;
                    n.rtt_ms = None;
                }
                continue;
            };

            let mut rtts = Vec::new();
            let mut last_load = 0u8;
            let mut last_sessions = 0u16;
            let trials = 3;

            for _ in 0..trials {
                self.probe_seq = self.probe_seq.wrapping_add(1).max(1);
                match probe_node(addr, self.probe_seq, Duration::from_millis(800)).await {
                    Ok(out) => {
                        rtts.push(out.rtt_ms);
                        last_load = out.node_load_pct;
                        last_sessions = out.active_sessions;
                    }
                    Err(e) => {
                        debug!("Probe failed for node {}: {}", id, e);
                    }
                }
            }

            if let Some(n) = self.nodes.get_mut(&id) {
                if rtts.is_empty() {
                    n.healthy = false;
                    n.rtt_ms = None;
                    n.packet_loss_pct = Some(100.0);
                } else {
                    let avg = rtts.iter().sum::<f64>() / rtts.len() as f64;
                    let jitter = if rtts.len() > 1 {
                        let diffs: f64 = rtts.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
                        diffs / (rtts.len() - 1) as f64
                    } else {
                        0.0
                    };
                    let loss = ((trials - rtts.len()) as f64 / trials as f64) * 100.0;
                    n.rtt_ms = Some((avg * 100.0).round() / 100.0);
                    n.jitter_ms = Some((jitter * 100.0).round() / 100.0);
                    n.packet_loss_pct = Some((loss * 100.0).round() / 100.0);
                    n.load_pct = last_load;
                    n.active_sessions = last_sessions;
                    n.healthy = loss < 50.0 && last_load < 95;
                }
            }
        }
        Ok(())
    }

    pub fn healthy_nodes(&self, region_filter: Option<&str>) -> Vec<OptimizationNode> {
        let mut list: Vec<OptimizationNode> = self
            .nodes
            .values()
            .filter(|n| n.healthy)
            .filter(|n| match region_filter {
                Some(r) if !r.is_empty() && r != "auto" => n.region.eq_ignore_ascii_case(r),
                _ => true,
            })
            .cloned()
            .collect();

        list.sort_by(|a, b| {
            let sa = a.rtt_ms.unwrap_or(9999.0) + (a.load_pct as f64 * 0.5);
            let sb = b.rtt_ms.unwrap_or(9999.0) + (b.load_pct as f64 * 0.5);
            sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
        });
        list
    }
}
