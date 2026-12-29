//! A guarda da tela de bloqueio: o teclado preso, quem está na frente e o pedido do PIN.
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use windows::core::*;
use windows::Security::Credentials::UI::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_future::IAsyncOperation;

/// Com a maré na tela, nenhuma tecla chega ao Windows. Na hora do PIN, e quando quem tranca é ele, o
/// Cais solta todas e não olha para nenhuma.
static PRESAS: AtomicBool = AtomicBool::new(true);
static CENTRAL: AtomicIsize = AtomicIsize::new(0);
/// Se o Windows sabe pedir o PIN, o dedo ou o rosto da pessoa: 0 é "ainda não respondeu", 1, "não".
static HELLO: AtomicU8 = AtomicU8::new(0);

pub fn prender_teclas(sim: bool) {
    PRESAS.store(sim, Ordering::Relaxed);
}

/// Volume e música funcionam com a tela trancada, como na do Windows.
fn do_som(k: VIRTUAL_KEY) -> bool {
    (VK_VOLUME_MUTE.0..=VK_MEDIA_PLAY_PAUSE.0).contains(&k.0)
}

/// Uma tecla que chama o pedido do PIN. As que só servem junto de outras não chamam.
pub fn acorda(k: u16) -> bool {
    let k = VIRTUAL_KEY(k);
    let junto = [
        VK_SHIFT, VK_CONTROL, VK_MENU, VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_CAPITAL,
        VK_NUMLOCK, VK_SCROLL, VK_SNAPSHOT, VK_SLEEP,
    ];
    !junto.contains(&k) && !do_som(k)
}

unsafe extern "system" fn gancho(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // só as descidas ficam presas. Quem apertou antes de a tela chegar ainda precisa conseguir
    // soltar: se não, o Windows acharia que o Ctrl continua apertado
    if PRESAS.load(Ordering::Relaxed) && n == HC_ACTION as i32 && matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        let vk = VIRTUAL_KEY(k.vkCode as u16);
        if !do_som(vk) {
            unsafe {
                let _ = PostMessageW(Some(HWND(CENTRAL.load(Ordering::Relaxed) as *mut _)), super::AVISO_TECLA, WPARAM(vk.0 as usize), LPARAM(0));
            }
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, n, w, l) }
}

/// O teclado preso, em um fio só para isso. Solta quando sai de cena.
pub struct Teclado(u32);

impl Teclado {
    pub fn prender(central: HWND) -> Result<Teclado> {
        CENTRAL.store(central.0 as isize, Ordering::Relaxed);
        prender_teclas(true);
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("teclado".into()).stack_size(128 * 1024).spawn(move || unsafe {
            let por = || SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), None, 0);
            let mut g = match por() {
                Ok(g) => g,
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            let _ = tx.send(Ok(GetCurrentThreadId()));
            // o Windows solta sem avisar um gancho que demorou a responder; por isso ele é refeito
            SetTimer(None, 0, 15_000, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_TIMER {
                    if let Ok(novo) = por() {
                        let _ = UnhookWindowsHookEx(std::mem::replace(&mut g, novo));
                    }
                }
            }
            let _ = UnhookWindowsHookEx(g);
        });
        rx.recv().unwrap_or_else(|_| Err(Error::empty())).map(Teclado)
    }
}

impl Drop for Teclado {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

// ------------------------------------------------------------------ o PIN

/// Descobre, sem fazer ninguém esperar, se há um PIN configurado neste Windows.
pub fn procurar_hello() {
    if std::env::var("CAIS_TESTE").is_ok_and(|v| v == "pin") {
        // pede mesmo sem PIN nenhum, para o teste passar por este caminho também
        return HELLO.store(2, Ordering::Relaxed);
    }
    std::thread::spawn(|| {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let r = UserConsentVerifier::CheckAvailabilityAsync().and_then(|o| o.get());
        crate::log!("Windows Hello: {r:?}");
        HELLO.store(if matches!(r, Ok(UserConsentVerifierAvailability::Available)) { 2 } else { 1 }, Ordering::Relaxed);
    });
}

/// `None` enquanto o Windows não responde.
pub fn tem_hello() -> Option<bool> {
    match HELLO.load(Ordering::Relaxed) {
        0 => None,
        n => Some(n == 2),
    }
}

/// Pede para o Windows conferir a pessoa. Só a resposta, sim ou não, chega aqui.
pub fn pedir_pin(h: HWND) -> Result<IAsyncOperation<UserConsentVerificationResult>> {
    let f = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
    unsafe { f.RequestVerificationForWindowAsync(h, h!("Para voltar ao seu computador")) }
}

fn classe(h: HWND) -> String {
    let mut c = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut c) }.max(0) as usize;
    String::from_utf16_lossy(&c[..n])
}

/// Esta janela é a do pedido?
pub fn e_do_pin(f: HWND, nossa: HWND) -> bool {
    if f.is_invalid() {
        return false;
    }
    classe(f) == "Credential Dialog Xaml Host"
        || unsafe { GetWindow(f, GW_OWNER) }.unwrap_or_default() == nossa
        || crate::apps::programa_da(f).to_lowercase().ends_with("\\system32\\credentialuibroker.exe")
}

/// Procura a janela do pedido, que pode ter aparecido sem vir para a frente.
pub fn achar_pin(nossa: HWND) -> Option<HWND> {
    unsafe extern "system" fn uma(h: HWND, l: LPARAM) -> BOOL {
        let achado = unsafe { &mut *(l.0 as *mut (HWND, HWND)) };
        if unsafe { IsWindowVisible(h) }.as_bool() && e_do_pin(h, achado.0) {
            achado.1 = h;
            return false.into();
        }
        true.into()
    }
    let mut r = (nossa, HWND::default());
    unsafe {
        let _ = EnumWindows(Some(uma), LPARAM(&mut r as *mut _ as isize));
    }
    (!r.1.is_invalid()).then_some(r.1)
}

/// O pedido tem que ficar em cima da maré, que fica em cima de tudo.
pub fn por_cima(pedido: HWND, nossa: HWND) {
    unsafe {
        let mut h = pedido;
        // de cima para baixo: se a nossa vier depois dele, está certo
        while let Ok(a) = GetWindow(h, GW_HWNDNEXT) {
            if a == nossa {
                return;
            }
            h = a;
        }
        let r = SetWindowPos(pedido, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        crate::log!("o pedido do PIN estava por baixo: {r:?}");
        if r.is_err() {
            let _ = SetWindowPos(nossa, Some(pedido), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

// ------------------------------------------------------------------ quem está na frente

/// O teclado e o mouse estão na área de trabalho de sempre? A tela do Ctrl+Alt+Del, a das permissões e
/// a de bloqueio do Windows ficam em outra, que só ele alcança.
pub fn area_normal() -> bool {
    unsafe {
        let Ok(d) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) else { return false };
        let _ = CloseDesktop(d);
    }
    true
}

pub fn tomar_a_vez(h: HWND) {
    unsafe {
        if GetForegroundWindow() == h {
            return;
        }
        crate::janela::pedir_a_vez();
        if !SetForegroundWindow(h).as_bool() {
            SwitchToThisWindow(h, true);
        }
        let _ = SetFocus(Some(h));
    }
}

/// Para o diário: de quem é uma janela, sem o título, que pode ser assunto da pessoa.
pub fn nome(h: HWND) -> String {
    format!("{} ({})", crate::apps::arquivo_de(&crate::apps::programa_da(h)), classe(h))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn teclas_que_acordam() {
        for k in [VK_SPACE, VK_RETURN, VK_A, VK_5, VK_ESCAPE, VK_NUMPAD0, VK_TAB, VK_BROWSER_HOME] {
            assert!(acorda(k.0), "{k:?}");
        }
        for k in [VK_LCONTROL, VK_RMENU, VK_LWIN, VK_CAPITAL, VK_SNAPSHOT, VK_VOLUME_UP, VK_VOLUME_MUTE, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_NEXT_TRACK] {
            assert!(!acorda(k.0), "{k:?}");
        }
    }
}
