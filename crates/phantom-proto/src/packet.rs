use bytes::{Buf, BufMut, BytesMut};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use thiserror::Error;

pub const PROTO_VERSION: u8 = 1;
pub const HEADER_LEN: usize = 18; // version_flags(1) + path_id(1) + session_id(4) + mp_seq(4) + counter(8)

#[derive(Debug, Error)]
pub enum PacketError {
    #[error("packet too short: {0} bytes")]
    TooShort(usize),
    #[error("unsupported protocol version: {0}")]
    UnsupportedVersion(u8),
    #[error("invalid packet type: {0}")]
    InvalidType(u8),
    #[error("invalid address family: {0}")]
    InvalidAddressFamily(u8),
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketType {
    HandshakeInit = 0x01,
    HandshakeResp = 0x02,
    Data = 0x03,
    Keepalive = 0x04,
    ProbeReq = 0x05,
    ProbeResp = 0x06,
}

impl TryFrom<u8> for PacketType {
    type Error = PacketError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0x01 => Ok(Self::HandshakeInit),
            0x02 => Ok(Self::HandshakeResp),
            0x03 => Ok(Self::Data),
            0x04 => Ok(Self::Keepalive),
            0x05 => Ok(Self::ProbeReq),
            0x06 => Ok(Self::ProbeResp),
            other => Err(PacketError::InvalidType(other)),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportProto {
    Udp = 17,
    Tcp = 6,
    Icmp = 1,
}

impl TryFrom<u8> for TransportProto {
    type Error = PacketError;
    fn try_from(v: u8) -> Result<Self, Self::Error> {
        match v {
            17 => Ok(Self::Udp),
            6 => Ok(Self::Tcp),
            1 => Ok(Self::Icmp),
            _ => Err(PacketError::InvalidType(v)),
        }
    }
}

/// Cleartext tunnel header (used as AAD for AEAD encryption).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TunnelHeader {
    pub version: u8,
    pub packet_type: PacketType,
    pub path_id: u8,
    pub session_id: u32,
    pub mp_seq: u32,
    pub counter: u64,
}

impl TunnelHeader {
    pub fn aad_bytes(&self) -> [u8; 10] {
        let mut out = [0u8; 10];
        out[0] = ((self.version & 0x0F) << 4) | ((self.packet_type as u8) & 0x0F);
        out[1] = self.path_id;
        out[2..6].copy_from_slice(&self.session_id.to_be_bytes());
        out[6..10].copy_from_slice(&self.mp_seq.to_be_bytes());
        out
    }

    pub fn encode(&self, buf: &mut BytesMut) {
        let vf = ((self.version & 0x0F) << 4) | ((self.packet_type as u8) & 0x0F);
        buf.put_u8(vf);
        buf.put_u8(self.path_id);
        buf.put_u32(self.session_id);
        buf.put_u32(self.mp_seq);
        buf.put_u64(self.counter);
    }

    pub fn decode(mut data: &[u8]) -> Result<Self, PacketError> {
        if data.len() < HEADER_LEN {
            return Err(PacketError::TooShort(data.len()));
        }
        let vf = data.get_u8();
        let version = (vf >> 4) & 0x0F;
        if version != PROTO_VERSION {
            return Err(PacketError::UnsupportedVersion(version));
        }
        let packet_type = PacketType::try_from(vf & 0x0F)?;
        let path_id = data.get_u8();
        let session_id = data.get_u32();
        let mp_seq = data.get_u32();
        let counter = data.get_u64();

        Ok(Self {
            version,
            packet_type,
            path_id,
            session_id,
            mp_seq,
            counter,
        })
    }
}

/// Inner encrypted payload for a `Data` frame: identifies target/source endpoint + raw L4 payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnerDataPacket {
    pub proto: TransportProto,
    pub remote_addr: SocketAddr,
    pub local_port: u16,
    pub payload: Vec<u8>,
}

impl InnerDataPacket {
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = BytesMut::with_capacity(32 + self.payload.len());
        buf.put_u8(self.proto as u8);
        buf.put_u16(self.local_port);
        match self.remote_addr {
            SocketAddr::V4(v4) => {
                buf.put_u8(4);
                buf.put_slice(&v4.ip().octets());
                buf.put_u16(v4.port());
            }
            SocketAddr::V6(v6) => {
                buf.put_u8(6);
                buf.put_slice(&v6.ip().octets());
                buf.put_u16(v6.port());
            }
        }
        buf.put_slice(&self.payload);
        buf.to_vec()
    }

    pub fn decode(mut data: &[u8]) -> Result<Self, PacketError> {
        if data.len() < 4 {
            return Err(PacketError::TooShort(data.len()));
        }
        let proto = TransportProto::try_from(data.get_u8())?;
        let local_port = data.get_u16();
        let family = data.get_u8();
        let remote_addr = match family {
            4 => {
                if data.len() < 6 {
                    return Err(PacketError::TooShort(data.len()));
                }
                let mut octets = [0u8; 4];
                data.copy_to_slice(&mut octets);
                let port = data.get_u16();
                SocketAddr::new(IpAddr::V4(Ipv4Addr::from(octets)), port)
            }
            6 => {
                if data.len() < 18 {
                    return Err(PacketError::TooShort(data.len()));
                }
                let mut octets = [0u8; 16];
                data.copy_to_slice(&mut octets);
                let port = data.get_u16();
                SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port)
            }
            other => return Err(PacketError::InvalidAddressFamily(other)),
        };

        Ok(Self {
            proto,
            remote_addr,
            local_port,
            payload: data.to_vec(),
        })
    }
}

/// Lightweight probe packet for latency, jitter, packet-loss, and node load measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbePacket {
    pub seq: u32,
    pub client_ts_us: u64,
    pub node_load_pct: u8,
    pub active_sessions: u16,
}

impl ProbePacket {
    pub const LEN: usize = 15;

    pub fn encode(&self) -> [u8; Self::LEN] {
        let mut out = [0u8; Self::LEN];
        out[0..4].copy_from_slice(&self.seq.to_be_bytes());
        out[4..12].copy_from_slice(&self.client_ts_us.to_be_bytes());
        out[12] = self.node_load_pct;
        out[13..15].copy_from_slice(&self.active_sessions.to_be_bytes());
        out
    }

    pub fn decode(data: &[u8]) -> Result<Self, PacketError> {
        if data.len() < Self::LEN {
            return Err(PacketError::TooShort(data.len()));
        }
        let seq = u32::from_be_bytes(data[0..4].try_into().unwrap());
        let client_ts_us = u64::from_be_bytes(data[4..12].try_into().unwrap());
        let node_load_pct = data[12];
        let active_sessions = u16::from_be_bytes(data[13..15].try_into().unwrap());
        Ok(Self {
            seq,
            client_ts_us,
            node_load_pct,
            active_sessions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_inner_packet_roundtrip() {
        let hdr = TunnelHeader {
            version: PROTO_VERSION,
            packet_type: PacketType::Data,
            path_id: 2,
            session_id: 0xDEAD_BEEF,
            mp_seq: 42,
            counter: 99,
        };
        let mut buf = BytesMut::new();
        hdr.encode(&mut buf);
        assert_eq!(buf.len(), HEADER_LEN);
        let decoded = TunnelHeader::decode(&buf).unwrap();
        assert_eq!(hdr, decoded);

        let inner = InnerDataPacket {
            proto: TransportProto::Udp,
            remote_addr: "198.51.100.10:27015".parse().unwrap(),
            local_port: 54321,
            payload: vec![1, 2, 3, 4, 5],
        };
        let enc = inner.encode();
        let dec = InnerDataPacket::decode(&enc).unwrap();
        assert_eq!(inner, dec);
    }

    #[test]
    fn probe_roundtrip() {
        let p = ProbePacket {
            seq: 77,
            client_ts_us: 1_700_000_000_123,
            node_load_pct: 34,
            active_sessions: 128,
        };
        let bytes = p.encode();
        let dec = ProbePacket::decode(&bytes).unwrap();
        assert_eq!(p, dec);
    }
}
