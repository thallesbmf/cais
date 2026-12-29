//! A tecla Windows, sozinha, abre o menu do Cais.
//!
//! O Windows abre o menu dele quando a tecla sobe sem que outra tenha sido apertada. Aqui, essa
//! subida é trocada por "outra tecla, e então a subida": para o Windows vira um atalho qualquer.
//! De todas as outras teclas só interessa que alguma foi apertada junto; as únicas olhadas são o E e
//! o Tab, para os atalhos Windows+E e Windows+Tab, e as do Alt+Tab enquanto o Alt está apertado. Nada
//! é guardado.
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::janela::*;

/// Uma tecla que não existe em teclado nenhum.
const MASCARA: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// Marca das teclas que nós mesmos mandamos.
const MARCA: usize = 0x4341_4953;

/// Windows+E abre a janela de Arquivos do Cais, e a tecla Windows sozinha, o menu dele.
pub static ARQUIVOS: AtomicBool = AtomicBool::new(false);
pub static MENU: AtomicBool = AtomicBool::new(false);

/// O Windows+Tab é do Cais.
pub static VISAO: AtomicBool = AtomicBool::new(false);
/// O Alt+Tab é do Cais. Desligado, ou com um jogo em tela cheia, quem cuida é o Windows.
pub static TROCA: AtomicBool = AtomicBool::new(false);
/// Quando o laço principal deu sinal de vida pela última vez. Se ele travar, o Alt+Tab volta a ser
/// do Windows.
pub static VIVO: AtomicU64 = AtomicU64::new(0);

pub fn estou_vivo() {
    VIVO.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
}

thread_local! {
    static CENTRAL: Cell<isize> = const { Cell::new(0) };
    static ALT: Cell<Alt> = const { Cell::new(Alt { trocando: false, tab: false }) };
    static ESTADO: Cell<Tecla> = const { Cell::new(Tecla { baixa: false, sozinha: false, engoliu: false, letra: false }) };
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Tecla {
    baixa: bool,
    sozinha: bool,
    /// Um atalho nosso foi usado: o Windows não viu a outra tecla, e acharia que esta foi
    /// apertada sozinha.
    engoliu: bool,
    letra: bool,
}

impl Tecla {
    /// Anota uma tecla. Devolve `true` quando a tecla Windows acabou de ser solta sozinha.
    fn anotar(&mut self, windows: bool, soltou: bool) -> bool {
        match (windows, soltou) {
            // segurar repete este aviso; só o primeiro conta
            (true, false) if !self.baixa => *self = Tecla { baixa: true, sozinha: true, ..Default::default() },
            (true, false) => {}
            (true, true) => {
                let abre = self.baixa && self.sozinha;
                *self = Tecla::default();
                return abre;
            }
            _ => self.sozinha = false,
        }
        false
    }
}

fn mandar(aviso: u32) {
    unsafe {
        let _ = PostMessageW(Some(HWND(CENTRAL.get() as *mut _)), aviso, WPARAM(0), LPARAM(0));
    }
}

fn uma(k: VIRTUAL_KEY, f: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: f, dwExtraInfo: MARCA, ..Default::default() } },
    }
}

/// Solta `vk` fazendo o Windows achar que ela fez parte de um atalho qualquer: nem o menu Iniciar
/// abre, nem a barra de menus do programa da frente acende.
fn soltar_disfarcada(vk: VIRTUAL_KEY, estendida: bool) -> bool {
    let f = if estendida { KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY } else { KEYEVENTF_KEYUP };
    let v = [uma(MASCARA, KEYBD_EVENT_FLAGS(0)), uma(MASCARA, KEYEVENTF_KEYUP), uma(vk, f)];
    unsafe { SendInput(&v, size_of::<INPUT>() as i32) == 3 }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Alt {
    /// Do primeiro Tab até o Alt subir.
    trocando: bool,
    tab: bool,
}

/// O que fazer com uma tecla enquanto o Alt está apertado.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Destino {
    /// Segue para o Windows.
    Passa,
    Engole(Option<u32>),
    /// O Alt subiu: fim da troca.
    Fim,
}

impl Alt {
    /// `comeca`: um Tab agora pode começar uma troca.
    fn tecla(&mut self, vk: VIRTUAL_KEY, alt: bool, soltou: bool, shift: bool, comeca: bool) -> Destino {
        match vk {
            VK_TAB if !soltou && alt && (self.trocando || comeca) => {
                (self.trocando, self.tab) = (true, true);
                Destino::Engole(Some(if shift { AVISO_TROCA_VOLTA } else { AVISO_TROCA }))
            }
            // quem viu a tecla descer foi só o Cais; o Windows não pode ver ela subir
            VK_TAB if soltou && self.tab => {
                self.tab = false;
                Destino::Engole(None)
            }
            VK_LMENU | VK_RMENU | VK_MENU if soltou && self.trocando => {
                self.trocando = false;
                Destino::Fim
            }
            _ if self.trocando => {
                let a = match vk {
                    VK_ESCAPE => AVISO_TROCA_DESISTE,
                    VK_RIGHT => AVISO_TROCA,
                    VK_LEFT => AVISO_TROCA_VOLTA,
                    VK_UP => AVISO_TROCA_ACIMA,
                    VK_DOWN => AVISO_TROCA_ABAIXO,
                    VK_RETURN => AVISO_TROCA_FIM,
                    VK_DELETE => AVISO_TROCA_FECHA,
                    _ => return Destino::Passa,
                };
                Destino::Engole((!soltou).then_some(a))
            }
            _ => Destino::Passa,
        }
    }
}

fn apertada(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}

/// O laço principal deu sinal há pouco: vale a pena entregar um atalho a ele.
fn acordado() -> bool {
    unsafe { GetTickCount64() }.saturating_sub(VIVO.load(Ordering::Relaxed)) < 4000
}

/// Cuida do Alt+Tab. Devolve `true` se a tecla não deve seguir adiante.
fn alt_tab(vk: VIRTUAL_KEY, k: &KBDLLHOOKSTRUCT) -> bool {
    let mut a = ALT.get();
    let (alt, soltou) = (k.flags.0 & LLKHF_ALTDOWN.0 != 0, k.flags.0 & LLKHF_UP.0 != 0);
    if vk != VK_TAB && !a.trocando {
        return false;
    }
    let comeca = || {
        TROCA.load(Ordering::Relaxed)
            && ![VK_CONTROL, VK_LWIN, VK_RWIN].iter().any(|k| apertada(*k))
            && acordado()
    };
    let d = a.tecla(vk, alt, soltou, apertada(VK_SHIFT), vk == VK_TAB && !soltou && comeca());
    ALT.set(a);
    match d {
        Destino::Passa => false,
        Destino::Engole(m) => {
            m.into_iter().for_each(mandar);
            true
        }
        Destino::Fim => {
            let ok = soltar_disfarcada(vk, k.flags.0 & LLKHF_EXTENDED.0 != 0);
            mandar(AVISO_TROCA_FIM);
            ok
        }
    }
}

unsafe extern "system" fn gancho(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n == HC_ACTION as i32 {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != MARCA {
            let vk = VIRTUAL_KEY(k.vkCode as u16);
            if alt_tab(vk, k) {
                return LRESULT(1);
            }
            let mut e = ESTADO.get();
            // quem trava a tela com a tecla apertada solta ela onde ninguém vê
            if matches!(vk, VK_LWIN | VK_RWIN) && k.flags.0 & LLKHF_UP.0 == 0 && e.baixa && unsafe { GetAsyncKeyState(vk.0 as i32) } >= 0 {
                e = Tecla::default();
            }
            let (win, soltou) = (matches!(vk, VK_LWIN | VK_RWIN), k.flags.0 & LLKHF_UP.0 != 0);
            let nosso = match vk {
                VK_E if ARQUIVOS.load(Ordering::Relaxed) => Some(AVISO_ARQUIVOS),
                VK_TAB if VISAO.load(Ordering::Relaxed) && acordado() => Some(AVISO_VISAO),
                _ => None,
            };
            if let Some(m) = nosso.filter(|_| e.baixa && ![VK_CONTROL, VK_MENU, VK_SHIFT].iter().any(|k| apertada(*k))) {
                let nova = !soltou && !e.letra;
                (e.sozinha, e.engoliu, e.letra) = (false, true, !soltou);
                ESTADO.set(e);
                if nova {
                    mandar(m);
                }
                return LRESULT(1);
            }
            let engoliu = win && soltou && e.engoliu;
            let abre = e.anotar(win, soltou) && MENU.load(Ordering::Relaxed);
            ESTADO.set(e);
            // a subida original é trocada pela nossa
            if (abre || engoliu) && soltar_disfarcada(vk, true) {
                if abre {
                    mandar(AVISO_INICIO);
                }
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, n, w, l) }
}

/// Começa a cuidar da tecla, em um fio só para isso. Devolve o número dele, para parar depois.
pub fn iniciar(central: HWND) -> Option<u32> {
    let c = central.0 as isize;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("teclado".into())
        .stack_size(128 * 1024)
        .spawn(move || unsafe {
            CENTRAL.set(c);
            let g = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), None, 0) {
                Ok(g) => g,
                Err(e) => {
                    crate::log!("tecla Windows: {e}");
                    return;
                }
            };
            let _ = tx.send(GetCurrentThreadId());
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(g);
        })
        .ok()?;
    rx.recv().ok()
}

pub fn parar(fio: u32) {
    unsafe {
        let _ = PostThreadMessageW(fio, WM_QUIT, WPARAM(0), LPARAM(0));
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn alt_tab_do_comeco_ao_fim() {
        let mut a = Alt::default();
        let (desce, sobe) = (false, true);
        // sem o Alt, o Tab é um Tab
        assert_eq!(a.tecla(VK_TAB, false, desce, false, true), Destino::Passa);
        assert_eq!(a.tecla(VK_TAB, false, sobe, false, true), Destino::Passa);
        // desligado, ou com um jogo na frente
        assert_eq!(a.tecla(VK_TAB, true, desce, false, false), Destino::Passa);
        assert_eq!(a.tecla(VK_LMENU, false, sobe, false, false), Destino::Passa);
        // começa, anda, volta e termina
        assert_eq!(a.tecla(VK_TAB, true, desce, false, true), Destino::Engole(Some(AVISO_TROCA)));
        assert_eq!(a.tecla(VK_TAB, true, sobe, false, true), Destino::Engole(None));
        assert_eq!(a.tecla(VK_TAB, true, desce, true, false), Destino::Engole(Some(AVISO_TROCA_VOLTA)));
        assert_eq!(a.tecla(VK_RIGHT, true, desce, false, false), Destino::Engole(Some(AVISO_TROCA)));
        assert_eq!(a.tecla(VK_RIGHT, true, sobe, false, false), Destino::Engole(None));
        assert_eq!(a.tecla(VK_A, true, desce, false, false), Destino::Passa);
        // o Alt sobe antes do Tab
        assert_eq!(a.tecla(VK_LMENU, false, sobe, false, false), Destino::Fim);
        assert_eq!(a.tecla(VK_TAB, false, sobe, false, false), Destino::Engole(None));
        assert_eq!(a, Alt::default());
        assert_eq!(a.tecla(VK_ESCAPE, true, desce, false, false), Destino::Passa);
    }

    #[test]
    fn so_sozinha_abre() {
        let (win, outra) = (true, false);
        let roda = |v: &[(bool, bool)]| {
            let mut t = Tecla::default();
            v.iter().filter(|(w, s)| t.anotar(*w, *s)).count()
        };
        assert_eq!(roda(&[(win, false), (win, true)]), 1);
        // segurar repete a descida
        assert_eq!(roda(&[(win, false), (win, false), (win, false), (win, true)]), 1);
        // Windows+R, soltando em qualquer ordem
        assert_eq!(roda(&[(win, false), (outra, false), (outra, true), (win, true)]), 0);
        assert_eq!(roda(&[(win, false), (outra, false), (win, true), (outra, true)]), 0);
        // dois toques seguidos abrem e fecham
        assert_eq!(roda(&[(win, false), (win, true), (win, false), (win, true)]), 2);
        assert_eq!(roda(&[(win, true)]), 0);
    }
}
