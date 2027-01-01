pub mod control;
pub mod crypto;
pub mod p2p;
pub mod rpc;

pub use control::{
    AgentControlMsg, ClientTunnelSetup, MachineInfo, RelayControlMsg, constant_time_token_eq,
};
pub use crypto::{
    ClientHandshake, CryptoError, E2eReceiver, E2eSender, E2eSession, HANDSHAKE_HELLO_LEN,
    agent_respond_handshake,
};
pub use p2p::{
    EphemeralQuicCert, NatType, P2pOffer, P2pSignal, PeerRole, STREAM_KIND_PTY, STREAM_KIND_RPC,
    UdpDiscovery, bind_and_discover_candidates, build_quic_client_config, build_quic_server_config,
    create_quic_endpoint, decode_relay_probe_ack, decode_stun_binding_response,
    derive_punch_token, encode_relay_probe, encode_stun_binding_request,
    generate_ephemeral_quic_cert, handle_relay_udp_probe, punch_udp_hole, random_nonce_16,
    read_quic_frame, write_quic_frame,
};
pub use rpc::{
    AgentFrame, ClientFrame, RpcEntryKind, RpcRemoteEntry, RpcRequest, RpcResponse, decode_frame,
    encode_frame,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e2e_handshake_and_bidirectional_encryption_roundtrip() {
        let token = "super-secret-relay-token-0123456789abcdef";
        let (client_hs, client_hello) = ClientHandshake::start(token).unwrap();
        assert_eq!(client_hello.len(), HANDSHAKE_HELLO_LEN);

        let (agent_hello, agent_session) = agent_respond_handshake(token, &client_hello).unwrap();
        let client_session = client_hs.finish(token, &agent_hello).unwrap();

        let (mut c_tx, mut c_rx) = client_session.split();
        let (mut a_tx, mut a_rx) = agent_session.split();

        let req_frame = ClientFrame::Request {
            id: 7,
            request: RpcRequest::ReadFile {
                path: "/workspace/main.rs".into(),
            },
        };
        let plain = encode_frame(&req_frame).unwrap();
        let ct = c_tx.encrypt(&plain).unwrap();
        assert_ne!(ct, plain);

        let dec = a_rx.decrypt(&ct).unwrap();
        let decoded: ClientFrame = decode_frame(&dec).unwrap();
        match decoded {
            ClientFrame::Request { id, .. } => assert_eq!(id, 7),
            _ => panic!("unexpected frame"),
        }

        // Agent -> Client reverse direction
        let resp = AgentFrame::PtyOutput {
            pty_id: 1,
            data: b"hello from NAT cloud pc\r\n".to_vec(),
        };
        let r_plain = encode_frame(&resp).unwrap();
        let r_ct = a_tx.encrypt(&r_plain).unwrap();
        let r_dec = c_rx.decrypt(&r_ct).unwrap();
        let r_decoded: AgentFrame = decode_frame(&r_dec).unwrap();
        match r_decoded {
            AgentFrame::PtyOutput { pty_id, data } => {
                assert_eq!(pty_id, 1);
                assert_eq!(data, b"hello from NAT cloud pc\r\n");
            }
            _ => panic!("unexpected frame"),
        }
    }

    #[test]
    fn e2e_rejects_wrong_token_and_tampered_ciphertext() {
        let (_, client_hello) = ClientHandshake::start("token-a").unwrap();
        let err = agent_respond_handshake("token-b", &client_hello)
            .err()
            .unwrap();
        assert!(matches!(err, CryptoError::AuthenticationFailed));

        let (client_hs, client_hello) = ClientHandshake::start("same-token").unwrap();
        let (agent_hello, agent_session) =
            agent_respond_handshake("same-token", &client_hello).unwrap();
        let client_session = client_hs.finish("same-token", &agent_hello).unwrap();
        let (mut c_tx, _) = client_session.split();
        let (_, mut a_rx) = agent_session.split();

        let mut ct = c_tx.encrypt(b"secret source code").unwrap();
        ct[0] ^= 0xFF;
        assert!(matches!(a_rx.decrypt(&ct), Err(CryptoError::DecryptFailed)));
    }

    #[test]
    fn relay_udp_probe_and_stun_codec_roundtrip() {
        let token = "test-udp-rendezvous-token-1234";
        let nonce = [0x42u8; 16];
        let probe = encode_relay_probe(token, &nonce);
        let observed: std::net::SocketAddr = "203.0.113.5:54321".parse().unwrap();

        // Wrong token must be rejected silently
        assert!(handle_relay_udp_probe("wrong-token", &probe, observed).is_none());

        let ack = handle_relay_udp_probe(token, &probe, observed).unwrap();
        assert_eq!(decode_relay_probe_ack(token, &ack, &nonce), Some(observed));
        assert!(decode_relay_probe_ack("wrong-token", &ack, &nonce).is_none());

        // RFC 5389 STUN XOR-MAPPED-ADDRESS IPv4 response decoding
        let tx_id = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let req = encode_stun_binding_request(&tx_id);
        assert_eq!(&req[4..8], &0x2112_A442u32.to_be_bytes());
        let mut resp = Vec::new();
        resp.extend_from_slice(&0x0101u16.to_be_bytes()); // Binding Success
        resp.extend_from_slice(&12u16.to_be_bytes()); // Attribute length = 12
        resp.extend_from_slice(&0x2112_A442u32.to_be_bytes());
        resp.extend_from_slice(&tx_id);
        // XOR-MAPPED-ADDRESS attribute: type=0x0020, len=8
        resp.extend_from_slice(&0x0020u16.to_be_bytes());
        resp.extend_from_slice(&8u16.to_be_bytes());
        resp.push(0x00);
        resp.push(0x01); // IPv4
        let xport = 51820u16 ^ 0x2112u16;
        resp.extend_from_slice(&xport.to_be_bytes());
        let xip = u32::from(std::net::Ipv4Addr::new(198, 51, 100, 9)) ^ 0x2112_A442u32;
        resp.extend_from_slice(&xip.to_be_bytes());

        assert_eq!(
            decode_stun_binding_response(&resp, &tx_id),
            Some("198.51.100.9:51820".parse().unwrap())
        );
    }

    #[tokio::test]
    async fn udp_hole_punch_and_pinned_quic_stream_exchange() {
        let client_sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let agent_sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let client_addr = client_sock.local_addr().unwrap();
        let agent_addr = agent_sock.local_addr().unwrap();

        let punch_token = derive_punch_token(&[0x11; 16], &[0x22; 16]);
        let cert = generate_ephemeral_quic_cert().unwrap();
        let cert_sha256 = cert.sha256;

        let agent_task = tokio::spawn(async move {
            let (punched_sock, peer) = punch_udp_hole(
                agent_sock,
                &[client_addr],
                NatType::Cone,
                NatType::Cone,
                PeerRole::Agent,
                &punch_token,
                std::time::Duration::from_secs(2),
            )
            .await
            .unwrap()
            .expect("agent punch should succeed");
            assert_eq!(peer, client_addr);

            let server_cfg = build_quic_server_config(&cert).unwrap();
            let ep = create_quic_endpoint(punched_sock, Some(server_cfg)).unwrap();
            let conn = ep.accept().await.unwrap().await.unwrap();
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            let payload = read_quic_frame(&mut recv).await.unwrap().unwrap();
            assert_eq!(payload, b"ping-direct-quic");
            write_quic_frame(&mut send, b"pong-direct-quic")
                .await
                .unwrap();
            send.finish().unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        });

        let (punched_sock, peer) = punch_udp_hole(
            client_sock,
            &[agent_addr],
            NatType::Cone,
            NatType::Cone,
            PeerRole::Client,
            &punch_token,
            std::time::Duration::from_secs(2),
        )
        .await
        .unwrap()
        .expect("client punch should succeed");
        assert_eq!(peer, agent_addr);

        let client_cfg = build_quic_client_config(cert_sha256).unwrap();
        let mut ep = create_quic_endpoint(punched_sock, None).unwrap();
        ep.set_default_client_config(client_cfg);
        let conn = ep.connect(peer, "yare-agent").unwrap().await.unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        write_quic_frame(&mut send, b"ping-direct-quic")
            .await
            .unwrap();
        let reply = read_quic_frame(&mut recv).await.unwrap().unwrap();
        assert_eq!(reply, b"pong-direct-quic");

        agent_task.await.unwrap();
    }

    #[tokio::test]
    async fn symmetric_nat_swarm_punches_through_to_cone_peer() {
        // Simulate a Symmetric NAT client whose advertised port is stale (+5 offset),
        // punching against a Cone NAT agent via multi-socket swarm + port prediction!
        let cone_sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let cone_addr = cone_sock.local_addr().unwrap();

        let sym_sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let sym_real_port = sym_sock.local_addr().unwrap().port();
        let stale_sym_addr = std::net::SocketAddr::new(
            std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            sym_real_port.saturating_sub(3),
        );
        let punch_token = derive_punch_token(&[0xAA; 16], &[0xBB; 16]);

        let cone_task = tokio::spawn(async move {
            punch_udp_hole(
                cone_sock,
                &[stale_sym_addr],
                NatType::Cone,
                NatType::Symmetric { port_delta: 3 },
                PeerRole::Agent,
                &punch_token,
                std::time::Duration::from_secs(2),
            )
            .await
            .unwrap()
            .expect("cone peer should punch through to symmetric peer")
        });

        let (sym_winner, peer_addr) = punch_udp_hole(
            sym_sock,
            &[cone_addr],
            NatType::Symmetric { port_delta: 3 },
            NatType::Cone,
            PeerRole::Client,
            &punch_token,
            std::time::Duration::from_secs(2),
        )
        .await
        .unwrap()
        .expect("symmetric peer should punch through to cone peer");
        assert_eq!(peer_addr, cone_addr);

        let (_cone_winner, sym_observed) = cone_task.await.unwrap();
        assert_eq!(sym_observed, sym_winner.local_addr().unwrap());
    }
}
