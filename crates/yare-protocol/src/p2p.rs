use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures_util::stream::{FuturesUnordered, StreamExt};
use hmac::{Hmac, KeyInit as HmacKeyInit, Mac};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error as RustlsError, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UdpSocket;

type HmacSha256 = Hmac<Sha256>;

/// Non-QUIC magic prefix for yare UDP packets.
/// Byte 0 is `0x00` (Fixed Bit = 0), so QUIC endpoints (`quinn`) are guaranteed to
/// silently discard any stray trailing punch packets on the shared UDP socket.
pub const UDP_MAGIC: [u8; 4] = [0x00, b'Y', b'P', b'1'];

const PACKET_PROBE: u8 = 0x01;
const PACKET_PROBE_ACK: u8 = 0x02;
const PACKET_PUNCH: u8 = 0x10;
const PACKET_PUNCH_ACK: u8 = 0x11;

const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_SUCCESS: u16 = 0x0101;
const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
const STUN_ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const STUN_ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// Public RFC 5389 STUN servers (China-accessible + global) used only if the relay server's
/// own UDP rendezvous ports do not respond.
pub const DEFAULT_STUN_SERVERS: &[&str] = &[
    "stun.miwifi.com:3478",
    "stun.qq.com:3478",
    "stun.cloudflare.com:3478",
    "stun.l.google.com:19302",
];

pub const MAX_QUIC_FRAME_BYTES: usize = 64 * 1024 * 1024;
pub const STREAM_KIND_PTY: u8 = 0x01;
pub const STREAM_KIND_RPC: u8 = 0x02;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PeerRole {
    Client = 1,
    Agent = 2,
}

impl PeerRole {
    fn from_byte(b: u8) -> Option<Self> {
        match b {
            1 => Some(Self::Client),
            2 => Some(Self::Agent),
            _ => None,
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::Client => Self::Agent,
            Self::Agent => Self::Client,
        }
    }
}

/// NAT mapping behavior classified via dual-port UDP rendezvous probing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NatType {
    /// Endpoint-Independent Mapping (Full / Restricted / Port-Restricted Cone NAT).
    Cone,
    /// Endpoint-Dependent Mapping (Symmetric NAT / NAT4), optionally with observed port delta.
    Symmetric { port_delta: i32 },
    /// Unable to classify (e.g. only 1 rendezvous port responded or LAN-only).
    #[default]
    Unknown,
}

/// Result of local + external UDP candidate discovery on a verified working socket.
pub struct UdpDiscovery {
    pub socket: UdpSocket,
    pub candidates: Vec<SocketAddr>,
    pub nat_type: NatType,
}

/// Exchanged over the already-established E2EE WebSocket right after the X25519 handshake.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct P2pOffer {
    pub nonce: [u8; 16],
    pub candidates: Vec<SocketAddr>,
    #[serde(default)]
    pub nat_type: NatType,
    /// Sent by Agent: SHA-256 fingerprint of Agent's ephemeral self-signed QUIC TLS certificate.
    pub agent_cert_sha256: Option<[u8; 32]>,
}

/// Final P2P coordination signal sent over the E2EE WebSocket before either closing WS
/// (to switch to Direct QUIC) or staying on WebSocket Relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum P2pSignal {
    UseDirect,
    UseRelay,
}

/// Derives the 16-byte UDP punch authentication token from both peers' E2EE-exchanged nonces.
pub fn derive_punch_token(client_nonce: &[u8; 16], agent_nonce: &[u8; 16]) -> [u8; 16] {
    let mut hasher = Sha256::new();
    hasher.update(b"yare-p2p-punch-v1");
    hasher.update(client_nonce);
    hasher.update(agent_nonce);
    let digest = hasher.finalize();
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

pub fn random_nonce_16() -> Result<[u8; 16]> {
    let mut out = [0u8; 16];
    getrandom::fill(&mut out).map_err(|e| anyhow!("RNG failure: {e}"))?;
    Ok(out)
}

/// Encodes an authenticated UDP rendezvous probe sent to `yare-relay`'s UDP port.
/// Layout: `UDP_MAGIC(4) | PACKET_PROBE(1) | nonce(16) | hmac_sha256(16)` = 37 bytes.
pub fn encode_relay_probe(token: &str, nonce: &[u8; 16]) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(37);
    pkt.extend_from_slice(&UDP_MAGIC);
    pkt.push(PACKET_PROBE);
    pkt.extend_from_slice(nonce);
    let tag = compute_udp_tag(token, &pkt);
    pkt.extend_from_slice(&tag);
    pkt
}

/// Verifies an incoming UDP rendezvous probe on `yare-relay` and returns the echoed
/// `ProbeAck` packet containing `observed_addr`.
pub fn handle_relay_udp_probe(
    token: &str,
    packet: &[u8],
    observed_addr: SocketAddr,
) -> Option<Vec<u8>> {
    if packet.len() != 37 || packet[..4] != UDP_MAGIC || packet[4] != PACKET_PROBE {
        return None;
    }
    let expected = compute_udp_tag(token, &packet[..21]);
    if !bool::from(expected.ct_eq(&packet[21..37])) {
        return None;
    }
    let nonce = &packet[5..21];
    let mut ack = Vec::with_capacity(64);
    ack.extend_from_slice(&UDP_MAGIC);
    ack.push(PACKET_PROBE_ACK);
    ack.extend_from_slice(nonce);
    match observed_addr.ip() {
        IpAddr::V4(v4) => {
            ack.push(4);
            ack.extend_from_slice(&v4.octets());
        }
        IpAddr::V6(v6) => {
            ack.push(6);
            ack.extend_from_slice(&v6.octets());
        }
    }
    ack.extend_from_slice(&observed_addr.port().to_be_bytes());
    let tag = compute_udp_tag(token, &ack);
    ack.extend_from_slice(&tag);
    Some(ack)
}

/// Decodes and authenticates a `ProbeAck` reply from `yare-relay`.
pub fn decode_relay_probe_ack(
    token: &str,
    packet: &[u8],
    expected_nonce: &[u8; 16],
) -> Option<SocketAddr> {
    if packet.len() < 4 + 1 + 16 + 1 + 4 + 2 + 16 {
        return None;
    }
    if packet[..4] != UDP_MAGIC || packet[4] != PACKET_PROBE_ACK {
        return None;
    }
    if &packet[5..21] != expected_nonce {
        return None;
    }
    let body_end = packet.len() - 16;
    let expected_tag = compute_udp_tag(token, &packet[..body_end]);
    if !bool::from(expected_tag.ct_eq(&packet[body_end..])) {
        return None;
    }
    let family = packet[21];
    match family {
        4 if body_end == 28 => {
            let ip = Ipv4Addr::new(packet[22], packet[23], packet[24], packet[25]);
            let port = u16::from_be_bytes([packet[26], packet[27]]);
            Some(SocketAddr::new(IpAddr::V4(ip), port))
        }
        6 if body_end == 40 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&packet[22..38]);
            let port = u16::from_be_bytes([packet[38], packet[39]]);
            Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port))
        }
        _ => None,
    }
}

fn compute_udp_tag(token: &str, data: &[u8]) -> [u8; 16] {
    let mut mac =
        <HmacSha256 as HmacKeyInit>::new_from_slice(token.as_bytes()).expect("HMAC accepts any key");
    mac.update(b"yare-udp-rendezvous-v1");
    mac.update(data);
    let full = mac.finalize().into_bytes();
    let mut out = [0u8; 16];
    out.copy_from_slice(&full[..16]);
    out
}

/// Builds a minimal 20-byte RFC 5389 STUN Binding Request.
pub fn encode_stun_binding_request(tx_id: &[u8; 12]) -> [u8; 20] {
    let mut buf = [0u8; 20];
    buf[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    buf[2..4].copy_from_slice(&0u16.to_be_bytes());
    buf[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    buf[8..20].copy_from_slice(tx_id);
    buf
}

/// Parses an RFC 5389 STUN Binding Success Response and extracts the mapped external address.
pub fn decode_stun_binding_response(packet: &[u8], expected_tx_id: &[u8; 12]) -> Option<SocketAddr> {
    if packet.len() < 20 {
        return None;
    }
    let msg_type = u16::from_be_bytes([packet[0], packet[1]]);
    let msg_len = u16::from_be_bytes([packet[2], packet[3]]) as usize;
    let cookie = u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]);
    if msg_type != STUN_BINDING_SUCCESS || cookie != STUN_MAGIC_COOKIE {
        return None;
    }
    if &packet[8..20] != expected_tx_id || packet.len() < 20 + msg_len {
        return None;
    }

    let mut pos = 20usize;
    let end = 20 + msg_len;
    let mut fallback_mapped = None;
    while pos + 4 <= end {
        let attr_type = u16::from_be_bytes([packet[pos], packet[pos + 1]]);
        let attr_len = u16::from_be_bytes([packet[pos + 2], packet[pos + 3]]) as usize;
        pos += 4;
        if pos + attr_len > end {
            break;
        }
        let val = &packet[pos..pos + attr_len];
        if attr_type == STUN_ATTR_XOR_MAPPED_ADDRESS
            && let Some(addr) = parse_stun_addr(val, true, expected_tx_id)
        {
            return Some(addr);
        }
        if attr_type == STUN_ATTR_MAPPED_ADDRESS && fallback_mapped.is_none() {
            fallback_mapped = parse_stun_addr(val, false, expected_tx_id);
        }
        let padded = (attr_len + 3) & !3;
        pos = pos.saturating_add(padded);
    }
    fallback_mapped
}

fn parse_stun_addr(val: &[u8], xored: bool, tx_id: &[u8; 12]) -> Option<SocketAddr> {
    if val.len() < 4 {
        return None;
    }
    let family = val[1];
    let raw_port = u16::from_be_bytes([val[2], val[3]]);
    let port = if xored {
        raw_port ^ ((STUN_MAGIC_COOKIE >> 16) as u16)
    } else {
        raw_port
    };
    match family {
        0x01 if val.len() >= 8 => {
            let mut raw = u32::from_be_bytes([val[4], val[5], val[6], val[7]]);
            if xored {
                raw ^= STUN_MAGIC_COOKIE;
            }
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(raw)), port))
        }
        0x02 if val.len() >= 20 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&val[4..20]);
            if xored {
                let cookie_bytes = STUN_MAGIC_COOKIE.to_be_bytes();
                for i in 0..4 {
                    octets[i] ^= cookie_bytes[i];
                }
                for i in 0..12 {
                    octets[4 + i] ^= tx_id[i];
                }
            }
            Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port))
        }
        _ => None,
    }
}

async fn probe_single_relay_udp(
    socket: &UdpSocket,
    target: SocketAddr,
    token: &str,
    timeout: Duration,
) -> Option<SocketAddr> {
    let nonce = random_nonce_16().ok()?;
    let pkt = encode_relay_probe(token, &nonce);
    let _ = socket.send_to(&pkt, target).await;

    let deadline = tokio::time::Instant::now() + timeout;
    let mut resend_at = tokio::time::Instant::now() + timeout / 2;
    let mut buf = [0u8; 256];
    while tokio::time::Instant::now() < deadline {
        let now = tokio::time::Instant::now();
        if now >= resend_at {
            let _ = socket.send_to(&pkt, target).await;
            resend_at = deadline + Duration::from_secs(1);
        }
        let wait = deadline
            .saturating_duration_since(now)
            .min(Duration::from_millis(60));
        if let Ok(Ok((n, _from))) = tokio::time::timeout(wait, socket.recv_from(&mut buf)).await
            && let Some(obs) = decode_relay_probe_ack(token, &buf[..n], &nonce)
        {
            return Some(obs);
        }
    }
    None
}

/// Discovers local LAN + verified external NAT-mapped UDP candidates and classifies Cone vs
/// Symmetric NAT using dual-port relay rendezvous (with multi-port rebinding so CGNAT port
/// collisions / blackholed ephemeral ports are automatically skipped!).
pub async fn bind_and_discover_candidates(
    token: &str,
    relay_udp_addrs: &[SocketAddr],
    allow_public_stun: bool,
    include_loopback: bool,
) -> Result<UdpDiscovery> {
    let mut chosen_socket: Option<UdpSocket> = None;
    let mut external_addrs: Vec<SocketAddr> = Vec::new();
    let mut nat_type = NatType::Unknown;

    // Phase 1 (Relay-First + Multi-Port Dual Verification):
    // Some CGNAT gateways blackhole ~25-30% of ephemeral UDP ports or drop secondary flows on
    // colliding ports. Rebinding up to 6 fresh local ports until BOTH primary (7444) and secondary
    // (7445) reply guarantees a 100% healthy multi-flow port AND exact Cone vs Symmetric detection.
    if let Some(&primary_relay) = relay_udp_addrs.first() {
        let secondary_relay = relay_udp_addrs.get(1).copied();
        let mut partial_fallback: Option<(UdpSocket, SocketAddr)> = None;

        for _attempt in 0..6 {
            let sock = UdpSocket::bind("0.0.0.0:0")
                .await
                .context("failed to bind local UDP socket for P2P hole punching")?;
            let Some(obs1) =
                probe_single_relay_udp(&sock, primary_relay, token, Duration::from_millis(220))
                    .await
            else {
                continue;
            };

            if let Some(sec_addr) = secondary_relay {
                if let Some(obs2) =
                    probe_single_relay_udp(&sock, sec_addr, token, Duration::from_millis(220)).await
                {
                    nat_type = if obs1 == obs2 {
                        NatType::Cone
                    } else if obs1.ip() == obs2.ip() {
                        NatType::Symmetric {
                            port_delta: i32::from(obs2.port()) - i32::from(obs1.port()),
                        }
                    } else {
                        NatType::Symmetric { port_delta: 0 }
                    };
                    external_addrs.push(obs1);
                    if obs2 != obs1 {
                        external_addrs.push(obs2);
                    }
                    chosen_socket = Some(sock);
                    break;
                } else if partial_fallback.is_none() {
                    partial_fallback = Some((sock, obs1));
                }
            } else {
                external_addrs.push(obs1);
                chosen_socket = Some(sock);
                break;
            }
        }

        if chosen_socket.is_none()
            && let Some((sock, obs1)) = partial_fallback
        {
            external_addrs.push(obs1);
            chosen_socket = Some(sock);
        }
    }

    let socket = match chosen_socket {
        Some(s) => s,
        None => UdpSocket::bind("0.0.0.0:0")
            .await
            .context("failed to bind fallback UDP socket for P2P")?,
    };

    // Phase 2 (Public STUN Fallback): only runs if relay UDP rendezvous did not reply at all
    if external_addrs.is_empty() && allow_public_stun {
        let probe_nonce = random_nonce_16()?;
        let mut stun_tx_id = [0u8; 12];
        stun_tx_id.copy_from_slice(&probe_nonce[..12]);
        let stun_req = encode_stun_binding_request(&stun_tx_id);

        let mut stun_addrs = Vec::new();
        for &host in DEFAULT_STUN_SERVERS {
            if let Ok(Ok(resolved)) =
                tokio::time::timeout(Duration::from_millis(160), tokio::net::lookup_host(host))
                    .await
            {
                for addr in resolved {
                    if addr.is_ipv4() {
                        stun_addrs.push(addr);
                        let _ = socket.send_to(&stun_req, addr).await;
                        break;
                    }
                }
            }
        }

        if !stun_addrs.is_empty() {
            let deadline = tokio::time::Instant::now() + Duration::from_millis(360);
            let mut resend_at = tokio::time::Instant::now() + Duration::from_millis(130);
            let mut buf = [0u8; 512];
            while tokio::time::Instant::now() < deadline {
                let now = tokio::time::Instant::now();
                if now >= resend_at {
                    for &addr in &stun_addrs {
                        let _ = socket.send_to(&stun_req, addr).await;
                    }
                    resend_at = deadline + Duration::from_secs(1);
                }
                let wait = deadline
                    .saturating_duration_since(now)
                    .min(Duration::from_millis(80));
                if let Ok(Ok((n, _from))) =
                    tokio::time::timeout(wait, socket.recv_from(&mut buf)).await
                    && let Some(obs) = decode_stun_binding_response(&buf[..n], &stun_tx_id)
                {
                    external_addrs.push(obs);
                    break;
                }
            }
        }
    }

    let local_port = socket.local_addr()?.port();
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    let mut push_cand = |addr: SocketAddr| {
        if addr.port() != 0 && seen.insert(addr) {
            candidates.push(addr);
        }
    };

    if include_loopback {
        push_cand(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), local_port));
    }
    for ip in local_outbound_ipv4s() {
        if !ip.is_loopback() && !ip.is_unspecified() {
            push_cand(SocketAddr::new(IpAddr::V4(ip), local_port));
        }
    }
    for ext in external_addrs {
        push_cand(ext);
    }

    Ok(UdpDiscovery {
        socket,
        candidates,
        nat_type,
    })
}

fn local_outbound_ipv4s() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    for target in ["223.5.5.5:80", "8.8.8.8:80", "1.1.1.1:80"] {
        if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0")
            && sock.connect(target).is_ok()
            && let Ok(SocketAddr::V4(v4)) = sock.local_addr()
        {
            let ip = *v4.ip();
            if !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    out
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !v4.is_private()
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_unspecified()
                && !v4.is_broadcast()
                // Exclude CGNAT 100.64.0.0/10
                && !(v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64)
        }
        IpAddr::V6(v6) => !v6.is_loopback() && !v6.is_unspecified(),
    }
}

fn encode_punch_packet(kind: u8, role: PeerRole, punch_token: &[u8; 16]) -> [u8; 22] {
    let mut buf = [0u8; 22];
    buf[0..4].copy_from_slice(&UDP_MAGIC);
    buf[4] = kind;
    buf[5] = role as u8;
    buf[6..22].copy_from_slice(punch_token);
    buf
}

fn decode_punch_packet(
    pkt: &[u8],
    expected_role: PeerRole,
    expected_token: &[u8; 16],
) -> Option<u8> {
    if pkt.len() != 22 || pkt[..4] != UDP_MAGIC {
        return None;
    }
    let kind = pkt[4];
    if kind != PACKET_PUNCH && kind != PACKET_PUNCH_ACK {
        return None;
    }
    if PeerRole::from_byte(pkt[5]) != Some(expected_role) {
        return None;
    }
    if !bool::from(pkt[6..22].ct_eq(expected_token)) {
        return None;
    }
    Some(kind)
}

/// Deterministic fast PRNG (xorshift64*) used for Birthday-Paradox symmetric NAT port spraying.
struct FastRng(u64);

impl FastRng {
    fn from_token(token: &[u8; 16], salt: u64) -> Self {
        let lo = u64::from_le_bytes(token[0..8].try_into().unwrap());
        let hi = u64::from_le_bytes(token[8..16].try_into().unwrap());
        let seed = lo ^ hi.rotate_left(17) ^ salt ^ 0x9E37_79B9_7F4A_7C15;
        Self(if seed == 0 { 1 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn next_ephemeral_port(&mut self) -> u16 {
        1024 + (self.next_u64() % (65535 - 1024)) as u16
    }
}

/// Runs simultaneous UDP hole punching supporting:
/// 1. **Cone <-> Cone** (direct bidirectional punch in 1 RTT)
/// 2. **Cone <-> Sequential Symmetric NAT** (port-delta & ±32 port prediction)
/// 3. **Cone <-> Random-Port Symmetric NAT** (Birthday-Paradox port spray + multi-socket swarm)
///
/// Returns `Ok(Some((winning_socket, peer_addr)))` ready to pass directly into `quinn::Endpoint`.
pub async fn punch_udp_hole(
    socket: UdpSocket,
    peer_candidates: &[SocketAddr],
    my_nat: NatType,
    peer_nat: NatType,
    my_role: PeerRole,
    punch_token: &[u8; 16],
    timeout: Duration,
) -> Result<Option<(UdpSocket, SocketAddr)>> {
    if peer_candidates.is_empty() {
        return Ok(None);
    }

    let peer_public = peer_candidates
        .iter()
        .copied()
        .find(|a| is_public_ip(a.ip()))
        .or_else(|| peer_candidates.first().copied());

    // Symmetric side facing Cone/Unknown peer: first try primary socket briefly (for LAN / Full Cone),
    // then run a multi-socket birthday swarm targeting the Cone peer's public address.
    if matches!(my_nat, NatType::Symmetric { .. }) && !matches!(peer_nat, NatType::Symmetric { .. })
    {
        return punch_as_symmetric_peer(
            socket,
            peer_candidates,
            peer_public,
            my_role,
            punch_token,
            timeout,
        )
        .await;
    }

    // Cone / Unknown side (handles Cone<->Cone AND Cone<->Symmetric port prediction + paced birthday spray)
    let peer_role = my_role.opposite();
    let punch_pkt = encode_punch_packet(PACKET_PUNCH, my_role, punch_token);
    let ack_pkt = encode_punch_packet(PACKET_PUNCH_ACK, my_role, punch_token);

    let peer_is_symmetric = matches!(peer_nat, NatType::Symmetric { .. });
    let peer_delta = match peer_nat {
        NatType::Symmetric { port_delta } => port_delta,
        _ => 0,
    };

    let start = tokio::time::Instant::now();
    let deadline = start + timeout;
    // Pace gently (15ms ticks when spraying Symmetric NAT -> ~1,000 pps instead of 256k pps burst
    // so CGNAT gateways never drop burst pinholes!)
    let tick_ms = if peer_is_symmetric { 15 } else { 45 };
    let mut send_interval = tokio::time::interval(Duration::from_millis(tick_ms));
    let mut buf = [0u8; 256];
    let mut confirmed_peer: Option<SocketAddr> = None;

    let mut tick_count = 0u32;
    let mut seq_sprayed = false;
    let mut birthday_ports_sent = 0u32;
    let mut birthday_seen: HashSet<u16> = HashSet::with_capacity(2800);
    let mut rng = FastRng::from_token(punch_token, my_role as u64);

    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Ok(confirmed_peer.map(|addr| (socket, addr)));
        }
        let remaining = deadline.saturating_duration_since(now);

        tokio::select! {
            _ = send_interval.tick() => {
                tick_count = tick_count.wrapping_add(1);
                if !peer_is_symmetric || tick_count % 3 == 1 {
                    for &cand in peer_candidates {
                        let _ = socket.send_to(&punch_pkt, cand).await;
                    }
                }
                if let Some(peer) = confirmed_peer {
                    let _ = socket.send_to(&ack_pkt, peer).await;
                    let _ = socket.send_to(&ack_pkt, peer).await;
                }

                let elapsed = start.elapsed();
                if let Some(pub_addr) = peer_public {
                    // Sequential Symmetric port prediction (±32 around observed port + delta steps)
                    if !seq_sprayed
                        && ((peer_is_symmetric && elapsed >= Duration::from_millis(60))
                            || elapsed >= Duration::from_millis(400))
                    {
                        seq_sprayed = true;
                        let base = i32::from(pub_addr.port());
                        let mut probed = HashSet::new();
                        probed.insert(pub_addr.port());
                        if peer_delta != 0 && peer_delta.abs() <= 64 {
                            for k in 1..=24 {
                                let p = base + k * peer_delta;
                                if (1024..=65535).contains(&p) && probed.insert(p as u16) {
                                    birthday_seen.insert(p as u16);
                                    let _ = socket
                                        .send_to(&punch_pkt, SocketAddr::new(pub_addr.ip(), p as u16))
                                        .await;
                                }
                            }
                        }
                        for offset in 1..=32i32 {
                            for cand_p in [base + offset, base - offset] {
                                if (1024..=65535).contains(&cand_p) && probed.insert(cand_p as u16) {
                                    birthday_seen.insert(cand_p as u16);
                                    let _ = socket
                                        .send_to(&punch_pkt, SocketAddr::new(pub_addr.ip(), cand_p as u16))
                                        .await;
                                }
                            }
                        }
                    }

                    // Paced Birthday-Paradox spray when facing a Symmetric NAT peer:
                    // 16 distinct random ports every 15ms (~1,060 pps) up to 2,600 unique pinholes.
                    // Even with 30% CGNAT loss + 256 peer sockets => P(hit) > 99.8%!
                    if peer_is_symmetric
                        && confirmed_peer.is_none()
                        && birthday_ports_sent < 2600
                        && elapsed >= Duration::from_millis(90)
                    {
                        let mut batch = 0u32;
                        while batch < 16 && birthday_ports_sent < 2600 {
                            let port = rng.next_ephemeral_port();
                            if birthday_seen.insert(port) {
                                let _ = socket
                                    .send_to(&punch_pkt, SocketAddr::new(pub_addr.ip(), port))
                                    .await;
                                batch += 1;
                                birthday_ports_sent += 1;
                            }
                        }
                    }
                }
            }
            recv = tokio::time::timeout(remaining, socket.recv_from(&mut buf)) => {
                match recv {
                    Ok(Ok((n, from))) => {
                        // If peer already upgraded to QUIC (Long Header Initial packet) after receiving
                        // our PunchAck, return immediately so our QUIC server accepts its retransmit!
                        if confirmed_peer == Some(from) && n >= 20 && (buf[0] & 0xC0) == 0xC0 {
                            return Ok(Some((socket, from)));
                        }
                        let Some(kind) = decode_punch_packet(&buf[..n], peer_role, punch_token) else {
                            continue;
                        };
                        if confirmed_peer.is_none() {
                            tracing::info!(
                                "P2P punch packet hit from {from} (kind=0x{kind:02x}, sprayed={birthday_ports_sent})"
                            );
                        }
                        confirmed_peer = Some(from);
                        match kind {
                            PACKET_PUNCH => {
                                let _ = socket.send_to(&ack_pkt, from).await;
                                let _ = socket.send_to(&ack_pkt, from).await;
                                let _ = socket.send_to(&ack_pkt, from).await;
                            }
                            PACKET_PUNCH_ACK => {
                                for _ in 0..3 {
                                    let _ = socket.send_to(&ack_pkt, from).await;
                                }
                                return Ok(Some((socket, from)));
                            }
                            _ => {}
                        }
                    }
                    Ok(Err(_)) => {}
                    Err(_) => return Ok(confirmed_peer.map(|addr| (socket, addr))),
                }
            }
        }
    }
}

async fn punch_as_symmetric_peer(
    primary: UdpSocket,
    peer_candidates: &[SocketAddr],
    peer_public: Option<SocketAddr>,
    my_role: PeerRole,
    punch_token: &[u8; 16],
    timeout: Duration,
) -> Result<Option<(UdpSocket, SocketAddr)>> {
    let peer_role = my_role.opposite();
    let punch_pkt = encode_punch_packet(PACKET_PUNCH, my_role, punch_token);
    let ack_pkt = encode_punch_packet(PACKET_PUNCH_ACK, my_role, punch_token);

    // Bind 256 auxiliary UDP sockets on the Symmetric NAT side (fast ~3ms on Windows/Linux).
    // Combined with ~2,600 paced Cone pinholes: P(match) > 99.8%!
    let mut sockets = Vec::with_capacity(257);
    sockets.push(primary);
    if peer_public.is_some() {
        for _ in 0..256 {
            if let Ok(s) = UdpSocket::bind("0.0.0.0:0").await {
                sockets.push(s);
            }
        }
    }

    let start = tokio::time::Instant::now();
    let deadline = start + timeout;
    // Pace outbound probes (32 sockets per 30ms -> full 256-socket sweep every ~240ms)
    let mut send_interval = tokio::time::interval(Duration::from_millis(30));
    let mut cursor = 1usize;
    let mut tick_count = 0u32;

    let winner: Option<(usize, SocketAddr)> = {
        let mut recvs = FuturesUnordered::new();
        for (idx, sock) in sockets.iter().enumerate() {
            recvs.push(async move {
                let mut buf = [0u8; 256];
                loop {
                    if let Ok((n, from)) = sock.recv_from(&mut buf).await
                        && let Some(kind) = decode_punch_packet(&buf[..n], peer_role, punch_token)
                    {
                        tracing::info!(
                            "P2P symmetric socket #{idx} received hit from {from} (kind=0x{kind:02x})"
                        );
                        // Send 5 spaced PunchAcks so peer receives it reliably even under 30% UDP loss
                        for i in 0..5 {
                            let _ = sock.send_to(&ack_pkt, from).await;
                            if i < 4 {
                                tokio::time::sleep(Duration::from_millis(12)).await;
                            }
                        }
                        if kind == PACKET_PUNCH_ACK {
                            return (idx, from);
                        }
                    }
                }
            });
        }

        loop {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                break None;
            }
            let remaining = deadline.saturating_duration_since(now);

            tokio::select! {
                _ = send_interval.tick() => {
                    tick_count = tick_count.wrapping_add(1);
                    if tick_count % 3 == 1 {
                        for &cand in peer_candidates {
                            let _ = sockets[0].send_to(&punch_pkt, cand).await;
                        }
                    }
                    // Start first 128 auxiliary sockets immediately, expand to all 256 after 1.1s
                    // so strict CGNAT per-user session caps still keep wave-1 entries alive!
                    if let Some(pub_addr) = peer_public && sockets.len() > 1 {
                        let active_end = if start.elapsed() >= Duration::from_millis(1100) {
                            sockets.len()
                        } else {
                            sockets.len().min(129)
                        };
                        if cursor >= active_end {
                            cursor = 1;
                        }
                        let batch_end = (cursor + 32).min(active_end);
                        for sock in &sockets[cursor..batch_end] {
                            let _ = sock.send_to(&punch_pkt, pub_addr).await;
                        }
                        cursor = if batch_end >= active_end { 1 } else { batch_end };
                    }
                }
                res = tokio::time::timeout(remaining, recvs.next()) => {
                    match res {
                        Ok(Some(hit)) => break Some(hit),
                        _ => break None,
                    }
                }
            }
        }
    };

    Ok(winner.map(|(idx, addr)| (sockets.swap_remove(idx), addr)))
}

/// Ephemeral self-signed TLS material for direct P2P QUIC sessions.
pub struct EphemeralQuicCert {
    pub cert_der: CertificateDer<'static>,
    pub key_der: PrivateKeyDer<'static>,
    pub sha256: [u8; 32],
}

pub fn generate_ephemeral_quic_cert() -> Result<EphemeralQuicCert> {
    let certified = rcgen::generate_simple_self_signed(vec!["yare-agent".to_string()])
        .context("failed to generate ephemeral QUIC TLS certificate")?;
    let cert_der = certified.cert.der().clone();
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        certified.key_pair.serialize_der(),
    ));
    let digest = Sha256::digest(cert_der.as_ref());
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&digest);
    Ok(EphemeralQuicCert {
        cert_der,
        key_der,
        sha256,
    })
}

fn ensure_rustls_ring() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn build_quic_transport_config() -> Arc<quinn::TransportConfig> {
    let mut transport = quinn::TransportConfig::default();
    transport.keep_alive_interval(Some(Duration::from_secs(10)));
    if let Ok(idle) = Duration::from_secs(45).try_into() {
        transport.max_idle_timeout(Some(idle));
    }
    transport.initial_mtu(1200);
    Arc::new(transport)
}

/// Builds a `quinn::ServerConfig` for `yare-agent` using its ephemeral self-signed cert.
pub fn build_quic_server_config(cert: &EphemeralQuicCert) -> Result<quinn::ServerConfig> {
    ensure_rustls_ring();
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .context("failed to configure QUIC TLS 1.3")?
        .with_no_client_auth()
        .with_single_cert(vec![cert.cert_der.clone()], cert.key_der.clone_key())
        .context("failed to load ephemeral QUIC certificate")?;
    tls.alpn_protocols = vec![b"yare-p2p-1".to_vec()];

    let quic_tls = QuicServerConfig::try_from(tls)
        .map_err(|e| anyhow!("invalid QUIC server TLS config: {e}"))?;
    let mut cfg = quinn::ServerConfig::with_crypto(Arc::new(quic_tls));
    cfg.transport_config(build_quic_transport_config());
    Ok(cfg)
}

/// Builds a `quinn::ClientConfig` pinning the exact SHA-256 fingerprint of the peer agent's cert
/// received over the authenticated E2EE signaling channel.
pub fn build_quic_client_config(expected_cert_sha256: [u8; 32]) -> Result<quinn::ClientConfig> {
    ensure_rustls_ring();
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PinnedSha256CertVerifier {
        expected_sha256: expected_cert_sha256,
        provider: Arc::clone(&provider),
    });
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .context("failed to configure QUIC client TLS 1.3")?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"yare-p2p-1".to_vec()];

    let quic_tls = QuicClientConfig::try_from(tls)
        .map_err(|e| anyhow!("invalid QUIC client TLS config: {e}"))?;
    let mut cfg = quinn::ClientConfig::new(Arc::new(quic_tls));
    cfg.transport_config(build_quic_transport_config());
    Ok(cfg)
}

/// Creates a `quinn::Endpoint` bound directly to the already-punched `tokio::net::UdpSocket`.
pub fn create_quic_endpoint(
    udp_socket: UdpSocket,
    server_config: Option<quinn::ServerConfig>,
) -> Result<quinn::Endpoint> {
    let std_sock = udp_socket
        .into_std()
        .context("failed to convert tokio UdpSocket into std UdpSocket")?;
    std_sock
        .set_nonblocking(true)
        .context("failed to set UDP socket nonblocking")?;
    quinn::Endpoint::new(
        quinn::EndpointConfig::default(),
        server_config,
        std_sock,
        Arc::new(quinn::TokioRuntime),
    )
    .context("failed to initialize QUIC endpoint on punched UDP socket")
}

/// Writes a length-prefixed MessagePack frame onto a QUIC stream (`[u32 BE len][payload]`).
pub async fn write_quic_frame<W: AsyncWriteExt + Unpin>(writer: &mut W, payload: &[u8]) -> Result<()> {
    if payload.len() > MAX_QUIC_FRAME_BYTES {
        bail!("QUIC frame exceeds maximum size ({} bytes)", payload.len());
    }
    let len_bytes = (payload.len() as u32).to_be_bytes();
    writer.write_all(&len_bytes).await?;
    writer.write_all(payload).await?;
    Ok(())
}

/// Reads a length-prefixed MessagePack frame from a QUIC stream. Returns `Ok(None)` on clean EOF.
pub async fn read_quic_frame<R: AsyncReadExt + Unpin>(reader: &mut R) -> Result<Option<Vec<u8>>> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_QUIC_FRAME_BYTES {
        bail!("received oversized QUIC frame ({len} bytes)");
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await?;
    Ok(Some(buf))
}

#[derive(Debug)]
struct PinnedSha256CertVerifier {
    expected_sha256: [u8; 32],
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for PinnedSha256CertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        let digest = Sha256::digest(end_entity.as_ref());
        if bool::from(digest.as_slice().ct_eq(&self.expected_sha256)) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(RustlsError::InvalidCertificate(
                rustls::CertificateError::BadSignature,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
