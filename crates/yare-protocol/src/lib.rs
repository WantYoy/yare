pub mod control;
pub mod crypto;
pub mod rpc;

pub use control::{AgentControlMsg, MachineInfo, RelayControlMsg, constant_time_token_eq};
pub use crypto::{
    ClientHandshake, CryptoError, E2eReceiver, E2eSender, E2eSession, HANDSHAKE_HELLO_LEN,
    agent_respond_handshake,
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
}
