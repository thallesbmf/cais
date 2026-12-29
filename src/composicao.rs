//! Cenas que o próprio Windows desenha, na placa de vídeo (DirectComposition): cada janela aberta
//! entra como uma imagem viva, com lugar, tamanho, giro e opacidade só dela. É do que são feitos o
//! Alt+Tab em 3D e a visão geral.
//!
//! Pedir a imagem viva usa uma função sem documentação do `dwmapi.dll`. Onde ela falta, nada disto
//! funciona, e quem chama mostra outra coisa.
use core::ffi::c_void;
use std::sync::Arc;
use tiny_skia::{Pixmap, PixmapMut};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Matrix3x2, Matrix4x4};

use crate::grafico::*;
use crate::imagens::Icone;
use crate::janela::Camada;
use crate::texto::*;
use crate::ui::Ui;
use crate::vidro::borrar;

/// O fundo e as sombras são borrados: basta desenhar um pixel a cada oito, e a placa de vídeo estica.
pub const PASSO: i32 = 8;

type CriarMini = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Uma função do Windows, carregada na hora: nada disto pesa em quem não usa as cenas.
unsafe fn da_dll<F: Copy>(dll: PCWSTR, nome: PCSTR) -> Result<F> {
    unsafe {
        let d = LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let f = GetProcAddress(d, nome).ok_or_else(Error::from_win32)?;
        Ok(std::mem::transmute_copy(&f))
    }
}

pub struct Motor {
    pub comp: IDCompositionDesktopDevice,
    criar: CriarMini,
}

impl Motor {
    pub fn novo() -> Result<Motor> {
        type CriarComp = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
        unsafe {
            // só tem número, não nome
            let criar: CriarMini = da_dll(w!("dwmapi.dll"), PCSTR(147 as *const u8))?;
            let f: CriarComp = da_dll(w!("dcomp.dll"), s!("DCompositionCreateDevice3"))?;
            let mut p = std::ptr::null_mut();
            f(std::ptr::null_mut(), &IDCompositionDesktopDevice::IID, &mut p).ok()?;
            Ok(Motor { comp: IDCompositionDesktopDevice::from_raw(p), criar })
        }
    }
}

/// A janela em que a cena aparece, do tamanho da tela. Quem a guarda junto com as peças precisa
/// deixá-la por último: as peças se soltam dela ao sumir.
pub struct Tablado {
    pub h: HWND,
    alvo: Option<IDCompositionTarget>,
    pub raiz: IDCompositionVisual2,
}

impl Tablado {
    pub fn novo(m: &Motor, classe: PCWSTR, titulo: PCWSTR, t: RECT) -> Result<Tablado> {
        unsafe {
            let (inst, raiz) = (GetModuleHandleW(None)?, m.comp.CreateVisual()?);
            let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let h = CreateWindowExW(ex, classe, titulo, WS_POPUP, t.left, t.top, t.right - t.left, t.bottom - t.top, None, None, Some(inst.into()), None)?;
            // daqui para baixo, se algo falhar, a janela some junto
            let mut r = Tablado { h, alvo: None, raiz };
            let alvo = m.comp.CreateTargetForHwnd(h, true)?;
            alvo.SetRoot(&r.raiz)?;
            r.alvo = Some(alvo);
            Ok(r)
        }
    }

    pub fn mostrar(&self) {
        unsafe {
            let _ = ShowWindow(self.h, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

impl Drop for Tablado {
    fn drop(&mut self) {
        self.alvo = None;
        unsafe {
            let _ = DestroyWindow(self.h);
        }
    }
}

/// Uma imagem na cena, com a matriz e a opacidade dela.
pub struct Peca {
    pub visual: IDCompositionVisual2,
    pub grupo: IDCompositionEffectGroup,
    matriz: IDCompositionMatrixTransform3D,
    corte: IDCompositionRectangleClip,
    /// Estica a imagem até o tamanho pedido e, se precisar, vira do avesso.
    avesso: IDCompositionVisual2,
    virada: bool,
    estica: (f32, f32),
    larg: f32,
    mini: isize,
}

impl Drop for Peca {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.mini);
        }
    }
}

/// A mesma matriz para uma imagem espelhada: o `x` contado da direita para a esquerda.
fn do_avesso(m: &Matrix4x4, larg: f32) -> Matrix4x4 {
    Matrix4x4 { M11: -m.M11, M12: -m.M12, M14: -m.M14, M41: m.M41 + larg * m.M11, M42: m.M42 + larg * m.M12, M44: m.M44 + larg * m.M14, ..*m }
}

impl Peca {
    /// `fonte` é a janela que serve de imagem, `corte` a parte dela que interessa, e o resto é o
    /// tamanho e o raio dos cantos, em pixels, antes da matriz.
    pub fn nova(m: &Motor, dona: HWND, fonte: HWND, corte: RECT, tam: (f32, f32), raio: f32) -> Result<Peca> {
        Peca::montar(m, dona, fonte, corte, tam, tam, raio)
    }

    /// `mini` é o tamanho da miniatura que o Windows entrega, e `tam`, até onde ela é esticada depois.
    fn montar(m: &Motor, dona: HWND, fonte: HWND, corte: RECT, mini: (f32, f32), (w, h): (f32, f32), raio: f32) -> Result<Peca> {
        let p = DWM_THUMBNAIL_PROPERTIES {
            // o último é o que permite girar a miniatura
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | 0x0400_0000,
            rcDestination: RECT { left: 0, top: 0, right: mini.0 as i32, bottom: mini.1 as i32 },
            rcSource: corte,
            opacity: 255,
            fVisible: true.into(),
            fSourceClientAreaOnly: false.into(),
        };
        let comp = &m.comp;
        let estica = (w / mini.0, h / mini.1);
        unsafe {
            let (mut v, mut mini) = (std::ptr::null_mut(), 0isize);
            (m.criar)(dona, fonte, 2, &p, comp.as_raw(), &mut v, &mut mini).ok()?;
            let foto = IDCompositionVisual2::from_raw(v);
            let (visual, dentro, avesso) = (comp.CreateVisual()?, comp.CreateVisual()?, comp.CreateVisual()?);
            let (grupo, matriz, corte) = (comp.CreateEffectGroup()?, comp.CreateMatrixTransform3D()?, comp.CreateRectangleClip()?);
            // já fica pronta para se desfazer se algo daqui para baixo falhar
            let peca = Peca { visual, grupo, matriz, corte, avesso, virada: false, estica, larg: w, mini };
            // de fábrica, o corte começa no infinito, e aí só o canto de baixo fica redondo
            peca.corte.SetLeft2(0.0)?;
            peca.corte.SetTop2(0.0)?;
            peca.recortar(w, h, raio)?;
            peca.avessar()?;
            foto.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            dentro.SetClip(&peca.corte)?;
            peca.avesso.AddVisual(&foto, false, None)?;
            dentro.AddVisual(&peca.avesso, false, None)?;
            peca.grupo.SetTransform3D(&peca.matriz)?;
            peca.visual.SetEffect(&peca.grupo)?;
            peca.visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            peca.visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            peca.visual.AddVisual(&dentro, false, None)?;
            Ok(peca)
        }
    }

    /// Uma tela nossa, esticada para o tamanho pedido. Quem estica é a cena, que amacia: esticada pela
    /// miniatura, ela fica quadriculada.
    pub fn de_tela(m: &Motor, dona: HWND, c: &Camada, corte: RECT, tam: (f32, f32)) -> Result<Peca> {
        let real = ((corte.right - corte.left) as f32, (corte.bottom - corte.top) as f32);
        Peca::montar(m, dona, c.h, corte, real, tam, 0.0)
    }

    fn avessar(&self) -> Result<()> {
        let (x, y) = self.estica;
        let m = if self.virada { Matrix3x2 { M11: -x, M22: y, M31: self.larg, ..Default::default() } } else { Matrix3x2 { M11: x, M22: y, ..Default::default() } };
        unsafe { self.avesso.SetTransform2(&m) }
    }

    /// O pedaço que aparece, a partir do canto, e o raio dos cantos dele.
    pub fn recortar(&self, w: f32, h: f32, raio: f32) -> Result<()> {
        let c = &self.corte;
        unsafe {
            c.SetRight2(w)?;
            c.SetBottom2(h)?;
            c.SetTopLeftRadiusX2(raio)?;
            c.SetTopLeftRadiusY2(raio)?;
            c.SetTopRightRadiusX2(raio)?;
            c.SetTopRightRadiusY2(raio)?;
            c.SetBottomLeftRadiusX2(raio)?;
            c.SetBottomLeftRadiusY2(raio)?;
            c.SetBottomRightRadiusX2(raio)?;
            c.SetBottomRightRadiusY2(raio)
        }
    }

    /// Põe a imagem no lugar. O Windows não desenha uma imagem que fica mais longe da esquerda para a
    /// direita, só o contrário: nesse caso ela é espelhada por dentro e de novo por fora, e dá no mesmo.
    pub fn por(&mut self, m: &Matrix4x4, alfa: f32) -> Result<()> {
        let vira = m.M14 > 0.0;
        unsafe {
            if vira != self.virada {
                self.virada = vira;
                self.avessar()?;
            }
            self.matriz.SetMatrix(&if vira { do_avesso(m, self.larg) } else { *m })?;
            self.grupo.SetOpacity2(alfa)
        }
    }

    /// De frente, sem perspectiva: o canto em `x`, `y`.
    pub fn plana(&mut self, x: f32, y: f32, escala: f32, alfa: f32) -> Result<()> {
        self.por(&Matrix4x4 { M11: escala, M22: escala, M33: 1.0, M41: x, M42: y, M44: 1.0, ..Default::default() }, alfa)
    }
}

/// Uma janela que ninguém vê, mas que o Windows continua desenhando: serve de imagem para a cena.
pub fn tela(classe: PCWSTR, larg: i32, alt: i32, pinta: impl FnOnce(PixmapMut)) -> Result<Camada> {
    let mut c = Camada::nova(classe, w!("Cais - cartaz"))?;
    c.deixar_passar();
    unsafe {
        let sim = BOOL(1);
        let _ = DwmSetWindowAttribute(c.h, DWMWA_CLOAK, &sim as *const BOOL as *const _, 4);
    }
    c.quadro(0, 0, larg, alt, pinta);
    c.mostrar(true);
    Ok(c)
}

/// O papel de parede borrado, para uma tela de `w` por `h`. `vidro` é a cópia pequena dele, e
/// `luz` diz quanto de luz fica em cada altura, de 0 no alto a 1 embaixo. Sai um pouco da tela de cada
/// lado, para a borda dele não aparecer.
pub fn papel(m: &Motor, dona: HWND, classe: PCWSTR, vidro: Option<&Pixmap>, (w, h): (i32, i32), luz: impl Fn(f32) -> f32) -> Result<(Camada, Peca)> {
    let (lw, lh) = (w / PASSO + 3, h / PASSO + 3);
    let (larg, alt) = (lw as usize, lh as usize);
    // esticado oito vezes, um desfoque a mais tira os degraus que ainda se veem
    let mut cores: [Vec<f32>; 3] = std::array::from_fn(|c| match vidro {
        None => vec![[74.0, 62.0, 58.0][c]; larg * alt],
        Some(v) => (0..larg * alt)
            .map(|i| {
                let (x, y) = ((i % larg).saturating_sub(1).min(v.width() as usize - 1), (i / larg).saturating_sub(1).min(v.height() as usize - 1));
                v.data()[(y * v.width() as usize + x) * 4 + c] as f32
            })
            .collect(),
    });
    let mut t = vec![0.0; larg * alt];
    for c in cores.iter_mut().filter(|_| vidro.is_some()) {
        for _ in 0..2 {
            borrar(c, &mut t, larg, alt, 1, larg, 2);
            borrar(&t, c, alt, larg, larg, 1, 2);
        }
    }
    let c = tela(classe, lw, lh, |mut p| {
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let luz = luz(((i / larg).saturating_sub(1) as f32 * PASSO as f32 / h as f32).min(1.0));
            for (d, c) in d.iter_mut().zip(&cores) {
                *d = (c[i] * luz) as u8;
            }
            d[3] = 255;
        }
    })?;
    let s = PASSO as f32;
    let mut p = Peca::de_tela(m, dona, &c, RECT { left: 0, top: 0, right: lw, bottom: lh }, (lw as f32 * s, lh as f32 * s))?;
    p.plana(-s, -s, 1.0, 0.0)?;
    Ok((c, p))
}

/// O cartaz de uma janela minimizada: o ícone dela, grande, em um cartão.
pub fn cartaz(classe: PCWSTR, nome: &str, icone: Option<&Arc<Icone>>, tam: (f32, f32), e: f32, tipos: &Tipos) -> Result<Camada> {
    tela(classe, tam.0 as i32, tam.1 as i32, |p| pintar_cartaz(p, nome, icone, tam, e, tipos))
}

pub fn pintar_cartaz(p: PixmapMut, nome: &str, icone: Option<&Arc<Icone>>, tam: (f32, f32), e: f32, tipos: &Tipos) {
    let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
    let r = Ret::novo(0.0, 0.0, tam.0 / e, tam.1 / e);
    ui.gradiente(r, 0.0, 0x3A3A42, 0x1E1E24);
    let l = (r.h.min(r.w) * 0.34).min(128.0);
    match icone {
        Some(i) => ui.imagem(i.para(l * e), Ret::novo(r.cx() - l / 2.0, r.cy() - l / 2.0, l, l), 0.0),
        None => ui.texto_meio(&nome.chars().take(1).collect::<String>().to_uppercase(), r.cx(), r.cy(), l * 0.8, FORTE, branco(0.9), r.w),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn espelhada_por_dentro_e_por_fora_cai_no_mesmo_lugar() {
        let leva = |m: &Matrix4x4, x: f32, y: f32| {
            let w = x * m.M14 + y * m.M24 + m.M44;
            ((x * m.M11 + y * m.M21 + m.M41) / w, (x * m.M12 + y * m.M22 + m.M42) / w)
        };
        let perto = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        let m = Matrix4x4 { M11: 0.8, M12: 0.1, M14: 0.0004, M22: 1.1, M33: 1.0, M41: 210.0, M42: 90.0, M44: 1.2, ..Default::default() };
        let a = do_avesso(&m, 800.0);
        assert!(a.M14 < 0.0 && perto(leva(&m, 0.0, 0.0), leva(&a, 800.0, 0.0)) && perto(leva(&m, 200.0, 300.0), leva(&a, 600.0, 300.0)));
    }
}
