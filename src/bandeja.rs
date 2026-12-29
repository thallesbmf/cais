//! Ícones da bandeja (aqueles perto do relógio do Windows).
//!
//! Os programas mandam seus ícones para uma janela chamada `Shell_TrayWnd`. O Cais abre uma
//! com esse nome na frente da do Windows, anota o que chega e repassa tudo para a original.
//! Se o Cais fechar, por qualquer motivo, a original volta a receber direto.
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::trabalho::{Avisa, Nova};

const CLASSE: PCWSTR = w!("Shell_TrayWnd");
const ASSINATURA: u32 = 0x3475_3423;

/// Quem é o ícone: um código fixo do programa ou a janela dele com um número.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chave {
    Guid([u8; 16]),
    Janela(isize, u32),
}

/// O que um programa mandou dizer sobre um ícone.
pub enum Recado {
    Muda { chave: Chave, dono: isize, id: u32, chamada: Option<u32>, dica: Option<String>, icone: Option<Pixmap>, oculto: Option<bool> },
    Versao(Chave, u32),
    Tira(Chave),
}

pub struct Icone {
    pub chave: Chave,
    pub dono: isize,
    id: u32,
    chamada: u32,
    versao: u32,
    pub dica: String,
    pub icone: Option<Pixmap>,
    pub oculto: bool,
}

static AVISA: OnceLock<Mutex<Avisa>> = OnceLock::new();
static ORIGINAL: AtomicIsize = AtomicIsize::new(0);

fn nossa(h: HWND) -> bool {
    let mut p = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut p));
        p == GetCurrentProcessId()
    }
}

/// A bandeja verdadeira, do Explorer.
fn original() -> Option<HWND> {
    let h = HWND(ORIGINAL.load(Ordering::Relaxed) as *mut _);
    unsafe {
        if !h.is_invalid() && IsWindow(Some(h)).as_bool() {
            return Some(h);
        }
        let mut antes = None;
        while let Ok(n) = FindWindowExW(None, antes, CLASSE, PCWSTR::null()) {
            if !nossa(n) {
                ORIGINAL.store(n.0 as isize, Ordering::Relaxed);
                return Some(n);
            }
            antes = Some(n);
        }
    }
    None
}

/// Lê o recado que o Windows monta em `Shell_NotifyIcon` (sempre com campos de 32 bits).
fn ler(b: &[u8]) -> Option<Recado> {
    let n = |i: usize| b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
    if n(0)? != ASSINATURA {
        return None;
    }
    let (acao, d) = (n(4)?, 8);
    let (dono, id, marcas) = (n(d + 4)? as i32 as isize, n(d + 8)?, n(d + 12)?);
    let chave = match (marcas & NIF_GUID_, b.get(d + 936..d + 952)) {
        (m, Some(g)) if m != 0 => Chave::Guid(g.try_into().ok()?),
        _ => Chave::Janela(dono, id),
    };
    // volume, rede e bateria do próprio Windows: a ilha já tem os seus
    if let Chave::Guid(g) = chave {
        if g[1..4] == [0xAE, 0x20, 0x78] && g[4..6] == [0xE3, 0x23] {
            return None;
        }
    }
    match acao {
        0 | 1 => {
            let dica = (marcas & 4 != 0).then(|| {
                let t: Vec<u16> = b[d + 24..(d + 280).min(b.len())]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .take_while(|c| *c != 0)
                    .collect();
                String::from_utf16_lossy(&t)
            });
            let icone = (marcas & 2 != 0)
                .then(|| n(d + 20))
                .flatten()
                .filter(|h| *h != 0)
                .and_then(|h| crate::imagens::do_icone(HICON(h as i32 as isize as *mut _), 32));
            let oculto = (marcas & 8 != 0 && n(d + 284)? & 1 != 0).then_some(n(d + 280)? & 1 != 0);
            Some(Recado::Muda { chave, dono, id, chamada: (marcas & 1 != 0).then_some(n(d + 16)?), dica, icone, oculto })
        }
        2 => Some(Recado::Tira(chave)),
        4 => Some(Recado::Versao(chave, n(d + 800)?)),
        _ => None,
    }
}

const NIF_GUID_: u32 = 0x20;

unsafe extern "system" fn procedimento(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_COPYDATA {
        let c = unsafe { &*(l.0 as *const COPYDATASTRUCT) };
        if c.dwData == 1 && !c.lpData.is_null() {
            let b = unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) };
            if let (Some(r), Some(a)) = (ler(b), AVISA.get()) {
                a.lock().unwrap_or_else(|e| e.into_inner()).mandar(Nova::Bandeja(r));
            }
        }
    }
    // tudo o que era para a bandeja do Windows continua chegando nela
    if m == WM_COPYDATA || m == WM_COMMAND || m == WM_ACTIVATEAPP || m >= WM_USER {
        if let Some(o) = original() {
            let mut r = 0usize;
            unsafe {
                SendMessageTimeoutW(o, m, w, l, SMTO_ABORTIFHUNG, 3000, Some(&mut r));
            }
            return LRESULT(r as isize);
        }
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn na_frente(h: HWND) {
    unsafe {
        if FindWindowW(CLASSE, None).ok() != Some(h) {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Começa a ouvir a bandeja em um fio próprio. Devolve como mandar parar.
pub fn iniciar(avisa: Avisa) -> Option<u32> {
    let _ = AVISA.set(Mutex::new(avisa));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("bandeja".into())
        .stack_size(512 * 1024)
        .spawn(move || unsafe {
            let inst = GetModuleHandleW(None).unwrap_or_default();
            let c = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedimento),
                hInstance: inst.into(),
                lpszClassName: CLASSE,
                ..Default::default()
            };
            RegisterClassExW(&c);
            original();
            let j = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASSE,
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(inst.into()),
                None,
            );
            let Ok(j) = j else {
                crate::log!("bandeja: não consegui abrir a janela");
                let _ = tx.send(None);
                return;
            };
            let _ = ChangeWindowMessageFilterEx(j, WM_COPYDATA, MSGFLT_ALLOW, None);
            na_frente(j);
            let _ = tx.send(Some(GetCurrentThreadId()));
            // pede para todo mundo mandar o ícone de novo
            let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
            let t = SetTimer(None, 0, 1000, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_TIMER && m.wParam.0 == t {
                    na_frente(j);
                }
                DispatchMessageW(&m);
            }
            let _ = DestroyWindow(j);
            let _ = UnregisterClassW(CLASSE, Some(inst.into()));
        })
        .ok()?;
    rx.recv().ok().flatten()
}

pub fn parar(fio: u32) {
    unsafe {
        let _ = PostThreadMessageW(fio, WM_QUIT, WPARAM(0), LPARAM(0));
    }
}

/// Aplica um recado à lista de ícones.
pub fn anotar(lista: &mut Vec<Icone>, r: Recado) {
    let onde = |l: &Vec<Icone>, c: Chave| l.iter().position(|i| i.chave == c);
    match r {
        Recado::Muda { chave, dono, id, chamada, dica, icone, oculto } => {
            let k = onde(lista, chave).unwrap_or_else(|| {
                lista.push(Icone { chave, dono, id, chamada: 0, versao: 0, dica: String::new(), icone: None, oculto: false });
                lista.len() - 1
            });
            let i = &mut lista[k];
            (i.dono, i.id) = (dono, id);
            i.chamada = chamada.unwrap_or(i.chamada);
            i.oculto = oculto.unwrap_or(i.oculto);
            if let Some(d) = dica {
                i.dica = d;
            }
            if icone.is_some() {
                i.icone = icone;
            }
        }
        Recado::Versao(c, v) => {
            if let Some(k) = onde(lista, c) {
                lista[k].versao = v;
            }
        }
        Recado::Tira(c) => lista.retain(|i| i.chave != c),
    }
}

/// Tira os ícones de programas que fecharam sem avisar.
pub fn limpar(lista: &mut Vec<Icone>) -> bool {
    let n = lista.len();
    lista.retain(|i| unsafe { IsWindow(Some(HWND(i.dono as *mut _))).as_bool() });
    n != lista.len()
}

impl Icone {
    fn falar(&self, evento: u32) {
        let (x, y) = crate::janela::mouse();
        let (w, l) = match self.versao >= 4 {
            true => (((y as usize & 0xFFFF) << 16) | (x as usize & 0xFFFF), ((self.id & 0xFFFF) << 16) | (evento & 0xFFFF)),
            false => (self.id as usize, evento),
        };
        unsafe {
            let _ = SendNotifyMessageW(HWND(self.dono as *mut _), self.chamada, WPARAM(w), LPARAM(l as i32 as isize));
        }
    }

    /// Um clique, do jeito que o Windows entregaria.
    pub fn clicar(&self, direito: bool) {
        if self.chamada == 0 {
            return;
        }
        unsafe {
            // deixa o programa trazer a própria janela para a frente
            let mut p = 0;
            GetWindowThreadProcessId(HWND(self.dono as *mut _), Some(&mut p));
            let _ = AllowSetForegroundWindow(p);
        }
        const SELECIONOU: u32 = WM_USER;
        if direito {
            self.falar(WM_RBUTTONDOWN);
            self.falar(WM_RBUTTONUP);
            if self.versao >= 3 {
                self.falar(WM_CONTEXTMENU);
            }
        } else {
            self.falar(WM_LBUTTONDOWN);
            self.falar(WM_LBUTTONUP);
            if self.versao >= 3 {
                self.falar(SELECIONOU);
            }
        }
    }

    pub fn duplo(&self) {
        if self.chamada != 0 {
            self.falar(WM_LBUTTONDBLCLK);
        }
    }
}
