//! O que as outras janelas estão fazendo: cobrindo a ilha, em tela cheia...
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn classe(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn do_windows(h: HWND) -> bool {
    if unsafe { h == GetDesktopWindow() || h == GetShellWindow() } {
        return true;
    }
    matches!(
        classe(h).as_str(),
        "#32769" | "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow" | "SHELLDLL_DefView"
            // o Alt+Tab e a Visão de Tarefas
            | "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame" | "ForegroundStaging"
    )
}

pub fn escondida_pelo_sistema(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut u32 as *mut _, 4);
    }
    v != 0
}

/// Tamanho visível da janela, sem a borda invisível que o Windows conta junto.
pub fn moldura(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let n = size_of::<RECT>() as u32;
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, n).is_err() || r.right <= r.left {
            let _ = GetWindowRect(h, &mut r);
        }
    }
    r
}

fn e_nossa(h: HWND) -> bool {
    let mut p = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut p));
        p == windows::Win32::System::Threading::GetCurrentProcessId()
    }
}

struct Busca {
    alvo: RECT,
    achou: bool,
}

unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
    let b = unsafe { &mut *(l.0 as *mut Busca) };
    unsafe {
        // só contam janelas de programas: camadas invisíveis de jogos e gravadores ficam de fora
        if IsIconic(h).as_bool() || !crate::apps::merece_botao(h) || e_nossa(h) || transparente(h) {
            return true.into();
        }
    }
    let (r, a) = (moldura(h), b.alvo);
    b.achou = r.left < a.right && r.right > a.left && r.top < a.bottom && r.bottom > a.top;
    (!b.achou).into()
}

/// Deixa os cliques passarem ou está com a opacidade em zero.
pub fn transparente(h: HWND) -> bool {
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TRANSPARENT.0 != 0 {
            return true;
        }
        let (mut alfa, mut modo) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        ex & WS_EX_LAYERED.0 != 0
            && GetLayeredWindowAttributes(h, None, Some(&mut alfa), Some(&mut modo)).is_ok()
            && modo.0 & LWA_ALPHA.0 != 0
            && alfa == 0
    }
}

/// Alguma janela aberta passa por cima deste pedaço da tela?
pub fn cobrem(alvo: RECT) -> bool {
    let mut b = Busca { alvo, achou: false };
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut b as *mut Busca as isize));
    }
    b.achou
}

/// Um jogo ou vídeo ocupa a tela inteira agora?
pub fn tela_cheia(tela: RECT) -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || e_nossa(h) || do_windows(h) {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        if r.left > tela.left || r.top > tela.top || r.right < tela.right || r.bottom < tela.bottom {
            return false;
        }
        // janela maximizada comum também cobre tudo, mas continua com barra de título
        let estilo = GetWindowLongW(h, GWL_STYLE) as u32;
        estilo & WS_CAPTION.0 != WS_CAPTION.0 && !IsZoomed(h).as_bool()
    }
}
