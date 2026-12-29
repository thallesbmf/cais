//! O aviso do Windows no canto de baixo da tela. Enquanto a ilha mostra as notificações, ele vai
//! para fora da tela assim que aparece: o som continua tocando, e tudo continua indo para a central
//! do Windows. O Windows põe o aviso de novo no lugar a cada notificação; se o Cais fechar, nada
//! ficou mudado.
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::janela::{self, Ev};
use crate::janelas_abertas::classe;

const SUMIU: u32 = EVENT_OBJECT_CLOAKED;
const APARECEU: u32 = EVENT_OBJECT_UNCLOAKED;
/// Se nesse tempo a notificação não chegar à ilha, o aviso volta para o lugar dele.
const PACIENCIA: Duration = Duration::from_millis(3200);

unsafe extern "system" fn recado(_: HWINEVENTHOOK, e: u32, h: HWND, o: i32, f: i32, _: u32, _: u32) {
    if o == 0 && f == 0 && !h.is_invalid() {
        janela::anotar(Ev::Canto(h, e));
    }
}

fn a_vista(h: HWND) -> bool {
    let mut v = 1u32;
    unsafe { IsWindow(Some(h)).as_bool() && DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut u32 as *mut _, 4).is_ok() && v == 0 }
}

fn lugar(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok().map(|_| r) }
}

/// É a janela dos avisos? Ela é do Windows, fica no canto de baixo à direita e nunca vem para a
/// frente; a central de notificações, que também fica ali, vem.
fn e_o_aviso(h: HWND) -> bool {
    if classe(h) != "Windows.UI.Core.CoreWindow" || unsafe { GetForegroundWindow() } == h {
        return false;
    }
    let Some(r) = lugar(h) else { return false };
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut m) }.as_bool() {
        return false;
    }
    let t = m.rcMonitor;
    // a central ocupa quase a altura toda
    let baixa = (r.bottom - r.top) * 10 < (t.bottom - t.top) * 8;
    let exe = crate::apps::programa_da(h).to_ascii_lowercase();
    r.right >= t.right - 60 && r.bottom >= t.bottom - 220 && baixa && (exe.ends_with("\\shellexperiencehost.exe") || exe.ends_with("\\shellhost.exe"))
}

#[derive(Default)]
pub struct Canto {
    ganchos: Vec<HWINEVENTHOOK>,
    aviso: HWND,
    /// Onde o Windows tinha posto o pé dele.
    casa: (i32, i32),
    fora: bool,
    /// Escondido à espera de a ilha confirmar que mostrou.
    ate: Option<Instant>,
    /// Até quando deixar em paz: chegou uma ligação ou um alarme, que são do Windows.
    deixa: Option<Instant>,
    /// A ilha já mostrou uma cujo aviso ainda nem apareceu: a ordem dos dois varia.
    mostrada: Option<Instant>,
}

impl Canto {
    /// Começa ou para de reparar nos avisos.
    pub fn ligar(&mut self, sim: bool) {
        if sim == !self.ganchos.is_empty() {
            return;
        }
        if !sim {
            self.devolver();
            for g in self.ganchos.drain(..) {
                unsafe {
                    let _ = UnhookWinEvent(g);
                }
            }
            return;
        }
        self.ganchos.push(unsafe { SetWinEventHook(SUMIU, APARECEU, None, Some(recado), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) });
    }

    /// Algo aconteceu com uma janela do sistema. `esconder`: a ilha pode mostrar notificações agora.
    pub fn recado(&mut self, h: HWND, e: u32, esconder: bool) {
        if e == APARECEU {
            crate::registro::detalhar(|| {
                let exe = crate::apps::programa_da(h);
                format!("apareceu {} de {} em {:?}", classe(h), crate::apps::arquivo_de(&exe), lugar(h))
            });
        }
        match e {
            APARECEU if e_o_aviso(h) => {
                crate::registro::detalhar(|| format!("aviso do Windows {}", if esconder { "sai da tela" } else { "fica" }));
                if h != self.aviso {
                    self.seguir(h);
                }
                self.fora = false;
                if esconder && self.deixa.is_none_or(|t| t < Instant::now()) {
                    let ja = self.mostrada.take().is_some_and(|t| t > Instant::now());
                    self.ate = (!ja).then(|| Instant::now() + PACIENCIA);
                    self.tirar();
                }
            }
            SUMIU if h == self.aviso => (self.fora, self.ate) = (false, None),
            // o Windows põe no lugar de novo enquanto ele cresce
            EVENT_OBJECT_LOCATIONCHANGE if h == self.aviso && self.fora => self.tirar(),
            _ => {}
        }
    }

    /// Passa a ouvir também os movimentos do aviso.
    fn seguir(&mut self, h: HWND) {
        for g in self.ganchos.drain(1..) {
            unsafe {
                let _ = UnhookWinEvent(g);
            }
        }
        self.aviso = h;
        let mut p = 0;
        unsafe {
            let t = GetWindowThreadProcessId(h, Some(&mut p));
            let m = EVENT_OBJECT_LOCATIONCHANGE;
            self.ganchos.push(SetWinEventHook(m, m, None, Some(recado), p, t, WINEVENT_OUTOFCONTEXT));
        }
    }

    /// Para baixo de todas as telas.
    fn tirar(&mut self) {
        let Some(r) = lugar(self.aviso) else { return };
        let abaixo = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN) } + 100;
        self.fora = true;
        if r.top >= abaixo {
            return;
        }
        self.casa = (r.left, r.bottom);
        self.mover(r.left, abaixo);
    }

    fn mover(&self, x: i32, y: i32) {
        unsafe {
            if let Err(e) = SetWindowPos(self.aviso, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) {
                crate::log!("aviso do Windows: {e}");
            }
        }
    }

    /// A ilha mostrou a notificação: o aviso não volta mais.
    pub fn confirmar(&mut self) {
        if self.ate.take().is_none() && !self.fora {
            self.mostrada = Some(Instant::now() + PACIENCIA);
        }
    }

    /// O próximo aviso, ou o que já está aí, fica com o Windows: os botões dele fazem falta.
    pub fn deixar(&mut self) {
        self.deixa = Some(Instant::now() + Duration::from_secs(5));
        self.mostrada = None;
        self.devolver();
    }

    /// Traz o aviso de volta: a notificação não chegou à ilha.
    fn devolver(&mut self) {
        self.ate = None;
        if !std::mem::take(&mut self.fora) || !a_vista(self.aviso) {
            return;
        }
        if let Some(r) = lugar(self.aviso) {
            self.mover(self.casa.0, self.casa.1 - (r.bottom - r.top));
        }
    }

    pub fn esperando(&self) -> bool {
        self.ate.is_some()
    }

    pub fn batida(&mut self) {
        if self.ate.is_some_and(|t| t < Instant::now()) {
            crate::registro::detalhar(|| "aviso do Windows devolvido: nada chegou à ilha".into());
            self.devolver();
        }
    }
}

impl Drop for Canto {
    fn drop(&mut self) {
        self.ligar(false);
    }
}

