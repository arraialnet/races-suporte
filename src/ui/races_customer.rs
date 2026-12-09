use crate::races_api::Api;
use crate::races_attendance::CustomerAttendance;
use std::sync::mpsc::{self, Sender, Receiver};
use hbb_common::tokio;

enum Command { Claim(String), Consent, End }

pub struct CustomerUi {
    commands: Sender<Command>,
    events: Receiver<String>,
}
impl CustomerUi {
    pub fn new() -> Self {
        let (commands, rx)=mpsc::channel();
        let (tx,events)=mpsc::channel();
        std::thread::spawn(move || {
            let Ok(rt)=tokio::runtime::Builder::new_current_thread().enable_all().build() else {return;};
            // Build-time configuration only. Unconfigured builds fail closed.
            let Some(url)=option_env!("RACES_V2_API_URL") else {
                let _=tx.send("error:Aplicativo sem configuração do servidor.".into()); return;
            };
            let Ok(api)=Api::new(url) else {
                let _=tx.send("error:Configuração inválida.".into());return;
            };
            let mut attendance: Option<CustomerAttendance>=None;
            while let Ok(command)=rx.recv() {
                let event=rt.block_on(async {
                    match command {
                        Command::Claim(code) => {
                            if attendance.is_some() {return "error:Encerre o atendimento anterior.".to_owned();}
                            match CustomerAttendance::claim(&api,&code).await {
                                Ok(a)=> {
                                    let event=format!("claimed:{}",a.technician());
                                    attendance=Some(a);event
                                }
                                Err(_)=>"error:Código inválido, expirado ou indisponível.".to_owned()
                            }
                        }
                        Command::Consent => {
                            match attendance.as_mut() {
                                Some(a) if a.state()==crate::races_attendance::State::Claimed => {
                                    if a.consent(&api).await.is_ok() {"authorized".into()} else {"error:Não foi possível autorizar.".into()}
                                }
                                _=>"error:Nenhum atendimento aguardando autorização.".into()
                            }
                        }
                        Command::End => {
                            if let Some(a)=attendance.as_mut() {
                                if a.end(&api).await.is_err() {return "error:Não foi possível confirmar o encerramento.".into();}
                            }
                            attendance=None;
                            "ended".into()
                        }
                    }
                });
                if tx.send(event).is_err() {break;}
            }
            if let Some(mut a)=attendance {let _=rt.block_on(a.end(&api));}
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
