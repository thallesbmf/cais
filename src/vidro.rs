//! Vidro fosco: uma cópia pequena e borrada do papel de parede. Custa quase nada para
//! desenhar e fica com as bordas lisas em qualquer formato.
use std::sync::Arc;
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Quantos pixels da tela cabem em um pixel do vidro.
pub const PASSO: u32 = 8;

/// O arquivo do papel de parede de um monitor.
pub fn arquivo(tela: RECT) -> Option<String> {
    unsafe {
        // cada monitor pode ter o seu papel de parede
        if let Ok(d) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL) {
            for i in 0..d.GetMonitorDevicePathCount().unwrap_or(0) {
                let Ok(id) = d.GetMonitorDevicePathAt(i) else { continue };
                let certo = d.GetMonitorRECT(PCWSTR(id.0)).map(|r| r == tela).unwrap_or(false);
                let nome = certo.then(|| d.GetWallpaper(PCWSTR(id.0)).ok()).flatten();
                CoTaskMemFree(Some(id.0 as *const _));
                if let Some(n) = nome {
                    let s = n.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(n.0 as *const _));
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
        let mut b = [0u16; 1024];
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            b.len() as u32,
            Some(b.as_mut_ptr() as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
        let s = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]);
        (!s.is_empty()).then_some(s)
    }
}

/// Média de cada pixel com os vizinhos, em uma direção. Três passadas parecem um desfoque de verdade.
pub fn borrar(o: &[f32], d: &mut [f32], n: usize, linhas: usize, passo: usize, salto: usize, raio: usize) {
    let peso = 1.0 / (2 * raio + 1) as f32;
    for l in 0..linhas {
        let base = l * salto;
        let em = |i: isize| o[base + (i.clamp(0, n as isize - 1) as usize) * passo];
        let mut soma: f32 = (-(raio as isize)..=raio as isize).map(em).sum();
        for i in 0..n as isize {
            d[base + i as usize * passo] = soma * peso;
            soma += em(i + raio as isize + 1) - em(i - raio as isize);
        }
    }
}

/// De qual imagem e tela o vidro atual foi feito.
pub type Origem = (String, Option<std::time::SystemTime>, RECT);

/// Refaz o vidro só se o papel de parede ou a tela mudaram. `None` quando não há nada novo.
pub fn atualizar(tela: RECT, ultima: &mut Option<Origem>) -> Option<Option<Arc<Pixmap>>> {
    let nome = arquivo(tela).unwrap_or_default();
    let quando = std::fs::metadata(&nome).and_then(|m| m.modified()).ok();
    let agora = Some((nome, quando, tela));
    if agora == *ultima {
        return None;
    }
    let v = preparar(tela, &agora.as_ref()?.0);
    *ultima = agora;
    Some(v)
}

fn preparar(tela: RECT, nome: &str) -> Option<Arc<Pixmap>> {
    let (tw, th) = ((tela.right - tela.left) as u32, (tela.bottom - tela.top) as u32);
    let (w, h) = (tw.div_ceil(PASSO), th.div_ceil(PASSO));
    let img = crate::imagens::do_arquivo(nome, w.max(h) * 2).ok()?;
    // preenche a tela sem esticar, cortando o que sobra (o modo padrão do Windows)
    let k = (w as f32 / img.width() as f32).max(h as f32 / img.height() as f32);
    let (sx, sy) = ((img.width() as f32 - w as f32 / k) / 2.0, (img.height() as f32 - h as f32 / k) / 2.0);
    let (wu, hu) = (w as usize, h as usize);
    let mut c: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0.0; wu * hu]);
    let d = img.data();
    for y in 0..hu {
        for x in 0..wu {
            let ix = ((sx + (x as f32 + 0.5) / k) as u32).min(img.width() - 1);
            let iy = ((sy + (y as f32 + 0.5) / k) as u32).min(img.height() - 1);
            let i = ((iy * img.width() + ix) * 4) as usize;
            for q in 0..3 {
                c[q][y * wu + x] = d[i + q] as f32;
            }
        }
    }
    let mut t = vec![0.0; wu * hu];
    for q in c.iter_mut() {
        for _ in 0..3 {
            borrar(q, &mut t, wu, hu, 1, wu, 3);
            borrar(&t, q, hu, wu, wu, 1, 3);
        }
    }
    let mut out = Pixmap::new(w, h)?;
    for (i, p) in out.data_mut().chunks_exact_mut(4).enumerate() {
        let (b, g, r) = (c[0][i], c[1][i], c[2][i]);
        let cinza = 0.114 * b + 0.587 * g + 0.299 * r;
        // o desfoque lava as cores; isto devolve a vida
        let viva = |v: f32| (cinza + (v - cinza) * 1.55 + 6.0).clamp(0.0, 255.0) as u8;
        (p[0], p[1], p[2], p[3]) = (viva(b), viva(g), viva(r), 255);
    }
    Some(Arc::new(out))
}
