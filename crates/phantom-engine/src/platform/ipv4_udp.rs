use std::net::{Ipv4Addr, SocketAddrV4};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ipv4UdpPacket {
    pub src: SocketAddrV4,
    pub dst: SocketAddrV4,
    pub payload: Vec<u8>,
}

/// Parses a raw IPv4 + UDP packet (no Ethernet header, as returned by WinDivert NETWORK layer).
pub fn parse_ipv4_udp(raw: &[u8]) -> Option<Ipv4UdpPacket> {
    if raw.len() < 28 {
        return None;
    }
    let version = raw[0] >> 4;
    if version != 4 {
        return None;
    }
    let ihl = ((raw[0] & 0x0F) as usize) * 4;
    if ihl < 20 || raw.len() < ihl + 8 {
        return None;
    }
    let protocol = raw[9];
    if protocol != 17 {
        return None; // Not UDP
    }

    let src_ip = Ipv4Addr::new(raw[12], raw[13], raw[14], raw[15]);
    let dst_ip = Ipv4Addr::new(raw[16], raw[17], raw[18], raw[19]);

    let udp = &raw[ihl..];
    let src_port = u16::from_be_bytes([udp[0], udp[1]]);
    let dst_port = u16::from_be_bytes([udp[2], udp[3]]);
    let udp_len = u16::from_be_bytes([udp[4], udp[5]]) as usize;

    if udp_len < 8 || udp.len() < udp_len {
        return None;
    }

    let payload = udp[8..udp_len].to_vec();
    Some(Ipv4UdpPacket {
        src: SocketAddrV4::new(src_ip, src_port),
        dst: SocketAddrV4::new(dst_ip, dst_port),
        payload,
    })
}

/// Builds a complete IPv4 + UDP packet with valid IPv4 header checksum and UDP checksum.
pub fn build_ipv4_udp(
    src_ip: Ipv4Addr,
    src_port: u16,
    dst_ip: Ipv4Addr,
    dst_port: u16,
    payload: &[u8],
) -> Vec<u8> {
    let udp_len = (8 + payload.len()) as u16;
    let total_len = (20 + udp_len as usize) as u16;
    let mut pkt = vec![0u8; total_len as usize];

    // IPv4 header (20 bytes)
    pkt[0] = 0x45; // Version 4, IHL 5
    pkt[1] = 0x00; // DSCP / ECN
    pkt[2..4].copy_from_slice(&total_len.to_be_bytes());
    pkt[4..6].copy_from_slice(&0u16.to_be_bytes()); // Identification
    pkt[6..8].copy_from_slice(&0x4000u16.to_be_bytes()); // Don't Fragment
    pkt[8] = 64; // TTL
    pkt[9] = 17; // Protocol = UDP
    pkt[10..12].copy_from_slice(&[0, 0]); // Checksum placeholder
    pkt[12..16].copy_from_slice(&src_ip.octets());
    pkt[16..20].copy_from_slice(&dst_ip.octets());

    let ip_csum = internet_checksum(&pkt[..20]);
    pkt[10..12].copy_from_slice(&ip_csum.to_be_bytes());

    // UDP header (8 bytes)
    pkt[20..22].copy_from_slice(&src_port.to_be_bytes());
    pkt[22..24].copy_from_slice(&dst_port.to_be_bytes());
    pkt[24..26].copy_from_slice(&udp_len.to_be_bytes());
    pkt[26..28].copy_from_slice(&[0, 0]); // Checksum placeholder
    pkt[28..].copy_from_slice(payload);

    let udp_csum = udp_ipv4_checksum(src_ip, dst_ip, &pkt[20..]);
    pkt[26..28].copy_from_slice(&udp_csum.to_be_bytes());

    pkt
}

fn internet_checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut chunks = data.chunks_exact(2);
    for chunk in &mut chunks {
        sum += u16::from_be_bytes([chunk[0], chunk[1]]) as u32;
    }
    if let Some(&last) = chunks.remainder().first() {
        sum += (last as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn udp_ipv4_checksum(src_ip: Ipv4Addr, dst_ip: Ipv4Addr, udp_segment: &[u8]) -> u16 {
    let mut pseudo = Vec::with_capacity(12 + udp_segment.len());
    pseudo.extend_from_slice(&src_ip.octets());
    pseudo.extend_from_slice(&dst_ip.octets());
    pseudo.push(0);
    pseudo.push(17);
    pseudo.extend_from_slice(&(udp_segment.len() as u16).to_be_bytes());
    pseudo.extend_from_slice(udp_segment);

    let csum = internet_checksum(&pseudo);
    if csum == 0 {
        0xFFFF
    } else {
        csum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_udp_build_and_parse_roundtrip() {
        let src_ip = Ipv4Addr::new(198, 51, 100, 20);
        let dst_ip = Ipv4Addr::new(192, 168, 1, 50);
        let raw = build_ipv4_udp(src_ip, 27015, dst_ip, 51234, b"game-tick-123");

        // Verify IPv4 header checksum validates to 0
        assert_eq!(internet_checksum(&raw[..20]), 0);

        let parsed = parse_ipv4_udp(&raw).expect("valid ipv4/udp");
        assert_eq!(parsed.src, SocketAddrV4::new(src_ip, 27015));
        assert_eq!(parsed.dst, SocketAddrV4::new(dst_ip, 51234));
        assert_eq!(parsed.payload, b"game-tick-123");
    }
}
