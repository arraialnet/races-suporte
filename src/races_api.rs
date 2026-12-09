//! V2 API client. No UI or remote transport integration yet.
use hbb_common::sodiumoxide::{self, crypto::sign::ed25519};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

pub struct Endpoint {
    public: ed25519::PublicKey,
    secret: ed25519::SecretKey,
}

impl Endpoint {
    pub fn new() -> Result<Self, &'static str> {
        sodiumoxide::init().map_err(|_| "cryptographic initialization failed")?;
        let (public, secret) = ed25519::gen_keypair();
        Ok(Self { public, secret })
    }
    pub fn public_key(&self) -> String {
        crate::encode64(self.public.0)
    }
    pub(crate) fn sign_peer_exchange(&self, message: &[u8]) -> [u8;64] {
        ed25519::sign_detached(message,&self.secret).to_bytes()
    }
    fn api_proof(&self, action: &str, context: &str, nonce: &[u8]) -> Result<String, &'static str> {
        if nonce.len() != 32 { return Err("invalid challenge"); }
        let mut message = b"RACES-API-V2-PROOF\0".to_vec();
        message.extend_from_slice(action.as_bytes());
        message.push(0);
        message.extend_from_slice(&self.public.0);
        message.extend_from_slice(&Sha256::digest(context.as_bytes()));
        message.extend_from_slice(nonce);
        Ok(crate::encode64(ed25519::sign_detached(&message, &self.secret).to_bytes()))
    }
    pub fn relay_proof(&self, signature: &[u8], nonce: &[u8]) -> Result<String, &'static str> {
        if signature.len() != 64 || nonce.len() != 32 { return Err("invalid relay challenge"); }
        let mut message = b"RACES-SUPPORT-V2-PROOF\0".to_vec();
        message.extend_from_slice(signature);
        message.extend_from_slice(nonce);
        Ok(crate::encode64(ed25519::sign_detached(&message, &self.secret).to_bytes()))
    }
}

pub struct Api {
    client: reqwest::Client,
    url: url::Url,
}
impl Api {
    pub fn new(address: &str) -> Result<Self, &'static str> {
        let url = url::Url::parse(address).map_err(|_| "invalid API URL")?;
        if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty()
            || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
            return Err("HTTPS API required");
        }
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10)).build().map_err(|_| "HTTP initialization failed")?;
        Ok(Self { client, url })
    }
    async fn post(&self, body: &Value, token: Option<&str>) -> Result<Value, &'static str> {
        let mut req = self.client.post(self.url.clone()).json(body);
        if let Some(token) = token { req = req.bearer_auth(token); }
        let mut response = req.send().await.map_err(|_| "API unavailable")?;
        if !response.status().is_success() {
            return Err(match response.status().as_u16() {
                429 => "too many attempts",
                401 | 403 => "not authorized",
                404 => "attendance unavailable",
                _ => "API request failed",
            });
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "API response failed")? {
            if bytes.len().saturating_add(chunk.len()) > 16384 { return Err("API response too large"); }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| "invalid API response")
    }
    pub async fn login(&self, email: &str, password: &str, otp: &str) -> Result<String, &'static str> {
        let response = self.post(&json!({"op":"login","email":email,"password":password,"otp":otp}),None).await?;
        let token = response["token"].as_str().ok_or("missing token")?;
        if token.len()!=64 || !token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return Err("invalid token");
        }
        Ok(token.to_owned())
    }
    pub async fn logout(&self, token: &str) -> Result<(), &'static str> {
        self.post(&json!({"op":"logout"}),Some(token)).await.map(|_| ())
    }
    pub async fn revoke(&self, session: &str, token: &str) -> Result<(), &'static str> {
        self.post(&json!({"op":"revoke","session":session}),Some(token)).await.map(|_| ())
    }
    pub async fn action(&self, endpoint: &Endpoint, action: &str, fields: Value, token: Option<&str>) -> Result<Value, &'static str> {
        let session = || fields["session"].as_str().filter(|s| s.len()==32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).ok_or("invalid session");
        let context = match action {
            "issue" => { if token.is_none() { return Err("login required"); } String::new() },
            "claim" => fields["code"].as_str().filter(|s| s.len()==6 && s.bytes().all(|b| b.is_ascii_digit())).ok_or("invalid code")?.to_owned(),
            "consent" | "status" | "end" => session()?.to_owned(),
            "grant" => {
                let audience=fields["audience"].as_str().filter(|s| matches!(*s,"hbbs"|"hbbr")).ok_or("invalid audience")?;
                format!("{}:{}",session()?,audience)
            },
            _ => return Err("invalid action"),
        };
        let mut request = fields.as_object().ok_or("invalid fields")?.clone();
        for reserved in ["op","action","key","nonce","proof"] { request.remove(reserved); }
        request.insert("op".into(),json!("challenge"));
        request.insert("action".into(),json!(action));
        request.insert("key".into(),json!(endpoint.public_key()));
        let challenge=self.post(&Value::Object(request.clone()),token).await?;
        let nonce=challenge["nonce"].as_str().ok_or("missing nonce")?;
        let decoded=crate::decode64(nonce).map_err(|_| "invalid nonce")?;
        let proof=endpoint.api_proof(action,&context,&decoded)?;
        request.remove("action");
        request.insert("op".into(),json!(action));
        request.insert("nonce".into(),json!(nonce));
        request.insert("proof".into(),json!(proof));
        self.post(&Value::Object(request),token).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proof_binds_context_and_nonce() {
        let endpoint=Endpoint::new().unwrap();
        let nonce=[7u8;32];
        let sig=endpoint.api_proof("claim","012345",&nonce).unwrap();
        assert_ne!(sig,endpoint.api_proof("claim","012346",&nonce).unwrap());
        assert_ne!(sig,endpoint.api_proof("claim","012345",&[8u8;32]).unwrap());
        assert!(endpoint.relay_proof(&[0;63],&nonce).is_err());
        assert!(Api::new("http://example.invalid").is_err());
    }
}
