use anyhow::Result;
use chrono::Utc;
use phantom_proto::{DiagnosticsReport, DnsBenchmarkResult, SessionRecord, TracerouteHop};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};
use tokio::net::{TcpStream, UdpSocket};

/// Builds a minimal RFC 1035 DNS A-record query packet for `domain`.
fn build_dns_query(tx_id: u16, domain: &str) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&[0x01, 0x00]); // Standard query, recursion desired
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT

    for label in domain.split('.').filter(|s| !s.is_empty()) {
        let bytes = label.as_bytes();
        pkt.push(bytes.len().min(63) as u8);
        pkt.extend_from_slice(&bytes[..bytes.len().min(63)]);
    }
    pkt.push(0); // Root label
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QTYPE = A
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    pkt
}

pub async fn benchmark_dns(domain: &str) -> Vec<DnsBenchmarkResult> {
    let resolvers = [
        ("Cloudflare", "1.1.1.1"),
        ("Google", "8.8.8.8"),
        ("Quad9", "9.9.9.9"),
        ("OpenDNS", "208.67.222.222"),
    ];

    let mut results = Vec::with_capacity(resolvers.len());
    for (idx, (name, ip)) in resolvers.iter().enumerate() {
        let addr: SocketAddr = format!("{}:53", ip).parse().unwrap();
        let query = build_dns_query(0x4200 + idx as u16, domain);

        let res = async {
            let sock = UdpSocket::bind("0.0.0.0:0").await?;
            let start = Instant::now();
            sock.send_to(&query, addr).await?;
            let mut buf = [0u8; 512];
            let n = tokio::time::timeout(Duration::from_millis(1200), sock.recv(&mut buf)).await??;
            if n < 12 {
                anyhow::bail!("short DNS response");
            }
            Ok::<f64, anyhow::Error>(start.elapsed().as_secs_f64() * 1000.0)
        }
        .await;

        match res {
            Ok(ms) => results.push(DnsBenchmarkResult {
                resolver_name: (*name).to_string(),
                resolver_ip: (*ip).to_string(),
                query_domain: domain.to_string(),
                latency_ms: Some((ms * 100.0).round() / 100.0),
                success: true,
                error: None,
            }),
            Err(e) => results.push(DnsBenchmarkResult {
                resolver_name: (*name).to_string(),
                resolver_ip: (*ip).to_string(),
                query_domain: domain.to_string(),
                latency_ms: None,
                success: false,
                error: Some(e.to_string()),
            }),
        }
    }
    results
}

/// Measures TCP/socket connect RTT burst to `target:port` (e.g. 443) for packet-loss & jitter estimation.
pub async fn run_burst_test(target: &str, port: u16, count: usize) -> (f64, f64, f64) {
    let addr_str = if target.contains(':') {
        target.to_string()
    } else {
        format!("{}:{}", target, port)
    };

    let resolved: Option<SocketAddr> = tokio::net::lookup_host(&addr_str)
        .await
        .ok()
        .and_then(|mut it| it.next());

    let Some(addr) = resolved else {
        return (100.0, 0.0, 0.0);
    };

    let mut rtts = Vec::new();
    let mut lost = 0usize;

    for _ in 0..count {
        let start = Instant::now();
        match tokio::time::timeout(Duration::from_millis(1000), TcpStream::connect(addr)).await {
            Ok(Ok(_stream)) => {
                rtts.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            _ => {
                lost += 1;
            }
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }

    let loss_pct = (lost as f64 / count.max(1) as f64) * 100.0;
    if rtts.is_empty() {
        return (loss_pct, 0.0, 0.0);
    }
    let avg_rtt = rtts.iter().sum::<f64>() / rtts.len() as f64;
    let jitter = if rtts.len() > 1 {
        let diffs: f64 = rtts.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
        diffs / (rtts.len() - 1) as f64
    } else {
        0.0
    };

    (
        (loss_pct * 100.0).round() / 100.0,
        (avg_rtt * 100.0).round() / 100.0,
        (jitter * 100.0).round() / 100.0,
    )
}

pub async fn run_traceroute(target: &str) -> Vec<TracerouteHop> {
    #[cfg(windows)]
    let output = tokio::process::Command::new("tracert")
        .args(["-d", "-h", "20", "-w", "700", target])
        .output()
        .await;

    #[cfg(not(windows))]
    let output = tokio::process::Command::new("traceroute")
        .args(["-n", "-m", "20", "-w", "1", "-q", "1", target])
        .output()
        .await;

    let Ok(out) = output else {
        return Vec::new();
    };

    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_traceroute_output(&stdout)
}

fn parse_traceroute_output(text: &str) -> Vec<TracerouteHop> {
    let mut hops = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }
        let Ok(hop_num) = parts[0].parse::<u8>() else {
            continue;
        };

        let mut ip: Option<String> = None;
        let mut rtt_ms: Option<f64> = None;
        let mut timeouts = 0usize;

        for token in &parts[1..] {
            if *token == "*" {
                timeouts += 1;
            } else if token.parse::<IpAddr>().is_ok() {
                ip = Some((*token).to_string());
            } else if let Ok(v) = token.trim_end_matches("ms").parse::<f64>() {
                if rtt_ms.is_none() && v < 10_000.0 {
                    rtt_ms = Some(v);
                }
            }
        }

        let loss_pct = if ip.is_none() && timeouts > 0 {
            100.0
        } else {
            0.0
        };

        hops.push(TracerouteHop {
            hop: hop_num,
            ip,
            hostname: None,
            rtt_ms,
            loss_pct,
        });
    }
    hops
}

pub async fn run_full_diagnostics(target: &str, public_ip: Option<String>) -> DiagnosticsReport {
    let (dns_results, (burst_loss_pct, burst_avg_rtt_ms, burst_jitter_ms), isp_hops) = tokio::join!(
        benchmark_dns("cloudflare.com"),
        run_burst_test(target, 443, 12),
        run_traceroute(target),
    );

    let best_dns = dns_results
        .iter()
        .filter(|d| d.success)
        .min_by(|a, b| {
            a.latency_ms
                .unwrap_or(999.0)
                .partial_cmp(&b.latency_ms.unwrap_or(999.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        });

    let summary = format!(
        "Target {}: avg RTT {:.1} ms, jitter {:.1} ms, loss {:.1}%. Fastest DNS: {}.",
        target,
        burst_avg_rtt_ms,
        burst_jitter_ms,
        burst_loss_pct,
        best_dns
            .map(|d| format!("{} ({:.1} ms)", d.resolver_name, d.latency_ms.unwrap_or(0.0)))
            .unwrap_or_else(|| "unavailable".to_string())
    );

    DiagnosticsReport {
        generated_at: Utc::now(),
        target: target.to_string(),
        public_ip,
        isp_hops,
        dns_results,
        burst_loss_pct,
        burst_avg_rtt_ms,
        burst_jitter_ms,
        summary,
    }
}

pub fn export_report_markdown(
    report: Option<&DiagnosticsReport>,
    sessions: &[SessionRecord],
) -> Result<String> {
    let mut md = String::new();
    md.push_str("# Phantom Network Diagnostic & Session Report\n\n");
    md.push_str(&format!("Generated: {}\n\n", Utc::now().to_rfc3339()));

    if let Some(r) = report {
        md.push_str(&format!("## Diagnostics Target: `{}`\n", r.target));
        md.push_str(&format!("- Summary: {}\n", r.summary));
        md.push_str(&format!("- Burst Avg RTT: {:.2} ms\n", r.burst_avg_rtt_ms));
        md.push_str(&format!("- Burst Jitter: {:.2} ms\n", r.burst_jitter_ms));
        md.push_str(&format!("- Burst Packet Loss: {:.2}%\n\n", r.burst_loss_pct));

        md.push_str("### DNS Benchmark\n| Resolver | IP | Latency | Status |\n|---|---|---|---|\n");
        for d in &r.dns_results {
            md.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                d.resolver_name,
                d.resolver_ip,
                d.latency_ms
                    .map(|v| format!("{:.2} ms", v))
                    .unwrap_or_else(|| "-".into()),
                if d.success { "OK" } else { "Failed" }
            ));
        }
        md.push('\n');
    }

    md.push_str("## Recent Optimization Sessions\n");
    if sessions.is_empty() {
        md.push_str("No recorded sessions yet.\n");
    } else {
        md.push_str("| Started | Game | Mode | Node | Baseline RTT | Active RTT | Jitter | Loss |\n|---|---|---|---|---|---|---|---|\n");
        for s in sessions {
            md.push_str(&format!(
                "| {} | {} | {:?} | {} | {:.1} ms | {:.1} ms | {:.1} ms | {:.1}% |\n",
                s.started_at.to_rfc3339(),
                s.game_name,
                s.mode,
                s.node_name.as_deref().unwrap_or("-"),
                s.baseline_rtt_ms,
                s.optimized_rtt_ms,
                s.avg_jitter_ms,
                s.packet_loss_pct,
            ));
        }
    }

    Ok(md)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_linux_traceroute_lines() {
        let sample = " 1  192.168.1.1  1.234 ms\n 2  * * *\n 3  1.1.1.1  11.45 ms\n";
        let hops = parse_traceroute_output(sample);
        assert_eq!(hops.len(), 3);
        assert_eq!(hops[0].ip.as_deref(), Some("192.168.1.1"));
        assert_eq!(hops[0].rtt_ms, Some(1.234));
        assert_eq!(hops[1].loss_pct, 100.0);
        assert_eq!(hops[2].ip.as_deref(), Some("1.1.1.1"));
    }

    #[test]
    fn dns_query_packet_format_valid() {
        let pkt = build_dns_query(0x1234, "cloudflare.com");
        assert!(pkt.len() > 20);
        assert_eq!(&pkt[0..2], &[0x12, 0x34]);
    }
}
