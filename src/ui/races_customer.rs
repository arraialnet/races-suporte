use crate::races_api::Api;
use crate::races_attendance::{CustomerAttendance, State};
use std::sync::mpsc::{self, Receiver};
use hbb_common::tokio;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

enum Command { Claim(String), Consent, End }

pub struct CustomerUi {
    commands: UnboundedSender<Command>,
    events: Receiver<String>,
}
impl CustomerUi {
    pub fn new() -> Self {
        let (commands, mut rx)=unbounded_channel();
        let (tx,events)=mpsc::channel();
        std::thread::spawn(move || {
            let Ok(rt)=tokio::runtime::Builder::new_current_thread().enable_all().build() else {return;};
            let (Some(url),Some(host),Some(port),Some(key))=(option_env!("RACES_V2_API_URL"),
                option_env!("RACES_V2_RELAY_HOST"),option_env!("RACES_V2_RELAY_PORT"),
                option_env!("RACES_V2_ISSUER_PUBLIC_KEY")) else {
                let _=tx.send("error:Aplicativo sem configuração do servidor.".into()); return;
            };
            let (Ok(api),Ok(port),Ok(key))=(Api::new(url),port.parse::<u16>(),crate::decode64(key)) else {
                let _=tx.send("error:Configuração inválida.".into());return;
            };
            let Ok(issuer): Result<[u8;32],_>=key.try_into() else {
                let _=tx.send("error:Chave do servidor inválida.".into());return;
            };
            rt.block_on(async move {
                let mut attendance: Option<CustomerAttendance>=None;
                while let Some(command)=rx.recv().await {
                    match command {
                        Command::Claim(code) => {
                            if attendance.is_some() {
                                let _=tx.send("error:Encerre o atendimento anterior.".into());continue;
                            }
                            match CustomerAttendance::claim(&api,&code).await {
                                Ok(a)=> {
                                    let _=tx.send(format!("claimed:{}",a.technician()));
                                    attendance=Some(a);
                                }
                                Err(_)=>{let _=tx.send("error:Código inválido, expirado ou indisponível.".into());}
                            }
                        }
                        Command::Consent => {
                            let Some(a)=attendance.as_mut() else {continue;};
                            if a.state()!=State::Claimed || a.consent(&api).await.is_err() {
                                let _=tx.send("error:Não foi possível autorizar.".into());continue;
                            }
                            let _=tx.send("authorized".into());
                            // Cancellation drops the pending transport or motor future immediately.
                            // No reconnect or fallback after the customer ends the attendance.
                            let result=tokio::select! {
                                biased;
                                cmd=rx.recv()=> {
                                    if cmd.is_none() { let _=a.end(&api).await; return; }
                                    None
                                },
                                result=async {
                                    let channel=a.connect(&api,host,port,&issuer).await?;
                                    let _=tx.send("channel_ready".into());
                                    crate::accept_races_customer_channel(crate::new(),channel).await
                                }=>Some(result),
                            };
                            let _=tx.send("local_closed".into());
                            let confirmed=a.end(&api).await.is_ok();
                            attendance=None;
                            let message=if !confirmed {"closed_unconfirmed"}
                                else if matches!(result,Some(Err(_))) {"connection_failed"}
                                else {"ended"};
                            let _=tx.send(message.into());
                        }
                        Command::End => {
                            let confirmed=match attendance.take() {
                                Some(mut a)=>a.end(&api).await.is_ok(),
                                None=>true,
                            };
                            let _=tx.send(if confirmed {"ended"} else {"closed_unconfirmed"}.into());
                        }
                    }
                }
                if let Some(mut a)=attendance {let _=a.end(&api).await;}
            });
        });
        Self {commands,events}
    }
    fn races_claim(&self,code:String)->bool {
        code.len()==6 && code.bytes().all(|b| b.is_ascii_digit()) && self.commands.send(Command::Claim(code)).is_ok()
    }
    fn races_consent(&self)->bool {self.commands.send(Command::Consent).is_ok()}
    fn races_end(&self)->bool {self.commands.send(Command::End).is_ok()}
    fn races_poll(&self)->String {self.events.try_recv().unwrap_or_default()}
}
impl sciter::EventHandler for CustomerUi {
    sciter::dispatch_script_call! {
        fn races_claim(String);
        fn races_consent();
        fn races_end();
        fn races_poll();
    }
}
