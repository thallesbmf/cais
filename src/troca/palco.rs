//! O Alt+Tab em 3D: a janela escolhida de frente, em pé sobre um piso escuro, e as outras viradas
//! para ela, uma atrás da outra. Ao abrir, cada uma sai voando do lugar em que está na tela; ao
//! escolher, volta para ele.
//!
//! Quem desenha é o Windows, na placa de vídeo (veja `composicao`). Onde isso não funciona, o Alt+Tab
//! usa as miniaturas comuns.
use std::sync::Arc;
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows_numerics::Matrix4x4;

use crate::anim::{degrau, mistura, Mola};
use crate::composicao::{cartaz, papel, tela, Motor, Peca, Tablado, PASSO};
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

pub struct Palco {
    motor: Motor,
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
    tablado: Tablado,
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

/// Onde a matriz põe um ponto.
fn leva(m: &Matrix4x4, x: f32, y: f32) -> (f32, f32) {
    let w = x * m.M14 + y * m.M24 + m.M44;
    ((x * m.M11 + y * m.M21 + m.M41) / w, (x * m.M12 + y * m.M22 + m.M42) / w)
}

impl Palco {
    /// `vidro`: a cópia pequena e desfocada do papel de parede.
    pub fn novo(classe: PCWSTR, fontes: &[Fonte], escolhida: usize, vidro: Option<&Pixmap>, mon: &Monitor, tipos: &Tipos) -> Result<Palco> {
        let t = mon.tudo;
        let (w, h) = (t.right - t.left, t.bottom - t.top);
        let motor = Motor::novo()?;
        let tablado = Tablado::novo(&motor, classe, w!("Cais - palco"), t)?;
        let mut texto = Camada::nova(classe, w!("Cais - nome da troca"))?;
        texto.alfa = 0.0;
        texto.deixar_passar();
        // mais escuro no piso
        let luz = |f: f32| if f < PISO { 0.52 - 0.14 * f } else { mistura(0.36, 0.22, (f - PISO) / (1.0 - PISO)) };
        let (parede, fundo) = papel(&motor, tablado.h, classe, vidro, (w, h), luz)?;
        let telas = [parede, sombra(classe, h)?];
        let piso = (h as f32 * PISO).round();
        let mut sombra = Peca::nova(&motor, tablado.h, telas[1].h, RECT { left: 0, top: 0, right: PASSO, bottom: h / PASSO }, (w as f32, h as f32 - piso), 0.0)?;
        sombra.plana(0.0, piso, 1.0, 0.0)?;
        let (reflexos, grupo, corpos) = unsafe {
            let (reflexos, grupo, corpos) = (motor.comp.CreateVisual()?, motor.comp.CreateEffectGroup()?, motor.comp.CreateVisual()?);
            reflexos.SetEffect(&grupo)?;
            tablado.raiz.AddVisual(&fundo.visual, false, None)?;
            tablado.raiz.AddVisual(&reflexos, true, &fundo.visual)?;
            tablado.raiz.AddVisual(&sombra.visual, true, &reflexos)?;
            tablado.raiz.AddVisual(&corpos, true, &sombra.visual)?;
            (reflexos, grupo, corpos)
        };
        let cartas = fontes.iter().map(|f| Carta::nova(&motor, tablado.h, classe, f, mon, tipos)).collect::<Result<Vec<_>>>()?;
        Ok(Palco {
            motor,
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
            tablado,
        })
    }

    pub fn e_minha(&self, h: HWND) -> bool {
        h == self.tablado.h
    }

    pub fn abrir(&mut self) {
        self.voo.ir(1.0);
        self.tablado.mostrar();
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
                self.motor.comp.Commit()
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

#[cfg(feature = "demo")]
impl Drop for Palco {
    fn drop(&mut self) {
        crate::log!("palco: {} quadros, {:.2} ms cada", self.conta.0, self.conta.1 / self.conta.0.max(1) as f32);
    }
}

impl Carta {
    fn nova(motor: &Motor, dona: HWND, classe: PCWSTR, f: &Fonte, mon: &Monitor, tipos: &Tipos) -> Result<Carta> {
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
        let cartaz = if f.minimizada || f.corte.is_none() { Some(cartaz(classe, &f.nome, f.icone.as_ref(), tam, e, tipos)?) } else { None };
        let (fonte, corte) = match &cartaz {
            Some(c) => (c.h, RECT { left: 0, top: 0, right: tam.0 as i32, bottom: tam.1 as i32 }),
            None => (f.h, r),
        };
        let raio = if cartaz.is_some() { 14.0 } else { 9.0 * (tam.0 / lw.max(1.0)).clamp(0.6, 1.2) } * e;
        let peca = || Peca::nova(motor, dona, fonte, corte, tam, raio);
        Ok(Carta { corpo: peca()?, reflexo: peca()?, tam, real: (!f.minimizada).then(|| moldura(f.h)), _cartaz: cartaz, na_tela: Ret::default() })
    }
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
