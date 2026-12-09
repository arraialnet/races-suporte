//! Attendance lifecycle. UI must explicitly call consent after showing the technician name.
use crate::races_api::{Api, Endpoint};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State { Pending, Claimed, Authorized, Ended, Revoked, Expired }
impl State {
    fn parse(value: &Value) -> Result<Self, &'static str> {
        match value["state"].as_str() {
            Some("pending") => Ok(Self::Pending),
            Some("claimed") => Ok(Self::Claimed),
            Some("authorized") => Ok(Self::Authorized),
            Some("ended") => Ok(Self::Ended),
            Some("revoked") => Ok(Self::Revoked),
            Some("expired") => Ok(Self::Expired),
            _ => Err("invalid attendance state"),
        }
    }
    pub fn terminal(self) -> bool {
        matches!(self, Self::Ended | Self::Revoked | Self::Expired)
    }
}
fn session_id(value: &Value) -> Result<String, &'static str> {
    value["session"].as_str().filter(|s| s.len()==32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        .map(str::to_owned).ok_or("invalid attendance id")
}
fn technician_name(value: &Value) -> Result<String, &'static str> {
    value["technician"].as_str().filter(|s| !s.trim().is_empty() && s.len()<=512 && !s.chars().any(char::is_control))
        .map(str::to_owned).ok_or("invalid technician name")
}

pub struct Technician {
    token: String,
}
impl Technician {
    pub async fn login(api: &Api, email: &str, password: &str, otp: &str) -> Result<Self, &'static str> {
        Ok(Self {token:api.login(email,password,otp).await?})
    }
    pub async fn issue(&self, api: &Api) -> Result<TechnicianAttendance, &'static str> {
        let endpoint=Endpoint::new()?;
        let result=api.action(&endpoint,"issue",json!({}),Some(&self.token)).await?;
        let session=session_id(&result)?;
        let code=result["code"].as_str().filter(|s| s.len()==6 && s.bytes().all(|b| b.is_ascii_digit())).ok_or("invalid attendance code")?.to_owned();
        let seconds=result["expires_in"].as_u64().filter(|s| *s>0 && *s<=600).ok_or("invalid expiration")?;
        Ok(TechnicianAttendance {endpoint,session,code,deadline:Instant::now()+Duration::from_secs(seconds),state:State::Pending})
    }
    pub async fn logout(self,api:&Api)->Result<(), &'static str> {
        api.logout(&self.token).await
    }
}

pub struct TechnicianAttendance {
    endpoint: Endpoint,
    session: String,
    code: String,
    deadline: Instant,
    state: State,
}
impl TechnicianAttendance {
    pub fn state(&self)->State {self.state}
    pub fn code(&self)->Option<&str> {
        if self.state==State::Pending && Instant::now()<self.deadline {Some(&self.code)} else {None}
    }
    pub fn remaining_seconds(&self)->u64 {
        self.deadline.saturating_duration_since(Instant::now()).as_secs()
    }
    pub async fn refresh(&mut self,api:&Api,tech:&Technician)->Result<State,&'static str> {
        let result=api.action(&self.endpoint,"status",json!({"session":self.session}),Some(&tech.token)).await?;
        self.state=State::parse(&result)?;
        if self.state!=State::Pending {self.code.clear();}
        Ok(self.state)
    }
    pub async fn revoke(&mut self,api:&Api,tech:&Technician)->Result<(), &'static str> {
        api.revoke(&self.session,&tech.token).await?;
        self.state=State::Revoked;
        self.code.clear();
        Ok(())
    }
    #[cfg(windows)]
    pub async fn connect(&mut self,api:&Api,tech:&Technician,host:&str,port:u16,issuer:&[u8;32])->hbb_common::ResultType<crate::races_relay::AuthorizedChannel> {
        if self.refresh(api,tech).await.map_err(|e| hbb_common::anyhow::anyhow!(e))?!=State::Authorized {
            hbb_common::bail!("Customer consent required");
        }
        crate::races_relay::connect(api,&self.endpoint,&self.session,Some(&tech.token),host,port,issuer).await
    }
}

pub struct CustomerAttendance {
    endpoint: Endpoint,
    session: String,
    technician: String,
    state: State,
    locally_consented: bool,
}
impl CustomerAttendance {
    pub async fn claim(api:&Api,code:&str)->Result<Self,&'static str> {
        let endpoint=Endpoint::new()?;
        let result=api.action(&endpoint,"claim",json!({"code":code}),None).await?;
        let session=session_id(&result)?;
        let status=&result["status"];
        if State::parse(status)?!=State::Claimed {return Err("attendance unavailable");}
        let technician=technician_name(status)?;
        Ok(Self {endpoint,session,technician,state:State::Claimed,locally_consented:false})
    }
    pub fn technician(&self)->&str {&self.technician}
    pub fn state(&self)->State {self.state}
    pub async fn consent(&mut self,api:&Api)->Result<(), &'static str> {
        if self.state!=State::Claimed {return Err("attendance unavailable");}
        let result=api.action(&self.endpoint,"consent",json!({"session":self.session}),None).await?;
        if result["ok"].as_bool()!=Some(true) {return Err("consent not confirmed");}
        self.locally_consented=true;
        self.state=State::Authorized;
        Ok(())
    }
    pub async fn refresh(&mut self,api:&Api)->Result<State,&'static str> {
        let result=api.action(&self.endpoint,"status",json!({"session":self.session}),None).await?;
        self.state=State::parse(&result)?;
        if self.state.terminal() {self.locally_consented=false;}
        Ok(self.state)
    }
    pub async fn end(&mut self,api:&Api)->Result<(), &'static str> {
        self.locally_consented=false;
        let result=api.action(&self.endpoint,"end",json!({"session":self.session}),None).await?;
        if result["ok"].as_bool()!=Some(true) {return Err("end not confirmed");}
        self.state=State::Ended;
        Ok(())
    }
    #[cfg(windows)]
    pub async fn connect(&mut self,api:&Api,host:&str,port:u16,issuer:&[u8;32])->hbb_common::ResultType<crate::races_relay::AuthorizedChannel> {
        if !self.locally_consented || self.refresh(api).await.map_err(|e| hbb_common::anyhow::anyhow!(e))?!=State::Authorized {
            hbb_common::bail!("Local customer consent required");
        }
        crate::races_relay::connect(api,&self.endpoint,&self.session,None,host,port,issuer).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn state_and_identity_validation() {
        assert_eq!(State::parse(&json!({"state":"authorized"})),Ok(State::Authorized));
        assert!(State::parse(&json!({"state":"unknown"})).is_err());
        assert!(State::Revoked.terminal());
        assert!(!State::Claimed.terminal());
        assert!(technician_name(&json!({"technician":"\n"})).is_err());
        assert!(session_id(&json!({"session":"wrong"})).is_err());
    }
}
