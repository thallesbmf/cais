//! Janelas transparentes e a fila de eventos.
//!
//! O Windows chama `procedimento` a qualquer momento, até no meio de outra chamada nossa.
//! Por isso ele só anota o que aconteceu em uma fila; quem trata é o laço principal.
use std::cell::RefCell;
use std::collections::VecDeque;
use tiny_skia::PixmapMut;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ev {
    Move(HWND, i32, i32),
    Sai(HWND),
    Baixo(HWND, i32, i32),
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
    /// Um botão do mouse desceu em qualquer lugar da tela.
    CliqueGlobal,
    /// Teclado, só para a janela que pediu foco.
    Letra(char),
    Tecla(VIRTUAL_KEY),
    /// A janela com foco perdeu a vez para outra.
    SemFoco(HWND),
    /// A tecla Windows foi apertada e solta sozinha.
    TeclaInicio,
    /// Uma das teclas que o Cais pediu para o Windows.
    Atalho(u32),
    /// Outro programa minimizou uma janela nossa.
    Minimizada(HWND),
    Encerrar,
}

thread_local! {
    static FILA: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static ESPECIAIS: RefCell<(u32, u32)> = const { RefCell::new((0, 0)) };
    /// A tecla Windows está no fundo, e nada mais foi apertado junto.
    static INICIO: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
    static INICIO_EM: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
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
            if entrada_bruta(l) {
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

/// Uma tecla que não existe em teclado nenhum. Apertada junto da tecla Windows, faz o Windows
/// entender que é um atalho e não abrir o menu dele.
const MASCARA: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Avisos crus do mouse e do teclado. Devolve `true` se um botão do mouse desceu.
fn entrada_bruta(l: LPARAM) -> bool {
    unsafe {
        let mut r = RAWINPUT::default();
        let mut n = size_of::<RAWINPUT>() as u32;
        let cab = size_of::<RAWINPUTHEADER>() as u32;
        let lido = GetRawInputData(HRAWINPUT(l.0 as *mut _), RID_INPUT, Some(&mut r as *mut _ as *mut _), &mut n, cab);
        if lido == u32::MAX {
            return false;
        }
        let desceu = r.header.dwType == RIM_TYPEMOUSE.0
            && r.data.mouse.Anonymous.Anonymous.usButtonFlags as u32
                & (RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN)
                != 0;
        if r.header.dwType == RIM_TYPEKEYBOARD.0 {
            let k = r.data.keyboard;
            tecla_bruta(VIRTUAL_KEY(k.VKey), k.Flags as u32 & RI_KEY_BREAK != 0);
        }
        if desceu {
            let (baixa, _) = INICIO.get();
            INICIO.set((baixa, false));
        }
        desceu
    }
}

/// Há outra tecla no fundo agora? Quem solta a tecla Windows antes da outra também fez um atalho.
fn outra_apertada() -> bool {
    (8..0xFFu16)
        .filter(|k| ![VK_LWIN.0, VK_RWIN.0, MASCARA.0].contains(k))
        .any(|k| unsafe { GetAsyncKeyState(k as i32) } < 0)
}

fn tecla_bruta(k: VIRTUAL_KEY, soltou: bool) {
    let (mut baixa, sozinha) = INICIO.get();
    if matches!(k, VK_LWIN | VK_RWIN) && !soltou {
        // segurar a tecla repete o aviso sem parar. Um aviso depois de muito tempo é um aperto
        // novo: o anterior foi solto na tela de bloqueio, onde ninguém avisa
        let antes = INICIO_EM.replace(Some(std::time::Instant::now()));
        baixa &= antes.is_some_and(|t| t.elapsed().as_millis() < 1300);
    }
    match (k, soltou) {
        (VK_LWIN | VK_RWIN, false) if !baixa => {
            INICIO.set((true, true));
            teclas(&[MASCARA]);
        }
        (VK_LWIN | VK_RWIN, false) => {}
        (VK_LWIN | VK_RWIN, true) => {
            INICIO.set((false, false));
            if baixa && sozinha && !outra_apertada() {
                anotar(Ev::TeclaInicio);
            }
        }
        (MASCARA, _) => {}
        // vale também quando ela sobe: em atalhos do Windows, só a subida chega até aqui
        _ => INICIO.set((baixa, false)),
    }
}

fn aparelho_bruto(central: HWND, uso: u16, sim: bool) {
    let d = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: uso,
        dwFlags: if sim { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if sim { central } else { HWND::default() },
    };
    if let Err(e) = unsafe { RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32) } {
        crate::log!("entrada crua ({uso}): {e}");
    }
}

/// Liga ou desliga o aviso de cliques em qualquer lugar da tela. Fica ligado só enquanto
/// há um painel aberto, para saber quando fechar.
pub fn ouvir_cliques(central: HWND, sim: bool) {
    aparelho_bruto(central, 2, sim);
}

/// Liga ou desliga a atenção à tecla Windows. As outras teclas só servem para saber que ela
/// não foi apertada sozinha; nenhuma é guardada.
pub fn ouvir_tecla_inicio(central: HWND, sim: bool) {
    INICIO.set((false, false));
    aparelho_bruto(central, 6, sim);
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
}

impl Camada {
    pub fn nova(classe: PCWSTR, titulo: PCWSTR) -> Result<Camada> {
        unsafe {
            let inst = GetModuleHandleW(None)?;
            let h = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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
            Ok(Camada { h, tela: None, x: 0, y: 0, visivel: false, alfa: 1.0, antes: None })
        }
    }

    /// Um lugar vago, para emprestar a janela de verdade durante o desenho.
    pub fn vazia() -> Camada {
        Camada { h: HWND::default(), tela: None, x: 0, y: 0, visivel: false, alfa: 1.0, antes: None }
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

    /// Pede ou devolve o teclado. Fora desses momentos a janela nunca rouba o foco.
    pub fn focar(&mut self, sim: bool) {
        if sim == self.antes.is_some() {
            return;
        }
        unsafe {
            let ex = GetWindowLongW(self.h, GWL_EXSTYLE) as u32;
            let na_frente = GetForegroundWindow();
            if sim {
                self.antes = Some(na_frente);
                SetWindowLongW(self.h, GWL_EXSTYLE, (ex & !WS_EX_NOACTIVATE.0) as i32);
                // um movimento de mouse de zero pixels: sem ele o Windows recusa a troca quando
                // quem chamou foi o teclado
                SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
                if !SetForegroundWindow(self.h).as_bool() {
                    SwitchToThisWindow(self.h, true);
                }
                let _ = SetFocus(Some(self.h));
            } else {
                SetWindowLongW(self.h, GWL_EXSTYLE, (ex | WS_EX_NOACTIVATE.0) as i32);
                let antes = self.antes.take().unwrap_or_default();
                // só devolve se ninguém mais pegou a vez no meio do caminho
                if na_frente == self.h && IsWindow(Some(antes)).as_bool() {
                    let _ = SetForegroundWindow(antes);
                }
            }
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
        unsafe {
            let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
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

    /// Entrega ao Windows o desenho que já está pronto, na posição e na opacidade dadas.
    pub fn mover(&mut self, x: i32, y: i32) {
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
            let r = UpdateLayeredWindow(
                self.h,
                None,
                Some(&POINT { x, y }),
                Some(&SIZE { cx: t.larg, cy: t.alt }),
                Some(t.dc),
                Some(&POINT { x: 0, y: 0 }),
                COLORREF(0),
                Some(&mistura),
                ULW_ALPHA,
            );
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
}

pub fn mouse() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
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
