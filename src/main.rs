//! Cais: ilha e dock para o Windows 11, leves, em Rust.
#![windows_subsystem = "windows"]

mod anim;
mod apps;
mod arquivos;
mod audio;
mod bandeja;
mod barra_windows;
mod baterias;
mod bloqueio;
mod bluetooth;
mod botoes;
mod busca;
mod campo;
mod canto;
mod casca;
mod claude;
mod composicao;
mod config;
mod cristal;
mod cursor;
mod dialogo;
mod dock;
mod expediente;
mod formas;
mod gesto;
mod grafico;
mod icones;
mod icones_dados;
mod ilha;
mod imagens;
mod inicio;
mod janela;
mod janelas_abertas;
mod mare;
mod mascote;
mod medidores;
mod menu;
mod menu_janela;
mod json;
mod luz;
mod mesa;
mod mesas;
mod midia;
mod musica;
mod notas;
mod numeros;
mod olho;
mod ponte;
mod registro;
mod sistema;
mod sons;
mod tamanhos;
mod tarefas;
mod teclado;
mod texto;
mod tocador;
mod trabalho;
mod travessuras;
mod troca;
mod ui;
mod vidro;
mod visao;
mod vitrine;
mod zap;
mod widget;
mod wifi;

#[cfg(feature = "demo")]
mod demo;

use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::audio::Audio;
use crate::casca::Pedido;
use crate::config::{Config, CorCursor, Esconder, Lado};
use crate::dock::{Dock, Gesto, Tipo};
use crate::icones::Ico;
use crate::ilha::{Ilha, Painel};
use crate::janela::*;
use crate::menu::{Linha, Menu, M};
use crate::midia::Midia;
use crate::sons::Quando;
use crate::widget::{Qual, Toque};
use crate::sistema::Bateria;
use crate::texto::Tipos;
use crate::trabalho::{Avisa, Nova, Rede, Tarefa};

/// Uma vez por segundo: relógio e conferências baratas.
const PULSO: usize = 1;
/// Vinte vezes por segundo, só enquanto algo se mexe sozinho (música, avisos).
const BATIDA: usize = 2;
/// Uma vez só, pouco depois de uma janela abrir ou fechar.
const LISTA: usize = 3;
/// Uma vez só, depois de uma janela deixar de estar maximizada: pode ser um vídeo indo para a tela
/// cheia, que não faz barulho.
const RESTAUROU: usize = 4;
/// Uma janela de Abrir ou Salvar ainda está se montando: olhar de novo.
const ESCOLHA: usize = 61;

/// Teclas de volume do teclado, com e sem Shift, Ctrl ou Alt apertados junto.
/// Ctrl+Shift+Espaço, para falar com o assistente.
const ATALHO_IA: u32 = 900;
/// Ctrl+Alt+L, para bloquear com a tela do Cais.
const ATALHO_MARE: u32 = 901;
const TECLAS_SOM: [VIRTUAL_KEY; 3] = [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE];
const JUNTO: [HOT_KEY_MODIFIERS; 4] = [HOT_KEY_MODIFIERS(0), MOD_SHIFT, MOD_CONTROL, MOD_ALT];

/// Tudo o que aparece na tela, num lugar só.
pub struct Estado {
    /// A câmera que vê o gesto de recolher o aviso.
    gesto: gesto::Estado,
    zap: zap::Estado,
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
    /// Um ajuste da dock acabou de mudar.
    pub dock_mudou: bool,
    pub bandeja: Vec<bandeja::Icone>,
    /// As notificações guardadas, a mais nova primeiro.
    pub notas: Vec<notas::Nota>,
    /// O "Não incomodar" do Windows está ligado.
    pub quieto: bool,
    /// Quantos aparelhos estão contando a bateria.
    pub baterias: usize,
    pub cargas: Vec<baterias::Carga>,
    /// O fim da chave da API, quando há uma guardada.
    pub ia_chave: Option<String>,
    /// A pessoa acabou de responder se o assistente pode fazer algo.
    pub ia_permitiu: Option<bool>,
    /// Pediram a tela de bloqueio: de verdade, ou (`false`) só para ver como ela é.
    pub pede_mare: Option<bool>,
    /// O Windows não deixou trocar a imagem da tela de bloqueio dele.
    pub foto_recusada: bool,
    /// O que o Claude está fazendo neste PC, e o ícone do app dele, o mesmo que a dock mostra.
    pub claude: Option<expediente::Obra>,
    pub claude_icone: Option<Arc<imagens::Icone>>,
    /// Pediram para abrir o app dele, ou para ver como ele avisa.
    pub abre_claude: bool,
    pub ver_claude: bool,
}

impl Estado {
    fn novo() -> Estado {
        let mut e = Estado {
            gesto: Default::default(),
            zap: zap::Estado { mudou: true, ..Default::default() },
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
            dock_mudou: false,
            bandeja: vec![],
            notas: vec![],
            quieto: false,
            baterias: 0,
            cargas: vec![],
            ia_chave: claude::fim_da_chave(),
            ia_permitiu: None,
            pede_mare: None,
            foto_recusada: false,
            claude: None,
            claude_icone: None,
            abre_claude: false,
            ver_claude: false,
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
    pub casca: Sender<Pedido>,
    mesa: std::cell::OnceCell<Sender<mesa::Pedido>>,
    olho: std::cell::OnceCell<Sender<olho::Pedido>>,
    notas: std::cell::OnceCell<Option<Sender<notas::Pedido>>>,
    claude: std::cell::OnceCell<claude::Linha>,
    avisa: Avisa,
}

impl Servicos {
    /// Pede algo sobre o volume dos programas. O fio que cuida disso nasce aqui, na primeira vez.
    pub fn mesa(&self, p: mesa::Pedido) {
        let _ = self.mesa.get_or_init(|| mesa::iniciar(self.avisa.clone())).send(p);
    }

    /// Pede uma cópia de um pedaço da tela. O fio que faz isso nasce no primeiro pedido.
    pub fn olhar(&self, p: olho::Pedido) {
        let _ = self.olho.get_or_init(|| olho::iniciar(self.avisa.clone())).send(p);
    }

    /// O fio que lê as notificações. Nasce na primeira vez em que alguém precisa dele.
    fn ler_notas(&self) -> Option<&Sender<notas::Pedido>> {
        self.notas.get_or_init(|| notas::iniciar(self.avisa.clone())).as_ref()
    }

    /// A conversa com o Claude. O fio dela nasce na primeira pergunta.
    fn linha_do_claude(&self) -> &claude::Linha {
        self.claude.get_or_init(|| claude::iniciar(self.avisa.clone(), tarefas::ferramentas()))
    }

    pub fn claude(&self, p: claude::Pedido) {
        self.linha_do_claude().mandar(p);
    }

    pub fn perguntar_ao_claude(&self, texto: String, sistema: String) {
        self.linha_do_claude().perguntar(texto, sistema);
    }

    pub fn recado_ao_claude(&self) -> Sender<claude::Pedido> {
        self.linha_do_claude().recado()
    }

    pub fn parar_claude(&self) {
        self.linha_do_claude().parar();
    }

    pub fn notas(&self, p: notas::Pedido) {
        // as do WhatsApp do Cais não passaram pelo Windows
        if let notas::Pedido::Abrir(n) | notas::Pedido::Tirar(n) = &p {
            if zap::de_qual(n).is_some() {
                return;
            }
        }
        if let Some(tx) = self.ler_notas() {
            let _ = tx.send(p);
        }
    }
}

/// A janela escolhida no Alt+Tab vem para a frente.
fn escolheu_janela(h: HWND) {
    sons::tocar(Quando::Escolher);
    apps::trazer(h);
}

/// A qual parte do farolzinho uma janela pertence.
fn parte_do_faro(f: &mut Option<mascote::Mascote>, h: HWND) -> Option<(&mut mascote::Mascote, mascote::Parte)> {
    let f = f.as_mut()?;
    let p = f.dono(h)?;
    Some((f, p))
}

unsafe extern "system" fn janelas_mudaram(_: HWINEVENTHOOK, e: u32, h: HWND, o: i32, f: i32, _: u32, _: u32) {
    match e {
        EVENT_SYSTEM_MOVESIZESTART => janela::anotar(Ev::Arrasto(Some(h))),
        EVENT_SYSTEM_MOVESIZEEND => {
            janela::anotar(Ev::Arrasto(None));
            janela::anotar(Ev::JanelasMudaram);
        }
        // só a janela em si; botões e textos de dentro dela também avisam que andaram
        EVENT_OBJECT_LOCATIONCHANGE if o != 0 || f != 0 || unsafe { GetForegroundWindow() } != h => {}
        _ => janela::anotar(Ev::JanelasMudaram),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|m| m == "--arquivos") {
        return arquivos::abrir(args.get(2).map(|s| s.as_str()), args.get(3).map(|s| s.as_str()));
    }
    if args.get(1).is_some_and(|m| m == "--zap") {
        return zap::servir();
    }
    if args.get(1).is_some_and(|m| m == "--claude") {
        return ponte::servir();
    }
    if let (Some(m), Some(h)) = (args.get(1), args.get(2)) {
        if m == "--escolher" {
            return arquivos::escolher(h.parse().unwrap_or(0));
        }
    }
    if args.get(1).is_some_and(|m| m == "--uso-claude") {
        return medidores::uso_do_claude();
    }
    if args.get(1).is_some_and(|m| m == "--areas") {
        std::process::exit(mesas::ajudar());
    }
    if args.get(1).is_some_and(|m| m == "--mare") {
        std::process::exit(bloqueio::rodar(&args[2..]));
    }
    if let [_, modo, pid] = &args[..] {
        if modo == "--vigia" {
            return barra_windows::vigiar(pid.parse().unwrap_or(0));
        }
        if modo == "--troca" {
            // a versão anterior está saindo; esta entra quando ela terminar
            unsafe {
                if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid.parse().unwrap_or(0)) {
                    WaitForSingleObject(p, 8000);
                    let _ = CloseHandle(p);
                }
            }
        }
    }
    if let [_, modo, lado] = &args[..] {
        if modo == "--vitrine" || modo == "--procurar" {
            return vitrine::ajudante(modo, lado.parse().unwrap_or(52));
        }
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // um Cais por vez
        let unico = CreateMutexW(None, false, w!("Local\\CaisUnico"));
        if unico.is_err() || GetLastError() == ERROR_ALREADY_EXISTS {
            let Ok(h) = FindWindowW(w!("CaisCentral"), None) else { return };
            let eu = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            if apps::programa_da(h).eq_ignore_ascii_case(&eu) {
                // o mesmo arquivo de novo: mostra os ajustes do que já está aberto
                let _ = PostMessageW(Some(h), AVISO_ABRIR_AJUSTES, WPARAM(0), LPARAM(0));
                return;
            }
            // outro arquivo é uma versão nova: a antiga sai e esta entra no lugar
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let antigo = OpenProcess(PROCESS_SYNCHRONIZE, false, pid);
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            if let Ok(p) = antigo {
                if WaitForSingleObject(p, 6000) != WAIT_OBJECT_0 {
                    return;
                }
                let _ = CloseHandle(p);
            }
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
    registro::abrir("cais.log");
    std::panic::set_hook(Box::new(|p| log!("parou: {p}")));
    log!("cais {} abriu", env!("CARGO_PKG_VERSION"));
    registro::detalhar(|| {
        let v = notas::do_registro(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber");
        format!("cais {} no Windows {}", env!("CARGO_PKG_VERSION"), v.unwrap_or_default())
    });
    match Cais::novo() {
        Ok(mut c) => c.rodar(),
        Err(e) => log!("não abriu: {e}"),
    }
    log!("cais fechou");
}

/// Uma versão nova deixada na pasta do programa, com o nome `Cais-novo.exe`, entra no lugar desta
/// sem precisar fechar nada à mão. Devolve `true` quando ela já foi aberta.
fn trocar_versao() -> bool {
    let Ok(eu) = std::env::current_exe() else { return false };
    let nova = eu.with_file_name("Cais-novo.exe");
    let Ok(m) = std::fs::metadata(&nova) else { return false };
    let idade = m.modified().ok().and_then(|t| t.elapsed().ok()).unwrap_or_default();
    // ainda pode estar sendo copiada
    if idade < Duration::from_secs(3) || m.len() < 100_000 {
        return false;
    }
    let velha = nome_para_a_velha(&eu);
    if let Err(e) = std::fs::rename(&eu, &velha) {
        log!("versão nova: {e}");
        return false;
    }
    let abriu = std::fs::rename(&nova, &eu).and_then(|_| {
        std::process::Command::new(&eu).args(["--troca", &std::process::id().to_string()]).spawn()
    });
    if let Err(e) = &abriu {
        log!("versão nova: {e}");
        let _ = std::fs::rename(&eu, &nova);
        let _ = std::fs::rename(&velha, &eu);
    }
    abriu.is_ok()
}

/// Um nome livre para guardar a versão que está saindo. Uma janela de Arquivos aberta desde antes da
/// última troca ainda segura o arquivo da versão dela, e esse não dá para apagar.
fn nome_para_a_velha(eu: &std::path::Path) -> std::path::PathBuf {
    apagar_velhas(eu);
    let nomes = std::iter::once("Cais-velho.exe".to_string()).chain((2..).map(|n| format!("Cais-velho-{n}.exe")));
    nomes.map(|n| eu.with_file_name(n)).find(|p| !p.exists()).unwrap()
}

/// Apaga as versões anteriores que ninguém mais usa.
fn apagar_velhas(eu: &std::path::Path) {
    for a in eu.parent().and_then(|p| std::fs::read_dir(p).ok()).into_iter().flatten().flatten() {
        if a.file_name().to_string_lossy().starts_with("Cais-velho") {
            let _ = std::fs::remove_file(a.path());
        }
    }
}

/// A tela de bloqueio do Cais, que roda em outro processo.
struct Mare {
    pid: u32,
    desde: Instant,
    /// De verdade, e não só para olhar.
    tranca: bool,
    /// Já cobriu a tela.
    cobriu: bool,
    saindo: bool,
    /// Quantas conferidas seguidas ela não respondeu.
    travada: u32,
}

impl Mare {
    /// Desiste dela, e o Windows assume. Ninguém pode ficar preso atrás de uma tela que travou.
    fn encerrar(&mut self) {
        self.cobriu = true;
        if self.tranca {
            sistema::bloquear();
        }
        unsafe {
            if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, self.pid) {
                let _ = TerminateProcess(p, 0);
                let _ = CloseHandle(p);
            }
        }
    }
}

struct Cais {
    central: HWND,
    tipos: Tipos,
    est: Estado,
    mon: Monitor,
    /// A mesma tela, sem o lado em que a dock mora.
    area: Monitor,
    serv: Servicos,
    novas: Receiver<Nova>,
    ilha: Ilha,
    dock: Dock,
    menu: Menu,
    inicio: inicio::Inicio,
    troca: troca::Troca,
    /// Há quantas batidas o Alt está solto com a troca aberta.
    sem_alt: u32,
    /// Fio que cuida da tecla Windows, quando ligado.
    tecla_inicio: Option<u32>,
    botoes: botoes::Botoes,
    cursor: Option<cursor::Cursor>,
    /// Já há um vigia esperando este processo.
    vigia: bool,
    janelas: apps::Janelas,
    /// Como a barra do Windows estava antes de ser escondida.
    barra: Option<u32>,
    /// O pedaço da tela que o Windows guarda para a dock, para as janelas maximizadas não entrarem.
    reservado: (Lado, i32),
    conferir: bool,
    segundos: u32,
    avisa: Avisa,
    /// Fio que ouve a bandeja, quando ligado.
    ouve_bandeja: Option<u32>,
    /// A própria bandeja provoca um aviso de "barra nova": este não conta.
    ignora_barra_ate: Instant,
    /// A janela da frente e o aviso de movimento dela.
    seguida: (HWND, HWINEVENTHOOK),
    /// Quem faz os vidros. Fica sempre aberta: abrir e fechar custa mais que manter.
    oficina: Option<cristal::Oficina>,
    /// Jeito de fazer o vidro que serve neste computador, e se já foi conferido na tela.
    modo_vidro: (cristal::Modo, bool),
    /// As teclas de volume estão com o Cais.
    teclas_som: bool,
    /// O aviso do Windows no canto da tela, fora de vista enquanto a ilha faz o papel dele.
    canto: canto::Canto,
    widgets: widget::Widgets,
    /// Fio que lê as baterias, enquanto o widget está ligado.
    baterias: Option<Sender<()>>,
    /// O último minuto que os widgets mostraram.
    minuto: u16,
    /// Tarefas do assistente esperando um sim.
    ia_espera: std::collections::VecDeque<tarefas::Espera>,
    /// Ele já leu, nesta resposta, algo que outra pessoa pode ter escrito: títulos, nomes ou a tela.
    ia_leu: bool,
    lembretes: Vec<(Instant, String)>,
    /// As janelas de Abrir e Salvar já resolvidas, e a que ainda está se montando, com as tentativas.
    escolhas: Vec<HWND>,
    escolha: (HWND, u32),
    /// O Windows não avisa quando a janela é do próprio Cais: até aqui, ele fica olhando.
    escolha_ate: Instant,
    /// O painel dos anéis, quando a pessoa quer ele na tela.
    medidores: Option<medidores::Medidores>,
    /// A barra de música, quando a pessoa quer ela na tela.
    musica: Option<musica::Musica>,
    /// A câmera, só enquanto há um aviso na tela ou um teste. E quando deixou de haver.
    camera: Option<gesto::Camera>,
    zap: Option<zap::Zap>,
    zap_vez: u32,
    camera_sobra: Option<Instant>,
    camera_vez: u32,
    /// O farolzinho, quando a pessoa quer ele na tela.
    faro: Option<mascote::Mascote>,
    /// De quais aparelhos ele já avisou que a bateria está no fim.
    faro_avisou: Vec<String>,
    /// O atalho do assistente está registrado.
    atalho_ia: bool,
    mare: Option<Mare>,
    atalho_mare: bool,
    /// O que já foi pedido sobre a foto na tela de bloqueio do Windows.
    foto: Option<bool>,
    ouvido: Ouvido,
    visao: visao::Visao,
    /// O Windows daqui não deixa montar a visão geral: o Windows+Tab fica com ele.
    sem_visao: bool,
    expediente: expediente::Expediente,
    luz: luz::Luz,
    /// O que está mudando nas áreas de trabalho, com a visão geral na frente.
    mudanca: Option<mesas::Mudanca>,
    ajudante: Option<mesas::Ajudante>,
    /// O que abrir para chegar ao app do Claude, quando ele não está na dock.
    app_do_claude: Option<String>,
}

/// O que estava aberto na volta anterior, e a janela da frente. O que mudou faz barulho.
struct Ouvido {
    visao: bool,
    painel: bool,
    inicio: bool,
    conversa: bool,
    /// A janela marcada no Alt+Tab, e no Windows+Tab.
    marcada: (Option<usize>, Option<HWND>),
    janela: HWND,
    maximizada: bool,
    minimizada: bool,
    /// Quando ela veio para a frente. Muitas se ajeitam sozinhas ao abrir.
    desde: Instant,
}

impl Cais {
    fn novo() -> Result<Cais> {
        for c in [w!("CaisCentral"), w!("CaisIlha"), w!("CaisDock"), w!("CaisBorda"), w!("CaisMenu"), w!("CaisInicio"), w!("CaisTroca"), w!("CaisWidget"), w!("CaisFaro"), musica::CLASSE, cristal::CLASSE, botoes::CLASSE, visao::CLASSE, luz::CLASSE, medidores::CLASSE] {
            janela::registrar_classe(c);
        }
        let central = janela::criar_central(w!("CaisCentral"))?;
        let tipos = Tipos::novo()?;
        let (avisa, novas) = Avisa::novo(central);
        let mut est = Estado::novo();
        let mon = Monitor::principal();
        est.monitor = mon.h.0 as isize;
        log!("tela {:?} livre {:?} escala {}", mon.tudo, mon.livre, mon.escala);
        let serv = Servicos {
            audio: Audio::novo(central),
            midia: midia::iniciar(avisa.clone()),
            trabalho: trabalho::iniciar(avisa.clone()),
            casca: casca::iniciar(avisa.clone()),
            mesa: Default::default(),
            olho: Default::default(),
            notas: Default::default(),
            claude: Default::default(),
            avisa: avisa.clone(),
        };
        est.som = serv.audio.nivel();
        for t in [Tarefa::Rede, Tarefa::Radios, Tarefa::LerBrilho(est.monitor)] {
            let _ = serv.trabalho.send(t);
        }
        let _ = serv.casca.send(Pedido::Vidro(mon.tudo));
        let _ = serv.casca.send(Pedido::Lixeira);
        if !est.cfg.importou {
            est.cfg.fixados = apps::importar();
            est.cfg.importou = true;
            est.cfg.salvar();
            log!("{} apps vieram da barra do Windows", est.cfg.fixados.len());
        }
        Ok(Cais {
            central,
            tipos,
            est,
            mon,
            area: mon,
            serv,
            novas,
            ilha: Ilha::nova(Camada::nova(w!("CaisIlha"), w!("Cais - ilha"))?),
            dock: Dock::nova(
                Camada::nova(w!("CaisDock"), w!("Cais - dock"))?,
                Camada::nova(w!("CaisBorda"), w!("Cais - borda"))?,
            ),
            menu: Menu::novo(Camada::nova(w!("CaisMenu"), w!("Cais - menu"))?),
            inicio: inicio::Inicio::novo(Camada::nova(w!("CaisInicio"), w!("Cais - iniciar"))?, avisa.clone()),
            troca: troca::Troca::nova(Camada::nova(w!("CaisTroca"), w!("Cais - troca"))?),
            sem_alt: 0,
            tecla_inicio: None,
            botoes: Default::default(),
            cursor: None,
            vigia: false,
            janelas: Default::default(),
            barra: None,
            reservado: (Lado::Baixo, 0),
            conferir: true,
            segundos: 0,
            avisa,
            ouve_bandeja: None,
            ignora_barra_ate: Instant::now(),
            oficina: cristal::Oficina::nova().inspect_err(|e| log!("sem vidro de verdade: {e}")).ok(),
            modo_vidro: (cristal::Modo::Compositor, false),
            seguida: Default::default(),
            teclas_som: false,
            canto: Default::default(),
            widgets: widget::Widgets::novos(|q| {
                Camada::da_mesa(
                    w!("CaisWidget"),
                    match q {
                        Qual::Bateria => w!("Cais - bateria"),
                        Qual::Relogio => w!("Cais - relogio"),
                        Qual::Calendario => w!("Cais - calendario"),
                        Qual::Musica => w!("Cais - musica"),
                    },
                )
            })?,
            baterias: None,
            minuto: 99,
            ia_espera: Default::default(),
            ia_leu: false,
            lembretes: vec![],
            escolhas: vec![],
            escolha: (HWND::default(), 0),
            escolha_ate: Instant::now(),
            medidores: None,
            musica: None,
            camera: None,
            zap: None,
            zap_vez: 0,
            camera_sobra: None,
            camera_vez: 0,
            faro: None,
            faro_avisou: vec![],
            atalho_ia: false,
            mare: None,
            atalho_mare: false,
            foto: None,
            visao: visao::Visao::nova(),
            sem_visao: false,
            expediente: expediente::Expediente::novo(),
            luz: luz::Luz::default(),
            mudanca: None,
            ajudante: None,
            app_do_claude: None,
            ouvido: Ouvido { visao: false, painel: false, inicio: false, conversa: false, marcada: (None, None), janela: HWND::default(), maximizada: false, minimizada: false, desde: Instant::now() },
        })
    }

    /// Liga o vidro de verdade quando o Windows está com os efeitos de transparência ligados.
    fn rever_vidro(&mut self) {
        let quer = self.est.cfg.dock && self.est.cfg.dock_vidro && sistema::transparencia();
        if quer != self.dock.cristal.is_some() {
            self.dock.cristal = if quer { self.novo_vidro(w!("Cais - vidro")) } else { None };
            self.dock.sujo = true;
        }
    }

    fn novo_vidro(&mut self, titulo: PCWSTR) -> Option<cristal::Cristal> {
        let o = self.oficina.as_ref()?;
        while self.modo_vidro.0 != cristal::Modo::Nenhum {
            match cristal::Cristal::novo(o, titulo, self.modo_vidro.0) {
                Ok(c) => return Some(c),
                Err(e) => {
                    log!("vidro {:?}: {e}", self.modo_vidro.0);
                    self.modo_vidro = (self.modo_vidro.0.seguinte(), false);
                }
            }
        }
        None
    }

    /// Uma vez só: olha se o vidro saiu mesmo transparente; se não, tenta o outro jeito.
    fn conferir_vidro(&mut self) {
        if self.modo_vidro.1 {
            return;
        }
        let (tinta, forca) = dock::tinta_do_vidro(self.est.escuro);
        let brilho = ((tinta & 255) as f32 * forca) as u32;
        let Some(ok) = self.dock.cristal.as_ref().and_then(|c| c.funciona(brilho)) else { return };
        log!("vidro {:?}: {}", self.modo_vidro.0, if ok { "funciona" } else { "saiu preto" });
        if ok {
            self.modo_vidro.1 = true;
            return;
        }
        self.modo_vidro.0 = self.modo_vidro.0.seguinte();
        self.dock.cristal = self.novo_vidro(w!("Cais - vidro"));
        self.dock.sujo = true;
        // o da barra de música foi feito do mesmo jeito que não serviu
        if let Some(m) = &mut self.musica {
            m.cristal = None;
        }
        self.rever_musica();
    }

    /// Onde o menu Iniciar se apoia: encostado na dock, ou perto do pé da tela sem ela.
    fn apoio_inicio(&self) -> inicio::Apoio {
        use inicio::Apoio;
        let vao = (12.0 * self.mon.escala) as i32;
        let r = self.dock.lugar(&self.mon, &self.est.cfg);
        match self.est.cfg.dock_lado {
            _ if !self.est.cfg.dock => Apoio::Chao(self.mon.livre.bottom - vao),
            Lado::Baixo => Apoio::Chao(r.top - vao),
            Lado::Esquerda => Apoio::Esquerda(r.right + vao),
            Lado::Direita => Apoio::Direita(r.left - vao),
        }
    }

    /// Os widgets e o Faro abrem espaço para a dock quando ela mora em um dos lados.
    fn rever_area(&mut self) {
        let (mut m, c) = (self.mon, &self.est.cfg);
        let l = (dock::grossura(c.dock_tam) * m.escala) as i32;
        match c.dock_lado {
            Lado::Esquerda if c.dock && c.dock_modo != Esconder::Sempre => m.livre.left = m.livre.left.max(m.tudo.left + l),
            Lado::Direita if c.dock && c.dock_modo != Esconder::Sempre => m.livre.right = m.livre.right.min(m.tudo.right - l),
            _ => {}
        }
        if m != self.area {
            self.area = m;
            self.widgets.sujar_todos();
            if let Some(f) = &mut self.faro {
                f.mudou();
            }
        }
    }

    fn alternar_inicio(&mut self) {
        if !self.est.cfg.inicio {
            return janela::teclas(&[VK_LWIN]);
        }
        if self.inicio.aberto {
            return self.fechar_inicio();
        }
        self.ilha.fechar();
        self.menu.fechar();
        if self.est.cfg.dock_vidro && sistema::transparencia() {
            self.inicio.cristal = self.novo_vidro(w!("Cais - vidro do iniciar"));
        }
        self.inicio.abrir(&self.mon);
        self.inicio.cam.mostrar(true);
        self.inicio.cam.para_cima();
        self.inicio.cam.focar(true);
    }

    /// Alt+Tab e as teclas que valem com o Alt apertado.
    fn trocar(&mut self, m: u32) {
        use troca::Passo;
        if !self.troca.aberta {
            if !matches!(m, janela::AVISO_TROCA | janela::AVISO_TROCA_VOLTA) {
                return;
            }
            self.fechar_inicio();
            self.ilha.fechar();
            self.menu.fechar();
            self.visao.largar();
            let frente = unsafe { GetForegroundWindow() };
            let v = self.janelas.por_uso(frente);
            let v = self.com_nome_e_icone(v);
            self.sem_alt = 0;
            return self.troca.abrir(v, frente, m == janela::AVISO_TROCA_VOLTA, self.est.cfg.troca_jeito, &self.mon);
        }
        match m {
            janela::AVISO_TROCA => self.troca.andar(Passo::Proxima),
            janela::AVISO_TROCA_VOLTA => self.troca.andar(Passo::Anterior),
            janela::AVISO_TROCA_ACIMA => self.troca.andar(Passo::Acima),
            janela::AVISO_TROCA_ABAIXO => self.troca.andar(Passo::Abaixo),
            janela::AVISO_TROCA_FECHA => self.troca.escolhida().into_iter().for_each(apps::fechar),
            janela::AVISO_TROCA_FIM => self.troca.escolher().into_iter().for_each(escolheu_janela),
            _ => self.troca.fechar(),
        }
    }

    /// As janelas com o que a dock sabe do app de cada uma.
    fn com_nome_e_icone(&mut self, v: Vec<(HWND, apps::Quem)>) -> Vec<troca::Janela> {
        self.dock.atualizar_se_mudou(v.clone(), &self.serv);
        v.into_iter()
            .map(|(h, q)| {
                let i = self.dock.itens.iter().find(|i| i.janelas.contains(&h));
                troca::Janela { h, nome: i.map_or_else(|| apps::arquivo_de(&q.exe).into(), |i| i.nome.clone()), icone: i.and_then(|i| i.icone.clone()) }
            })
            .collect()
    }

    /// Windows+Tab: espalha as janelas pela tela, ou devolve cada uma ao lugar.
    fn alternar_visao(&mut self) {
        if self.visao.aberta() {
            return self.visao.fechar(None);
        }
        self.visao.largar();
        self.fechar_inicio();
        self.ilha.fechar();
        self.menu.fechar();
        self.troca.fechar();
        self.montar_visao(false);
    }

    /// Com `ja`, as janelas aparecem espalhadas de uma vez, no lugar da visão que estava aberta.
    fn montar_visao(&mut self, ja: bool) {
        let desde = Instant::now();
        // na ordem da tela, da de cima para a de baixo
        let v = self.janelas.abertas();
        let v = self.com_nome_e_icone(v);
        let n = v.len();
        let mesas = mesas::listar();
        let outras = mesas::janelas_das_outras(&mesas.0, mesas.1);
        let c = &self.est.cfg;
        let l = dock::grossura(c.dock_tam) * self.mon.escala;
        let b = match c.dock_lado {
            _ if !c.dock || c.dock_modo == Esconder::Sempre => Default::default(),
            Lado::Baixo => visao::Beiradas { pe: l, ..Default::default() },
            Lado::Esquerda => visao::Beiradas { esquerda: l, ..Default::default() },
            Lado::Direita => visao::Beiradas { direita: l, ..Default::default() },
        };
        match self.visao.abrir(v, mesas, &outras, self.dock.vidro.clone(), &self.mon, self.est.acento, !c.botoes_mac, b, ja, &self.tipos) {
            Ok(()) => {
                registro::detalhar(|| format!("visão geral: {n} janelas em {} ms", desde.elapsed().as_millis()));
                // a ilha e a dock aparecem por cima, como no Mac
                (self.conferir, self.ilha.sujo, self.dock.sujo) = (true, true, true);
                self.ilha.cam.para_cima();
                self.dock.cam.para_cima();
            }
            Err(e) => {
                log!("sem a visão geral: {e}");
                self.visao.largar();
                self.sem_visao = true;
                teclado::VISAO.store(false, Ordering::Relaxed);
                janela::teclas(&[VK_LWIN, VK_TAB]);
            }
        }
    }

    /// O Claude começou, mudou de assunto ou terminou?
    fn conferir_claude(&mut self) {
        let agora = self.expediente.conferir();
        let est = &mut self.est;
        match (&mut est.claude, agora) {
            (None, None) => return,
            (None, Some(texto)) => {
                est.claude = Some(expediente::Obra { texto, fim: None });
                self.achar_claude();
            }
            (Some(o), Some(texto)) => {
                if o.fim.is_none() && o.texto == texto {
                    return;
                }
                (o.texto, o.fim) = (texto, None);
            }
            (Some(o), None) => match o.fim {
                None => {
                    o.fim = Some(Instant::now());
                    sons::tocar(Quando::Claude);
                }
                Some(f) if f.elapsed() > Duration::from_secs(6) => {
                    est.claude = None;
                    self.ilha.sujo = true;
                    return;
                }
                Some(_) => return,
            },
        }
        self.ilha.contar_do_claude(&self.est);
        self.rever_luz();
    }

    /// Um programa abriu a janela de Abrir ou de Salvar? A do Cais entra no lugar dela.
    fn ver_escolha(&mut self) {
        let h = unsafe { GetForegroundWindow() };
        let central = Some(self.central);
        unsafe {
            let _ = KillTimer(central, ESCOLHA);
        }
        self.escolhas.retain(|h| unsafe { IsWindow(Some(*h)) }.as_bool());
        if !self.est.cfg.escolher || self.escolhas.contains(&h) || janelas_abertas::classe(h) != "#32770" {
            if Instant::now() < self.escolha_ate && !self.escolhas.contains(&h) {
                unsafe {
                    SetTimer(central, ESCOLHA, 60, None);
                }
            }
            return;
        }
        let mut p = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
        // as que o próprio Cais abre ficam como são
        let nossa = apps::arquivo_de(&apps::processo(p).exe).eq_ignore_ascii_case("cais.exe") && !apps::titulo(h).starts_with("Cais: ");
        if nossa || dialogo::reconhecer(h).is_none() {
            // ela vem para a frente antes de ter tudo dentro, até o título
            self.escolha = (h, if self.escolha.0 == h { self.escolha.1 + 1 } else { 0 });
            if self.escolha.1 < 40 {
                unsafe {
                    SetTimer(central, ESCOLHA, 40, None);
                }
                return;
            }
        }
        self.escolhas.push(h);
        if nossa || self.escolha == (h, 40) {
            return;
        }
        let Ok(eu) = std::env::current_exe() else { return };
        if !dialogo::esconder(h, true) {
            dialogo::esconder(h, false);
            return;
        }
        match std::process::Command::new(eu).args(["--escolher", &(h.0 as isize).to_string()]).spawn() {
            Ok(mut f) => {
                unsafe {
                    let _ = AllowSetForegroundWindow(f.id());
                }
                // aconteça o que acontecer com ela, a do Windows não pode ficar invisível
                let h = h.0 as isize;
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(4));
                    if matches!(f.try_wait(), Ok(None)) && !dialogo::substituida(HWND(h as *mut _)) {
                        log!("escolher: a do Cais não apareceu");
                        let _ = f.kill();
                    }
                    let _ = f.wait();
                    dialogo::esconder(HWND(h as *mut _), false);
                });
            }
            Err(e) => {
                log!("escolher: {e}");
                dialogo::esconder(h, false);
            }
        }
    }

    /// Abre ou fecha a janela do WhatsApp conforme a pessoa quer.
    fn rever_zap(&mut self) {
        let z = &mut self.est.zap;
        let c = &self.est.cfg;
        if std::mem::take(&mut z.apagar) {
            (self.est.cfg.zap, z.numero, z.recado) = (false, 0, String::new());
            self.est.cfg.salvar();
            self.est.notas.retain(|n| zap::de_qual(n).is_none());
            self.ilha.sujo = true;
            match self.zap.take() {
                Some(j) => j.apagar(self.avisa.clone()),
                None => {
                    let a = self.avisa.clone();
                    std::thread::spawn(move || zap::limpar(a));
                }
            }
            return;
        }
        let (mudou, abrir, clicou) = (std::mem::take(&mut z.mudou), std::mem::take(&mut z.abrir), z.clicou.take());
        if !c.zap {
            if self.zap.take().is_some() {
                z.numero = 0;
                self.ilha.sujo = true;
            }
            return;
        }
        if z.icone.is_none() {
            z.icone = zap::desenho(144).and_then(imagens::Icone::novo).map(Arc::new);
        }
        // sozinha, ela só abre para quem já entrou na conta e quer os avisos
        let quer = abrir || mudou && c.zap_fundo && zap::usado();
        let nova = quer && self.zap.is_none();
        if nova {
            self.zap_vez += 1;
            match zap::Zap::ligar(self.zap_vez, self.avisa.clone()) {
                Ok(j) => {
                    self.zap = Some(j);
                    z.recado = "Abrindo...".into();
                }
                Err(e) => {
                    log!("whatsapp: {e}");
                    z.recado = "A janela do WhatsApp não abriu".into();
                }
            }
            self.ilha.sujo = true;
        }
        let Some(j) = &mut self.zap else { return };
        if nova || mudou {
            j.mandar(&format!("ilha\t{}", c.notas as u8));
            j.mandar(&format!("fica\t{}", c.zap_fundo as u8));
        }
        match clicou {
            Some(n) => j.mandar(&format!("clicou\t{n}")),
            None if abrir => j.mandar("abrir"),
            None => {}
        }
    }

    fn zap_disse(&mut self, vez: u32, d: zap::Disse) {
        if self.zap.as_ref().is_none_or(|z| z.vez != vez) {
            return;
        }
        let z = &mut self.est.zap;
        match d {
            zap::Disse::Abriu => z.recado.clear(),
            zap::Disse::Numero(n) => z.numero = n,
            zap::Disse::Falhou(t) => {
                log!("whatsapp: {t}");
                z.recado = t;
            }
            zap::Disse::Saiu => {
                // se caiu sozinha depois de um tempo aberta, volta; se cai logo, não insiste
                let caiu = self.est.cfg.zap && self.est.cfg.zap_fundo && self.zap.as_ref().is_some_and(|z| z.desde.elapsed() > Duration::from_secs(60));
                self.zap = None;
                (z.numero, z.mudou) = (0, caiu);
            }
            zap::Disse::Nota(id, titulo, texto) => {
                let n = zap::nota(id, &titulo, &texto, z.icone.clone());
                if self.mare.is_none() && self.ilha.pode_notificar(&self.est) && !notas::quieto() {
                    self.ilha.notificar(n.clone(), &self.est, &self.tipos);
                }
                self.est.notas.insert(0, n);
                self.est.notas.truncate(60);
                self.ilha.medir_notas(&mut self.est, &self.tipos, false);
            }
        }
        self.ilha.sujo = true;
    }

    /// Liga a câmera quando há o que recolher, e desliga assim que não há mais.
    fn rever_gesto(&mut self) {
        let g = &mut self.est.gesto;
        let agora = Instant::now();
        if g.teste.is_some_and(|t| t < agora) {
            g.teste = None;
            g.recado = "Não vi o gesto. Tente mais perto da câmera, com mais luz, ou aumente a sensibilidade".into();
            self.ilha.sujo = true;
        }
        let descansa = g.descansa.is_some_and(|t| t > agora);
        let aviso = self.ilha.nota_na_tela() && self.ilha.cam.visivel() && self.mare.is_none();
        let quer = self.est.cfg.gesto && (g.teste.is_some() || aviso && !descansa);
        match (quer, &self.camera) {
            (true, None) => {
                self.camera_vez += 1;
                let c = &self.est.cfg;
                self.camera = Some(gesto::ligar(c.gesto_camera.clone(), c.gesto_sensivel, self.camera_vez, self.avisa.clone()));
            }
            (true, _) => self.camera_sobra = None,
            // um aviso logo atrás do outro não faz ela piscar
            (false, Some(_)) => {
                let t = *self.camera_sobra.get_or_insert(agora);
                if !self.est.cfg.gesto || t.elapsed() > Duration::from_millis(900) {
                    (self.camera, self.camera_sobra) = (None, None);
                    self.est.gesto.ligada = false;
                    self.ilha.sujo = true;
                }
            }
            _ => {}
        }
    }

    fn camera_viu(&mut self, vez: u32, v: gesto::Viu) {
        if self.camera.as_ref().is_none_or(|c| c.vez != vez) {
            return;
        }
        let g = &mut self.est.gesto;
        match v {
            gesto::Viu::Cameras(v) => g.cameras = v,
            gesto::Viu::Ligou => {
                g.ligada = true;
                if g.teste.is_some() {
                    (g.teste, g.recado) = (Some(Instant::now() + Duration::from_secs(12)), "Câmera ligada. Jogue a mão para cima, rápido".into());
                }
                self.ilha.nota_espera();
            }
            gesto::Viu::Jogou => {
                registro::detalhar(|| format!("gesto: mão para cima, com aviso na tela: {}", self.ilha.nota_na_tela()));
                if g.teste.take().is_some() {
                    g.recado = "Peguei! Está funcionando".into();
                }
                self.ilha.nota_jogada();
            }
            gesto::Viu::Falhou(t) => {
                (g.teste, g.ligada, g.recado) = (None, false, t);
                g.descansa = Some(Instant::now() + Duration::from_secs(120));
                self.camera = None;
            }
        }
        self.ilha.sujo = true;
    }

    fn rever_musica(&mut self) {
        match (self.est.cfg.musica, self.musica.is_some()) {
            (true, false) => match musica::Musica::nova(self.avisa.clone(), self.est.cfg.musica_noite, self.est.cfg.musica_aberta) {
                Ok(m) => {
                    (self.musica, self.conferir) = (Some(m), true);
                }
                Err(e) => log!("sem a barra de música: {e}"),
            },
            // sem ela, a música dela para
            (false, true) => self.musica = None,
            _ => {}
        }
        if self.musica.is_none() {
            return;
        }
        let quer = sistema::transparencia();
        let tem = self.musica.as_ref().is_some_and(|m| m.cristal.is_some());
        let c = if quer && !tem { self.novo_vidro(w!("Cais - vidro da música")) } else { None };
        if let Some(m) = &mut self.musica {
            if quer != tem {
                m.cristal = c;
            }
            (m.vidro, m.sujo) = (self.widgets.vidro.clone(), true);
        }
    }

    fn rever_medidores(&mut self) {
        match (self.est.cfg.medidores, self.medidores.is_some()) {
            (true, false) => match medidores::Medidores::novo() {
                Ok(m) => {
                    self.medidores = Some(m);
                    self.icones_dos_medidores();
                    self.conferir = true;
                }
                Err(e) => log!("sem os medidores: {e}"),
            },
            (false, true) => self.medidores = None,
            _ => {}
        }
        if let Some(m) = &mut self.medidores {
            m.sujo = true;
        }
    }

    /// Um anel com o nome de um app que está na dock ganha o ícone dele.
    fn icones_dos_medidores(&mut self) {
        let Some(m) = &mut self.medidores else { return };
        let mut v = vec![];
        for (id, nome) in m.nomes() {
            let nome = nome.to_lowercase();
            let i = self.dock.itens.iter().find(|i| nome.chars().count() > 3 && i.nome.to_lowercase().split_whitespace().any(|p| p == nome));
            v.extend(i.and_then(|i| i.icone.clone()).map(|i| (id, i)));
        }
        if v.len() != m.icones.len() || v.iter().zip(&m.icones).any(|(a, b)| a.0 != b.0 || !Arc::ptr_eq(&a.1, &b.1)) {
            (m.icones, m.sujo) = (v, true);
        }
    }

    /// O que os medidores fazem uma vez por segundo.
    fn pulso_dos_medidores(&mut self) {
        if self.segundos % 5 == 0 {
            self.icones_dos_medidores();
        }
        let Some(m) = &mut self.medidores else { return };
        m.pulso(self.segundos % 5 == 0);
        if let Some(chave) = m.perguntar_a_openai() {
            let avisa = self.avisa.clone();
            let desde = medidores::comeco_do_mes();
            std::thread::spawn(move || avisa.mandar(Nova::OpenAi(claude::gasto_da_openai(&chave, desde))));
        }
    }

    /// A luz em volta da tela, só enquanto ele trabalha e nada ocupa a tela inteira.
    fn rever_luz(&mut self) {
        let quieta = self.dock.cheia || self.dormindo();
        let quer = self.est.cfg.claude_luz && !quieta && self.est.claude.as_ref().is_some_and(|o| o.fim.is_none());
        if quieta {
            self.luz.largar();
        } else if quer != self.luz.acesa() && self.luz.acender(quer, &self.mon) {
            // ela passa por baixo da ilha e da dock
            self.ilha.cam.para_cima();
            self.dock.cam.para_cima();
        }
    }

    /// O ícone do app do Claude: o que a dock já tem ou, se ele não estiver lá, o do programa aberto.
    fn achar_claude(&mut self) {
        if self.est.claude_icone.is_some() {
            return;
        }
        self.est.claude_icone = self.claude_na_dock().and_then(|i| i.icone.clone());
        if self.est.claude_icone.is_none() {
            if let Some(quem) = expediente::Expediente::app().map(apps::processo) {
                let _ = self.serv.casca.send(Pedido::Detalhe { chave: expediente::CHAVE, abrir: String::new(), quem, janela: 0 });
            }
        }
    }

    fn claude_na_dock(&self) -> Option<&dock::Item> {
        self.dock.itens.iter().find(|i| apps::arquivo_de(&i.quem.exe).eq_ignore_ascii_case("claude.exe"))
    }

    fn abrir_claude(&mut self) {
        match self.claude_na_dock().map(|i| (i.janelas.first().copied(), i.abrir.clone())) {
            Some((Some(h), _)) => escolheu_janela(h),
            Some((None, o)) => sistema::abrir(&o, ""),
            None => self.app_do_claude.iter().for_each(|o| sistema::abrir(o, "")),
        }
    }

    /// Faz o que foi pedido na visão geral.
    fn pediu_na_visao(&mut self, p: visao::Pedido) {
        use visao::Pedido;
        match p {
            Pedido::Nada => {}
            Pedido::Trazer(h) => {
                self.visao.fechar(Some(h));
                escolheu_janela(h);
            }
            Pedido::Fechar(h) => {
                sons::tocar(Quando::Botao);
                apps::fechar(h);
            }
            Pedido::Andar(n) => {
                sons::tocar(Quando::Escolher);
                mesas::largar_a_vez();
                self.visao.largar();
                mesas::andar(n);
            }
            Pedido::CriarMesa | Pedido::FecharMesa(_) | Pedido::Levar(..) => {
                sons::tocar(if let Pedido::Levar(..) = p { Quando::Escolher } else { Quando::Botao });
                let m = self.mudanca.get_or_insert_with(mesas::Mudanca::nova);
                match p {
                    Pedido::FecharMesa(g) => m.fechar(g),
                    Pedido::Levar(h, g) => m.levar(h, g),
                    _ => m.criar(),
                }
            }
        }
        self.conferir = true;
    }

    fn batida_da_troca(&mut self) {
        let antes = self.troca.na_tela();
        self.troca.batida(&self.mon, &self.tipos, self.dock.vidro.as_deref());
        if !antes && self.troca.na_tela() && !self.troca.em_3d() && self.est.cfg.dock_vidro && sistema::transparencia() {
            self.troca.cristal = self.novo_vidro(w!("Cais - vidro da troca"));
        }
        // o Alt pode ser solto onde ninguém vê: na tela de senha, por exemplo
        self.sem_alt = if unsafe { GetAsyncKeyState(VK_MENU.0 as i32) } < 0 { 0 } else { self.sem_alt + 1 };
        if self.sem_alt > 4 {
            self.troca.fechar();
        }
    }

    fn fechar_inicio(&mut self) {
        if self.inicio.aberto {
            self.inicio.fechar();
            self.inicio.cam.focar(false);
        }
    }

    /// Faz o que o menu Iniciar pediu.
    fn saida_inicio(&mut self, s: inicio::Saida) {
        use inicio::Saida;
        match s {
            Saida::Nada => {}
            Saida::Fechar => self.fechar_inicio(),
            Saida::Abrir(o) => {
                // o app novo precisa de licença para vir para a frente
                unsafe {
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                }
                sons::tocar(Quando::App);
                let _ = self.serv.casca.send(Pedido::Abrir(o));
                self.fechar_inicio();
            }
            Saida::MenuApp(i) => {
                let Some(a) = self.inicio.apps.get(i) else { return };
                let mut v = vec![Linha::nova("Abrir", Some(Ico::AbrirFora), M::AppAbrir(i))];
                if !a.exe.is_empty() {
                    v.push(Linha::nova("Executar como administrador", Some(Ico::Cadeado), M::AppAdmin(i)));
                }
                v.push(Linha::nova("Manter na dock", Some(Ico::Alfinete), M::AppFixar(i)));
                if !a.exe.is_empty() {
                    v.push(Linha::nova("Mostrar na pasta", Some(Ico::Pasta), M::AppPasta(i)));
                }
                v.push(Linha::Risco);
                v.push(Linha::nova("Desinstalar…", Some(Ico::Lixeira), M::AppRemover));
                self.menu_no_mouse(v);
            }
            Saida::MenuEnergia => self.menu_no_mouse(vec![
                Linha::nova("Bloquear", Some(Ico::Cadeado), M::Bloquear),
                Linha::nova("Suspender", Some(Ico::Lua), M::Suspender),
                Linha::Risco,
                Linha::nova("Reiniciar", Some(Ico::Reiniciar), M::Reiniciar),
                Linha::perigo("Desligar", Some(Ico::Energia), M::Desligar),
            ]),
        }
    }

    fn menu_no_mouse(&mut self, v: Vec<Linha>) {
        let (x, y) = janela::mouse();
        self.menu.abrir(v, (x, y + (6.0 * self.mon.escala) as i32), menu::Para::Cima, &self.tipos);
        self.menu.cam.mostrar(true);
        self.menu.cam.para_cima();
    }

    fn chamar_vigia(&mut self) {
        if !std::mem::replace(&mut self.vigia, true) {
            barra_windows::chamar_vigia();
        }
    }

    /// Liga, desliga ou ajusta o ponteiro do mouse.
    fn rever_cursor(&mut self) {
        let c = &self.est.cfg;
        if !c.cursor {
            self.cursor = None;
            return;
        }
        let (miolo, borda) = match c.cursor_cor {
            CorCursor::Preto => (0x000000, 0xFFFFFF),
            CorCursor::Branco => (0xFFFFFF, 0x1A1A1A),
            CorCursor::Destaque => (self.est.acento, 0xFFFFFF),
        };
        let a = cursor::Ajustes {
            miolo,
            borda,
            escala: cursor::tamanho_do_windows(self.mon.escala) * c.cursor_tam,
            balanco: c.cursor_balanco,
            clique: c.cursor_clique,
            beirada: c.cursor_beirada,
            sacudir: c.cursor_sacudir,
            brincar: c.cursor_brincar.then_some(c.cursor_espera),
        };
        match &self.cursor {
            Some(x) => x.ajustar(a),
            None => {
                self.chamar_vigia();
                self.cursor = Some(cursor::Cursor::novo(a));
            }
        }
    }

    /// Bloqueia o computador, com a tela do Cais ou a do Windows. Com `false`, só mostra como ela é.
    fn bloquear(&mut self, tranca: bool) {
        if tranca && !self.est.cfg.mare {
            return sistema::bloquear();
        }
        if self.mare.is_some() {
            return;
        }
        self.fechar_inicio();
        self.ilha.fechar();
        self.menu.fechar();
        self.troca.fechar();
        self.visao.largar();
        self.luz.largar();
        self.est.cfg.salvar();
        let mut filho = match bloqueio::chamar(if tranca { "tela" } else { "ver" }, self.central) {
            Ok(f) => f,
            Err(e) => {
                log!("a tela de bloqueio não abriu: {e}");
                if tranca {
                    sistema::bloquear();
                }
                return;
            }
        };
        self.mare = Some(Mare { pid: filho.id(), desde: Instant::now(), tranca, cobriu: false, saindo: false, travada: 0 });
        janela::TRANCADO.store(true, Ordering::Relaxed);
        if let Some(c) = &self.cursor {
            c.pausar(true);
        }
        // nenhum aviso do Windows pode aparecer por cima dela
        self.canto.ligar(true);
        let avisa = self.avisa.clone();
        std::thread::spawn(move || {
            let fim = filho.wait().ok().and_then(|s| s.code()).unwrap_or(1);
            avisa.mandar(Nova::Mare(fim));
        });
    }

    fn mare_acabou(&mut self, codigo: i32) {
        let Some(m) = self.mare.take() else { return };
        janela::TRANCADO.store(false, Ordering::Relaxed);
        if m.tranca && codigo != 0 {
            // caiu ou foi encerrada à força: quem tranca agora é o Windows
            log!("a tela de bloqueio parou no meio ({codigo})");
            sistema::bloquear();
        }
        self.rever_notas();
        (self.ilha.sujo, self.dock.sujo, self.conferir) = (true, true, true);
        if !m.tranca {
            // era só para ver: volta para onde a pessoa estava mexendo
            self.abrir_ajustes(false);
            self.ilha.aba = ilha::Aba::Bloqueio;
        }
    }

    /// Escondido atrás da tela de bloqueio, o Cais não desenha nada.
    fn dormindo(&self) -> bool {
        self.mare.as_ref().is_some_and(|m| m.cobriu && !m.saindo)
    }

    fn pulso_da_mare(&mut self) {
        let c = &self.est.cfg;
        if let Some(m) = &mut self.mare {
            if !m.cobriu && m.desde.elapsed() > Duration::from_secs(8) {
                log!("a tela de bloqueio não apareceu");
                m.encerrar();
            } else if m.cobriu {
                // o Windows diz que uma janela travou quando ela passa 5 segundos sem responder
                let parou = unsafe { FindWindowW(bloqueio::CLASSE, None).is_ok_and(|h| IsHungAppWindow(h).as_bool()) };
                m.travada = if parou { m.travada + 1 } else { 0 };
                if m.travada == 10 {
                    log!("a tela de bloqueio travou");
                    m.encerrar();
                }
            }
        } else if c.mare
            && c.mare_espera > 0
            && self.segundos % 5 == 0
            && sistema::sem_mexer() >= Duration::from_secs(c.mare_espera as u64 * 60)
            && !self.dock.cheia
            && !sistema::tela_em_uso()
            && bloqueio::area_normal()
        {
            self.bloquear(true);
        }
    }

    /// A foto da maré na tela de bloqueio do Windows segue o ajuste e o papel de parede.
    fn rever_foto(&mut self, papel_novo: bool) {
        let quer = self.est.cfg.mare_foto;
        let mudou = self.foto.replace(quer) != Some(quer);
        let modo = match quer {
            true if (mudou || papel_novo) && bloqueio::foto_mudou(self.mon.tudo) => "foto",
            false if mudou && bloqueio::foto_no_lugar() => "foto-volta",
            _ => return,
        };
        let filho = bloqueio::chamar(modo, self.central);
        let avisa = self.avisa.clone();
        std::thread::spawn(move || {
            let ok = filho.and_then(|mut f| f.wait()).is_ok_and(|s| s.success());
            avisa.mandar(Nova::Foto(ok));
        });
    }

    /// Mostra, esconde e redesenha os widgets conforme os ajustes.
    fn rever_widgets(&mut self) {
        let quer = self.est.cfg.widgets[Qual::Bateria as usize].ligado;
        if quer != self.baterias.is_some() {
            self.baterias = quer.then(|| baterias::iniciar(self.avisa.clone()));
        }
        self.widgets.rever(&self.est.cfg);
    }

    /// Liga ou desliga as notificações na ilha.
    fn rever_notas(&mut self) {
        let quer = self.est.cfg.notas && self.serv.ler_notas().is_some();
        self.canto.ligar(quer);
        self.ilha.medir_notas(&mut self.est, &self.tipos, true);
        if !quer {
            self.ilha.recolher_nota();
        }
    }

    /// Chegaram ou saíram notificações.
    fn chegaram_notas(&mut self, novas: Vec<notas::Nota>, presentes: Option<Vec<i64>>, antigas: bool) {
        for mut n in novas {
            n.lida = antigas;
            if n.urgente && !antigas {
                // ligação, alarme, lembrete: os botões estão na janela do Windows
                self.canto.deixar();
            } else if !antigas && self.mare.is_some() {
                // com a tela trancada ninguém lê nada; ela espera na lista
                self.canto.confirmar();
            } else if !antigas && !n.calado && self.ilha.pode_notificar(&self.est) && !notas::quieto() {
                self.ilha.notificar(n.clone(), &self.est, &self.tipos);
                self.canto.confirmar();
            }
            self.est.notas.insert(0, n);
        }
        self.est.notas.truncate(60);
        if let Some(p) = presentes {
            // lidas no próprio app, ou tiradas pela central do Windows
            self.est.notas.retain(|n| p.contains(&n.id) || zap::de_qual(n).is_some());
            if self.ilha.nota_atual().is_some_and(|i| !p.contains(&i) && i >= 0) {
                self.ilha.recolher_nota();
            }
        }
        if self.ilha.painel == Some(Painel::Notas) {
            self.est.notas.iter_mut().for_each(|n| n.lida = true);
        }
        self.ilha.medir_notas(&mut self.est, &self.tipos, false);
    }

    /// Mostra o app de uma notificação que não sabe receber cliques.
    fn abrir_app(&mut self, id: &str) {
        let q = apps::Quem { id: id.into(), exe: String::new() };
        let item = self.dock.itens.iter().find(|i| i.tipo == Tipo::App && apps::mesmo(&i.quem, &q));
        match item.and_then(|i| i.janelas.first()) {
            Some(h) => apps::trazer(*h),
            None => _ = self.serv.casca.send(Pedido::Abrir(format!("shell:AppsFolder\\{id}"))),
        }
    }

    /// Pega as teclas de volume, para o aviso ser o da ilha e não o do Windows.
    fn rever_teclas(&mut self) {
        let c = &self.est.cfg;
        teclado::MENU.store(c.inicio, Ordering::Relaxed);
        teclado::ARQUIVOS.store(c.arquivos, Ordering::Relaxed);
        arquivos::LIGADA.store(c.arquivos, Ordering::Relaxed);
        teclado::TROCA.store(c.troca, Ordering::Relaxed);
        teclado::VISAO.store(c.visao && !self.sem_visao, Ordering::Relaxed);
        match (c.inicio || c.arquivos || c.troca || c.visao, self.tecla_inicio) {
            (true, None) => self.tecla_inicio = teclado::iniciar(self.central),
            (false, Some(f)) => {
                teclado::parar(f);
                self.tecla_inicio = None;
            }
            _ => {}
        }
        if self.est.cfg.ia != self.atalho_ia {
            self.atalho_ia = self.est.cfg.ia;
            unsafe {
                match self.atalho_ia {
                    true => _ = RegisterHotKey(Some(self.central), ATALHO_IA as i32, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_SPACE.0 as u32),
                    false => _ = UnregisterHotKey(Some(self.central), ATALHO_IA as i32),
                }
            }
        }
        if self.est.cfg.mare != self.atalho_mare {
            self.atalho_mare = self.est.cfg.mare;
            unsafe {
                match self.atalho_mare {
                    true => _ = RegisterHotKey(Some(self.central), ATALHO_MARE as i32, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_L.0 as u32),
                    false => _ = UnregisterHotKey(Some(self.central), ATALHO_MARE as i32),
                }
            }
        }
        let quer = self.est.cfg.teclas_som;
        if quer == self.teclas_som {
            return;
        }
        self.teclas_som = quer;
        for (i, k) in TECLAS_SOM.iter().enumerate() {
            for (j, m) in JUNTO.iter().enumerate() {
                let id = (i + j * 4) as i32 + 1;
                unsafe {
                    match quer {
                        true => _ = RegisterHotKey(Some(self.central), id, *m, k.0 as u32),
                        false => _ = UnregisterHotKey(Some(self.central), id),
                    }
                }
            }
        }
    }

    fn rodar(&mut self) {
        #[cfg(feature = "demo")]
        if std::env::var_os("CAIS_CENAS").is_some() {
            return demo::cenas(self);
        }
        let ganchos = unsafe {
            SetTimer(Some(self.central), PULSO, 1000, None);
            let _ = RegisterShellHookWindow(self.central);
            [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            ]
            .map(|(a, b)| {
                SetWinEventHook(a, b, None, Some(janelas_mudaram), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
            })
        };
        self.dock.montar(&self.est.cfg, &self.serv);
        self.dock.atualizar(self.janelas.abertas(), &self.serv);
        self.aplicar_dock();
        self.ilha.quadro(&self.est, &self.tipos, &self.mon, 0.016);
        self.ilha.cam.mostrar(true);
        if self.est.cfg.inicio {
            self.inicio.preparar(&self.mon);
        }

        let (mut batendo, mut ouvindo) = (false, false);
        let (mut m_ilha, mut m_dock, mut m_menu, mut m_inicio, mut m_botoes, mut m_troca, mut m_widget) = (false, false, false, false, false, false, false);
        let (mut m_faro, mut m_visao, mut m_luz, mut m_medidores, mut m_musica) = (false, false, false, false, false);
        let mut antes = Instant::now();
        loop {
            teclado::estou_vivo();
            let mut m = MSG::default();
            unsafe {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        return self.sair(&ganchos);
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(ev) = janela::proximo() {
                #[cfg(feature = "demo")]
                if !matches!(ev, Ev::Relogio(_) | Ev::Move(..)) {
                    log!("{ev:?}");
                }
                if self.tratar(ev) {
                    return self.sair(&ganchos);
                }
            }
            if let Some(sim) = self.est.ia_permitiu.take() {
                self.permissao(sim);
            }
            if std::mem::take(&mut self.est.dock_mudou) {
                self.aplicar_dock();
            }
            if let Some(tranca) = self.est.pede_mare.take() {
                self.bloquear(tranca);
            }
            self.rever_zap();
            if std::mem::take(&mut self.est.abre_claude) {
                self.abrir_claude();
            }
            if std::mem::take(&mut self.est.ver_claude) {
                self.expediente.mostrar();
                self.conferir_claude();
            }
            // com a tela de bloqueio na frente, tudo fica como estava antes dela
            if self.mare.is_none() && std::mem::take(&mut self.conferir) {
                self.conferir_telas();
            }
            self.fazer_barulho();
            if let Some(m) = &mut self.mudanca {
                if m.batida(&mut self.ajudante) && !self.visao.ocupada() {
                    self.mudanca = None;
                    if self.visao.aberta() {
                        self.montar_visao(true);
                    }
                }
            }

            let quer = self.ilha.quer_teclado();
            self.ilha.cam.focar(quer);
            if let Some(f) = &mut self.faro {
                let quer = f.quer_teclado(&self.est);
                f.focar(quer);
            }

            if let Some(m) = &mut self.medidores {
                let quer = m.quer_teclado();
                m.cam.focar(quer);
            }
            if let Some(m) = &mut self.musica {
                let quer = m.quer_teclado();
                m.cam.focar(quer);
                if std::mem::take(&mut m.pediu) {
                    self.escolha_ate = Instant::now() + Duration::from_secs(4);
                    self.ver_escolha();
                }
            }

            // estes dois só ficam ligados enquanto alguém precisa deles
            let quer = self.medidores.as_ref().is_some_and(|m| m.ouve_cliques()) || self.ilha.painel.is_some() || self.menu.aberto() || self.faro.as_ref().is_some_and(|f| f.conversando());
            if quer != ouvindo {
                ouvindo = quer;
                janela::ouvir_cliques(self.central, quer);
            }
            self.rever_gesto();
            let quer = self.camera.is_some() || !self.dormindo() && (self.est.gesto.teste.is_some() || self.ilha.precisa_batida(&self.est) || self.inicio.aberto || self.botoes.ocupado() || self.dock.precisa_batida() || self.troca.aberta || self.visao.aberta() || self.mudanca.is_some() || self.canto.esperando() || self.faro.as_ref().is_some_and(|f| f.precisa_batida()) || self.medidores.as_ref().is_some_and(|m| m.precisa_batida()) || self.musica.as_ref().is_some_and(|m| m.precisa_batida(&self.est)));
            if quer != batendo {
                batendo = quer;
                unsafe {
                    match quer {
                        true => _ = SetTimer(Some(self.central), BATIDA, 50, None),
                        false => _ = KillTimer(Some(self.central), BATIDA),
                    }
                }
            }

            if self.dormindo() {
                (m_ilha, m_dock, m_menu, m_inicio, m_botoes, m_troca, m_visao, m_luz, m_widget, m_faro) = Default::default();
                (m_medidores, m_musica) = (false, false);
                unsafe {
                    let _ = WaitMessage();
                }
                continue;
            }

            let agora = Instant::now();
            let andando = m_musica || m_medidores || m_ilha || m_dock || m_menu || m_inicio || m_botoes || m_troca || m_visao || m_luz || m_widget || m_faro;
            let dt = if andando { agora.duration_since(antes).as_secs_f32().min(0.05) } else { 0.016 };
            antes = agora;
            if std::mem::take(&mut self.ilha.ia.mudou) {
                self.ilha.sujo = true;
                if let Some(f) = &mut self.faro {
                    f.mudou();
                }
            }
            let (est, tipos, mon) = (&self.est, &self.tipos, &self.mon);
            m_ilha = self.ilha.cam.visivel() && (m_ilha || self.ilha.sujo || self.ilha.retoque) && self.ilha.quadro(est, tipos, mon, dt);
            if self.menu.sujo || m_menu {
                self.menu.cam.mostrar(true);
                m_menu = self.menu.quadro(est.acento, tipos, mon, dt);
            }
            if self.inicio.sujo || m_inicio {
                let apoio = self.apoio_inicio();
                let (est, tipos, mon) = (&self.est, &self.tipos, &self.mon);
                m_inicio = self.inicio.quadro(est.acento, tipos, mon, apoio, dt);
                self.inicio.cam.mostrar(self.inicio.a_vista());
                if !self.inicio.a_vista() {
                    // fechado, o vidro sai de vez: não gasta placa de vídeo à toa
                    self.inicio.cristal = None;
                    m_inicio = false;
                }
            }
            let (est, tipos, mon) = (&self.est, &self.tipos, &self.mon);
            self.dock.segura = self.menu.aberto();
            if self.dock.presa != self.inicio.aberto {
                (self.dock.presa, self.dock.sujo) = (self.inicio.aberto, true);
            }
            if est.cfg.dock && (m_dock || self.dock.sujo) {
                m_dock = self.dock.quadro(est, tipos, mon, dt);
                let some = self.dock.escondida();
                self.dock.cam.mostrar(!some);
                if let Some(c) = &mut self.dock.cristal {
                    c.mostrar(!some && est.cfg.dock_vidro, self.dock.cam.h);
                }
                self.dock.ajeitar_gatilho(mon, some && !self.dock.cheia);
            } else {
                m_dock = false;
            }

            m_botoes = est.cfg.botoes && self.botoes.quadro(&est.cfg, tipos, &self.serv, self.luz.janela(), dt);
            m_troca = (m_troca || self.troca.sujo) && self.troca.quadro(est.acento, est.escuro, tipos, mon, dt);
            m_luz = self.luz.quadro(dt);
            let gira = est.cfg.claude_ilha && est.claude.as_ref().is_some_and(|o| o.fim.is_none()) && !self.dock.cheia;
            self.luz.rodar(gira.then(|| self.ilha.meio_do_claude(mon)).flatten(), self.ilha.escala(), self.ilha.cam.h);
            let havia = self.visao.na_tela();
            // com algo mudando nas áreas, cada quadro olha se já aconteceu
            m_visao = havia && self.visao.quadro(dt) || self.mudanca.is_some();
            // as janelas voltaram: a dock e a ilha olham de novo se há algo em cima delas
            if havia && !self.visao.na_tela() {
                self.conferir = true;
            }
            if self.ajudante.is_some() && self.mudanca.is_none() && !self.visao.na_tela() {
                self.ajudante = None;
            }
            if m_widget || self.widgets.sujo() {
                m_widget = self.widgets.quadro(est, tipos, &self.area, dt);
            }
            if let Some(f) = self.faro.as_mut() {
                if m_faro || f.quer_quadro() {
                    m_faro = f.quadro(est, &mut self.ilha.ia, self.ilha.painel == Some(Painel::Assistente), tipos, &self.area, dt);
                }
            } else {
                m_faro = false;
            }
            m_musica = match self.musica.as_mut() {
                Some(m) if m_musica || m.quer_quadro() => m.quadro(est, tipos, mon, &self.area, dt),
                _ => false,
            };
            m_medidores = match self.medidores.as_mut() {
                Some(m) if m_medidores || m.quer_quadro() => m.quadro(&est.cfg, est.acento, est.claude_icone.as_ref(), tipos, &self.area, dt),
                _ => false,
            };
            if m_musica || m_medidores || m_ilha || m_dock || m_menu || m_inicio || m_botoes || m_troca || m_visao || m_luz || m_widget || m_faro {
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
            unsafe {
                let _ = WaitMessage();
            }
        }
    }

    fn sair(&mut self, ganchos: &[HWINEVENTHOOK]) {
        unsafe {
            for g in ganchos {
                let _ = UnhookWinEvent(*g);
            }
            let _ = DeregisterShellHookWindow(self.central);
        }
        if let Some(f) = self.ouve_bandeja.take() {
            bandeja::parar(f);
        }
        if let Some(f) = self.tecla_inicio.take() {
            teclado::parar(f);
        }
        self.cursor = None;
        self.canto.ligar(false);
        if self.reservado.1 != 0 {
            barra_windows::liberar(self.central);
        }
        if let Some(e) = self.barra.take() {
            barra_windows::devolver(e);
        }
        self.est.cfg.salvar();
    }

    /// Liga, desliga e arruma a dock conforme os ajustes.
    fn aplicar_dock(&mut self) {
        self.rever_vidro();
        self.rever_teclas();
        self.rever_notas();
        self.rever_widgets();
        self.rever_faro();
        self.rever_medidores();
        self.rever_musica();
        self.rever_foto(false);
        self.rever_luz();
        self.botoes.redesenhar();
        self.rever_cursor();
        let sem_barra = self.est.cfg.dock && self.est.cfg.sem_barra;
        match (sem_barra, self.barra) {
            (true, None) => {
                let e = barra_windows::estado();
                self.chamar_vigia();
                barra_windows::esconder();
                self.barra = Some(e);
                log!("barra do Windows escondida (estado {e})");
            }
            (false, Some(e)) => {
                barra_windows::devolver(e);
                self.barra = None;
                log!("barra do Windows de volta");
            }
            _ => {}
        }
        let cfg = &self.est.cfg;
        let quer = match cfg.dock && cfg.dock_modo == Esconder::Nunca {
            true => (cfg.dock_lado, (dock::grossura(cfg.dock_tam) * self.mon.escala) as i32),
            false => (cfg.dock_lado, 0),
        };
        if quer != self.reservado {
            if self.reservado.1 != 0 {
                barra_windows::liberar(self.central);
            }
            if quer.1 != 0 {
                barra_windows::reservar(self.central, self.mon.tudo, quer.0, quer.1);
            }
            self.reservado = quer;
        }
        self.rever_area();
        let cfg = &self.est.cfg;
        match (cfg.bandeja, self.ouve_bandeja) {
            (true, None) => {
                self.ignora_barra_ate = Instant::now() + Duration::from_secs(3);
                self.ouve_bandeja = bandeja::iniciar(self.avisa.clone());
            }
            (false, Some(f)) => {
                bandeja::parar(f);
                self.ouve_bandeja = None;
                self.est.bandeja.clear();
            }
            _ => {}
        }
        let cfg = &self.est.cfg;
        let tem_lixeira = self.dock.itens.iter().any(|i| i.tipo == Tipo::Lixeira);
        if tem_lixeira != cfg.lixeira {
            self.dock.montar(cfg, &self.serv);
        }
        if !cfg.dock {
            self.dock.cam.mostrar(false);
            self.dock.cristal = None;
            self.dock.gatilho.mostrar(false);
        }
        self.dock.sujo = true;
        self.conferir = true;
    }

    /// Tela cheia, janelas por cima, barra do Windows que voltou sozinha.
    fn conferir_telas(&mut self) {
        let cheia = janelas_abertas::tela_cheia(self.mon.tudo);
        // um aviso de volume aparece mesmo por cima de um jogo ou vídeo
        let some = cheia && !self.ilha.avisando();
        if self.ilha.cam.visivel() == some {
            if some {
                self.ilha.fechar();
            }
            self.ilha.cam.mostrar(!some);
            self.ilha.sujo = true;
        }
        if let Some(c) = &self.cursor {
            c.pausar(cheia);
        }
        self.ouvir_janela(cheia);
        teclado::TROCA.store(self.est.cfg.troca && !cheia, Ordering::Relaxed);
        teclado::VISAO.store(self.est.cfg.visao && !cheia && !self.sem_visao, Ordering::Relaxed);
        // com as janelas espalhadas, nenhuma cobre a ilha nem a dock
        let espalhadas = self.visao.aberta();
        if self.dock.cheia != cheia {
            (self.dock.cheia, self.dock.sujo) = (cheia, true);
        }
        self.rever_luz();
        let c = !cheia && !espalhadas && self.est.cfg.recolher && janelas_abertas::cobrem(self.ilha.lugar(&self.mon));
        if c != self.ilha.coberta {
            (self.ilha.coberta, self.ilha.sujo) = (c, true);
        }
        let c = !cheia
            && !espalhadas
            && self.est.cfg.dock_modo == Esconder::SobJanelas
            && janelas_abertas::cobrem(self.dock.lugar(&self.mon, &self.est.cfg));
        if c != self.dock.coberta {
            (self.dock.coberta, self.dock.sujo) = (c, true);
        }
        if self.barra.is_some() {
            barra_windows::calar();
        }
        self.widgets.assentar();
        if let Some(f) = &mut self.faro {
            f.esconder(cheia);
            let c = !cheia && self.est.cfg.faro_abaixa && janelas_abertas::cobrem(f.lugar());
            if c != f.coberto {
                (f.coberto, f.sujo) = (c, true);
            }
        }
        if let Some(m) = &mut self.musica {
            m.esconder(cheia);
            let c = !cheia && !espalhadas && self.est.cfg.musica_recolhe && janelas_abertas::cobrem(m.lugar(&self.est.cfg, &self.area));
            if c != m.coberto {
                (m.coberto, m.sujo) = (c, true);
            }
        }
        if let Some(m) = &mut self.medidores {
            m.esconder(cheia);
            let c = !cheia && !espalhadas && self.est.cfg.medidores_recolhe && janelas_abertas::cobrem(m.lugar(&self.est.cfg, &self.area));
            if c != m.coberto {
                (m.coberto, m.sujo) = (c, true);
            }
        }
        self.seguir_frente();
        if self.est.cfg.botoes {
            self.botoes.conferir(&self.est.cfg, &self.serv, self.luz.janela());
        } else {
            self.botoes.limpar();
        }
    }

    /// Maximizar, restaurar e minimizar fazem barulho, venham de onde vierem.
    fn ouvir_janela(&mut self, cheia: bool) {
        let (o, h) = (&mut self.ouvido, unsafe { GetForegroundWindow() });
        let (maximizada, minimizada) = unsafe { (IsZoomed(h).as_bool(), IsIconic(h).as_bool()) };
        // uma janela minimizada pode continuar sendo a da frente, se não houver outra
        if !cheia && !std::mem::replace(&mut o.minimizada, unsafe { IsIconic(o.janela) }.as_bool()) && o.minimizada {
            sons::tocar_se(Quando::Janela, false);
        }
        if cheia || h != o.janela {
            // sair da tela cheia também muda a janela de tamanho: conta como se ela tivesse acabado de chegar
            (o.janela, o.maximizada, o.minimizada, o.desde) = (h, maximizada, minimizada, Instant::now());
        } else if std::mem::replace(&mut o.maximizada, maximizada) != maximizada && o.desde.elapsed() > Duration::from_millis(700) {
            match maximizada {
                true => sons::tocar_se(Quando::Janela, true),
                false => _ = unsafe { SetTimer(Some(self.central), RESTAUROU, 60, None) },
            }
        }
    }

    /// Os cliques já foram anotados por quem os recebeu. Aqui entra o que abriu e fechou, e no fim
    /// toca um som só, o mais importante.
    fn fazer_barulho(&mut self) {
        let (painel, inicio) = (self.ilha.painel.is_some(), self.inicio.aberto);
        let conversa = self.faro.as_ref().is_some_and(|f| f.conversando());
        let (visao, marcada) = (self.visao.aberta(), (self.troca.marcada(), self.visao.marcada()));
        let (o, widgets) = (&mut self.ouvido, &self.widgets);
        if (painel, inicio, visao) != (o.painel, o.inicio, o.visao) {
            let abriu = painel && !o.painel || inicio && !o.inicio || visao && !o.visao;
            // fechou porque o mouse desceu em outra parte do Cais: quem faz barulho é o clique
            if abriu || !janela::apertando().is_some_and(|h| janela::e_nossa(h) && widgets.dono(h).is_none()) {
                sons::tocar_se(Quando::Abrir, abriu);
            }
        }
        if conversa != o.conversa {
            sons::tocar_se(Quando::Faro, conversa);
        }
        if marcada.0.is_some() && marcada.0 != o.marcada.0 || marcada.1.is_some() && marcada.1 != o.marcada.1 {
            sons::tocar(Quando::Passar);
        }
        (o.visao, o.painel, o.inicio, o.conversa, o.marcada) = (visao, painel, inicio, conversa, marcada);
        sons::soltar(&self.est.cfg, self.dock.cheia || self.dormindo());
    }

    /// Ouve os movimentos só da janela da frente: maximizar pelo teclado ou com dois cliques não
    /// passa por nenhum outro aviso, e ouvir todas daria trabalho à toa.
    fn seguir_frente(&mut self) {
        let c = &self.est.cfg;
        let quer = c.botoes || c.sons && c.som[Quando::Janela as usize].is_some();
        let h = if quer { unsafe { GetForegroundWindow() } } else { HWND::default() };
        if h == self.seguida.0 {
            return;
        }
        unsafe {
            if !self.seguida.1.is_invalid() {
                let _ = UnhookWinEvent(self.seguida.1);
            }
            let mut p = 0;
            let t = GetWindowThreadProcessId(h, Some(&mut p));
            let e = EVENT_OBJECT_LOCATIONCHANGE;
            self.seguida = (h, Default::default());
            if t != 0 && p != std::process::id() {
                self.seguida.1 = SetWinEventHook(e, e, None, Some(janelas_mudaram), p, t, WINEVENT_OUTOFCONTEXT);
            }
        }
    }

    fn rever_monitor(&mut self) {
        let novo = Monitor::principal();
        if novo != self.mon {
            if novo.tudo != self.mon.tudo {
                let _ = self.serv.casca.send(Pedido::Vidro(novo.tudo));
            }
            self.mon = novo;
            self.est.monitor = novo.h.0 as isize;
            self.visao.largar();
            self.luz.largar();
        }
        self.rever_area();
        (self.ilha.sujo, self.dock.sujo, self.conferir) = (true, true, true);
        self.widgets.sujar_todos();
        if let Some(f) = &mut self.faro {
            f.mudou();
        }
    }

    /// Devolve `true` para encerrar o app.
    fn tratar(&mut self, ev: Ev) -> bool {
        // com a tela trancada, os atalhos do Cais não abrem nada
        if self.mare.is_some() && matches!(ev, Ev::Aviso(AVISO_INICIO | AVISO_ARQUIVOS | AVISO_VISAO | AVISO_TROCA..=AVISO_TROCA_FECHA) | Ev::Atalho(ATALHO_IA)) {
            return false;
        }
        let (ilha, dock, ini) = (self.ilha.cam.h, self.dock.cam.h, self.inicio.cam.h);
        let (est, serv) = (&mut self.est, &self.serv);
        match ev {
            Ev::Move(h, x, y) if h == ilha => self.ilha.moveu(x, y, est, serv),
            Ev::Sai(h) if h == ilha => self.ilha.saiu(),
            Ev::Baixo(h, x, y) if h == ilha => {
                self.ilha.baixo(x, y, est, serv);
                self.fechar_inicio();
            }
            Ev::Cima(h, x, y) if h == ilha => return self.ilha.cima(x, y, est, serv),
            Ev::Direito(h, x, y) if h == ilha => self.ilha.direito(x, y, est, serv),
            Ev::Meio(h, ..) if h == ilha => self.ilha.meio(est, serv),
            Ev::Roda(h, d) if h == dock && est.cfg.dock_volume && self.dock.app_sob_o_mouse().is_some() => {
                if let Some(i) = self.dock.app_sob_o_mouse() {
                    let janelas = i.janelas.iter().map(|h| h.0 as isize).collect();
                    serv.mesa(mesa::Pedido::Passo { chave: i.chave, exe: i.quem.exe.clone(), janelas, passos: d as f32 / 120.0 });
                }
            }
            Ev::Roda(h, d) if h == ilha || h == dock => self.ilha.roda(d, est, serv),

            Ev::Move(h, ..) if h == self.dock.gatilho.h => self.dock.chamada(),
            Ev::Move(h, x, y) if h == dock => self.dock.moveu(x, y),
            Ev::Sai(h) if h == dock => self.dock.saiu(),
            Ev::Baixo(h, x, y) if h == dock => {
                self.dock.baixo(x, y);
                if self.dock.apertou_app() {
                    self.fechar_inicio();
                }
            }
            Ev::Meio(h, x, y) if h == dock => self.dock.meio(x, y, serv),
            Ev::Cima(h, x, y) if h == dock => {
                match self.dock.cima(x, y, serv) {
                    Gesto::Fixados => self.guardar_fixados(),
                    Gesto::Inicio => self.alternar_inicio(),
                    _ => {}
                }
            }
            Ev::Direito(h, x, y) if h == dock => {
                if let Gesto::Menu(c, x, y, para) = self.dock.direito(x, y) {
                    let l = self.linhas_menu(c);
                    self.menu.abrir(l, (x, y), para, &self.tipos);
                }
            }

            Ev::Move(h, x, y) if h == self.menu.cam.h => self.menu.moveu(x, y),
            Ev::Sai(h) if h == self.menu.cam.h => self.menu.saiu(),
            Ev::Cima(h, x, y) if h == self.menu.cam.h => {
                if let Some(a) = self.menu.cima(x, y) {
                    return self.escolheu(a);
                }
            }

            Ev::Move(h, x, y) if h == ini => self.inicio.moveu(x, y),
            Ev::Sai(h) if h == ini => self.inicio.saiu(),
            Ev::Baixo(h, x, y) if h == ini => self.inicio.baixo(x, y),
            Ev::Roda(h, d) if h == ini => self.inicio.roda(d),
            Ev::Cima(h, x, y) if h == ini => {
                let s = self.inicio.cima(x, y);
                self.saida_inicio(s);
            }
            Ev::Direito(h, x, y) if h == ini => {
                let s = self.inicio.direito(x, y);
                self.saida_inicio(s);
            }
            Ev::Move(h, x, y) if self.troca.e_minha(h) => self.troca.moveu(x, y),
            Ev::Baixo(h, x, y) if self.troca.e_minha(h) => self.troca.baixo(x, y),
            Ev::Cima(h, x, y) if self.troca.e_minha(h) => self.troca.cima(x, y).into_iter().for_each(escolheu_janela),
            Ev::Meio(h, x, y) if self.troca.e_minha(h) => self.troca.meio(x, y).into_iter().for_each(apps::fechar),
            Ev::Roda(h, d) if self.troca.e_minha(h) => self.troca.andar(if d < 0 { troca::Passo::Proxima } else { troca::Passo::Anterior }),
            Ev::Aviso(m @ janela::AVISO_TROCA..=janela::AVISO_TROCA_FECHA) => self.trocar(m),

            Ev::Recado => {
                self.expediente.recebeu(&janela::recado());
                self.conferir_claude();
            }

            Ev::Aviso(janela::AVISO_VISAO) => self.alternar_visao(),
            Ev::Move(h, ..) if self.visao.e_minha(h) => {
                self.visao.moveu(&self.tipos);
                // ele leva um instante para abrir: melhor já estar pronto na hora do pedido
                if self.ajudante.is_none() && self.visao.nas_areas() && !mesas::so_atalhos() {
                    self.ajudante = mesas::Ajudante::novo().ok();
                }
            }
            Ev::Baixo(h, ..) if self.visao.e_minha(h) => self.visao.baixo(),
            Ev::Cima(h, ..) if self.visao.e_minha(h) => {
                let p = self.visao.cima(&self.tipos);
                self.pediu_na_visao(p);
            }
            Ev::Meio(h, ..) if self.visao.e_minha(h) => {
                let p = self.visao.meio();
                self.pediu_na_visao(p);
            }
            // no meio de uma mudança nas áreas, a vez passa de janela em janela
            Ev::SemFoco(h) if self.visao.e_minha(h) && self.mudanca.is_some() => {}
            Ev::SemFoco(h) if self.visao.e_minha(h) => {
                // outra janela tomou a vez: pela dock, pelo menu Iniciar ou por conta própria
                let f = unsafe { GetForegroundWindow() };
                self.visao.fechar(Some(f));
                self.conferir = true;
            }
            Ev::Letra(c) if self.visao.aberta() => self.visao.letra(c, &self.tipos),
            Ev::Tecla(k) if self.visao.aberta() => {
                let p = self.visao.tecla(k, &self.tipos);
                self.pediu_na_visao(p);
            }

            Ev::Move(h, x, y) if let Some(q) = self.widgets.dono(h) => self.widgets.moveu(q, x, y, &mut est.cfg, &self.area),
            Ev::Sai(h) if let Some(q) = self.widgets.dono(h) => self.widgets.saiu(q),
            Ev::Baixo(h, x, y) if let Some(q) = self.widgets.dono(h) => self.widgets.baixo(q, x, y, &est.cfg, &self.area),
            Ev::Cima(h, ..) if let Some(q) = self.widgets.dono(h) => {
                let (toque, mudou) = self.widgets.cima(q, &mut est.cfg, &self.area);
                if mudou {
                    est.cfg.salvar();
                }
                if let Some(t) = toque {
                    sons::tocar(Quando::Botao);
                    let _ = serv.midia.send(match t {
                        Toque::Anterior => midia::Cmd::Anterior,
                        Toque::Tocar => midia::Cmd::Alternar,
                        Toque::Proxima => midia::Cmd::Proxima,
                    });
                }
            }
            Ev::Direito(h, ..) if let Some(q) = self.widgets.dono(h) => {
                let marca = |sim: bool| sim.then_some(Ico::Certo);
                let mut v = match q {
                    Qual::Bateria => vec![
                        Linha::nova("Quadrado", marca(!est.cfg.bateria_medio), M::WidgetFormato(false)),
                        Linha::nova("Em fila", marca(est.cfg.bateria_medio), M::WidgetFormato(true)),
                        Linha::Risco,
                    ],
                    Qual::Relogio => vec![Linha::nova("Ponteiro dos segundos", marca(est.cfg.ponteiro), M::WidgetSegundos), Linha::Risco],
                    _ => vec![],
                };
                v.push(Linha::nova("Todos os widgets", Some(Ico::Engrenagem), M::WidgetAjustes));
                v.push(Linha::nova("Tirar da área de trabalho", Some(Ico::Fechar), M::WidgetTirar(q)));
                self.menu_no_mouse(v);
            }

            Ev::Move(h, x, y) if let Some((f, p)) = parte_do_faro(&mut self.faro, h) => f.moveu(p, x, y, &mut est.cfg, &self.area),
            Ev::Sai(h) if let Some((f, p)) = parte_do_faro(&mut self.faro, h) => f.saiu(p),
            Ev::Baixo(h, x, y) if let Some((f, p)) = parte_do_faro(&mut self.faro, h) => f.baixo(p, x, y),
            Ev::Cima(h, ..) if let Some((f, p)) = parte_do_faro(&mut self.faro, h) => {
                let (a, mudou) = f.cima(p, &mut est.cfg, &self.area);
                if f.conversando() && self.ilha.painel.is_some() {
                    self.ilha.fechar();
                }
                if mudou {
                    est.cfg.salvar();
                }
                if let Some(a) = a {
                    sons::tocar(Quando::Botao);
                    self.ilha.agir_ia(a, est, serv);
                }
            }
            Ev::Roda(h, d) if let Some((_, mascote::Parte::Balao)) = parte_do_faro(&mut self.faro, h) => self.ilha.rolar_ia(d as f32 / 120.0),
            Ev::Direito(h, ..) if let Some((_, mascote::Parte::Corpo)) = parte_do_faro(&mut self.faro, h) => {
                self.menu_no_mouse(vec![
                    Linha::nova("Conversar", Some(Ico::Faisca), M::FaroConversar),
                    Linha::nova("Fazer uma graça", Some(Ico::Estrela), M::FaroGraca),
                    Linha::Risco,
                    Linha::nova("Ajustes do Faro", Some(Ico::Engrenagem), M::FaroAjustes),
                    Linha::nova("Tirar da tela", Some(Ico::Fechar), M::FaroEsconder),
                ]);
            }

            Ev::Move(h, x, y) if let Some(m) = self.musica.as_mut().filter(|m| m.dono(h)) => m.moveu(x, y, est, serv, &self.area),
            Ev::Sai(h) if let Some(m) = self.musica.as_mut().filter(|m| m.dono(h)) => m.saiu(),
            Ev::Baixo(h, ..) if let Some(m) = self.musica.as_mut().filter(|m| m.dono(h)) => m.baixo(est, serv),
            Ev::Cima(h, ..) if let Some(m) = self.musica.as_mut().filter(|m| m.dono(h)) => {
                if m.cima(est, serv) {
                    est.cfg.salvar();
                    m.sujo = true;
                    self.conferir = true;
                }
            }
            Ev::Roda(h, d) if let Some(m) = self.musica.as_mut().filter(|m| m.dono(h)) => m.roda(d as f32 / 120.0, est, serv),
            Ev::SemFoco(h) if let Some(m) = self.musica.as_mut().filter(|m| m.dono(h)) => m.perdeu_teclado(),
            Ev::Letra(c) if let Some(m) = self.musica.as_mut().filter(|m| m.quer_teclado()) => m.letra(c),
            Ev::Tecla(k) if let Some(m) = self.musica.as_mut().filter(|m| m.quer_teclado()) => m.tecla(k, est, serv),

            Ev::Move(h, x, y) if let Some(m) = self.medidores.as_mut().filter(|m| m.dono(h)) => m.moveu(x, y, &mut est.cfg, &self.area),
            Ev::Sai(h) if let Some(m) = self.medidores.as_mut().filter(|m| m.dono(h)) => m.saiu(),
            Ev::Baixo(h, ..) if let Some(m) = self.medidores.as_mut().filter(|m| m.dono(h)) => m.baixo(&est.cfg),
            Ev::Cima(h, ..) if let Some(m) = self.medidores.as_mut().filter(|m| m.dono(h)) => {
                if m.cima(&mut est.cfg) {
                    est.cfg.salvar();
                    m.sujo = true;
                    self.conferir = true;
                }
            }
            Ev::Roda(h, d) if let Some(m) = self.medidores.as_mut().filter(|m| m.dono(h)) => m.roda(d as f32 / 120.0),
            Ev::SemFoco(h) if let Some(m) = self.medidores.as_mut().filter(|m| m.dono(h)) => m.perdeu_teclado(),
            Ev::Letra(c) if let Some(m) = self.medidores.as_mut().filter(|m| m.quer_teclado()) => m.letra(c),
            Ev::Tecla(k) if let Some(m) = self.medidores.as_mut().filter(|m| m.quer_teclado()) => m.tecla(k),

            Ev::SemFoco(h) if h == ini => self.fechar_inicio(),
            Ev::Aviso(AVISO_INICIO) => self.alternar_inicio(),
            Ev::Aviso(AVISO_ARQUIVOS) => {
                self.fechar_inicio();
                arquivos::outra_janela(None, None);
            }
            Ev::Letra(c) if self.inicio.aberto => self.inicio.letra(c),
            Ev::Tecla(k) if self.inicio.aberto => {
                if self.menu.aberto() {
                    self.menu.fechar();
                } else {
                    let s = self.inicio.tecla(k);
                    self.saida_inicio(s);
                }
            }
            Ev::Letra(c) if let Some(f) = self.faro.as_mut().filter(|f| f.quer_teclado(est)) => {
                f.digitou();
                self.ilha.letra_ia(c);
            }
            Ev::Letra(c) => self.ilha.letra(c),
            Ev::Tecla(k) if let Some(f) = self.faro.as_mut().filter(|f| f.quer_teclado(est)) => {
                f.digitou();
                if self.ilha.tecla_ia(k, est, serv) {
                    f.fechar();
                }
            }
            Ev::Tecla(k) => self.ilha.tecla(k, est, serv),
            Ev::SemFoco(h) if let Some((f, mascote::Parte::Balao)) = parte_do_faro(&mut self.faro, h) => f.perdeu_teclado(),
            Ev::SemFoco(h) if h == ilha => {
                if self.ilha.quer_teclado() {
                    self.ilha.fechar();
                }
            }

            Ev::Relogio(PULSO) => {
                self.pulso();
                self.conferir_claude();
                return self.segundos % 3 == 0 && self.mare.is_none() && trocar_versao();
            }
            Ev::Canto(h, e) => {
                let quer = self.mare.is_some() || self.ilha.pode_notificar(est) && !notas::quieto();
                self.canto.recado(h, e, quer);
            }
            Ev::Relogio(BATIDA) => {
                self.conferir |= self.botoes.hora_de_procurar();
                self.canto.batida();
                self.ilha.batida(est, serv);
                self.dock.batida();
                if let Some(m) = &mut self.musica {
                    m.batida(est, &self.tipos);
                }
                if let Some(m) = &mut self.medidores {
                    m.batida();
                }
                if let Some(f) = &mut self.faro {
                    f.batida();
                }
                if self.inicio.aberto {
                    self.inicio.batida();
                }
                if self.troca.aberta {
                    self.batida_da_troca();
                }
                if self.mudanca.is_none() {
                    if let Some(h) = self.visao.batida() {
                        self.visao.fechar(Some(h));
                        apps::trazer(h);
                    }
                }
                let itens = &self.dock.itens;
                let chegou = |h: HWND| itens.iter().find(|i| i.janelas.contains(&h)).and_then(|i| Some((h, i.nome.clone(), i.icone.clone()?)));
                for (h, nome, icone) in self.visao.sem_icone().filter_map(chegou).collect::<Vec<_>>() {
                    self.visao.chegou_icone(h, nome, icone, &self.tipos);
                }
            }
            Ev::Relogio(RESTAUROU) => {
                unsafe {
                    let _ = KillTimer(Some(self.central), RESTAUROU);
                    let h = GetForegroundWindow();
                    if h == self.ouvido.janela && !IsZoomed(h).as_bool() && !IsIconic(h).as_bool() && !janelas_abertas::tela_cheia(self.mon.tudo) {
                        sons::tocar_se(Quando::Janela, false);
                    }
                }
            }
            Ev::Relogio(LISTA) => {
                unsafe {
                    let _ = KillTimer(Some(self.central), LISTA);
                }
                self.dock.atualizar(self.janelas.abertas(), serv);
                self.conferir = true;
            }
            Ev::Casca(codigo, h) => match codigo {
                // piscou na barra pedindo atenção
                0x8006 => self.dock.chamou(h),
                // só o título mudou
                6 => {}
                _ => {
                    if codigo & 0x7FFF == 4 {
                        if let Some(q) = self.dock.veio_para_frente(h) {
                            // abriu o app: o que ele mandou já foi visto
                            for n in est.notas.iter_mut().filter(|n| !n.lida && apps::mesmo(q, &apps::Quem { id: n.app.clone(), exe: String::new() })) {
                                (n.lida, self.ilha.sujo) = (true, true);
                            }
                        }
                        self.janelas.usou(h);
                    }
                    unsafe {
                        SetTimer(Some(self.central), LISTA, 70, None);
                    }
                }
            },
            Ev::Relogio(ESCOLHA) => self.ver_escolha(),
            Ev::JanelasMudaram => {
                self.conferir = true;
                self.ver_escolha();
            }
            Ev::Arrasto(h) => self.botoes.arrastando(h),
            Ev::Move(h, x, y) if self.botoes.dono(h) => self.botoes.moveu(h, x, y),
            Ev::Sai(h) if self.botoes.dono(h) => self.botoes.saiu(h),
            Ev::Baixo(h, x, y) if self.botoes.dono(h) => self.botoes.baixo(h, x, y, false),
            Ev::Dois(h, x, y) if self.botoes.dono(h) => self.botoes.baixo(h, x, y, true),
            Ev::Cima(h, x, y) if self.botoes.dono(h) => {
                self.botoes.cima(h, x, y);
                self.conferir = true;
            }
            Ev::Direito(h, ..) if self.botoes.dono(h) => self.botoes.direito(h),
            Ev::CliqueGlobal => {
                self.ilha.clique_global();
                if let Some(m) = &mut self.medidores {
                    m.clique_global();
                }
                if let Some(f) = &mut self.faro {
                    f.clique_global();
                }
                self.menu.clique_global();
            }
            Ev::Minimizada(h) => {
                if let Some(m) = self.musica.as_mut().filter(|m| m.dono(h)) {
                    m.cam.restaurar();
                    m.sujo = true;
                }
                if let Some(m) = self.medidores.as_mut().filter(|m| m.dono(h)) {
                    m.cam.restaurar();
                    m.sujo = true;
                }
                if let Some(f) = self.faro.as_ref().filter(|f| f.janelas().contains(&h)) {
                    f.para_cima();
                }
                for c in [&self.ilha.cam, &self.dock.cam, &self.dock.gatilho] {
                    if c.h == h {
                        c.restaurar();
                    }
                }
                (self.ilha.sujo, self.dock.sujo) = (true, true);
            }
            Ev::TelaMudou => self.rever_monitor(),
            Ev::AjusteMudou => {
                est.acento = sistema::acento();
                est.escuro = sistema::modo_escuro();
                est.hora.clear();
                est.atualizar_relogio();
                let _ = serv.casca.send(Pedido::Vidro(self.mon.tudo));
                self.botoes.cores();
                self.rever_cursor();
                if let Some(c) = &self.cursor {
                    // trocar de tema recarrega os ponteiros do Windows por cima dos nossos
                    c.revestir();
                }
                self.rever_vidro();
                self.rever_musica();
                self.rever_monitor();
            }
            // o Explorer reiniciou e trouxe uma barra nova
            Ev::BarraCriada if Instant::now() < self.ignora_barra_ate => {}
            Ev::BarraCriada => {
                if self.barra.is_some() {
                    std::thread::sleep(Duration::from_millis(400));
                    barra_windows::esconder();
                }
                unsafe {
                    let _ = RegisterShellHookWindow(self.central);
                }
                self.reservado.1 = 0;
                est.dock_mudou = true;
            }
            Ev::Atalho(ATALHO_MARE) => {
                sons::tocar(Quando::Chave);
                self.bloquear(true);
            }
            Ev::Aviso(AVISO_MARE) => {
                if let Some(m) = &mut self.mare {
                    m.cobriu = true;
                }
            }
            Ev::Aviso(AVISO_MARE_SAI) => {
                if let Some(m) = &mut self.mare {
                    m.saindo = true;
                }
                (self.ilha.sujo, self.dock.sujo) = (true, true);
                self.widgets.sujar_todos();
            }
            Ev::Atalho(ATALHO_IA) => {
                self.alternar_conversa();
            }
            Ev::Atalho(n) => {
                match (n - 1) % 4 {
                    0 => self.ilha.mudar_volume(1.0, est, serv),
                    1 => self.ilha.mudar_volume(-1.0, est, serv),
                    _ => self.ilha.meio(est, serv),
                }
                self.conferir = true;
            }
            Ev::Aviso(AVISO_SOM) => {
                est.som = serv.audio.nivel();
                self.ilha.sujo = true;
            }
            Ev::Aviso(AVISO_SAIDA_SOM) => {
                self.serv.audio.religar();
                est.som = self.serv.audio.nivel();
                self.ilha.saida_mudou(&self.serv);
            }
            Ev::Aviso(AVISO_ABRIR_AJUSTES) => self.abrir_ajustes(false),
            Ev::Aviso(AVISO_NOVIDADE) => self.novidades(),
            Ev::Encerrar => return true,
            _ => {}
        }
        false
    }

    fn pulso(&mut self) {
        self.segundos += 1;
        self.conferir = true;
        self.dock.conferir_mouse();
        self.conferir_vidro();
        if self.segundos % 2 == 0 {
            self.botoes.pulso();
        }
        if self.segundos == 9 {
            // a versão anterior, se esta acabou de entrar no lugar dela
            if let Ok(eu) = std::env::current_exe() {
                apagar_velhas(&eu);
            }
        }
        self.pulso_da_mare();
        self.pulso_dos_medidores();
        self.ilha.sujo |= self.est.atualizar_relogio();
        self.ver_lembretes();
        if let Some(f) = &mut self.faro {
            f.pulso(sistema::sem_mexer(), self.ilha.ia.ocupado, &self.est);
        }
        // atrás de um jogo ou de uma janela maximizada, ninguém vê os widgets
        let coberto = unsafe {
            let f = GetForegroundWindow();
            IsZoomed(f).as_bool() && MonitorFromWindow(f, MONITOR_DEFAULTTONEAREST) == self.mon.h
        };
        if !self.dock.cheia && !coberto {
            let minuto = sistema::agora().wMinute;
            self.widgets.pulso(&self.est, std::mem::replace(&mut self.minuto, minuto) != minuto);
        }
        if self.segundos % 5 == 0 {
            self.ilha.sujo |= bandeja::limpar(&mut self.est.bandeja);
        }
        if self.segundos % 3 == 0 && self.est.cfg.dock {
            self.dock.atualizar_se_mudou(self.janelas.abertas(), &self.serv);
        }
        if self.segundos % 10 == 0 {
            let b = sistema::bateria();
            self.ilha.sujo |= b != self.est.bateria;
            self.est.bateria = b;
            if self.est.cfg.dock && self.est.cfg.lixeira {
                let _ = self.serv.casca.send(Pedido::Lixeira);
            }
        }
        if self.segundos % 30 == 0 {
            let _ = self.serv.trabalho.send(Tarefa::Rede);
        }
        // com a lista aberta: relê de 2 em 2 segundos e procura de novo a cada 10
        match self.ilha.painel {
            Some(Painel::Wifi) if self.segundos % 2 == 0 => {
                let _ = self.serv.trabalho.send(Tarefa::Redes(self.segundos % 10 == 0));
            }
            Some(Painel::Bluetooth) if self.segundos % 2 == 0 => {
                let _ = self.serv.trabalho.send(Tarefa::Aparelhos);
            }
            Some(Painel::Som) => self.serv.mesa(mesa::Pedido::Listar),
            _ => {}
        }
        if self.segundos % 2 == 0 && self.est.cfg.dock && !self.dock.cheia {
            let mut v = if self.est.cfg.dock_avisos { self.janelas.avisos() } else { vec![] };
            if self.est.cfg.dock_avisos && self.est.cfg.notas {
                // quem não conta no título da janela, conta nas notificações
                for n in self.est.notas.iter().filter(|n| !n.lida && !n.app.is_empty()) {
                    match v.iter_mut().find(|x| x.0.exe.is_empty() && x.0.id == n.app) {
                        Some((_, apps::Aviso::Numero(q))) => *q += 1,
                        _ => v.push((apps::Quem { id: n.app.clone(), exe: String::new() }, apps::Aviso::Numero(1))),
                    }
                }
            }
            self.dock.avisos(&v);
        }
    }

    fn novidades(&mut self) {
        while let Ok(n) = self.novas.try_recv() {
            let est = &mut self.est;
            match n {
                Nova::Midia(m) => {
                    let outra = m.ativa && (m.titulo != est.midia.titulo || m.artista != est.midia.artista);
                    est.midia = m;
                    if let Some(m) = &mut self.musica {
                        m.sujo = true;
                    }
                    if outra {
                        self.ilha.trocou_musica();
                        if let Some(f) = self.faro.as_mut().filter(|_| est.cfg.faro_gracas) {
                            f.ouviu_musica();
                        }
                    }
                    self.widgets.sujar(Qual::Musica);
                }
                Nova::Rede(r) => est.rede = r,
                Nova::Radios { wifi, bluetooth } => (est.wifi, est.bluetooth) = (wifi, bluetooth),
                Nova::Brilho(b) => est.brilho = b,
                Nova::Botoes(h, m) => {
                    self.botoes.medida_chegou(h, m);
                    self.conferir = true;
                    continue;
                }
                Nova::Olho(f) => {
                    self.conferir |= self.botoes.viu(f, &self.luz);
                    continue;
                }
                Nova::Redes(l) => self.ilha.redes.chegou_wifi(l),
                Nova::Aparelhos(v) => self.ilha.redes.chegaram_aparelhos(v),
                Nova::Conexao { rede, erro } => {
                    self.ilha.redes.terminou(rede, erro);
                    let _ = self.serv.trabalho.send(Tarefa::Redes(false));
                }
                Nova::Detalhe { chave: expediente::CHAVE, ficha } => {
                    self.app_do_claude = ficha.abrir;
                    est.claude_icone = ficha.icone.map(Arc::new);
                }
                Nova::Detalhe { chave, ficha } if chave & ilha::DA_ILHA != 0 && chave < u32::MAX - 1 => self.ilha.ficha_do_som(chave, ficha),
                Nova::Detalhe { chave, ficha } => {
                    self.dock.detalhe(chave, ficha);
                    continue;
                }
                Nova::Mesa(v) => self.ilha.chegou_mesa(v, &self.dock, &self.serv),
                Nova::VolumeDe { chave, volume: Some(v), .. } => {
                    self.dock.mostrar_volume(chave, v);
                    continue;
                }
                // sem som aberto nesse app: a roda vale para o volume geral
                Nova::VolumeDe { passos, .. } => self.ilha.mudar_volume(passos, est, &self.serv),
                Nova::Bandeja(r) => {
                    bandeja::anotar(&mut est.bandeja, r);
                }
                Nova::Inicio(n) => {
                    self.inicio.chegou(n);
                    continue;
                }
                Nova::Lixeira(c) => {
                    self.dock.lixeira(c, &self.serv);
                    continue;
                }
                Nova::Notas { novas, presentes, antigas } => {
                    self.chegaram_notas(novas, presentes, antigas);
                    continue;
                }
                Nova::AbrirApp(id) => {
                    self.abrir_app(&id);
                    continue;
                }
                Nova::Baterias(v) => {
                    est.baterias = v.len();
                    est.cargas = v.clone();
                    self.widgets.chegaram(v);
                    self.rever_widgets();
                    self.avisar_baterias();
                }
                Nova::Quieto => est.quieto = notas::quieto(),
                // o que foi gasto conta mesmo se a pergunta foi interrompida
                Nova::Claude(_, claude::Passo::Gasto(d)) => {
                    medidores::anotar_gasto(d);
                    if let Some(m) = &mut self.medidores {
                        m.reler_gasto();
                    }
                    continue;
                }
                Nova::Zap(vez, d) => {
                    self.zap_disse(vez, d);
                    continue;
                }
                Nova::ZapApagado(ok) => {
                    self.est.zap.recado = if ok { String::new() } else { "Alguns arquivos do WhatsApp ainda estão em uso. Tente apagar de novo".into() };
                    self.ilha.sujo = true;
                    continue;
                }
                Nova::Gesto(vez, v) => {
                    self.camera_viu(vez, v);
                    continue;
                }
                Nova::Acervo(_) | Nova::Tocador(_) | Nova::Escolhido(..) | Nova::IconeDaMusica(..) if self.musica.is_none() => continue,
                Nova::Acervo(a) => {
                    self.musica.as_mut().unwrap().chegou_acervo(a);
                    continue;
                }
                Nova::Tocador(t) => {
                    self.musica.as_mut().unwrap().tocador_disse(t);
                    continue;
                }
                Nova::Escolhido(pasta, s) => {
                    self.musica.as_mut().unwrap().escolhido(pasta, s);
                    continue;
                }
                Nova::IconeDaMusica(a, i) => {
                    self.musica.as_mut().unwrap().chegou_icone(&a, i);
                    continue;
                }
                Nova::OpenAi(r) => {
                    if let Some(m) = &mut self.medidores {
                        m.openai_disse(r);
                    }
                    continue;
                }
                Nova::Claude(vez, p) => {
                    // de uma pergunta que a pessoa já interrompeu, nada mais interessa
                    if vez == self.serv.linha_do_claude().vez() {
                        self.passo_do_claude(p);
                    }
                    continue;
                }
                Nova::Vidro(v) => {
                    self.widgets.vidro = v.clone();
                    if let Some(m) = &mut self.musica {
                        (m.vidro, m.sujo) = (v.clone(), true);
                    }
                    self.widgets.sujar_todos();
                    (self.dock.vidro, self.dock.sujo) = (v, true);
                    // só chega quando o papel de parede ou a tela mudam
                    self.rever_foto(true);
                    continue;
                }
                Nova::Foto(ok) => {
                    est.foto_recusada = !ok;
                    if !ok && est.cfg.mare_foto {
                        (est.cfg.mare_foto, self.foto) = (false, Some(false));
                        est.cfg.salvar();
                    }
                }
                Nova::Mare(codigo) => {
                    self.mare_acabou(codigo);
                    continue;
                }
            }
            self.ilha.sujo = true;
        }
    }

    fn abrir_ajustes(&mut self, dock: bool) {
        self.ilha.aba = if dock { ilha::Aba::Dock } else { ilha::Aba::Ilha };
        if self.ilha.painel != Some(Painel::Ajustes) {
            self.ilha.abrir(Painel::Ajustes, &mut self.est, &self.serv);
        }
        self.ilha.sujo = true;
    }

    fn guardar_fixados(&mut self) {
        self.est.cfg.fixados = self.dock.fixados();
        self.est.cfg.salvar();
    }

    fn linhas_menu(&self, c: Option<u32>) -> Vec<Linha> {
        let item = c.and_then(|c| self.dock.item(c));
        let mut v = vec![];
        match item.map(|i| (i, i.tipo)) {
            Some((i, Tipo::App)) => {
                for h in i.janelas.iter().take(9) {
                    v.push(Linha::nova(apps::titulo(*h), Some(Ico::Janela), M::Janela(*h)));
                }
                if !v.is_empty() {
                    v.push(Linha::Risco);
                }
                let nova = if i.janelas.is_empty() { "Abrir" } else { "Nova janela" };
                v.push(Linha::nova(nova, Some(Ico::Mais), M::Nova(i.chave)));
                match i.fixado {
                    true => v.push(Linha::nova("Tirar da dock", Some(Ico::AlfineteSem), M::Soltar(i.chave))),
                    false => v.push(Linha::nova("Manter na dock", Some(Ico::Alfinete), M::Fixar(i.chave))),
                }
                if !i.janelas.is_empty() {
                    v.push(Linha::Risco);
                    let t = if i.janelas.len() > 1 { "Fechar todas as janelas" } else { "Fechar" };
                    v.push(Linha::perigo(t, Some(Ico::Fechar), M::Fechar(i.chave)));
                }
            }
            Some((_, Tipo::Lixeira)) => {
                v.push(Linha::nova("Abrir a lixeira", Some(Ico::Pasta), M::AbrirLixeira));
                v.push(Linha::perigo("Esvaziar a lixeira", Some(Ico::Lixeira), M::Esvaziar));
            }
            _ => {
                v.push(Linha::nova("Ajustes da dock", Some(Ico::Engrenagem), M::Ajustes));
                v.push(Linha::Risco);
                v.push(Linha::perigo("Sair do Cais", Some(Ico::Energia), M::Sair));
            }
        }
        v
    }

    fn escolheu(&mut self, a: M) -> bool {
        sons::tocar(match a {
            M::Janela(_) | M::Nova(_) | M::AbrirLixeira | M::AppAdmin(_) | M::AppPasta(_) => Quando::App,
            M::Bloquear => Quando::Chave,
            _ => Quando::Botao,
        });
        match a {
            M::Janela(h) => apps::trazer(h),
            M::Nova(c) => self.dock.lancar(c, &self.serv),
            M::Fixar(c) | M::Soltar(c) => {
                self.dock.fixar(c, matches!(a, M::Fixar(_)));
                self.guardar_fixados();
            }
            M::Fechar(c) => {
                if let Some(i) = self.dock.item(c) {
                    i.janelas.iter().for_each(|h| apps::fechar(*h));
                }
            }
            M::AbrirLixeira => _ = self.serv.casca.send(Pedido::Abrir("shell:RecycleBinFolder".into())),
            M::Esvaziar => _ = self.serv.casca.send(Pedido::EsvaziarLixeira),
            M::Ajustes => self.abrir_ajustes(true),
            M::WidgetFormato(m) => {
                self.est.cfg.bateria_medio = m;
                self.est.cfg.salvar();
                self.rever_widgets();
            }
            M::WidgetSegundos => {
                self.est.cfg.ponteiro ^= true;
                self.est.cfg.salvar();
                self.rever_widgets();
            }
            M::FaroConversar => self.alternar_conversa(),
            M::FaroGraca => {
                if let Some(f) = &mut self.faro {
                    f.qualquer_graca(self.est.midia.tocando);
                }
            }
            M::FaroAjustes => {
                self.abrir_ajustes(false);
                self.ilha.aba = ilha::Aba::Ia;
            }
            M::FaroEsconder => {
                self.est.cfg.faro = false;
                self.est.cfg.salvar();
                self.rever_faro();
            }
            M::WidgetAjustes => {
                self.abrir_ajustes(false);
                self.ilha.aba = ilha::Aba::Widgets;
            }
            M::WidgetTirar(q) => {
                self.est.cfg.widgets[q as usize].ligado = false;
                self.est.cfg.salvar();
                self.rever_widgets();
            }
            M::Sair => return true,
            M::AppAbrir(i) | M::AppAdmin(i) | M::AppFixar(i) | M::AppPasta(i) => {
                let Some(app) = self.inicio.apps.get(i).cloned() else { return false };
                let abrir = format!("shell:AppsFolder\\{}", app.id);
                match a {
                    M::AppAbrir(_) => self.saida_inicio(inicio::Saida::Abrir(abrir)),
                    M::AppAdmin(_) => {
                        self.fechar_inicio();
                        sistema::abrir_como_admin(&app.exe);
                    }
                    M::AppPasta(_) => {
                        self.fechar_inicio();
                        sistema::mostrar_na_pasta(&app.exe);
                    }
                    _ => {
                        self.dock.fixar_novo(app.nome, abrir, app.id, app.exe, &self.serv);
                        self.guardar_fixados();
                    }
                }
            }
            M::AppRemover => self.saida_inicio(inicio::Saida::Abrir("ms-settings:appsfeatures".into())),
            M::Bloquear | M::Suspender | M::Reiniciar | M::Desligar => {
                self.fechar_inicio();
                match a {
                    M::Bloquear => self.bloquear(true),
                    M::Suspender => sistema::suspender(),
                    _ => sistema::desligar(a == M::Reiniciar),
                }
            }
        }
        false
    }
}
