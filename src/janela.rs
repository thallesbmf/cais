//! Janelas transparentes e a fila de eventos.
//!
//! O Windows chama `procedimento` a qualquer momento, até no meio de outra chamada nossa.
//! Por isso ele só anota o que aconteceu em uma fila; quem trata é o laço principal.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tiny_skia::PixmapMut;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::grafico::Tela;

pub const AVISO_NOVIDADE: u32 = WM_APP + 1;
pub const AVISO_SOM: u32 = WM_APP + 2;
pub const AVISO_SAIDA_SOM: u32 = WM_APP + 3;
pub const AVISO_ABRIR_AJUSTES: u32 = WM_APP + 4;
/// A tecla Windows foi apertada e solta sozinha.
pub const AVISO_INICIO: u32 = WM_APP + 5;
/// Windows+E.
pub const AVISO_ARQUIVOS: u32 = WM_APP + 6;
/// Windows+Tab.
pub const AVISO_VISAO: u32 = WM_APP + 7;
/// Alt+Tab, e as teclas que valem enquanto o Alt está apertado.
pub const AVISO_TROCA: u32 = WM_APP + 30;
pub const AVISO_TROCA_VOLTA: u32 = WM_APP + 31;
pub const AVISO_TROCA_ACIMA: u32 = WM_APP + 32;
pub const AVISO_TROCA_ABAIXO: u32 = WM_APP + 33;
pub const AVISO_TROCA_FIM: u32 = WM_APP + 34;
pub const AVISO_TROCA_DESISTE: u32 = WM_APP + 35;
pub const AVISO_TROCA_FECHA: u32 = WM_APP + 36;
/// A tela de bloqueio cobriu tudo, e depois, está indo embora.
pub const AVISO_MARE: u32 = WM_APP + 40;
pub const AVISO_MARE_SAI: u32 = WM_APP + 42;

/// Largura e altura de uma janela, em pixels.
pub fn tamanho(h: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(h, &mut r) };
    (r.right - r.left, r.bottom - r.top)
}

/// Com a tela de bloqueio aberta, nenhuma janela nossa pode passar para cima dela.
pub static TRANCADO: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ev {
    Move(HWND, i32, i32),
    Sai(HWND),
    Baixo(HWND, i32, i32),
    /// Segundo clique de um clique duplo; vem depois do `Baixo` dele.
    Dois(HWND, i32, i32),
    Cima(HWND, i32, i32),
    Direito(HWND, i32, i32),
    Meio(HWND, i32, i32),
    Roda(HWND, i32),
    Relogio(usize),
    Casca(u32, HWND),
    Aviso(u32),
    TelaMudou,
    AjusteMudou,
    BarraCriada,
    /// Outra janela veio para a frente, mudou de lugar ou foi minimizada.
    JanelasMudaram,
    /// Uma janela começou a ser arrastada, ou foi solta.
    Arrasto(Option<HWND>),
    /// Uma janela do sistema apareceu, sumiu ou andou: pode ser o aviso do canto da tela.
    Canto(HWND, u32),
    /// Um botão do mouse desceu em qualquer lugar da tela.
    CliqueGlobal,
    /// Teclado, só para a janela que pediu foco.
    Letra(char),
    Tecla(VIRTUAL_KEY),
    /// A janela com foco perdeu a vez para outra.
    SemFoco(HWND),
    /// Uma das teclas que o Cais pediu para o Windows.
    Atalho(u32),
    /// Outro programa minimizou uma janela nossa.
    Minimizada(HWND),
    /// O complemento do app do Claude contou algo: está em `recado()`.
    Recado,
    Encerrar,
}

thread_local! {
    static FILA: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static ESPECIAIS: RefCell<(u32, u32)> = const { RefCell::new((0, 0)) };
    /// Primeira metade de um caractere que vem em duas mensagens (emoji).
    static METADE: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
}

/// Junta as metades de caracteres longos.
fn letra(u: u16) -> Option<char> {
    if (0xD800..0xDC00).contains(&u) {
        METADE.set(u);
        return None;
    }
    let antes = METADE.replace(0);
    let v = if (0xDC00..0xE000).contains(&u) { vec![antes, u] } else { vec![u] };
    char::decode_utf16(v).next().and_then(|r| r.ok()).filter(|c| !c.is_control())
}

pub fn proximo() -> Option<Ev> {
    FILA.with(|f| f.borrow_mut().pop_front())
}

pub fn anotar(e: Ev) {
    FILA.with(|f| {
        let mut f = f.borrow_mut();
        // vários movimentos seguidos do mouse viram um só
        if let (Ev::Move(a, ..), Some(Ev::Move(b, x, y))) = (e, f.back_mut()) {
            if a == *b {
                if let Ev::Move(_, nx, ny) = e {
                    (*x, *y) = (nx, ny);
                }
                return;
            }
        }
        f.push_back(e);
    });
}

fn ponto(l: LPARAM) -> (i32, i32) {
    ((l.0 & 0xFFFF) as i16 as i32, ((l.0 >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn procedimento(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (x, y) = ponto(l);
    match m {
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut t);
            }
            anotar(Ev::Move(h, x, y));
        }
        WM_MOUSELEAVE => anotar(Ev::Sai(h)),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            unsafe {
                SetCapture(h);
            }
            anotar(Ev::Baixo(h, x, y));
            if m == WM_LBUTTONDBLCLK {
                anotar(Ev::Dois(h, x, y));
            }
        }
        WM_LBUTTONUP => {
            unsafe {
                let _ = ReleaseCapture();
            }
            anotar(Ev::Cima(h, x, y));
        }
        WM_RBUTTONUP => anotar(Ev::Direito(h, x, y)),
        WM_MBUTTONUP => anotar(Ev::Meio(h, x, y)),
        WM_MOUSEWHEEL => anotar(Ev::Roda(h, ((w.0 >> 16) & 0xFFFF) as i16 as i32)),
        WM_INPUT => {
            if clique_bruto(l) {
                anotar(Ev::CliqueGlobal);
            }
            return unsafe { DefWindowProcW(h, m, w, l) };
        }
        WM_MOUSEACTIVATE => {
            let foca = unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32 & WS_EX_NOACTIVATE.0 == 0;
            return LRESULT(if foca { MA_ACTIVATE } else { MA_NOACTIVATE } as isize);
        }
        WM_CHAR => {
            if let Some(c) = letra(w.0 as u16) {
                anotar(Ev::Letra(c));
            }
        }
        WM_KEYDOWN => anotar(Ev::Tecla(VIRTUAL_KEY(w.0 as u16))),
        WM_ACTIVATE if w.0 & 0xFFFF == 0 => anotar(Ev::SemFoco(h)),
        WM_SIZE if w.0 as u32 == SIZE_MINIMIZED => anotar(Ev::Minimizada(h)),
        WM_TIMER => anotar(Ev::Relogio(w.0)),
        WM_HOTKEY => anotar(Ev::Atalho(w.0 as u32)),
        WM_DISPLAYCHANGE | WM_DPICHANGED => anotar(Ev::TelaMudou),
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
            anotar(Ev::AjusteMudou);
            return unsafe { DefWindowProcW(h, m, w, l) };
        }
        WM_CLOSE | WM_ENDSESSION => {
            if m == WM_CLOSE || w.0 != 0 {
                anotar(Ev::Encerrar);
            }
        }
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_COPYDATA => {
            let c = unsafe { &*(l.0 as *const COPYDATASTRUCT) };
            if c.dwData != RECADO || c.cbData > 400 {
                return LRESULT(0);
            }
            let b = if c.cbData == 0 { &[] } else { unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) } };
            CHEGOU.with(|r| *r.borrow_mut() = String::from_utf8_lossy(b).into_owned());
            anotar(Ev::Recado);
            return LRESULT(1);
        }
        WM_ERASEBKGND => return LRESULT(1),
        _ if (WM_APP..WM_APP + 64).contains(&m) => anotar(Ev::Aviso(m)),
        _ => {
            let (casca, barra) = ESPECIAIS.with(|e| *e.borrow());
            if casca != 0 && m == casca {
                anotar(Ev::Casca(w.0 as u32, HWND(l.0 as *mut _)));
                return LRESULT(0);
            }
            if barra != 0 && m == barra {
                anotar(Ev::BarraCriada);
                return LRESULT(0);
            }
            return unsafe { DefWindowProcW(h, m, w, l) };
        }
    }
    LRESULT(0)
}

/// Por quanto tempo vale um recado do Claude sem ser renovado: a luz não pode ficar acesa à toa.
pub const VALE_O_RECADO: Duration = Duration::from_secs(180);
/// Como uma janela do Cais reconhece o recado.
const RECADO: usize = 0x4341_4953;

thread_local! {
    static CHEGOU: RefCell<String> = const { RefCell::new(String::new()) };
}

/// O último recado que chegou.
pub fn recado() -> String {
    CHEGOU.with(|r| r.take())
}

/// Entrega ao Cais que está aberto, de outro processo, o que o Claude está fazendo. Devolve `false` se
/// não há nenhum.
pub fn levar_recado(texto: &str) -> bool {
    let mut n = texto.len().min(400);
    while !texto.is_char_boundary(n) {
        n -= 1;
    }
    let c = COPYDATASTRUCT { dwData: RECADO, cbData: n as u32, lpData: texto.as_ptr() as *mut _ };
    let mut r = 0usize;
    unsafe {
        let Ok(h) = FindWindowW(w!("CaisCentral"), None) else { return false };
        SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&c as *const _ as isize), SMTO_ABORTIFHUNG, 1500, Some(&mut r));
    }
    r == 1
}

fn clique_bruto(l: LPARAM) -> bool {
    unsafe {
        let mut r = RAWINPUT::default();
        let mut n = size_of::<RAWINPUT>() as u32;
        let cab = size_of::<RAWINPUTHEADER>() as u32;
        let lido = GetRawInputData(HRAWINPUT(l.0 as *mut _), RID_INPUT, Some(&mut r as *mut _ as *mut _), &mut n, cab);
        if lido == u32::MAX || r.header.dwType != RIM_TYPEMOUSE.0 {
            return false;
        }
        let b = r.data.mouse.Anonymous.Anonymous.usButtonFlags as u32;
        b & (RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN) != 0
    }
}

/// Liga ou desliga o aviso de cliques em qualquer lugar da tela. Fica ligado só enquanto
/// há um painel aberto, para saber quando fechar.
pub fn ouvir_cliques(central: HWND, sim: bool) {
    let d = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: if sim { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if sim { central } else { HWND::default() },
    };
    if let Err(e) = unsafe { RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32) } {
        crate::log!("cliques globais: {e}");
    }
}

pub fn registrar_classe(nome: PCWSTR) {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let c = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(procedimento),
            hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(Some(inst.into()), PCWSTR(1 as *const u16)).unwrap_or_default(),
            lpszClassName: nome,
            ..Default::default()
        };
        RegisterClassExW(&c);
        let casca = RegisterWindowMessageW(w!("SHELLHOOK"));
        let barra = RegisterWindowMessageW(w!("TaskbarCreated"));
        ESPECIAIS.with(|e| *e.borrow_mut() = (casca, barra));
    }
}

/// Janela invisível que recebe os recados do sistema e dos outros fios.
pub fn criar_central(classe: PCWSTR) -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            classe,
            w!("Cais"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(inst.into()),
            None,
        )
    }
}

/// Uma janela sem borda, com transparência por pixel, sempre por cima e que não rouba o foco.
pub struct Camada {
    pub h: HWND,
    tela: Option<Tela>,
    pub x: i32,
    pub y: i32,
    visivel: bool,
    /// Opacidade da janela inteira, sem precisar redesenhar.
    pub alfa: f32,
    /// Quem estava na frente antes de esta janela pedir o teclado.
    antes: Option<HWND>,
    /// Mora na área de trabalho, por baixo das outras janelas.
    no_fundo: bool,
}

impl Camada {
    pub fn nova(classe: PCWSTR, titulo: PCWSTR) -> Result<Camada> {
        Self::criar(classe, titulo, WS_EX_TOPMOST)
    }

    /// Uma janela que fica logo acima do papel de parede.
    pub fn da_mesa(classe: PCWSTR, titulo: PCWSTR) -> Result<Camada> {
        let mut c = Self::criar(classe, titulo, WINDOW_EX_STYLE(0))?;
        c.no_fundo = true;
        Ok(c)
    }

    fn criar(classe: PCWSTR, titulo: PCWSTR, mais: WINDOW_EX_STYLE) -> Result<Camada> {
        unsafe {
            let inst = GetModuleHandleW(None)?;
            let h = CreateWindowExW(
                WS_EX_LAYERED | mais | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                classe,
                titulo,
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(inst.into()),
                None,
            )?;
            Ok(Camada { h, tela: None, x: 0, y: 0, visivel: false, alfa: 1.0, antes: None, no_fundo: false })
        }
    }

    /// Um lugar vago, para emprestar a janela de verdade durante o desenho.
    pub fn vazia() -> Camada {
        Camada { h: HWND::default(), tela: None, x: 0, y: 0, visivel: false, alfa: 1.0, antes: None, no_fundo: false }
    }

    pub fn visivel(&self) -> bool {
        self.visivel
    }

    pub fn mostrar(&mut self, sim: bool) {
        if self.visivel == sim {
            return;
        }
        self.visivel = sim;
        unsafe {
            let _ = ShowWindow(self.h, if sim { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if sim {
                self.para_cima();
            }
        }
    }

    /// Pede ou devolve o teclado. Fora desses momentos a janela nunca rouba o foco. Devolve `true` se
    /// mudou algo.
    pub fn focar(&mut self, sim: bool) -> bool {
        tomar_teclado(self.h, &mut self.antes, sim)
    }

    /// Os cliques passam direto para o que estiver embaixo.
    pub fn deixar_passar(&self) {
        unsafe {
            let ex = GetWindowLongW(self.h, GWL_EXSTYLE) as u32;
            SetWindowLongW(self.h, GWL_EXSTYLE, (ex | WS_EX_TRANSPARENT.0) as i32);
        }
    }

    /// Desfaz um "minimizar" vindo de fora: a ilha e a dock não têm para onde ir.
    pub fn restaurar(&self) {
        if self.visivel {
            unsafe {
                let _ = ShowWindow(self.h, SW_SHOWNOACTIVATE);
            }
            self.para_cima();
        }
    }

    pub fn para_cima(&self) {
        if self.no_fundo {
            return crate::widget::assentar(&[self.h]);
        }
        if TRANCADO.load(Ordering::Relaxed) {
            return;
        }
        unsafe {
            let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Fica logo abaixo desta outra janela.
    pub fn abaixo_de(&self, h: HWND) {
        unsafe {
            let _ = SetWindowPos(self.h, Some(h), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Desenha um quadro e entrega ao Windows já na posição e no tamanho certos.
    pub fn quadro(&mut self, x: i32, y: i32, larg: i32, alt: i32, pinta: impl FnOnce(PixmapMut)) {
        let (larg, alt) = (larg.max(1), alt.max(1));
        let serve = matches!(&self.tela, Some(t) if t.larg == larg && t.alt == alt);
        if !serve {
            self.tela = None;
            self.tela = Tela::nova(larg, alt);
        }
        let Some(t) = &mut self.tela else { return };
        t.bytes().fill(0);
        pinta(t.pix());
        self.mover(x, y);
    }

    /// Já há um desenho deste tamanho guardado?
    pub fn pronta(&self, larg: i32, alt: i32) -> bool {
        matches!(&self.tela, Some(t) if t.larg == larg && t.alt == alt)
    }

    /// Mexe só em um pedaço do desenho que já está na tela.
    pub fn retocar(&mut self, pedaco: RECT, pinta: impl FnOnce(PixmapMut)) {
        let Some(t) = &mut self.tela else { return };
        let r = RECT { left: pedaco.left.max(0), top: pedaco.top.max(0), right: pedaco.right.min(t.larg), bottom: pedaco.bottom.min(t.alt) };
        if r.right <= r.left || r.bottom <= r.top {
            return;
        }
        pinta(t.pix());
        self.entregar(self.x, self.y, Some(r));
    }

    /// Entrega ao Windows o desenho que já está pronto, na posição e na opacidade dadas.
    pub fn mover(&mut self, x: i32, y: i32) {
        self.entregar(x, y, None);
    }

    fn entregar(&mut self, x: i32, y: i32, pedaco: Option<RECT>) {
        let Some(t) = &self.tela else { return };
        (self.x, self.y) = (x, y);
        unsafe {
            let _ = GdiFlush();
            let mistura = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (self.alfa.clamp(0.0, 1.0) * 255.0).round() as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let (onde, tam, zero) = (POINT { x, y }, SIZE { cx: t.larg, cy: t.alt }, POINT { x: 0, y: 0 });
            let i = UPDATELAYEREDWINDOWINFO {
                cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                pptDst: &onde,
                psize: &tam,
                hdcSrc: t.dc,
                pptSrc: &zero,
                pblend: &mistura,
                dwFlags: ULW_ALPHA,
                prcDirty: pedaco.as_ref().map_or(std::ptr::null(), |r| r as *const RECT),
                ..Default::default()
            };
            let r = UpdateLayeredWindowIndirect(self.h, &i).ok();
            if let Err(e) = r {
                crate::log!("falha ao entregar quadro {}x{}: {e}", t.larg, t.alt);
            }
        }
    }

    #[cfg(feature = "demo")]
    pub fn salvar(&mut self, nome: &str) {
        if let Some(t) = &mut self.tela {
            let (l, a) = (t.larg, t.alt);
            let mut v = Vec::with_capacity(t.bytes().len() + 16);
            for n in [l, a, self.x, self.y] {
                v.extend_from_slice(&n.to_le_bytes());
            }
            v.extend_from_slice(t.bytes());
            let _ = std::fs::write(crate::registro::pasta().join(nome), v);
        }
    }
}

impl Drop for Camada {
    fn drop(&mut self) {
        if self.h.is_invalid() {
            return;
        }
        unsafe {
            let _ = DestroyWindow(self.h);
        }
    }
}

/// Monitor principal: área toda, área livre e escala.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub tudo: RECT,
    pub livre: RECT,
    pub escala: f32,
    pub h: HMONITOR,
}

impl Monitor {
    pub fn principal() -> Monitor {
        unsafe {
            let h = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(h, &mut i);
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(
                h,
                windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI,
                &mut dx,
                &mut dy,
            );
            Monitor { tudo: i.rcMonitor, livre: i.rcWork, escala: dx as f32 / 96.0, h }
        }
    }
    pub fn cx(&self) -> i32 {
        (self.tudo.left + self.tudo.right) / 2
    }
    pub fn cy(&self) -> i32 {
        (self.tudo.top + self.tudo.bottom) / 2
    }
}

/// Pede o teclado para uma janela nossa, ou devolve a quem estava com ele (`antes`). Devolve `true` se
/// mudou algo.
pub fn tomar_teclado(h: HWND, antes: &mut Option<HWND>, sim: bool) -> bool {
    if sim == antes.is_some() {
        return false;
    }
    unsafe {
        let na_frente = GetForegroundWindow();
        if sim {
            *antes = Some(na_frente);
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            SetWindowLongW(h, GWL_EXSTYLE, (ex & !WS_EX_NOACTIVATE.0) as i32);
            pedir_a_vez();
            if !SetForegroundWindow(h).as_bool() {
                SwitchToThisWindow(h, true);
            }
            let _ = SetFocus(Some(h));
        } else {
            let dono = antes.unwrap_or_default();
            soltar_teclado(h, antes);
            // só devolve se ninguém mais pegou a vez no meio do caminho
            if na_frente == h && IsWindow(Some(dono)).as_bool() {
                let _ = SetForegroundWindow(dono);
            }
        }
    }
    true
}

/// Deixa de querer o teclado, sem escolher quem fica com ele.
pub fn soltar_teclado(h: HWND, antes: &mut Option<HWND>) {
    *antes = None;
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        SetWindowLongW(h, GWL_EXSTYLE, (ex | WS_EX_NOACTIVATE.0) as i32);
    }
}

/// Um movimento de mouse de zero pixels: sem ele o Windows recusa que outra janela venha para a
/// frente quando quem pediu foi o teclado.
pub fn pedir_a_vez() {
    unsafe {
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
    }
}

pub fn mouse() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// A janela embaixo do mouse, se o botão da esquerda está apertado.
pub fn apertando() -> Option<HWND> {
    let (x, y) = mouse();
    unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0).then(|| WindowFromPoint(POINT { x, y })) }
}

pub fn e_nossa(h: HWND) -> bool {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p == std::process::id()
}

/// Tira janelas nossas das fotos da tela, ou devolve. Elas continuam à vista para a pessoa.
pub fn fora_das_fotos(v: &[isize], sim: bool) {
    for h in v {
        unsafe {
            let _ = SetWindowDisplayAffinity(HWND(*h as *mut _), if sim { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
        }
    }
}

/// Aperta uma combinação de teclas, como se fosse no teclado.
pub fn teclas(t: &[VIRTUAL_KEY]) {
    let uma = |k: VIRTUAL_KEY, solta: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k,
                wScan: 0,
                dwFlags: if solta { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let mut v: Vec<INPUT> = t.iter().map(|k| uma(*k, false)).collect();
    v.extend(t.iter().rev().map(|k| uma(*k, true)));
    unsafe {
        SendInput(&v, size_of::<INPUT>() as i32);
    }
}
