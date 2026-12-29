//! A tecla Windows, sozinha, abre o menu do Cais.
//!
//! O Windows abre o menu dele quando a tecla sobe sem que outra tenha sido apertada. Aqui, essa
//! subida é trocada por "outra tecla, e então a subida": para o Windows vira um atalho qualquer.
//! De todas as outras teclas só interessa que alguma foi apertada; qual delas não é olhado nem
//! guardado.
use std::cell::Cell;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::janela::AVISO_INICIO;

/// Uma tecla que não existe em teclado nenhum.
const MASCARA: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// Marca das teclas que nós mesmos mandamos.
const MARCA: usize = 0x4341_4953;

thread_local! {
    static CENTRAL: Cell<isize> = const { Cell::new(0) };
    static ESTADO: Cell<Tecla> = const { Cell::new(Tecla { baixa: false, sozinha: false }) };
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Tecla {
    baixa: bool,
    sozinha: bool,
}

impl Tecla {
    /// Anota uma tecla. Devolve `true` quando a tecla Windows acabou de ser solta sozinha.
    fn anotar(&mut self, windows: bool, soltou: bool) -> bool {
        match (windows, soltou) {
            // segurar repete este aviso; só o primeiro conta
            (true, false) if !self.baixa => *self = Tecla { baixa: true, sozinha: true },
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

unsafe extern "system" fn gancho(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n == HC_ACTION as i32 {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != MARCA {
            let vk = VIRTUAL_KEY(k.vkCode as u16);
            let mut e = ESTADO.get();
            // quem trava a tela com a tecla apertada solta ela onde ninguém vê
            if matches!(vk, VK_LWIN | VK_RWIN) && k.flags.0 & LLKHF_UP.0 == 0 && e.baixa && unsafe { GetAsyncKeyState(vk.0 as i32) } >= 0 {
                e = Tecla::default();
            }
            let abre = e.anotar(matches!(vk, VK_LWIN | VK_RWIN), k.flags.0 & LLKHF_UP.0 != 0);
            ESTADO.set(e);
            if abre {
                let uma = |k: VIRTUAL_KEY, f: KEYBD_EVENT_FLAGS| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: f, dwExtraInfo: MARCA, ..Default::default() } },
                };
                let v = [
                    uma(MASCARA, KEYBD_EVENT_FLAGS(0)),
                    uma(MASCARA, KEYEVENTF_KEYUP),
                    uma(vk, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY),
                ];
                unsafe {
                    if SendInput(&v, size_of::<INPUT>() as i32) == 3 {
                        let _ = PostMessageW(Some(HWND(CENTRAL.get() as *mut _)), AVISO_INICIO, WPARAM(0), LPARAM(0));
                        return LRESULT(1); // a subida original é trocada pela nossa
                    }
                }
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
    use super::Tecla;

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
