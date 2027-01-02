//! Tarefas que podem demorar (rede, Bluetooth, brilho do monitor) ficam fora do fio que desenha.
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::apps::Ficha;
use crate::janela::AVISO_NOVIDADE;
use crate::midia::Midia;
use crate::{bluetooth, wifi};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum TipoRede {
    #[default]
    Sem,
    Wifi,
    Cabo,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Rede {
    pub tipo: TipoRede,
    pub nome: String,
    pub barras: u8,
}

/// Recados dos outros fios para o fio que desenha.
pub enum Nova {
    Midia(Midia),
    Rede(Rede),
    Radios { wifi: Option<bool>, bluetooth: Option<bool> },
    Brilho(Option<f32>),
    Detalhe { chave: u32, ficha: Ficha },
    Vidro(Option<Arc<Pixmap>>),
    Lixeira(bool),
    Bandeja(crate::bandeja::Recado),
    Redes(wifi::Lista),
    /// Uma tentativa de conexão terminou, com a explicação se deu errado.
    Conexao { rede: String, erro: Option<String> },
    Aparelhos(Vec<bluetooth::Aparelho>),
    Inicio(crate::vitrine::Novidade),
    Botoes(isize, crate::botoes::Achado),
    /// Os programas com som aberto.
    Mesa(Vec<crate::mesa::Programa>),
    /// O volume novo de um app da dock, ou nada se ele não está com o som aberto.
    VolumeDe { chave: u32, passos: f32, volume: Option<(f32, bool)> },
    /// Notificações novas, da mais antiga para a mais nova, e quais ainda estão na central do
    /// Windows. `antigas`: já estavam lá quando o Cais abriu.
    Notas { novas: Vec<crate::notas::Nota>, presentes: Option<Vec<i64>>, antigas: bool },
    /// Clicaram na notificação de um app que não sabe receber o clique: abre só o app.
    AbrirApp(String),
    /// O "Não incomodar" do Windows mudou.
    Quieto,
    /// A bateria de cada aparelho por perto.
    Baterias(Vec<crate::baterias::Carga>),
    /// Mais um pedaço da conversa com o assistente.
    Claude(u32, crate::claude::Passo),
    /// O processo da tela de bloqueio terminou, com este código.
    Mare(i32),
    /// O Windows aceitou, ou não, a foto dela na tela de bloqueio dele.
    Foto(bool),
    /// Quanto a OpenAI disse que foi gasto no mês, ou por que não disse.
    OpenAi(std::result::Result<f64, String>),
    /// O que a janela do WhatsApp contou, e em qual das vezes que ela abriu.
    Zap(u32, crate::zap::Disse),
    ZapApagado(bool),
    /// O que a câmera viu, e em qual das vezes que ela ligou.
    Gesto(u32, crate::gesto::Viu),
    /// As músicas achadas nas pastas da pessoa.
    Acervo(Arc<crate::tocador::Acervo>),
    /// O que o tocador do Cais está fazendo.
    Tocador(crate::tocador::Tocando),
    /// A pessoa escolheu uma pasta de músicas (`true`) ou o alvo de um atalho.
    Escolhido(bool, String),
    /// O desenho de um atalho da barra de música.
    IconeDaMusica(String, crate::imagens::Icone),
    /// Uma cópia de um pedaço da tela, pedida pelas bolinhas das janelas.
    Olho(crate::olho::Foto),
}

#[derive(Clone)]
pub struct Avisa {
    tx: Sender<Nova>,
    central: isize,
}

impl Avisa {
    pub fn novo(central: HWND) -> (Avisa, Receiver<Nova>) {
        let (tx, rx) = channel();
        (Avisa { tx, central: central.0 as isize }, rx)
    }
    pub fn mandar(&self, n: Nova) {
        if self.tx.send(n).is_ok() {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.central as *mut _)), AVISO_NOVIDADE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub enum Tarefa {
    Rede,
    Radios,
    Wifi(bool),
    Bluetooth(bool),
    LerBrilho(isize),
    Brilho(isize, f32),
    /// Lista as redes; `true` pede antes uma busca nova, que o Windows leva uns segundos para fazer.
    Redes(bool),
    Conectar(wifi::Rede, Option<String>),
    Desconectar,
    Aparelhos,
    Aparelho(bluetooth::Aparelho, bool),
    /// Achar os botões de uma janela.
    Botoes(isize),
}

fn ler_rede() -> Rede {
    let f = || -> Result<Rede> {
        let p = NetworkInformation::GetInternetConnectionProfile()?;
        let wifi = p.IsWlanConnectionProfile().unwrap_or(false);
        Ok(Rede {
            tipo: if wifi { TipoRede::Wifi } else { TipoRede::Cabo },
            nome: p.ProfileName().map(|n| n.to_string()).unwrap_or_default(),
            barras: p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(5),
        })
    };
    f().unwrap_or_default()
}

fn radios(mudar: Option<(RadioKind, bool)>) -> (Option<bool>, Option<bool>) {
    let mut r = (None, None);
    let f = || Radio::GetRadiosAsync()?.get();
    let lista = match f() {
        Ok(l) => l,
        Err(_) => return r,
    };
    for x in lista {
        let Ok(k) = x.Kind() else { continue };
        if let Some((qual, sim)) = mudar {
            if qual == k {
                let e = if sim { RadioState::On } else { RadioState::Off };
                let _ = x.SetStateAsync(e).and_then(|o| o.get());
            }
        }
        let ligado = x.State().map(|s| s == RadioState::On).ok();
        match k {
            RadioKind::WiFi => r.0 = ligado,
            RadioKind::Bluetooth => r.1 = ligado,
            _ => {}
        }
    }
    r
}

/// Brilho do monitor pelo cabo de vídeo (DDC/CI). Nem todo monitor aceita.
fn brilho(monitor: isize, novo: Option<f32>) -> Option<f32> {
    unsafe {
        let h = HMONITOR(monitor as *mut _);
        let mut n = 0u32;
        GetNumberOfPhysicalMonitorsFromHMONITOR(h, &mut n).ok()?;
        if n == 0 {
            return None;
        }
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(h, &mut v).ok()?;
        let mut r = None;
        let alvo = v[0].hPhysicalMonitor;
        let (mut a, mut b, mut c) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(alvo, &mut a, &mut b, &mut c) != 0 && c > a {
            r = Some((b - a) as f32 / (c - a) as f32);
            if let Some(x) = novo {
                SetMonitorBrightness(alvo, a + ((c - a) as f32 * x.clamp(0.0, 1.0)).round() as u32);
                r = Some(x);
            }
        }
        let _ = DestroyPhysicalMonitors(&v);
        r
    }
}

pub fn iniciar(avisa: Avisa) -> Sender<Tarefa> {
    let (tx, rx) = channel::<Tarefa>();
    let volta = tx.clone();
    std::thread::Builder::new()
        .name("trabalho".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            unsafe {
                let _ = windows::Win32::System::WinRT::RoInitialize(
                    windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
                );
            }
            let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
                let _ = volta.send(Tarefa::Rede);
                Ok(())
            }));
            let mut placa: Option<wifi::Wifi> = None;
            while let Ok(mut t) = rx.recv() {
                // arrastar o brilho gera dezenas de pedidos: só o último interessa
                if matches!(t, Tarefa::Brilho(..)) {
                    while let Ok(p) = rx.try_recv() {
                        if matches!(p, Tarefa::Brilho(..)) {
                            t = p;
                        }
                    }
                }
                match t {
                    Tarefa::Rede => avisa.mandar(Nova::Rede(ler_rede())),
                    Tarefa::Radios => {
                        let (wifi, bluetooth) = radios(None);
                        avisa.mandar(Nova::Radios { wifi, bluetooth });
                    }
                    Tarefa::Wifi(s) => {
                        let (wifi, bluetooth) = radios(Some((RadioKind::WiFi, s)));
                        avisa.mandar(Nova::Radios { wifi, bluetooth });
                        avisa.mandar(Nova::Rede(ler_rede()));
                    }
                    Tarefa::Bluetooth(s) => {
                        let (wifi, bluetooth) = radios(Some((RadioKind::Bluetooth, s)));
                        avisa.mandar(Nova::Radios { wifi, bluetooth });
                    }
                    Tarefa::LerBrilho(m) => avisa.mandar(Nova::Brilho(brilho(m, None))),
                    Tarefa::Brilho(m, v) => {
                        brilho(m, Some(v));
                    }
                    Tarefa::Redes(nova_busca) => {
                        if placa.is_none() {
                            placa = wifi::Wifi::abrir();
                        }
                        let l = placa.as_ref().map(|w| w.listar()).unwrap_or(wifi::Lista::SemPlaca);
                        if let (true, Some(w)) = (nova_busca, &placa) {
                            w.procurar();
                        }
                        avisa.mandar(Nova::Redes(l));
                    }
                    Tarefa::Desconectar => {
                        if let Some(w) = &placa {
                            w.desconectar();
                        }
                    }
                    // esperar a conexão leva segundos: não segura as outras tarefas
                    Tarefa::Conectar(rede, senha) => {
                        let avisa = avisa.clone();
                        std::thread::spawn(move || {
                            let r = match wifi::Wifi::abrir() {
                                Some(w) => w.conectar(&rede, senha.as_deref()),
                                None => Err("Sem placa de Wi-Fi".into()),
                            };
                            avisa.mandar(Nova::Conexao { rede: rede.nome, erro: r.err() });
                        });
                    }
                    Tarefa::Botoes(h) => avisa.mandar(Nova::Botoes(h, crate::botoes::medir(h))),
                    Tarefa::Aparelhos => match bluetooth::listar() {
                        Ok(v) => avisa.mandar(Nova::Aparelhos(v)),
                        Err(e) => crate::log!("bluetooth: {e}"),
                    },
                    Tarefa::Aparelho(a, sim) => {
                        if !bluetooth::ligar(&a, sim) {
                            crate::log!("bluetooth: {} não aceitou o pedido", a.nome);
                        }
                    }
                }
            }
        })
        .ok();
    tx
}
