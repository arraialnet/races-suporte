//! V2 Windows relay transport. Never falls back to the legacy public relay.
use crate::races_api::{Api, Endpoint};
use hbb_common::{tokio, tcp::FramedStream, Stream, ResultType, bail, anyhow::anyhow};
use bytes::Bytes;
use serde_json::json;
use std::time::Duration;

pub async fn connect(api: &Api, endpoint: &Endpoint, session: &str,
    token: Option<&str>, host: &str, port: u16) -> ResultType<Stream> {
    // Only a configured DNS hostname, not a URL or arbitrary peer-supplied address.
    if host.is_empty() || host.len()>253 || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b==b'.' || b==b'-') {
        bail!("Invalid relay hostname");
    }
    let grant = api.action(endpoint,"grant",json!({"session":session,"audience":"hbbr"}),token)
        .await.map_err(|e| anyhow!(e))?;
    let payload=grant["payload"].as_str().ok_or_else(|| anyhow!("Missing grant"))?;
    let signature=grant["signature"].as_str().ok_or_else(|| anyhow!("Missing grant signature"))?;
    let signature_raw=crate::decode64(signature).map_err(|_| anyhow!("Invalid grant signature"))?;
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
    conn.set_max_packet_length(usize::MAX);
    // Only the server switches to raw forwarding; client retains RustDesk framing.
    Ok(conn)
}
