//! Cais: ilha e dock para o Windows 11, leves, em Rust.
#![windows_subsystem = "windows"]

mod anim;
mod audio;
mod config;
mod grafico;
mod icones;
mod icones_dados;
mod ilha;
mod imagens;
mod janela;
mod janelas_abertas;
mod midia;
mod registro;
mod sistema;
mod texto;
mod trabalho;
mod ui;

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::audio::Audio;
use crate::config::Config;
use crate::ilha::{Ilha, Painel};
use crate::janela::*;
use crate::midia::Midia;
use crate::sistema::Bateria;
use crate::texto::Tipos;
use crate::trabalho::{Avisa, Nova, Rede, Tarefa};

const PULSO: usize = 1;
const BATIDA: usize = 2;

/// Tudo o que aparece na tela, num lugar só.
pub struct Estado {
    pub cfg: Config,
    pub midia: Midia,
    pub som: Option<(f32, bool)>,
    pub rede: Rede,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub brilho: Option<f32>,
    pub bateria: Option<Bateria>,
    pub escuro: bool,
    pub inicio: bool,
    pub acento: u32,
    pub hora: String,
    pub data: String,
    pub data_longa: String,
    pub monitor: isize,
}

impl Estado {
    fn novo() -> Estado {
        let mut e = Estado {
            cfg: Config::ler(),
            midia: Midia::default(),
            som: None,
            rede: Rede::default(),
            wifi: None,
            bluetooth: None,
            brilho: None,
            bateria: sistema::bateria(),
            escuro: sistema::modo_escuro(),
            inicio: sistema::inicia_com_windows(),
            acento: sistema::acento(),
            hora: String::new(),
            data: String::new(),
            data_longa: String::new(),
            monitor: 0,
        };
        e.atualizar_relogio();
        e
    }

    /// Devolve `true` se o texto mudou.
    pub fn atualizar_relogio(&mut self) -> bool {
        let h = sistema::hora(self.cfg.segundos);
        if h == self.hora && !self.data.is_empty() {
            return false;
        }
        self.hora = h;
        self.data = sistema::data(None, "ddd d MMM").replace('.', "");
        self.data_longa = sistema::data(None, "dddd, d 'de' MMMM");
        true
    }
}

/// Por onde a interface manda no computador.
pub struct Servicos {
    pub audio: Audio,
    pub midia: Sender<midia::Cmd>,
    pub trabalho: Sender<Tarefa>,
}

unsafe extern "system" fn janelas_mudaram(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    janela::anotar(Ev::JanelasMudaram);
}

fn main() {
    if let Err(e) = rodar() {
        log!("fim com erro: {e}");
    }
}

fn rodar() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // um Cais por vez: abrir de novo mostra os ajustes do que já está aberto
        let _unico = CreateMutexW(None, false, w!("Local\\CaisUnico"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(h) = FindWindowW(w!("CaisCentral"), None) {
                let _ = PostMessageW(Some(h), AVISO_ABRIR_AJUSTES, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
    }
    registro::abrir("cais.log");
    std::panic::set_hook(Box::new(|p| log!("parou: {p}")));
    log!("cais {} abriu", env!("CARGO_PKG_VERSION"));

    janela::registrar_classe(w!("CaisCentral"));
    janela::registrar_classe(w!("CaisIlha"));
    let central = janela::criar_central(w!("CaisCentral"))?;
    let tipos = Tipos::novo()?;
    let (avisa, novas) = Avisa::novo(central);
    let mut est = Estado::novo();
    let mut mon = Monitor::principal();
    est.monitor = mon.h.0 as isize;
    log!("tela {:?} livre {:?} escala {}", mon.tudo, mon.livre, mon.escala);
    let mut serv = Servicos {
        audio: Audio::novo(central),
        midia: midia::iniciar(avisa.clone()),
        trabalho: trabalho::iniciar(avisa.clone()),
    };
    est.som = serv.audio.nivel();
    for t in [Tarefa::Rede, Tarefa::Radios, Tarefa::LerBrilho(est.monitor)] {
        let _ = serv.trabalho.send(t);
    }
    let mut ilha = Ilha::nova(Camada::nova(w!("CaisIlha"), w!("Cais - ilha"))?);

    #[cfg(feature = "demo")]
    if std::env::var_os("CAIS_CENAS").is_some() {
        return demo::cenas(&mut ilha, &mut est, &tipos, &mon, &serv);
    }

    let ganchos = unsafe {
        SetTimer(Some(central), PULSO, 1000, None);
        [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ]
        .map(|(a, b)| SetWinEventHook(a, b, None, Some(janelas_mudaram), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS))
    };

    let mut batendo = false;
    let mut ouvindo = false;
    let mut segundos = 0u32;
    let mut antes = Instant::now();
    let mut mexendo = false;
    let mut conferir = true;
    ilha.quadro(&est, &tipos, &mon, 0.016);
    ilha.cam.mostrar(true);

    'laco: loop {
        let mut m = MSG::default();
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    break 'laco;
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        while let Some(ev) = janela::proximo() {
            #[cfg(feature = "demo")]
            if !matches!(ev, Ev::Relogio(_)) {
                log!("{ev:?}");
            }
            match ev {
                Ev::Move(h, x, y) if h == ilha.cam.h => ilha.moveu(x, y, &mut est, &serv),
                Ev::Sai(h) if h == ilha.cam.h => ilha.saiu(),
                Ev::Baixo(h, x, y) if h == ilha.cam.h => ilha.baixo(x, y, &mut est, &serv),
                Ev::Cima(h, x, y) if h == ilha.cam.h => {
                    if ilha.cima(x, y, &mut est, &serv) {
                        break 'laco;
                    }
                }
                Ev::Direito(h, ..) if h == ilha.cam.h => ilha.abrir(Painel::Ajustes, &est, &serv),
                Ev::Meio(h, ..) if h == ilha.cam.h => ilha.meio(&est, &serv),
                Ev::Roda(h, d) if h == ilha.cam.h => ilha.roda(d, &est, &serv),
                Ev::Relogio(PULSO) => {
                    segundos += 1;
                    conferir = true;
                    ilha.sujo |= est.atualizar_relogio();
                    if segundos % 10 == 0 {
                        let b = sistema::bateria();
                        ilha.sujo |= b != est.bateria;
                        est.bateria = b;
                    }
                    if segundos % 30 == 0 {
                        let _ = serv.trabalho.send(Tarefa::Rede);
                    }
                }
                Ev::Relogio(BATIDA) => ilha.batida(&est, &serv),
                Ev::JanelasMudaram => conferir = true,
                Ev::CliqueGlobal => ilha.clique_global(),
                Ev::TelaMudou => {
                    mon = Monitor::principal();
                    est.monitor = mon.h.0 as isize;
                    (ilha.sujo, conferir) = (true, true);
                }
                Ev::AjusteMudou => {
                    est.acento = sistema::acento();
                    est.escuro = sistema::modo_escuro();
                    let novo = Monitor::principal();
                    if novo != mon {
                        mon = novo;
                        est.monitor = mon.h.0 as isize;
                    }
                    est.hora.clear();
                    est.atualizar_relogio();
                    ilha.sujo = true;
                }
                Ev::Aviso(AVISO_SOM) => {
                    est.som = serv.audio.nivel();
                    ilha.sujo = true;
                }
                Ev::Aviso(AVISO_SAIDA_SOM) => {
                    serv.audio.religar();
                    est.som = serv.audio.nivel();
                    ilha.saida_mudou(&serv);
                }
                Ev::Aviso(AVISO_ABRIR_AJUSTES) => {
                    if ilha.painel != Some(Painel::Ajustes) {
                        ilha.abrir(Painel::Ajustes, &est, &serv);
                    }
                }
                Ev::Aviso(AVISO_NOVIDADE) => {
                    while let Ok(n) = novas.try_recv() {
                        match n {
                            Nova::Midia(m) => {
                                let outra = m.ativa && (m.titulo != est.midia.titulo || m.artista != est.midia.artista);
                                est.midia = m;
                                if outra {
                                    ilha.trocou_musica();
                                }
                            }
                            Nova::Rede(r) => est.rede = r,
                            Nova::Radios { wifi, bluetooth } => (est.wifi, est.bluetooth) = (wifi, bluetooth),
                            Nova::Brilho(b) => est.brilho = b,
                        }
                        ilha.sujo = true;
                    }
                }
                Ev::Encerrar => break 'laco,
                _ => {}
            }
        }

        if conferir {
            conferir = false;
            let cheia = janelas_abertas::tela_cheia(mon.tudo);
            if ilha.cam.visivel() == cheia {
                if cheia {
                    ilha.fechar();
                }
                ilha.cam.mostrar(!cheia);
                ilha.sujo = true;
            }
            let c = !cheia && est.cfg.recolher && janelas_abertas::cobrem(ilha.lugar(&mon));
            if c != ilha.coberta {
                ilha.coberta = c;
                ilha.sujo = true;
            }
        }

        if ilha.painel.is_some() != ouvindo {
            ouvindo = !ouvindo;
            janela::ouvir_cliques(central, ouvindo);
        }

        // o relógio rápido só existe enquanto alguém precisa dele
        let quer = ilha.precisa_batida(&est);
        if quer != batendo {
            batendo = quer;
            unsafe {
                if quer {
                    SetTimer(Some(central), BATIDA, 50, None);
                } else {
                    let _ = KillTimer(Some(central), BATIDA);
                }
            }
        }

        if ilha.cam.visivel() && (mexendo || ilha.sujo) {
            let agora = Instant::now();
            let dt = if mexendo { agora.duration_since(antes).as_secs_f32().min(0.05) } else { 0.016 };
            antes = agora;
            mexendo = ilha.quadro(&est, &tipos, &mon, dt);
            if mexendo {
                unsafe {
                    let _ = DwmFlush();
                }
                // sem o compositor (sessão remota), espera por conta própria
                let gasto = agora.elapsed();
                if gasto < Duration::from_millis(3) {
                    std::thread::sleep(Duration::from_millis(8) - gasto);
                }
                continue;
            }
        }
        mexendo = false;
        unsafe {
            let _ = WaitMessage();
        }
    }

    unsafe {
        for g in ganchos {
            let _ = UnhookWinEvent(g);
        }
    }
    est.cfg.salvar();
    log!("cais fechou");
    Ok(())
}

#[cfg(feature = "demo")]
mod demo;
