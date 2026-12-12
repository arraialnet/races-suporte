//! V2 Windows relay transport. Never falls back to the legacy public relay.
use crate::races_api::{Api, Endpoint};
use hbb_common::{tokio, tcp::FramedStream, Stream, ResultType, bail, anyhow::anyhow};
use bytes::Bytes;
use serde_json::json;
use serde::Deserialize;
use hbb_common::sodiumoxide::crypto::{box_, secretbox, sign::ed25519};
use std::time::Duration;

/// A successfully verified, encrypted channel with an API-authorized role.
/// Private fields prevent construction by an unverified network caller.
pub struct AuthorizedChannel {
    stream: Stream,
    customer: bool,
    target: LoginTarget,
}

// Both peers need the same routing ID, without exposing the API session ID in the UI.
#[derive(Clone)]
pub(crate) struct LoginTarget(String);

impl LoginTarget {
    fn derive(session: &str, initiator: bool, own: &[u8; 32], peer: &[u8; 32]) -> Self {
        use sha2::{Digest, Sha256};
        let (tech, customer) = if initiator { (own, peer) } else { (peer, own) };
        let hash = Sha256::new()
            .chain_update(b"RACES-LOGIN-V2\0")
            .chain_update(session.as_bytes())
            .chain_update(tech)
            .chain_update(customer)
            .finalize();
        let suffix = hash[..16].iter().map(|b| format!("{b:02x}")).collect::<String>();
        Self(format!("races-v2-{suffix}"))
    }

    pub(crate) fn matches(&self, username: &str) -> bool {
        self.0 == username
    }
}

impl AuthorizedChannel {
    pub(crate) fn into_customer_stream(self) -> ResultType<(Stream, LoginTarget)> {
        if !self.customer || !self.stream.is_secured() { bail!("Customer channel required"); }
        Ok((self.stream, self.target))
    }
    pub(crate) fn into_technician_stream(self) -> ResultType<Stream> {
        if self.customer || !self.stream.is_secured() { bail!("Technician channel required"); }
        Ok(self.stream)
    }
}

pub async fn connect(api: &Api, endpoint: &Endpoint, session: &str,
    token: Option<&str>, host: &str, port: u16, issuer_key: &[u8;32]) -> ResultType<AuthorizedChannel> {
    // Only a configured DNS hostname, not a URL or arbitrary peer-supplied address.
    if host.is_empty() || host.len()>253 || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b==b'.' || b==b'-') {
        bail!("Invalid relay hostname");
    }
    let grant = api.action(endpoint,"grant",json!({"session":session,"audience":"hbbr"}),token)
        .await.map_err(|e| anyhow!(e))?;
    let payload=grant["payload"].as_str().ok_or_else(|| anyhow!("Missing grant"))?;
    let signature=grant["signature"].as_str().ok_or_else(|| anyhow!("Missing grant signature"))?;
    let signature_raw=crate::decode64(signature).map_err(|_| anyhow!("Invalid grant signature"))?;
    let raw=crate::decode64(payload).map_err(|_| anyhow!("Invalid grant payload"))?;
    if raw.len()>4096 { bail!("Oversized grant"); }
    let issuer=ed25519::PublicKey(*issuer_key);
    let sig=ed25519::Signature::from_bytes(&signature_raw).map_err(|_| anyhow!("Invalid issuer signature"))?;
    if !ed25519::verify_detached(&sig,&raw,&issuer) { bail!("Untrusted grant"); }
    let identity: IdentityGrant=serde_json::from_slice(&raw)?;
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let expected_role=if token.is_some() {"tech"} else {"customer"};
    if identity.version!=2 || identity.session!=session || identity.audience!="hbbr"
        || identity.endpoint!=expected_role || identity.peer!=(if expected_role=="tech" {"customer"} else {"tech"})
        || crate::encode64(identity.endpoint_key)!=endpoint.public_key()
        || identity.endpoint_key==identity.peer_key || identity.issued_at>now
        || identity.expires_at<=now || identity.expires_at.saturating_sub(identity.issued_at)>600 {
        bail!("Grant identity or scope mismatch");
    }
    let tcp=tokio::time::timeout(Duration::from_secs(10),tokio::net::TcpStream::connect((host,port))).await??;
    let local=tcp.local_addr()?;
    tcp.set_nodelay(true)?;
    // System trust store and hostname validation; never enable invalid certificates.
    let connector=tokio_native_tls::native_tls::TlsConnector::builder().build()?;
    let tls=tokio::time::timeout(Duration::from_secs(10),tokio_native_tls::TlsConnector::from(connector).connect(host,tcp)).await??;
    let mut framed=FramedStream::from(tls,local);
    framed.codec_mut().set_max_packet_length(8192);
    let mut conn=Stream::Tcp(framed);
    tokio::time::timeout(Duration::from_secs(5),conn.send_bytes(Bytes::from_static(b"RACES-RELAY-V2"))).await??;
    let nonce=tokio::time::timeout(Duration::from_secs(5),conn.next()).await?
        .ok_or_else(|| anyhow!("Relay disconnected"))??;
    let proof=endpoint.relay_proof(&signature_raw,&nonce).map_err(|e| anyhow!(e))?;
    let envelope=serde_json::to_vec(&json!({"payload":payload,"signature":signature,"proof":proof}))?;
    tokio::time::timeout(Duration::from_secs(5),conn.send_bytes(Bytes::from(envelope))).await??;
    let ready=tokio::time::timeout(Duration::from_secs(45),conn.next()).await?
        .ok_or_else(|| anyhow!("Relay disconnected"))??;
    if ready.as_ref()!=b"RACES-READY-V2" { bail!("Relay authorization refused"); }
    let target = peer_exchange(&mut conn,endpoint,&identity).await?;
    conn.set_max_packet_length(usize::MAX);
    // Only the server switches to raw forwarding; client retains RustDesk framing.
    if !conn.is_secured() { bail!("End-to-end encryption required"); }
    Ok(AuthorizedChannel { stream: conn, customer: expected_role == "customer", target })
}


#[derive(Deserialize)]
struct IdentityGrant {
    version: u8,
    session: String,
    endpoint: String,
    peer: String,
    endpoint_key: [u8;32],
    peer_key: [u8;32],
    audience: String,
    issued_at: u64,
    expires_at: u64,
}

fn exchange_message(session: &str, role: u8, own: &[u8;32], other: &[u8;32]) -> Vec<u8> {
    let mut msg=b"RACES-E2E-V2\0".to_vec();
    msg.extend_from_slice(session.as_bytes());
    msg.push(role);
    msg.extend_from_slice(own);
    msg.extend_from_slice(other);
    msg
}

async fn read_frame(conn: &mut Stream, length: usize) -> ResultType<Vec<u8>> {
    let bytes=tokio::time::timeout(Duration::from_secs(10),conn.next()).await?
        .ok_or_else(|| anyhow!("Peer disconnected"))??;
    if bytes.len()!=length { bail!("Invalid peer exchange frame"); }
    Ok(bytes.to_vec())
}

async fn send_frame(conn: &mut Stream, data: Vec<u8>) -> ResultType<()> {
    tokio::time::timeout(Duration::from_secs(10),conn.send_bytes(Bytes::from(data))).await??;
    Ok(())
}

async fn peer_exchange(conn: &mut Stream, endpoint: &Endpoint, grant: &IdentityGrant) -> ResultType<LoginTarget> {
    let initiator=grant.endpoint=="tech";
    let role=if initiator {1} else {2};
    let (own_pk, own_sk)=box_::gen_keypair();
    send_frame(conn,own_pk.0.to_vec()).await?;
    let other_bytes=read_frame(conn,32).await?;
    let other_pk=box_::PublicKey::from_slice(&other_bytes).ok_or_else(|| anyhow!("Invalid ephemeral key"))?;
    let msg=exchange_message(&grant.session,role,&own_pk.0,&other_pk.0);
    send_frame(conn,endpoint.sign_peer_exchange(&msg).to_vec()).await?;
    let peer_sig=read_frame(conn,64).await?;
    let peer_sig=ed25519::Signature::from_bytes(&peer_sig).map_err(|_| anyhow!("Invalid peer signature"))?;
    let peer_msg=exchange_message(&grant.session,if initiator {2} else {1},&other_pk.0,&own_pk.0);
    if !ed25519::verify_detached(&peer_sig,&peer_msg,&ed25519::PublicKey(grant.peer_key)) {
        bail!("Peer identity verification failed");
    }
    // Fresh ephemeral keys on both sides. A unique shared secret per connection.
    let shared=box_::precompute(&other_pk,&own_sk);
    let key=secretbox::Key(shared.0);
    let (a,b)=if initiator {(&own_pk.0,&other_pk.0)} else {(&other_pk.0,&own_pk.0)};
    conn.set_negotiated_key(key,initiator,&hbb_common::tcp::KxTranscript{
        initiator_pk:a,responder_pk:b,advertised:1,picked:1,
    })?;
    // Confirm both directions with encrypted frames (send_raw uses stream encryption).
    tokio::time::timeout(Duration::from_secs(10),conn.send_raw(b"RACES-E2E-READY-V2".to_vec())).await??;
    if read_frame(conn,b"RACES-E2E-READY-V2".len()).await?.as_slice()!=b"RACES-E2E-READY-V2" {
        bail!("Peer key confirmation failed");
    }
    Ok(LoginTarget::derive(&grant.session, initiator, &own_pk.0, &other_pk.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn login_target_is_shared_only_by_the_matching_channel() {
        let tech = LoginTarget::derive("one", true, &[1; 32], &[2; 32]);
        let customer = LoginTarget::derive("one", false, &[2; 32], &[1; 32]);
        assert!(customer.matches(&tech.0));
        assert!(tech.0.starts_with("races-v2-") && tech.0.len() == 41);
        assert!(!customer.matches(&LoginTarget::derive("two", true, &[1; 32], &[2; 32]).0));
        assert!(!customer.matches(&LoginTarget::derive("one", true, &[1; 32], &[3; 32]).0));
        assert!(!customer.matches(&LoginTarget::derive("one", true, &[2; 32], &[1; 32]).0));
        assert!(!customer.matches("127.0.0.1"));
    }

    #[test]
    fn peer_signature_binds_both_keys_role_and_session() {
        let endpoint=Endpoint::new().unwrap();
        let pk=ed25519::PublicKey::from_slice(&crate::decode64(endpoint.public_key()).unwrap()).unwrap();
        let msg=exchange_message("session-a",1,&[1;32],&[2;32]);
        let sig=ed25519::Signature::from_bytes(&endpoint.sign_peer_exchange(&msg)).unwrap();
        assert!(ed25519::verify_detached(&sig,&msg,&pk));
        for altered in [exchange_message("session-b",1,&[1;32],&[2;32]),exchange_message("session-a",2,&[1;32],&[2;32]),exchange_message("session-a",1,&[2;32],&[1;32])] {
            assert!(!ed25519::verify_detached(&sig,&altered,&pk));
        }
    }
}


// Single-use, process-local handoff to the existing technician motor.
// Never serialize a channel, token or private key to command-line arguments.
struct PendingTechnician {
    id: String,
    channel: AuthorizedChannel,
    deadline: std::time::Instant,
}
static PENDING_TECHNICIAN: std::sync::Mutex<Option<PendingTechnician>> =
    std::sync::Mutex::new(None);

pub(crate) fn stage_technician(channel: AuthorizedChannel) -> ResultType<String> {
    if channel.customer || !channel.stream.is_secured() {
        bail!("Technician channel required");
    }
    let mut slot=PENDING_TECHNICIAN.lock().map_err(|_| anyhow!("Handoff unavailable"))?;
    if slot.as_ref().map_or(false, |p| p.deadline>std::time::Instant::now()) {
        bail!("A technician handoff is already pending");
    }
    let id = channel.target.0.clone();
    *slot=Some(PendingTechnician {id:id.clone(),channel,deadline:std::time::Instant::now()+Duration::from_secs(15)});
    Ok(id)
}

pub(crate) fn take_technician(id: &str) -> ResultType<AuthorizedChannel> {
    let mut slot=PENDING_TECHNICIAN.lock().map_err(|_| anyhow!("Handoff unavailable"))?;
    if slot.as_ref().map_or(false,|p|p.deadline<=std::time::Instant::now()) {*slot=None;}
    if slot.as_ref().map_or(true,|p|p.id!=id) {
        bail!("Canal indisponível ou expirado. Feche esta janela e gere um novo código.");
    }
    hbb_common::log::info!("RACES technician channel accepted, build {}", option_env!("GITHUB_SHA").unwrap_or("local"));
    Ok(slot.take().ok_or_else(||anyhow!("Handoff unavailable"))?.channel)
}

pub(crate) fn discard_technician(id: &str) {
    if let Ok(mut slot)=PENDING_TECHNICIAN.lock() {
        if slot.as_ref().map_or(false,|p|p.id==id) {*slot=None;}
    }
}
