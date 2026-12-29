//! As áreas de trabalho do Windows. Para saber quais existem, basta ler o registro. Trocar, criar e
//! fechar, ele só deixa pelos atalhos do teclado: Ctrl+Windows com as setas, D e F4.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::janela::teclas;

const ONDE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

#[derive(Clone, Debug, PartialEq)]
pub struct Mesa {
    id: GUID,
    pub nome: String,
}

fn valor(chave: &str, nome: PCWSTR, tipo: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    unsafe {
        let k = HSTRING::from(chave);
        let mut n = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, &k, nome, tipo, None, None, Some(&mut n)).ok().ok()?;
        let mut b = vec![0u8; n as usize];
        RegGetValueW(HKEY_CURRENT_USER, &k, nome, tipo, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)).ok().ok()?;
        b.truncate(n as usize);
        Some(b)
    }
}

fn identidade(b: &[u8]) -> Option<GUID> {
    let b: &[u8; 16] = b.try_into().ok()?;
    Some(GUID {
        data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        data2: u16::from_le_bytes([b[4], b[5]]),
        data3: u16::from_le_bytes([b[6], b[7]]),
        data4: [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]],
    })
}

/// Todas, na ordem, e qual está na tela agora. Quem nunca criou nenhuma tem uma só.
pub fn listar() -> (Vec<Mesa>, usize) {
    let ids: Vec<GUID> = valor(ONDE, w!("VirtualDesktopIDs"), RRF_RT_REG_BINARY).unwrap_or_default().chunks_exact(16).filter_map(identidade).collect();
    let atual = valor(ONDE, w!("CurrentVirtualDesktop"), RRF_RT_REG_BINARY).and_then(|b| identidade(&b));
    let k = ids.iter().position(|i| Some(*i) == atual).unwrap_or(0);
    let nome = |(n, id): (usize, &GUID)| {
        let escolhido = valor(&format!("{ONDE}\\Desktops\\{{{id:?}}}"), w!("Name"), RRF_RT_REG_SZ).map(|b| {
            let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&u)
        });
        escolhido.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| format!("Área {}", n + 1))
    };
    let v: Vec<Mesa> = ids.iter().enumerate().map(|x| Mesa { id: *x.1, nome: nome(x) }).collect();
    if v.is_empty() { (vec![Mesa { id: GUID::zeroed(), nome: "Área 1".into() }], 0) } else { (v, k) }
}

/// As janelas que estão nas outras áreas, de cima para baixo, com o número da área de cada uma.
pub fn janelas_das_outras(mesas: &[Mesa], atual: usize) -> Vec<(usize, HWND)> {
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        let mut v = 0u32;
        unsafe {
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut u32 as *mut _, 4);
            if v == DWM_CLOAKED_SHELL && crate::apps::parece_de_app(h) {
                (*(l.0 as *mut Vec<HWND>)).push(h);
            }
        }
        true.into()
    }
    if mesas.len() < 2 {
        return vec![];
    }
    let mut v: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut v as *mut _ as isize));
        let Ok(m) = CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER) else { return vec![] };
        v.into_iter()
            .filter_map(|h| {
                let id = m.GetWindowDesktopId(h).ok()?;
                mesas.iter().position(|x| x.id == id).filter(|k| *k != atual).map(|k| (k, h))
            })
            .collect()
    }
}

/// Tira a vez de quem está na frente. Sem isto, quando a visão geral some, o Windows passa a vez para
/// uma janela desta área, e volta para cá para mostrá-la.
pub fn largar_a_vez() {
    unsafe {
        let _ = SetForegroundWindow(GetShellWindow());
    }
}

/// Anda este tanto de áreas para a direita; negativo, para a esquerda.
pub fn andar(passos: i32) {
    let seta = if passos > 0 { VK_RIGHT } else { VK_LEFT };
    for _ in 0..passos.abs() {
        teclas(&[VK_CONTROL, VK_LWIN, seta]);
    }
}

pub fn criar() {
    teclas(&[VK_CONTROL, VK_LWIN, VK_D]);
}

/// Fecha a que está na tela. As janelas dela passam para a vizinha.
pub fn fechar() {
    teclas(&[VK_CONTROL, VK_LWIN, VK_F4]);
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn identidade_como_o_registro_guarda() {
        let b = [0x78, 0x56, 0x34, 0x12, 0xBC, 0x9A, 0xF0, 0xDE, 1, 2, 3, 4, 5, 6, 7, 8];
        let g = identidade(&b).unwrap();
        assert_eq!(format!("{g:?}"), "12345678-9ABC-DEF0-0102-030405060708");
        assert_eq!(identidade(&b[..15]), None);
    }
}
