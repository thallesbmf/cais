//! O Alt+Tab em 3D: a janela escolhida de frente, em pé sobre um piso escuro, e as outras viradas
//! para ela, uma atrás da outra. Ao abrir, cada uma sai voando do lugar em que está na tela; ao
//! escolher, volta para ele.
//!
//! Quem desenha é o Windows, na placa de vídeo: cada janela é uma miniatura viva dentro de um visual
//! do DirectComposition. Pedir essa miniatura usa uma função sem documentação do `dwmapi.dll`; onde
//! ela falta, o Alt+Tab usa as miniaturas comuns.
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

use crate::anim::{degrau, mistura, Mola};
use crate::grafico::*;
use crate::imagens::Icone;
use crate::janela::{Camada, Monitor};
use crate::janelas_abertas::moldura;
use crate::texto::*;
use crate::ui::Ui;

/// Quantas janelas ficam à vista de cada lado da escolhida.
const DE_LADO: f32 = 5.0;
/// A distância de quem olha até a janela da frente, em larguras da tela.
const OLHO: f32 = 0.95;
/// O piso, em fração da altura da tela.
const PISO: f32 = 0.70;
/// Força do reflexo no piso.
const REFLEXO: f32 = 0.24;
/// O fundo é desfocado: basta desenhar um pixel a cada oito, e a placa de vídeo estica.
const PASSO: i32 = 8;

type CriarMini = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Uma janela do jeito que o palco precisa dela.
pub struct Fonte {
    pub h: HWND,
    pub nome: String,
    pub icone: Option<Arc<Icone>>,
    pub corte: Option<RECT>,
    pub prop: f32,
    pub minimizada: bool,
}

struct Carta {
    corpo: Peca,
    reflexo: Peca,
    /// O tamanho de frente, em pixels.
    tam: (f32, f32),
    /// Onde a janela de verdade está na tela. Minimizada, não está em lugar nenhum.
    real: Option<RECT>,
    /// De uma janela minimizada não há imagem viva: vale um cartaz com o ícone.
    _cartaz: Option<Camada>,
    /// O retângulo que ela ocupa na tela agora, para o mouse.
    na_tela: Ret,
}

/// Uma imagem no palco, com a matriz e a opacidade dela.
struct Peca {
    visual: IDCompositionVisual2,
    grupo: IDCompositionEffectGroup,
    matriz: IDCompositionMatrixTransform3D,
    /// Vira a imagem do avesso, por dentro.
    avesso: IDCompositionVisual2,
    virada: bool,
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

pub struct Palco {
    pub h: HWND,
    comp: IDCompositionDesktopDevice,
    _alvo: IDCompositionTarget,
    /// O papel de parede desfocado, que toma o lugar da tela, e a sombra que cai no piso.
    fundo: Peca,
    sombra: Peca,
    /// Os reflexos juntos, com uma opacidade só: assim os da frente cobrem os de trás.
    reflexos: (IDCompositionVisual2, IDCompositionEffectGroup),
    corpos: IDCompositionVisual2,
    _telas: [Camada; 2],
    cartas: Vec<Carta>,
    ordem: Vec<usize>,
    /// Qual está na frente, com as posições do meio do caminho.
    pos: Mola,
    /// 0: cada janela no lugar dela na tela; 1: todas no palco.
    voo: Mola,
    fechando: Option<usize>,
    texto: Camada,
    escrito: Option<usize>,
    mon: Monitor,
    #[cfg(feature = "demo")]
    conta: (u32, f32),
}

/// A posição de uma janela no palco, em pixels. `z` negativo é para longe.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    x: f32,
    /// Onde os pés dela ficam.
    y: f32,
    z: f32,
    /// Em radianos: positivo mostra o lado esquerdo mais perto.
    vira: f32,
    escala: f32,
    alfa: f32,
}

/// A pose de quem está a `d` lugares da escolhida, em uma tela de `w` por `h`.
fn pose(d: f32, w: f32, h: f32) -> Pose {
    let perto = d.clamp(-1.0, 1.0);
    let longe = d - perto;
    Pose {
        x: perto * w * 0.262 + longe * w * 0.074,
        y: (PISO - 0.5) * h,
        z: -(perto.abs() * 0.14 + longe.abs() * 0.021) * w,
        vira: -perto * 58f32.to_radians(),
        escala: 1.0,
        alfa: 1.0 - degrau(DE_LADO - 1.0, DE_LADO, d.abs()),
    }
}

impl Pose {
    /// O caminho entre o lugar de verdade e o palco.
    fn entre(a: Pose, b: Pose, t: f32) -> Pose {
        let m = |x, y| mistura(x, y, t);
        Pose { x: m(a.x, b.x), y: m(a.y, b.y), z: m(a.z, b.z), vira: m(a.vira, b.vira), escala: m(a.escala, b.escala), alfa: b.alfa }
    }

    /// A matriz que leva um retângulo de `w` por `h`, com o canto em zero, até o lugar dele na tela
    /// (`cx`, `cy` é o meio dela). `espelho`: a imagem do piso, de cabeça para baixo.
    fn matriz(&self, (w, h): (f32, f32), (cx, cy): (f32, f32), olho: f32, espelho: bool) -> Matrix4x4 {
        let (s, (sen, cos)) = (self.escala, self.vira.sin_cos());
        let (sy, ty) = if espelho { (-s, self.y + s * h) } else { (s, self.y - s * h) };
        // o fundo dividido por `w1`: quanto mais longe, menor
        let w1 = s * sen / olho;
        let w0 = 1.0 - (s * sen * w / 2.0 + self.z) / olho;
        Matrix4x4 {
            M11: s * cos + cx * w1,
            M12: cy * w1,
            M13: 0.0,
            M14: w1,
            M21: 0.0,
            M22: sy,
            M23: 0.0,
            M24: 0.0,
            M31: 0.0,
            M32: 0.0,
            M33: 1.0,
            M34: 0.0,
            M41: -s * cos * w / 2.0 + self.x + cx * w0,
            M42: ty + cy * w0,
            M43: 0.0,
            M44: w0,
        }
    }
}

/// A mesma matriz para uma imagem espelhada: o `x` contado da direita para a esquerda.
fn do_avesso(m: &Matrix4x4, larg: f32) -> Matrix4x4 {
    Matrix4x4 { M11: -m.M11, M12: -m.M12, M14: -m.M14, M41: m.M41 + larg * m.M11, M42: m.M42 + larg * m.M12, M44: m.M44 + larg * m.M14, ..*m }
}

/// Onde a matriz põe um ponto.
fn leva(m: &Matrix4x4, x: f32, y: f32) -> (f32, f32) {
    let w = x * m.M14 + y * m.M24 + m.M44;
    ((x * m.M11 + y * m.M21 + m.M41) / w, (x * m.M12 + y * m.M22 + m.M42) / w)
}

/// Uma função do Windows, carregada na hora: nada disto pesa em quem não usa o 3D.
unsafe fn da_dll<F: Copy>(dll: PCWSTR, nome: PCSTR) -> Result<F> {
    unsafe {
        let d = LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let f = GetProcAddress(d, nome).ok_or_else(Error::from_win32)?;
        Ok(std::mem::transmute_copy(&f))
    }
}

impl Palco {
    /// `vidro`: a cópia pequena e desfocada do papel de parede.
    pub fn novo(classe: PCWSTR, fontes: &[Fonte], escolhida: usize, vidro: Option<&Pixmap>, mon: &Monitor, tipos: &Tipos) -> Result<Palco> {
        let t = mon.tudo;
        let (w, h) = (t.right - t.left, t.bottom - t.top);
        unsafe {
            // só tem número, não nome
            let criar: CriarMini = da_dll(w!("dwmapi.dll"), PCSTR(147 as *const u8))?;
            type CriarComp = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
            let f: CriarComp = da_dll(w!("dcomp.dll"), s!("DCompositionCreateDevice3"))?;
            let mut p = std::ptr::null_mut();
            f(std::ptr::null_mut(), &IDCompositionDesktopDevice::IID, &mut p).ok()?;
            let comp = IDCompositionDesktopDevice::from_raw(p);

            let inst = GetModuleHandleW(None)?;
            let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hw = CreateWindowExW(ex, classe, w!("Cais - palco"), WS_POPUP, t.left, t.top, w, h, None, None, Some(inst.into()), None)?;
            let mut texto = Camada::nova(classe, w!("Cais - nome da troca"))?;
            texto.alfa = 0.0;
            texto.deixar_passar();
            let montar = || -> Result<Palco> {
                let alvo = comp.CreateTargetForHwnd(hw, true)?;
                let (raiz, reflexos, grupo, corpos) = (comp.CreateVisual()?, comp.CreateVisual()?, comp.CreateEffectGroup()?, comp.CreateVisual()?);
                alvo.SetRoot(&raiz)?;
                reflexos.SetEffect(&grupo)?;
                let telas = [papel(classe, vidro, w, h)?, sombra(classe, h)?];
                let inteira = |c: &Camada, (lw, lh): (i32, i32), y: f32| -> Result<Peca> {
                    let p = Peca::nova(&comp, criar, hw, c.h, RECT { left: 0, top: 0, right: lw, bottom: lh }, (w as f32, h as f32 - y), 0.0)?;
                    p.matriz.SetMatrix(&Matrix4x4 { M11: 1.0, M22: 1.0, M33: 1.0, M42: y, M44: 1.0, ..Default::default() })?;
                    Ok(p)
                };
                let piso = (h as f32 * PISO).round();
                let (fundo, sombra) = (inteira(&telas[0], (w / PASSO, h / PASSO), 0.0)?, inteira(&telas[1], (PASSO, h / PASSO), piso)?);
                raiz.AddVisual(&fundo.visual, false, None)?;
                raiz.AddVisual(&reflexos, true, &fundo.visual)?;
                raiz.AddVisual(&sombra.visual, true, &reflexos)?;
                raiz.AddVisual(&corpos, true, &sombra.visual)?;
                let cartas = fontes.iter().map(|f| Carta::nova(&comp, criar, hw, classe, f, mon, tipos)).collect::<Result<Vec<_>>>()?;
                Ok(Palco {
                    h: hw,
                    comp: comp.clone(),
                    _alvo: alvo,
                    fundo,
                    sombra,
                    reflexos: (reflexos, grupo),
                    corpos,
                    _telas: telas,
                    cartas,
                    ordem: vec![],
                    pos: Mola::nova(escolhida as f32, 210.0, 27.0).fina(),
                    voo: Mola::nova(0.0, 190.0, 27.0).fina(),
                    fechando: None,
                    texto,
                    escrito: None,
                    mon: *mon,
                    #[cfg(feature = "demo")]
                    conta: (0, 0.0),
                })
            };
            montar().inspect_err(|_| _ = DestroyWindow(hw))
        }
    }

    pub fn e_minha(&self, h: HWND) -> bool {
        h == self.h
    }

    pub fn abrir(&mut self) {
        self.voo.ir(1.0);
        unsafe {
            let _ = ShowWindow(self.h, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Cada janela volta para o lugar; a escolhida, à vista até o fim.
    pub fn fechar(&mut self, escolhida: Option<usize>) {
        self.fechando.get_or_insert(escolhida.unwrap_or(usize::MAX));
        self.voo.ir(0.0);
    }

    pub fn ir(&mut self, i: usize) {
        self.pos.ir(i as f32);
    }

    /// Algumas janelas fecharam no meio do caminho: só ficam as marcadas.
    pub fn manter(&mut self, vivas: &[bool]) {
        let sairam = vivas.iter().take(self.pos.alvo.round() as usize).filter(|v| !**v).count() as f32;
        let mut v = vivas.iter();
        self.cartas.retain(|_| *v.next().unwrap_or(&true));
        let alvo = self.pos.alvo - sairam;
        self.pos.v -= sairam;
        self.pos.ir(alvo.max(0.0));
        (self.ordem, self.escrito) = (vec![], None);
    }

    /// A janela do palco que está neste ponto da tela.
    pub fn sob(&self, x: i32, y: i32) -> Option<usize> {
        self.ordem.iter().rev().copied().find(|i| self.cartas[*i].na_tela.tem((x as f32, y as f32)))
    }

    fn escrever(&mut self, i: usize, titulo: &str, nome: &str, icone: Option<&Arc<Icone>>, tipos: &Tipos) {
        self.escrito = Some(i);
        let (e, t) = (self.mon.escala, self.mon.tudo);
        let l = 760.0f32.min((t.right - t.left) as f32 / e - 40.0);
        let y = t.top + ((t.bottom - t.top) as f32 * PISO + 40.0 * e) as i32;
        self.texto.quadro(self.mon.cx() - (l * e / 2.0) as i32, y, (l * e) as i32, (70.0 * e) as i32, |p| {
            let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
            let (t, sub) = if titulo.is_empty() { (nome, "") } else { (titulo, nome) };
            let lt = tipos.linha(t, 18.0, FORTE, l - 60.0).larg;
            let x = (l - lt - 42.0) / 2.0;
            if let Some(i) = icone {
                ui.imagem(i.para(30.0 * e), Ret::novo(x, 9.0, 30.0, 30.0), 0.0);
            }
            ui.texto(t, x + 42.0, 24.0, 18.0, FORTE, branco(1.0), l - 60.0);
            if !sub.is_empty() {
                ui.texto_meio(sub, l / 2.0, 54.0, 13.0, NORMAL, branco(0.62), l);
            }
        });
        self.texto.mostrar(true);
        self.texto.para_cima();
    }

    /// Avança e desenha. `dono` diz o título, o nome e o ícone da escolhida. Devolve `true` enquanto
    /// há movimento.
    pub fn quadro<'a>(&mut self, escolhida: usize, dono: impl FnOnce() -> (&'a str, &'a str, Option<&'a Arc<Icone>>), tipos: &Tipos, dt: f32) -> bool {
        #[cfg(feature = "demo")]
        let ini = std::time::Instant::now();
        let mexe = self.pos.passo(dt) | self.voo.passo(dt);
        let t = self.mon.tudo;
        let (w, h) = ((t.right - t.left) as f32, (t.bottom - t.top) as f32);
        let v = self.voo.v.clamp(0.0, 1.1);
        let olho = OLHO * w;
        if self.escrito != Some(escolhida) && self.fechando.is_none() {
            let (a, b, c) = dono();
            self.escrever(escolhida, a, b, c, tipos);
        }
        let alfa = degrau(0.0, 1.0, v);
        let some = degrau(0.5, 1.0, v);
        if self.texto.alfa != some {
            self.texto.alfa = some;
            let (x, y) = (self.texto.x, self.texto.y);
            self.texto.mover(x, y);
        }
        let r = || -> Result<()> {
            for (i, c) in self.cartas.iter_mut().enumerate() {
                let mut p = pose(i as f32 - self.pos.v, w, h);
                if p.alfa <= 0.0 {
                    c.na_tela = Ret::default();
                    continue;
                }
                match c.real {
                    // no voo, a perspectiva some junto: no fim a miniatura cobre a janela de verdade
                    Some(r) if v < 1.0 => {
                        let casa = Pose {
                            x: (r.left + r.right) as f32 / 2.0 - t.left as f32 - w / 2.0,
                            y: (r.bottom - t.top) as f32 - h / 2.0,
                            z: 0.0,
                            vira: 0.0,
                            escala: (r.right - r.left) as f32 / c.tam.0,
                            alfa: 1.0,
                        };
                        p = Pose::entre(casa, p, v);
                    }
                    _ => {}
                }
                p.alfa *= match self.fechando {
                    Some(f) if f == i && c.real.is_some() => 1.0,
                    Some(_) => degrau(0.25, 0.9, v),
                    None => degrau(0.0, 0.45, v),
                };
                let m = p.matriz(c.tam, (w / 2.0, h / 2.0), olho, false);
                c.corpo.por(&m, p.alfa)?;
                c.reflexo.por(&p.matriz(c.tam, (w / 2.0, h / 2.0), olho, true), p.alfa)?;
                let (a, b, x, y) = (leva(&m, 0.0, 0.0), leva(&m, 0.0, c.tam.1), leva(&m, c.tam.0, 0.0), leva(&m, c.tam.0, c.tam.1));
                let (topo, pe) = (a.1.min(x.1), b.1.max(y.1));
                c.na_tela = if p.alfa > 0.3 { Ret::novo(a.0.min(x.0) + t.left as f32, topo + t.top as f32, (x.0 - a.0).abs(), pe - topo) } else { Ret::default() };
            }
            // de trás para a frente: as pontas primeiro, a escolhida por último
            let mut ordem: Vec<usize> = (0..self.cartas.len()).filter(|i| (*i as f32 - self.pos.v).abs() < DE_LADO).collect();
            ordem.sort_by(|a, b| (*b as f32 - self.pos.v).abs().total_cmp(&(*a as f32 - self.pos.v).abs()));
            unsafe {
                self.fundo.grupo.SetOpacity2(alfa)?;
                self.sombra.grupo.SetOpacity2(alfa)?;
                self.reflexos.1.SetOpacity2(REFLEXO * degrau(0.6, 1.0, v))?;
                if ordem != self.ordem {
                    for (pai, qual) in [(&self.reflexos.0, true), (&self.corpos, false)] {
                        pai.RemoveAllVisuals()?;
                        let mut antes: Option<&IDCompositionVisual> = None;
                        for i in &ordem {
                            let c = &self.cartas[*i];
                            let v = if qual { &c.reflexo.visual } else { &c.corpo.visual };
                            pai.AddVisual(v, antes.is_some(), antes)?;
                            antes = Some(v);
                        }
                    }
                    self.ordem = ordem;
                }
                self.comp.Commit()
            }
        }();
        if let Err(e) = r {
            crate::log!("palco: {e}");
        }
        #[cfg(feature = "demo")]
        {
            self.conta = (self.conta.0 + 1, self.conta.1 + ini.elapsed().as_secs_f32() * 1000.0);
        }
        mexe
    }

    /// Já voltou tudo para o lugar?
    pub fn acabou(&self) -> bool {
        self.fechando.is_some() && self.voo.v < 0.004
    }
}

impl Drop for Palco {
    fn drop(&mut self) {
        #[cfg(feature = "demo")]
        crate::log!("palco: {} quadros, {:.2} ms cada", self.conta.0, self.conta.1 / self.conta.0.max(1) as f32);
        self.cartas.clear();
        unsafe {
            let _ = DestroyWindow(self.h);
        }
    }
}

impl Carta {
    fn nova(comp: &IDCompositionDesktopDevice, criar: CriarMini, dona: HWND, classe: PCWSTR, f: &Fonte, mon: &Monitor, tipos: &Tipos) -> Result<Carta> {
        let (t, e) = (mon.tudo, mon.escala);
        let (w, h) = ((t.right - t.left) as f32, (t.bottom - t.top) as f32);
        // cabe em uma parte da tela, sem esticar demais as janelas pequenas
        let r = f.corte.unwrap_or_default();
        let (lw, lh) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let mut lado = (h * 0.50).min(w * 0.47 / f.prop);
        if !f.minimizada && lh > 1.0 {
            lado = lado.min((lh * 1.12).max(h * 0.30));
        }
        let tam = ((lado * f.prop).round(), lado.round());
        let cartaz = if f.minimizada || f.corte.is_none() { Some(cartaz(classe, f, tam, e, tipos)?) } else { None };
        let (fonte, corte) = match &cartaz {
            Some(c) => (c.h, RECT { left: 0, top: 0, right: tam.0 as i32, bottom: tam.1 as i32 }),
            None => (f.h, r),
        };
        let raio = if cartaz.is_some() { 14.0 } else { 9.0 * (tam.0 / lw.max(1.0)).clamp(0.6, 1.2) } * e;
        let peca = || Peca::nova(comp, criar, dona, fonte, corte, tam, raio);
        Ok(Carta { corpo: peca()?, reflexo: peca()?, tam, real: (!f.minimizada).then(|| moldura(f.h)), _cartaz: cartaz, na_tela: Ret::default() })
    }
}

/// Uma janela que ninguém vê, mas que o Windows continua desenhando: serve de imagem para o palco.
fn tela(classe: PCWSTR, larg: i32, alt: i32, pinta: impl FnOnce(PixmapMut)) -> Result<Camada> {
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

/// O papel de parede desfocado e escurecido, mais escuro no piso.
fn papel(classe: PCWSTR, vidro: Option<&Pixmap>, w: i32, h: i32) -> Result<Camada> {
    let (w, h) = (w / PASSO, h / PASSO);
    tela(classe, w, h, |mut p| {
        let larg = w as usize;
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % larg, i / larg);
            let f = y as f32 / h as f32;
            let luz = if f < PISO { 0.52 - 0.14 * f } else { mistura(0.36, 0.22, (f - PISO) / (1.0 - PISO)) };
            let cor = match vidro {
                Some(v) => {
                    let (vx, vy) = (x.min(v.width() as usize - 1), y.min(v.height() as usize - 1));
                    let k = (vy * v.width() as usize + vx) * 4;
                    [v.data()[k], v.data()[k + 1], v.data()[k + 2]]
                }
                None => [74, 62, 58],
            };
            for (d, c) in d.iter_mut().zip(cor) {
                *d = (c as f32 * luz) as u8;
            }
            d[3] = 255;
        }
    })
}

/// O piso escurece para baixo, e os reflexos somem nele.
fn sombra(classe: PCWSTR, h: i32) -> Result<Camada> {
    let h = h / PASSO;
    tela(classe, PASSO, h, |mut p| {
        for (y, l) in p.data_mut().chunks_exact_mut(PASSO as usize * 4).enumerate() {
            let a = (degrau(-0.1, 0.95, y as f32 / h as f32) * 235.0) as u8;
            l.chunks_exact_mut(4).for_each(|p| p[3] = a);
        }
    })
}

/// O cartaz de uma janela minimizada: o ícone dela, grande, em um cartão.
fn cartaz(classe: PCWSTR, f: &Fonte, tam: (f32, f32), e: f32, tipos: &Tipos) -> Result<Camada> {
    tela(classe, tam.0 as i32, tam.1 as i32, |p| {
        let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
        let r = Ret::novo(0.0, 0.0, tam.0 / e, tam.1 / e);
        ui.gradiente(r, 0.0, 0x3A3A42, 0x1E1E24);
        let l = (r.h.min(r.w) * 0.34).min(128.0);
        match &f.icone {
            Some(i) => ui.imagem(i.para(l * e), Ret::novo(r.cx() - l / 2.0, r.cy() - l / 2.0, l, l), 0.0),
            None => ui.texto_meio(&f.nome.chars().take(1).collect::<String>().to_uppercase(), r.cx(), r.cy(), l * 0.8, FORTE, branco(0.9), r.w),
        }
    })
}

impl Peca {
    /// Põe a imagem no lugar. O Windows não desenha uma imagem que fica mais longe da esquerda para a
    /// direita, só o contrário: nesse caso ela é espelhada por dentro e de novo por fora, e dá no mesmo.
    fn por(&mut self, m: &Matrix4x4, alfa: f32) -> Result<()> {
        let vira = m.M14 > 0.0;
        unsafe {
            if vira != self.virada {
                self.virada = vira;
                self.avesso.SetTransform2(&if vira { Matrix3x2 { M11: -1.0, M22: 1.0, M31: self.larg, ..Default::default() } } else { Matrix3x2 { M11: 1.0, M22: 1.0, ..Default::default() } })?;
            }
            self.matriz.SetMatrix(&if vira { do_avesso(m, self.larg) } else { *m })?;
            self.grupo.SetOpacity2(alfa)
        }
    }

    fn nova(comp: &IDCompositionDesktopDevice, criar: CriarMini, dona: HWND, fonte: HWND, corte: RECT, (w, h): (f32, f32), raio: f32) -> Result<Peca> {
        let p = DWM_THUMBNAIL_PROPERTIES {
            // o último é o que permite girar a miniatura
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | 0x0400_0000,
            rcDestination: RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 },
            rcSource: corte,
            opacity: 255,
            fVisible: true.into(),
            fSourceClientAreaOnly: false.into(),
        };
        unsafe {
            let (mut v, mut mini) = (std::ptr::null_mut(), 0isize);
            criar(dona, fonte, 2, &p, comp.as_raw(), &mut v, &mut mini).ok()?;
            let foto = IDCompositionVisual2::from_raw(v);
            let (visual, dentro, avesso) = (comp.CreateVisual()?, comp.CreateVisual()?, comp.CreateVisual()?);
            let (grupo, matriz, c) = (comp.CreateEffectGroup()?, comp.CreateMatrixTransform3D()?, comp.CreateRectangleClip()?);
            // já fica pronta para se desfazer se algo daqui para baixo falhar
            let peca = Peca { visual, grupo, matriz, avesso, virada: false, larg: w, mini };
            c.SetRight2(w)?;
            c.SetBottom2(h)?;
            c.SetTopLeftRadiusX2(raio)?;
            c.SetTopLeftRadiusY2(raio)?;
            c.SetTopRightRadiusX2(raio)?;
            c.SetTopRightRadiusY2(raio)?;
            c.SetBottomLeftRadiusX2(raio)?;
            c.SetBottomLeftRadiusY2(raio)?;
            c.SetBottomRightRadiusX2(raio)?;
            c.SetBottomRightRadiusY2(raio)?;
            dentro.SetClip(&c)?;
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
}

#[cfg(test)]
mod testes {
    use super::*;

    fn perto(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn de_frente_nada_entorta() {
        let p = pose(0.0, 1920.0, 1080.0);
        let m = p.matriz((800.0, 450.0), (960.0, 540.0), 1500.0, false);
        // de pé no piso, no meio da tela
        assert!(perto(leva(&m, 0.0, 450.0), (560.0, 1080.0 * PISO)));
        assert!(perto(leva(&m, 800.0, 0.0), (1360.0, 1080.0 * PISO - 450.0)));
        // o reflexo começa onde os pés estão
        let r = p.matriz((800.0, 450.0), (960.0, 540.0), 1500.0, true);
        assert!(perto(leva(&r, 0.0, 450.0), (560.0, 1080.0 * PISO)));
        assert!(perto(leva(&r, 0.0, 0.0), (560.0, 1080.0 * PISO + 450.0)));
    }

    #[test]
    fn as_do_lado_se_viram_para_o_meio() {
        let t = (800.0, 450.0);
        let lados = |d: f32| {
            let m = pose(d, 1920.0, 1080.0).matriz(t, (960.0, 540.0), 1500.0, false);
            let (a, b, c, d) = (leva(&m, 0.0, 0.0), leva(&m, 0.0, t.1), leva(&m, t.0, 0.0), leva(&m, t.0, t.1));
            (b.1 - a.1, d.1 - c.1, a.0, c.0)
        };
        let (e, d, x0, x1) = lados(-1.0);
        assert!(e > d, "à esquerda, o lado de fora fica mais perto: {e} {d}");
        assert!(x0 < x1 && x1 < 960.0);
        let (e2, d2, y0, y1) = lados(1.0);
        // espelhada por dentro e por fora, cai no mesmo lugar
        let m = pose(-1.0, 1920.0, 1080.0).matriz(t, (960.0, 540.0), 1500.0, false);
        let a = do_avesso(&m, t.0);
        assert!(m.M14 > 0.0 && a.M14 < 0.0 && perto(leva(&m, 0.0, 0.0), leva(&a, t.0, 0.0)) && perto(leva(&m, 200.0, 300.0), leva(&a, 600.0, 300.0)));
        assert!((e2 - d).abs() < 0.1 && (d2 - e).abs() < 0.1 && (y0 + x1 - 1920.0).abs() < 0.1 && (y1 + x0 - 1920.0).abs() < 0.1, "os lados são espelhados");
    }

    #[test]
    fn o_voo_comeca_em_cima_da_janela() {
        let casa = Pose { x: -300.0, y: 200.0, z: 0.0, vira: 0.0, escala: 1.5, alfa: 1.0 };
        let p = Pose::entre(casa, pose(1.0, 1920.0, 1080.0), 0.0);
        let m = p.matriz((400.0, 200.0), (960.0, 540.0), 1500.0, false);
        assert!(perto(leva(&m, 0.0, 0.0), (360.0, 440.0)) && perto(leva(&m, 400.0, 200.0), (960.0, 740.0)));
    }
}
