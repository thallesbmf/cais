//! A tela de bloqueio "Maré", em um processo só dela: `Cais.exe --mare tela|ver|foto|foto-volta`.
//!
//! Ela só enfeita. Quem confere a pessoa é sempre o Windows, com o PIN dele, e o Cais nunca vê o que
//! foi digitado. E o que fugir do combinado (outra janela na frente, a placa de vídeo que falhou, este
//! processo encerrado à força) vira o bloqueio do próprio Windows, que não tem como contornar.
mod cena;
mod foto;
mod guarda;

use std::cell::RefCell;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Security::Credentials::UI::UserConsentVerificationResult;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_future::{AsyncStatus, IAsyncOperation};

use crate::anim::Suave;
use crate::config::Config;
use crate::janela::{AVISO_MARE, AVISO_MARE_SAI, AVISO_NOVIDADE};
use crate::mare::{self, Agua};
use crate::midia::{self, Midia};
use crate::sistema;
use crate::trabalho::{Avisa, Nova};
use cena::{Cena, Toque};

pub const CLASSE: PCWSTR = w!("CaisMare");
/// Uma tecla apertada, que o fio do teclado segurou. Vem com o código dela.
const AVISO_TECLA: u32 = WM_APP + 41;
/// Tempo da tela até o relógio e a água pararem no lugar.
const CHEGOU: f32 = 4.5;

/// Abre a maré em outro processo. Quem chama fica com ele, para saber como terminou.
pub fn chamar(modo: &str, central: HWND) -> std::io::Result<std::process::Child> {
    let c = std::process::Command::new(std::env::current_exe()?)
        .args(["--mare", modo, &std::process::id().to_string(), &(central.0 as isize).to_string()])
        .spawn()?;
    unsafe {
        // ela precisa de licença para vir para a frente
        let _ = AllowSetForegroundWindow(c.id());
    }
    Ok(c)
}

pub use foto::{no_lugar as foto_no_lugar, precisa as foto_mudou};
pub use guarda::area_normal;

/// O processo da maré. Devolve 0 quando terminou como devia; qualquer outro número faz o Cais
/// trancar o Windows.
pub fn rodar(args: &[String]) -> i32 {
    crate::registro::abrir("mare.log");
    std::panic::set_hook(Box::new(|p| crate::log!("parou: {p}")));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
    let modo = args.first().map_or("", |s| s.as_str());
    let n = |i: usize| args.get(i).and_then(|s| s.parse::<isize>().ok()).unwrap_or(0);
    let r = match modo {
        "tela" | "ver" => Bloqueio::novo(modo == "tela", n(1) as u32, HWND(n(2) as *mut _)).and_then(|mut b| b.rodar()),
        "foto" => foto::por(),
        "foto-volta" => foto::tirar(),
        #[cfg(feature = "demo")]
        "retratos" => retratos(),
        _ => return 1,
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            crate::log!("maré ({modo}): {e}");
            if modo == "tela" {
                sistema::bloquear();
            }
            2
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ev {
    Moveu(HWND, i32, i32),
    Clicou(HWND, i32, i32),
    Tecla(u16),
    /// O Windows trancou ou destrancou a sessão.
    Sessao(bool),
    /// O monitor apagou ou acendeu.
    Monitor(bool),
    Telas,
    Novidade,
    Fechar,
    /// A pessoa foi para outra janela.
    SemFoco,
    /// O computador está desligando, ou a pessoa saiu da conta.
    Desligando,
}

thread_local! {
    static FILA: RefCell<Vec<Ev>> = const { RefCell::new(vec![]) };
}

unsafe extern "system" fn procedimento(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ponto = || ((l.0 & 0xFFFF) as i16 as i32, ((l.0 >> 16) & 0xFFFF) as i16 as i32);
    let ev = match m {
        WM_MOUSEMOVE => Some(Ev::Moveu(h, ponto().0, ponto().1)),
        WM_LBUTTONDOWN => Some(Ev::Clicou(h, ponto().0, ponto().1)),
        WM_KEYDOWN | WM_SYSKEYDOWN | AVISO_TECLA => Some(Ev::Tecla(w.0 as u16)),
        WM_WTSSESSION_CHANGE => match w.0 as u32 {
            WTS_SESSION_LOCK => Some(Ev::Sessao(true)),
            WTS_SESSION_UNLOCK => Some(Ev::Sessao(false)),
            _ => None,
        },
        WM_POWERBROADCAST if w.0 as u32 == PBT_POWERSETTINGCHANGE && l.0 != 0 => {
            let s = unsafe { &*(l.0 as *const POWERBROADCAST_SETTING) };
            (s.PowerSetting == GUID_CONSOLE_DISPLAY_STATE).then_some(Ev::Monitor(s.Data[0] != 0))
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => Some(Ev::Telas),
        AVISO_NOVIDADE => Some(Ev::Novidade),
        WM_ACTIVATE if w.0 & 0xFFFF == 0 => Some(Ev::SemFoco),
        WM_CLOSE => Some(Ev::Fechar),
        WM_ENDSESSION if w.0 != 0 => Some(Ev::Desligando),
        // Alt+F4, e o Alt sozinho, que acenderia um menu que não existe
        WM_SYSCOMMAND if matches!(w.0 as u32 & 0xFFF0, SC_CLOSE | SC_KEYMENU | SC_MOVE | SC_MINIMIZE) => return LRESULT(0),
        WM_QUERYENDSESSION | WM_ERASEBKGND => return LRESULT(1),
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    };
    if let Some(e) = ev {
        FILA.with(|f| {
            let mut f = f.borrow_mut();
            // vários movimentos seguidos do mouse viram um só
            if let (Ev::Moveu(a, ..), Some(u @ Ev::Moveu(..))) = (e, f.last_mut()) {
                if matches!(u, Ev::Moveu(b, ..) if *b == a) {
                    *u = e;
                    return;
                }
            }
            f.push(e);
        });
    }
    LRESULT(0)
}

fn criar_janela(estilo: WINDOW_EX_STYLE, r: RECT) -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let c = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedimento),
            hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASSE,
            ..Default::default()
        };
        RegisterClassExW(&c);
        CreateWindowExW(estilo, CLASSE, w!("Cais - tela de bloqueio"), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(inst.into()), None)
    }
}

/// Os monitores, com o principal na frente.
fn monitores() -> Vec<RECT> {
    unsafe extern "system" fn um(_: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<RECT>)).push(*r) };
        true.into()
    }
    let mut v: Vec<RECT> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(um), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|r| (r.left, r.top) != (0, 0));
    v
}

/// A maré em um monitor.
struct Tela {
    h: HWND,
    lugar: RECT,
    jan: Option<mare::Janela>,
    /// Quanto o papel de parede dele é claro.
    claro: f32,
}

/// O papel de parede de cada monitor, com o principal na frente, e o quanto cada um é claro.
type Papeis = Vec<(RECT, tiny_skia::Pixmap, f32)>;

fn papeis() -> Papeis {
    let um = |r: RECT| {
        let p = cena::papel(r);
        let c = cena::claridade(&p);
        (r, p, c)
    };
    monitores().into_iter().map(um).collect()
}

impl Tela {
    fn nova(p: &mare::Pintor, (r, papel, claro): (RECT, tiny_skia::Pixmap, f32)) -> Result<Tela> {
        let h = criar_janela(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, r)?;
        let mut t = Tela { h, lugar: r, jan: None, claro };
        let tam = ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32);
        let mut j = mare::Janela::nova(p, h, tam)?;
        p.placa.imagem(&mut j.papel, &papel)?;
        t.jan = Some(j);
        Ok(t)
    }

    fn unidades(&self, x: i32, y: i32) -> (f32, f32) {
        let e = (self.lugar.bottom - self.lugar.top) as f32 / mare::ALTURA;
        (x as f32 / e, y as f32 / e)
    }
}

impl Drop for Tela {
    fn drop(&mut self) {
        self.jan = None;
        unsafe {
            let _ = DestroyWindow(self.h);
        }
    }
}

/// O Windows está pedindo o PIN.
struct Pedido {
    op: IAsyncOperation<UserConsentVerificationResult>,
    desde: Instant,
    /// A janela dele já apareceu.
    veio: bool,
    procurou: Instant,
}

struct Bloqueio {
    cfg: Config,
    /// De verdade; se não, é só para olhar, e qualquer tecla sai.
    tranca: bool,
    /// O Cais, que tranca o Windows se este processo cair; e o contrário também vale.
    pai: Option<HANDLE>,
    central_do_cais: HWND,
    /// Janela invisível que recebe os recados.
    central: HWND,
    cena: Cena,
    telas: Vec<Tela>,
    midia: std::sync::mpsc::Sender<midia::Cmd>,
    novas: Receiver<Nova>,
    /// Quem estava na frente quando ela chegou.
    antes: HWND,
    teclado: Option<guarda::Teclado>,
    comeco: Instant,
    /// Quando começou a sair, e de que altura.
    saindo: Option<(Instant, f32)>,
    pedido: Option<Pedido>,
    /// Alguém quer entrar, mas o Windows ainda não disse se tem um PIN.
    quer_entrar: Option<Instant>,
    recuo: Suave,
    /// Quando pedimos para o Windows trancar de verdade, quantas vezes, e se ele já trancou.
    trancando: Option<Instant>,
    pedidos: u32,
    trancado: bool,
    monitor_aceso: bool,
    /// Quantas conferidas seguidas alguém de fora estava na frente.
    intruso: u32,
    fora: u32,
    conferido: Instant,
    mexeu: Instant,
    mouse: (HWND, i32, i32),
    ponteiro: bool,
    fim: bool,
    quadros: u32,
}

impl Bloqueio {
    fn novo(tranca: bool, pid: u32, central_do_cais: HWND) -> Result<Bloqueio> {
        let agora = Instant::now();
        let antes = unsafe { GetForegroundWindow() };
        // o teclado primeiro: enquanto a tela não vem, ninguém digita nada
        let central = criar_janela(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, RECT::default())?;
        let teclado = if tranca { Some(guarda::Teclado::prender(central)?) } else { None };
        let pai = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok() };
        if tranca {
            unsafe { WTSRegisterSessionNotification(central, NOTIFY_FOR_THIS_SESSION)? };
            guarda::procurar_hello();
        }
        unsafe {
            let _ = RegisterPowerSettingNotification(HANDLE(central.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        }
        let cfg = Config::ler();
        // abrir as imagens demora tanto quanto preparar a placa de vídeo: vão as duas coisas juntas
        let papeis = std::thread::spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            papeis()
        });
        let mut cena = Cena::nova(&cfg)?;
        cena.dizer(if tranca { "Aperte qualquer tecla para entrar" } else { "Aperte qualquer tecla para sair" });
        let telas = Self::montar(&mut cena, papeis.join().map_err(|_| Error::empty())?)?;
        let (avisa, novas) = Avisa::novo(central);
        crate::log!("maré: {} tela(s) em {} ms{}", telas.len(), agora.elapsed().as_millis(), if tranca { "" } else { ", só para olhar" });
        Ok(Bloqueio {
            midia: midia::iniciar(avisa),
            cfg,
            tranca,
            pai,
            central_do_cais,
            central,
            cena,
            telas,
            novas,
            antes,
            teclado,
            comeco: Instant::now(),
            saindo: None,
            pedido: None,
            quer_entrar: None,
            recuo: Suave::nova(0.0, 7.0),
            trancando: None,
            pedidos: 0,
            trancado: false,
            monitor_aceso: true,
            intruso: 0,
            fora: 0,
            conferido: Instant::now(),
            mexeu: Instant::now(),
            mouse: (HWND::default(), 0, 0),
            ponteiro: true,
            fim: false,
            quadros: 0,
        })
    }

    fn montar(cena: &mut Cena, papeis: Papeis) -> Result<Vec<Tela>> {
        let telas = papeis.into_iter().map(|p| Tela::nova(&cena.pintor, p)).collect::<Result<Vec<_>>>()?;
        let p = telas.first().ok_or_else(Error::empty)?;
        cena.medir(p.lugar);
        Ok(telas)
    }

    fn rodar(&mut self) -> Result<()> {
        let mut antes = Instant::now();
        self.comeco = antes;
        self.desenhar(0.0)?;
        for t in &self.telas {
            unsafe {
                let _ = ShowWindow(t.h, SW_SHOWNOACTIVATE);
            }
        }
        self.para_a_frente();
        unsafe {
            let _ = PostMessageW(Some(self.central_do_cais), AVISO_MARE, WPARAM(0), LPARAM(0));
        }
        let hz = ritmo_do_monitor();
        while !self.fim {
            self.receber();
            if self.tranca && self.saindo.is_none() {
                self.vigiar();
                self.acompanhar_pin();
                if self.quer_entrar.is_some() {
                    self.chamar();
                }
            }
            if self.saindo.is_some_and(|(d, _)| d.elapsed().as_secs_f32() >= mare::SAIDA) {
                break;
            }
            if self.trancado || !self.monitor_aceso {
                // ninguém está vendo
                antes = Instant::now();
                esperar(200);
                continue;
            }
            let agora = Instant::now();
            let dt = agora.duration_since(antes).as_secs_f32().min(0.1);
            antes = agora;
            self.recuo.ir(if self.pedido.is_some() { 1.0 } else { 0.0 });
            let mexe = self.recuo.passo(dt) | self.cena.passo(dt);
            let vivo = mexe || self.saindo.is_some() || self.comeco.elapsed().as_secs_f32() < CHEGOU || self.mexeu.elapsed() < Duration::from_secs(3);
            // parada, a água corre com metade dos quadros
            let quadros = if vivo { 60.0 } else { 30.0 };
            self.desenhar(hz / quadros)?;
            self.esconder_ponteiro();
            // sem o monitor marcando o ritmo, espera por conta própria
            let falta = 1.0 / quadros * 0.8 - agora.elapsed().as_secs_f32();
            if falta > 0.004 {
                std::thread::sleep(Duration::from_secs_f32(falta));
            }
        }
        let t = self.comeco.elapsed().as_secs_f32();
        crate::log!("maré: {} quadros em {t:.1} s", self.quadros);
        self.teclado = None;
        Ok(())
    }

    fn agua(&self) -> Agua {
        match self.saindo {
            Some((d, de)) => mare::saindo(d.elapsed().as_secs_f32(), de),
            None => mare::chegando(self.comeco.elapsed().as_secs_f32()),
        }
    }

    fn desenhar(&mut self, espera: f32) -> Result<()> {
        let agua = self.agua();
        // o cartão chega depois da água e some antes dela
        self.cena.cartao = match self.saindo {
            Some((d, _)) => 1.0 - (d.elapsed().as_secs_f32() / 0.22).min(1.0),
            None => ((self.comeco.elapsed().as_secs_f32() - mare::ENCHE - 1.0) / 0.6).clamp(0.0, 1.0),
        } * (1.0 - self.recuo.v * 0.9);
        self.cena.preparar()?;
        for (i, t) in self.telas.iter().enumerate() {
            let Some(j) = &t.jan else { continue };
            let d = self.cena.dados(j.tam, agua, i == 0, t.claro, self.recuo.v, j.transparente());
            // só a primeira espera o monitor; as outras vão junto
            self.cena.pintor.quadro(j, &d, if i == 0 { espera.round().clamp(1.0, 4.0) as u32 } else { 0 })?;
        }
        self.quadros += 1;
        Ok(())
    }

    // ------------------------------------------------------------ o que chega

    fn receber(&mut self) {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        for e in FILA.with(|f| std::mem::take(&mut *f.borrow_mut())) {
            self.tratar(e);
        }
    }

    fn tratar(&mut self, e: Ev) {
        match e {
            Ev::Moveu(h, x, y) => {
                // a janela que aparece embaixo do mouse conta como movimento; esse não vale
                let antes = std::mem::replace(&mut self.mouse, (h, x, y));
                if antes.0 != h || (antes.1, antes.2) == (x, y) {
                    return;
                }
                self.mexeu = Instant::now();
                self.cena.dica();
                if let Some(p) = self.no_principal(h, x, y) {
                    self.cena.moveu(p);
                }
            }
            Ev::Clicou(h, x, y) => {
                self.mexeu = Instant::now();
                let p = self.no_principal(h, x, y);
                match p.and_then(|p| self.cena.clicou(p)) {
                    Some(Toque::Cartao) => {}
                    Some(Toque::Musica(c)) => _ = self.midia.send(c),
                    None => self.chamar(),
                }
            }
            Ev::Tecla(k) if guarda::acorda(k) => self.chamar(),
            Ev::Tecla(_) => {}
            Ev::Sessao(true) => {
                crate::log!("o Windows trancou");
                // a tela dele também precisa ouvir o teclado
                guarda::prender_teclas(false);
                (self.trancado, self.trancando, self.pedido) = (true, None, None);
            }
            Ev::Sessao(false) if self.trancado => {
                // a pessoa já passou pela tela do Windows
                crate::log!("o Windows destrancou");
                self.trancado = false;
                self.sair();
            }
            Ev::Sessao(false) => {}
            Ev::Monitor(sim) => {
                self.monitor_aceso = sim;
                if sim {
                    self.cena.recomecar();
                }
            }
            Ev::Telas => {
                let v = monitores();
                if v.is_empty() || v.iter().eq(self.telas.iter().map(|t| &t.lugar)) {
                    return;
                }
                crate::log!("maré: as telas mudaram");
                match Self::montar(&mut self.cena, papeis()) {
                    Ok(novas) => {
                        for t in &novas {
                            unsafe {
                                let _ = ShowWindow(t.h, SW_SHOWNOACTIVATE);
                            }
                        }
                        self.telas = novas;
                        self.para_a_frente();
                    }
                    Err(e) => self.trancar(&format!("as telas mudaram: {e}")),
                }
            }
            Ev::Novidade => {
                while let Ok(n) = self.novas.try_recv() {
                    if let Nova::Midia(m) = n {
                        self.cena.musica(if self.cfg.mare_musica { m } else { Midia::default() });
                    }
                }
            }
            Ev::Fechar if !self.tranca => self.sair(),
            Ev::SemFoco if !self.tranca && self.comeco.elapsed() > Duration::from_millis(1500) => self.sair(),
            Ev::SemFoco => {}
            Ev::Fechar => {}
            Ev::Desligando => self.fim = true,
        }
    }

    /// Um ponto da tela do relógio, nas medidas do desenho.
    fn no_principal(&self, h: HWND, x: i32, y: i32) -> Option<(f32, f32)> {
        self.telas.first().filter(|t| t.h == h).map(|t| t.unidades(x, y))
    }

    fn esconder_ponteiro(&mut self) {
        let quer = self.mexeu.elapsed() < Duration::from_secs(3) || self.pedido.is_some() || self.saindo.is_some();
        if quer != self.ponteiro {
            self.ponteiro = quer;
            unsafe { ShowCursor(quer) };
        }
    }

    // ------------------------------------------------------------ entrar de volta

    /// Alguém apertou uma tecla ou clicou: hora de conferir quem é.
    fn chamar(&mut self) {
        // o fim do próprio atalho que trancou a tela não conta
        if self.saindo.is_some() || self.pedido.is_some() || self.trancando.is_some() || self.comeco.elapsed().as_secs_f32() < mare::ENCHE {
            return;
        }
        if !self.tranca || !self.cfg.mare_pin {
            return self.sair();
        }
        let desde = *self.quer_entrar.get_or_insert_with(Instant::now);
        match guarda::tem_hello() {
            None if desde.elapsed() < Duration::from_secs(3) => return,
            Some(true) => self.quer_entrar = None,
            _ => {
                self.quer_entrar = None;
                return self.trancar("este Windows não tem PIN: quem pede a senha é a tela dele");
            }
        }
        self.para_a_frente();
        // daqui em diante quem ouve o teclado é o pedido do Windows
        guarda::prender_teclas(false);
        match guarda::pedir_pin(self.telas[0].h) {
            Ok(op) => self.pedido = Some(Pedido { op, desde: Instant::now(), veio: false, procurou: Instant::now() }),
            Err(e) => self.trancar(&format!("pedido do PIN: {e}")),
        }
    }

    fn acompanhar_pin(&mut self) {
        let Some(p) = &mut self.pedido else { return };
        if !p.veio && p.procurou.elapsed() > Duration::from_millis(250) {
            p.procurou = Instant::now();
            if let Some(h) = guarda::achar_pin(self.telas[0].h) {
                p.veio = true;
                crate::log!("o pedido do PIN veio em {} ms: {}", p.desde.elapsed().as_millis(), guarda::nome(h));
                guarda::por_cima(h, self.telas[0].h);
                guarda::tomar_a_vez(h);
            }
        }
        let r = match p.op.Status() {
            Ok(AsyncStatus::Started) if p.veio || p.desde.elapsed() < Duration::from_secs(7) => return,
            Ok(AsyncStatus::Started) => return self.trancar("o pedido do PIN não apareceu"),
            Ok(AsyncStatus::Completed) => p.op.GetResults(),
            _ => Err(Error::empty()),
        };
        self.pedido = None;
        guarda::prender_teclas(true);
        match r {
            Ok(UserConsentVerificationResult::Verified) => self.sair(),
            Ok(UserConsentVerificationResult::Canceled) => {
                self.mexeu = Instant::now();
                self.para_a_frente();
            }
            r => self.trancar(&format!("o PIN não pôde ser pedido: {r:?}")),
        }
    }

    /// A maré sobe, vai embora e deixa a área de trabalho.
    fn sair(&mut self) {
        if self.saindo.is_some() {
            return;
        }
        self.saindo = Some((Instant::now(), self.agua().linha.max(-46.0)));
        self.pedido = None;
        self.teclado = None;
        unsafe {
            // o Cais volta a se desenhar, para já estar pronto quando a água baixar
            let _ = PostMessageW(Some(self.central_do_cais), AVISO_MARE_SAI, WPARAM(0), LPARAM(0));
            // devolve a vez a quem estava usando, a não ser que a pessoa já tenha ido para outra janela
            let f = GetForegroundWindow();
            if self.telas.iter().any(|t| t.h == f) && IsWindow(Some(self.antes)).as_bool() {
                let _ = SetForegroundWindow(self.antes);
            }
        }
    }

    // ------------------------------------------------------------ a guarda

    /// Passa a vez para a tela de bloqueio do Windows. A maré continua por baixo dela.
    fn trancar(&mut self, motivo: &str) {
        if self.trancado || self.trancando.is_some() {
            return;
        }
        crate::log!("trancando o Windows: {motivo}");
        if let Some(p) = self.pedido.take() {
            let _ = p.op.Cancel();
        }
        guarda::prender_teclas(true);
        (self.trancando, self.pedidos) = (Some(Instant::now()), 1);
        sistema::bloquear();
    }

    /// O Windows ainda não se trancou.
    fn insistir(&mut self) {
        if self.pedidos < 3 {
            (self.trancando, self.pedidos) = (Some(Instant::now()), self.pedidos + 1);
            return sistema::bloquear();
        }
        self.trancando = None;
        crate::log!("o Windows não se trancou");
        // com um PIN, a maré continua aqui e pede de novo. Sem ele, não há como conferir ninguém, e a
        // pessoa não pode ficar presa.
        if guarda::tem_hello() != Some(true) {
            self.sair();
        }
    }

    fn para_a_frente(&self) {
        for t in &self.telas {
            unsafe {
                let _ = SetWindowPos(t.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        let Some(t) = self.telas.first() else { return };
        guarda::tomar_a_vez(t.h);
    }

    fn vigiar(&mut self) {
        if self.trancado || self.conferido.elapsed() < Duration::from_millis(40) {
            return;
        }
        self.conferido = Instant::now();
        let f = unsafe { GetForegroundWindow() };
        let minha = self.telas.iter().any(|t| t.h == f);
        if let Some(d) = self.trancando {
            if !minha {
                self.para_a_frente();
            }
            // na tela do Ctrl+Alt+Del ele pode não atender; na área de trabalho, sempre atende
            if d.elapsed() > Duration::from_secs(5) && guarda::area_normal() {
                self.insistir();
            }
            return;
        }
        if self.pai.is_some_and(|p| unsafe { WaitForSingleObject(p, 0) } == WAIT_OBJECT_0) {
            self.pai = None;
            return self.trancar("o Cais fechou");
        }
        // a tela do Ctrl+Alt+Del e a das permissões ficam em outro lugar, onde a maré não chega
        self.fora = if guarda::area_normal() { 0 } else { self.fora + 1 };
        if self.fora > 1 {
            return self.trancar("Ctrl+Alt+Del ou um pedido de permissão");
        }
        if minha {
            self.intruso = 0;
            return;
        }
        if let Some(p) = &self.pedido {
            if guarda::e_do_pin(f, self.telas[0].h) {
                self.intruso = 0;
                return;
            }
            // a janela do PIN demora um pouco para aparecer
            if !p.veio && p.desde.elapsed() < Duration::from_secs(5) {
                return;
            }
        }
        self.intruso += 1;
        // logo que chega, ela ainda disputa a frente com quem estava lá
        let paciencia = if self.comeco.elapsed() < Duration::from_secs(2) { 40 } else { 5 };
        if self.intruso > paciencia {
            return self.trancar(&format!("outra janela na frente: {}", guarda::nome(f)));
        }
        if self.pedido.is_none() {
            self.para_a_frente();
        }
    }
}

impl Drop for Bloqueio {
    fn drop(&mut self) {
        self.telas.clear();
        unsafe {
            if self.tranca {
                let _ = WTSUnRegisterSessionNotification(self.central);
            }
            let _ = DestroyWindow(self.central);
            if let Some(p) = self.pai {
                let _ = CloseHandle(p);
            }
        }
    }
}

/// Dorme até chegar um recado, ou até o tempo acabar.
fn esperar(ms: u32) {
    unsafe {
        MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}

/// Quantas vezes por segundo o monitor troca de imagem.
fn ritmo_do_monitor() -> f32 {
    let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let r = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut t) };
    let (n, d) = (t.rateRefresh.uiNumerator, t.rateRefresh.uiDenominator);
    if r.is_ok() && n > 0 && d > 0 { (n as f32 / d as f32).clamp(24.0, 500.0) } else { 60.0 }
}

/// Desenha alguns instantes da maré em arquivos, para conferir o desenho sem abrir janela nenhuma.
#[cfg(feature = "demo")]
fn retratos() -> Result<()> {
    let pasta = crate::registro::pasta();
    let ler = |n: &str, p: f32| std::env::var(n).ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(p);
    let r = RECT { left: 0, top: 0, right: ler("L", 1920.0) as i32, bottom: ler("A", 1080.0) as i32 };
    let mut c = Cena::nova(&Config::ler())?;
    c.musica(Midia { ativa: true, titulo: "Nome da música".into(), artista: "Artista".into(), tocando: true, ..Default::default() });
    c.cartao = 1.0;
    c.medir(r);
    let pingos = [(1010.0, 640.0, 0.5, 1.0), (560.0, 700.0, 1.1, 0.6)];
    let parada = mare::chegando(8.0);
    for (nome, agua, t, recuo, vira) in [
        ("subindo", mare::chegando(0.5), 0.5, 0.0, None),
        ("descendo", mare::chegando(1.25), 1.25, 0.0, None),
        ("parada", parada, 4.4, 0.0, None),
        ("pin", parada, 9.0, 1.0, None),
        ("saindo", mare::saindo(1.0, mare::PISO), 12.0, 0.0, None),
        ("vira1", parada, 4.4, 0.0, Some(0.2)),
        ("vira2", parada, 4.5, 0.0, Some(0.5)),
        ("vira3", parada, 4.6, 0.0, Some(0.8)),
    ] {
        if let Some(k) = vira {
            c.virando("09:59", "10:00", k)?;
        }
        let p = c.instante(r, agua, t, recuo, &pingos)?;
        let mut v = vec![];
        for n in [p.width() as i32, p.height() as i32, 0, 0] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v.extend_from_slice(p.data());
        let _ = std::fs::write(pasta.join(format!("mare_{nome}.bin")), v);
    }
    Ok(())
}
