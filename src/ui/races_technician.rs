use crate::races_api::Api;
use crate::races_attendance::{Technician, TechnicianAttendance, State};
use hbb_common::tokio;
use std::{sync::mpsc::{self, Receiver}, time::Duration};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

enum Command { Login(String,String,String), Issue, Cancel, Logout, Connect, RemoteClosed, Legacy(String,String) }
pub struct TechnicianUi {
    commands: UnboundedSender<Command>,
    events: Receiver<String>,
}

impl TechnicianUi {
    pub fn new()->Self {
        let (commands,mut rx)=unbounded_channel();
        let (tx,events)=mpsc::channel();
        std::thread::spawn(move || {
            let Ok(rt)=tokio::runtime::Builder::new_current_thread().enable_all().build() else {return;};
            let Some(url)=option_env!("RACES_V2_API_URL") else {
                let _=tx.send("error:Aplicativo sem configuração do servidor.".into());return;
            };
            let Ok(api)=Api::new(url) else {
                let _=tx.send("error:Configuração inválida.".into());return;
            };
            rt.block_on(async move {
                let mut technician:Option<Technician>=None;
                let mut staged:Option<String>=None;
                let mut attendance:Option<TechnicianAttendance>=None;
                let mut timer=tokio::time::interval(Duration::from_secs(1));
                timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                let mut last_refresh=std::time::Instant::now();
                loop {
                    tokio::select! {
                        biased;
                        command=rx.recv()=> {
                            let Some(command)=command else {break;};
                            let event=match command {
                                Command::Login(email,password,otp)=>{
                                    if technician.is_some() {"error:Já autenticado.".into()}
                                    else {match Technician::login(&api,&email,&password,&otp).await {
                                        Ok(t)=>{technician=Some(t);"logged_in".into()},
                                        Err(_)=>"error:Credenciais inválidas ou serviço indisponível.".into()
                                    }}
                                },
                                Command::Issue=>{
                                    match technician.as_ref() {
                                        Some(t) if attendance.is_none()=>match t.issue(&api).await {
                                            Ok(a)=>{
                                                let msg=format!("issued:{}",a.code().unwrap_or(""));
                                                attendance=Some(a);last_refresh=std::time::Instant::now();msg
                                            },
                                            Err(_)=>"error:Não foi possível gerar o código.".into()
                                        },
                                        _=>"error:Encerre o atendimento anterior ou autentique-se.".into()
                                    }
                                },
                                Command::Legacy(mode,id)=>{
                                    if technician.is_none() || attendance.is_some() || staged.is_some() {
                                        "error:Autentique-se e encerre o atendimento anterior.".into()
                                    } else {
                                        match super::prepare_legacy_peer(&mode,&id) {
                                            Some(peer)=>format!("open_legacy:{}",peer),
                                            None=>"error:ID ou servidor inválido.".into()
                                        }
                                    }
                                },
                                Command::Connect=>{
                                    if staged.is_some() {"error:Conexão já iniciada.".into()}
                                    else if let (Some(t),Some(a))=(technician.as_ref(),attendance.as_mut()) {
                                        let config=(option_env!("RACES_V2_RELAY_HOST"),option_env!("RACES_V2_RELAY_PORT"),option_env!("RACES_V2_ISSUER_PUBLIC_KEY"));
                                        if let (Some(host),Some(port),Some(key))=config {
                                            let parsed=port.parse::<u16>().ok().zip(crate::decode64(key).ok().and_then(|v| <[u8;32]>::try_from(v).ok()));
                                            if let Some((port,issuer))=parsed {
                                                if a.state()!=State::Authorized {"error:Aguarde a autorização.".into()}
                                                else {
                                                    let result=tokio::select! {
                                                        biased;
                                                        _=rx.recv()=>None,
                                                        result=a.connect(&api,t,host,port,&issuer)=>Some(result),
                                                    };
                                                    match result {
                                                        Some(Ok(channel))=>match crate::races_relay::stage_technician(channel) {
                                                            Ok(id)=>{staged=Some(id.clone());format!("open_remote:{}",id)},
                                                            Err(_)=>"error:Não foi possível preparar a janela.".into()
                                                        },
                                                        Some(Err(_))=>"error:Conexão segura não estabelecida.".into(),
                                                        None=>{
                                                            let confirmed=a.revoke(&api,t).await.is_ok();
                                                            attendance=None;
                                                            if confirmed {"cancelled".into()} else {"cancel_unconfirmed".into()}
                                                        }
                                                    }
                                                }
                                            } else {"error:Configuração do relay inválida.".into()}
                                        } else {"error:Relay não configurado.".into()}
                                    } else {"error:Nenhum atendimento autorizado.".into()}
                                },
                                Command::RemoteClosed | Command::Cancel=>{
                                    if let Some(id)=staged.take(){crate::races_relay::discard_technician(&id);}

                                    match (technician.as_ref(),attendance.as_mut()) {
                                        (Some(t),Some(a))=>if a.revoke(&api,t).await.is_ok() {
                                            attendance=None;"cancelled".into()
                                        } else {"error:Cancelamento não confirmado pelo servidor.".into()},
                                        _=>"error:Nenhum atendimento ativo.".into()
                                    }
                                },
                                Command::Logout=>{
                                    if attendance.is_some() {"error:Cancele o atendimento antes de sair.".into()}
                                    else if let Some(t)=technician.take() {
                                        if t.logout(&api).await.is_ok() {"logged_out".into()}
                                        else {"logout_unconfirmed".into()}
                                    } else {"logged_out".into()}
                                }
                            };
                            if tx.send(event).is_err(){break;}
                        },
                        _=timer.tick()=>{
                            if let (Some(t),Some(a))=(technician.as_ref(),attendance.as_mut()) {
                                if a.state()==State::Pending {
                                    let _=tx.send(format!("remaining:{}",a.remaining_seconds()));
                                    if a.code().is_none(){let _=tx.send("code_expired".into());}
                                }
                                if last_refresh.elapsed()>=Duration::from_secs(5) {
                                    last_refresh=std::time::Instant::now();
                                    let previous=a.state();
                                    match a.refresh(&api,t).await {
                                        Ok(state)=>{
                                            if state!=previous || state.terminal() {
                                                let _=tx.send(match state {
                                                    State::Pending=>"pending",
                                                    State::Claimed=>"claimed",
                                                    State::Authorized=>"authorized",
                                                    State::Ended=>"ended",
                                                    State::Revoked=>"revoked",
                                                    State::Expired=>"expired",
                                                }.into());
                                            }
                                            if state.terminal(){attendance=None;}
                                        },
                                        Err(_)=>{let _=tx.send("error:Não foi possível atualizar o atendimento.".into());}
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(id)=staged.take(){crate::races_relay::discard_technician(&id);}
                if let Some(t)=technician {
                    if let Some(mut a)=attendance {let _=a.revoke(&api,&t).await;}
                    let _=t.logout(&api).await;
                }
            });
        });
        Self{commands,events}
    }
    fn races_login(&self,email:String,password:String,otp:String)->bool {
        !email.is_empty() && email.len()<=254 && !password.is_empty() && password.len()<=1024
            && otp.len()==6 && otp.bytes().all(|b|b.is_ascii_digit())
            && self.commands.send(Command::Login(email,password,otp)).is_ok()
    }
    fn races_legacy(&self,mode:String,id:String)->bool {self.commands.send(Command::Legacy(mode,id)).is_ok()}
    fn races_open_legacy(&self,peer:String)->bool {super::open_legacy_remote(&peer)}
    fn races_connect(&self)->bool {self.commands.send(Command::Connect).is_ok()}
    fn races_open_remote(&self,id:String)->bool {
        if !id.starts_with("races-v2-") || id.len()!=41 {return false;}
        let opened=super::open_races_remote(&id);
        crate::races_relay::discard_technician(&id);
        let _=self.commands.send(Command::RemoteClosed);
        opened
    }
    fn races_issue(&self)->bool {self.commands.send(Command::Issue).is_ok()}
    fn races_cancel(&self)->bool {self.commands.send(Command::Cancel).is_ok()}
    fn races_logout(&self)->bool {self.commands.send(Command::Logout).is_ok()}
    fn races_poll(&self)->String {self.events.try_recv().unwrap_or_default()}
}
impl sciter::EventHandler for TechnicianUi {
    sciter::dispatch_script_call! {
        fn races_login(String,String,String);
        fn races_legacy(String,String);
        fn races_open_legacy(String);
        fn races_connect();
        fn races_open_remote(String);
        fn races_issue();
        fn races_cancel();
        fn races_logout();
        fn races_poll();
    }
}
