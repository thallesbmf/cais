//! A luz que corre pela beirada da tela enquanto o Claude trabalha neste PC. Ela sai da ilha, dá a
//! volta pelos dois lados e se fecha embaixo; quando ele termina, volta para a ilha pelo mesmo caminho.
//!
//! Quem faz a luz andar é o Windows, na placa de vídeo (veja `composicao`). Daqui saem o desenho, uma
//! vez só, e a ida e a volta: acesa, ela não ocupa o processador.
use std::f32::consts::TAU;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

use crate::anim::{degrau, mistura};
use crate::composicao::{tela, Motor, Peca, Tablado};
use crate::janela::{Camada, Monitor};

pub const CLASSE: PCWSTR = w!("CaisLuz");

/// Até onde a luz entra na tela, em pontos.
const FUNDO: f32 = 92.0;
/// O rastro claro que corre por cima da cor, e quanto ele leva para dar uma volta.
const COMETA: f32 = 900.0;
const VOLTA: f32 = 7.0;
/// A cor anda mais devagar.
const VOLTA_DA_COR: f32 = 26.0;
/// Quanto a luz leva para sair da ilha e se fechar embaixo, e para voltar.
const IDA: f32 = 1.25;
const RETORNO: f32 = 0.85;
/// A faísca na ponta da luz.
const PONTA: f32 = 170.0;
/// A roda em volta do ícone do Claude na ilha, em pontos.
pub const RODA: f32 = 30.0;

/// As cores em volta da tela, de coral a violeta. A última emenda na primeira.
const CORES: [(f32, u32); 5] = [(0.0, 0xFF7647), (0.24, 0xFFB23E), (0.48, 0xFF5B86), (0.74, 0xA06BFF), (1.0, 0xFF7647)];

fn canais(c: u32) -> [f32; 3] {
    [(c & 255) as f32, ((c >> 8) & 255) as f32, ((c >> 16) & 255) as f32]
}

fn cor_em(f: f32) -> [f32; 3] {
    let f = f.rem_euclid(1.0);
    let i = CORES.iter().rposition(|c| c.0 <= f).unwrap_or(0).min(CORES.len() - 2);
    let (a, b) = (CORES[i], CORES[i + 1]);
    let (t, a, b) = (degrau(a.0, b.0, f), canais(a.1), canais(b.1));
    std::array::from_fn(|k| mistura(a[k], b[k], t))
}

/// Pinta ponto por ponto: `f` recebe o meio do ponto, em pixels, e devolve a cor e a opacidade.
fn pintura(larg: i32, alt: i32, f: impl Fn(f32, f32) -> ([f32; 3], f32)) -> Result<Camada> {
    tela(CLASSE, larg, alt, |mut p| {
        for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let (c, a) = f((i as i32 % larg) as f32 + 0.5, (i as i32 / larg) as f32 + 0.5);
            let a = a.clamp(0.0, 1.0);
            for (d, c) in d.iter_mut().zip(c) {
                *d = (c * a) as u8;
            }
            d[3] = (255.0 * a) as u8;
        }
    })
}

/// Onde fica um ponto da volta, contada em pixels a partir do canto de cima da esquerda, no sentido
/// do relógio.
fn ponto(s: f32, (w, h): (f32, f32)) -> (f32, f32) {
    let s = s.rem_euclid(2.0 * (w + h));
    match s {
        s if s < w => (s, 0.0),
        s if s < w + h => (w, s - w),
        s if s < 2.0 * w + h => (2.0 * w + h - s, h),
        s => (0.0, 2.0 * (w + h) - s),
    }
}

/// O pedaço de cada lado que está aceso quando a luz já andou `l` pixels a partir do meio do alto:
/// em cima, à direita, embaixo (as duas metades) e à esquerda. Cada lado se conta no sentido do relógio.
fn acesos(l: f32, (w, h): (f32, f32)) -> [(f32, f32); 5] {
    let meio = w / 2.0;
    let (desceu, dobrou) = ((l - meio).clamp(0.0, h), (l - meio - h).clamp(0.0, meio));
    [((meio - l).max(0.0), (meio + l).min(w)), (0.0, desceu), (0.0, dobrou), (w - dobrou, w), (h - desceu, h)]
}

/// Um valor que cresce sempre na mesma velocidade e, ao chegar em `ate`, volta para `de`. Começa em
/// `agora`.
fn andar(m: &Motor, de: f32, ate: f32, agora: f32, segundos: f32) -> Result<IDCompositionAnimation> {
    let v = (ate - de) / segundos;
    let falta = ((ate - agora) / v).max(0.001) as f64;
    unsafe {
        let a = m.comp.CreateAnimation()?;
        a.AddCubic(0.0, agora, v, 0.0, 0.0)?;
        a.AddCubic(falta, de, v, 0.0, 0.0)?;
        a.AddRepeat(falta + segundos as f64, segundos as f64)?;
        Ok(a)
    }
}

/// A janela não atrapalha: o clique passa para quem estiver embaixo.
fn deixar_passar(h: HWND) {
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        SetWindowLongW(h, GWL_EXSTYLE, (ex | (WS_EX_LAYERED | WS_EX_TRANSPARENT).0) as i32);
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
    }
}

struct Lado {
    corte: IDCompositionRectangleClip,
    /// Só para continuarem vivas.
    _pecas: [Peca; 2],
}

struct Volta {
    motor: Motor,
    lados: Vec<Lado>,
    pontas: [Peca; 2],
    /// 0: tudo apagado; 1: a volta fechada.
    andou: f32,
    acesa: bool,
    tam: (f32, f32),
    e: f32,
    _telas: [Camada; 3],
    tablado: Tablado,
}

impl Volta {
    fn nova(mon: &Monitor) -> Result<Volta> {
        let (t, e) = (mon.tudo, mon.escala);
        let (w, h) = ((t.right - t.left) as f32, (t.bottom - t.top) as f32);
        let volta = 2.0 * (w + h);
        let motor = Motor::novo()?;
        let tablado = Tablado::novo(&motor, CLASSE, w!("Cais - luz"), t)?;
        deixar_passar(tablado.h);

        // duas voltas de cor, uma emendada na outra: enquanto uma sai, a outra já entrou
        let (n, f) = (256, (FUNDO * e).ceil());
        let cores = pintura(n * 2, f as i32, |x, y| {
            let (q, d) = (x / n as f32, y / e);
            let onda = 0.70 + 0.20 * (TAU * 3.0 * q).sin() + 0.10 * (TAU * 5.0 * q + 1.3).sin();
            let fim = degrau(FUNDO, FUNDO * 0.7, d);
            (cor_em(q), (0.95 * (-d / 3.6).exp() + 0.66 * (-(d / 25.0).powf(1.3)).exp()) * onda * fim)
        })?;
        let lc = (COMETA * e).ceil();
        let cometa = pintura(lc as i32, f as i32, |x, y| {
            let (q, d) = (x / lc, y / e);
            // o rastro engrossa até a cabeça, que é redonda
            let a = q.powf(2.6) * degrau(1.0, 0.965, q + 0.03 * (d / FUNDO).powi(2));
            let c = [mistura(140.0, 214.0, a), mistura(200.0, 236.0, a), 255.0];
            (c, a * (0.92 * (-d / 4.8).exp() + 0.42 * (-(d / 20.0).powf(1.4)).exp()))
        })?;
        let lp = (PONTA * e).ceil();
        let faisca = pintura(lp as i32, lp as i32, |x, y| {
            let r = ((x - lp / 2.0).powi(2) + (y - lp / 2.0).powi(2)).sqrt() / e;
            ([190.0, 225.0, 255.0], (0.95 * (-(r / 9.0).powf(1.4)).exp() + 0.42 * (-(r / 26.0).powf(1.5)).exp()) * degrau(PONTA / 2.0, PONTA / 3.0, r))
        })?;

        // de cada lado, contado no sentido do relógio, para a tela: em cima, à direita, embaixo e à esquerda
        let m = |a: [f32; 6]| Matrix3x2 { M11: a[0], M12: a[1], M21: a[2], M22: a[3], M31: a[4], M32: a[5] };
        let baixo = m([-1.0, 0.0, 0.0, -1.0, w, h]);
        let onde = [
            (m([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]), 0.0),
            (m([0.0, 1.0, -1.0, 0.0, w, 0.0]), w),
            (baixo, w + h),
            (baixo, w + h),
            (m([0.0, -1.0, 1.0, 0.0, 0.0, h]), 2.0 * w + h),
        ];
        let inteira = |c: &Camada, (lw, lh): (i32, i32), tam: (f32, f32)| -> Result<Peca> {
            let mut p = Peca::de_tela(&motor, tablado.h, c, RECT { left: 0, top: 0, right: lw, bottom: lh }, tam)?;
            p.plana(0.0, 0.0, 1.0, 1.0)?;
            Ok(p)
        };
        let mut lados = vec![];
        for (matriz, inicio) in onde {
            let cor = inteira(&cores, (n * 2, f as i32), (volta * 2.0, f))?;
            let rastro = inteira(&cometa, (lc as i32, f as i32), (lc, f))?;
            unsafe {
                let comp = &motor.comp;
                let (fora, dentro, corte) = (comp.CreateVisual()?, comp.CreateVisual()?, comp.CreateRectangleClip()?);
                corte.SetTop2(0.0)?;
                corte.SetBottom2(f)?;
                corte.SetLeft2(0.0)?;
                corte.SetRight2(0.0)?;
                fora.SetTransform2(&matriz)?;
                dentro.SetClip(&corte)?;
                fora.AddVisual(&dentro, false, None)?;
                let anda_a_cor = andar(&motor, -volta, 0.0, -inicio - if inicio == 0.0 { volta } else { 0.0 }, VOLTA_DA_COR)?;
                // o rastro também sai da ilha, no meio do alto, e chega em cada lado depois dos de antes
                let veio = (volta - inicio + w / 2.0) % volta;
                let anda_o_rastro = andar(&motor, -lc, volta - lc, veio - lc, VOLTA)?;
                for (p, a) in [(&cor, anda_a_cor), (&rastro, anda_o_rastro)] {
                    let desliza = comp.CreateVisual()?;
                    desliza.SetOffsetX(&a)?;
                    desliza.AddVisual(&p.visual, false, None)?;
                    dentro.AddVisual(&desliza, false, None)?;
                }
                tablado.raiz.AddVisual(&fora, false, None)?;
                lados.push(Lado { corte, _pecas: [cor, rastro] });
            }
        }
        let mut pontas = [inteira(&faisca, (lp as i32, lp as i32), (lp, lp))?, inteira(&faisca, (lp as i32, lp as i32), (lp, lp))?];
        for p in &mut pontas {
            p.plana(0.0, 0.0, 1.0, 0.0)?;
            unsafe { tablado.raiz.AddVisual(&p.visual, false, None)? };
        }
        let mut v = Volta { motor, lados, pontas, andou: 0.0, acesa: true, tam: (w, h), e, _telas: [cores, cometa, faisca], tablado };
        v.quadro(0.0)?;
        v.tablado.mostrar();
        Ok(v)
    }

    fn quadro(&mut self, dt: f32) -> Result<bool> {
        let passo = if self.acesa { dt / IDA } else { -dt / RETORNO };
        self.andou = (self.andou + passo).clamp(0.0, 1.0);
        let (w, h) = self.tam;
        let l = degrau(0.0, 1.0, self.andou) * (w + h);
        unsafe {
            for (lado, (de, ate)) in self.lados.iter().zip(acesos(l, self.tam)) {
                lado.corte.SetLeft2(de)?;
                lado.corte.SetRight2(ate.max(de))?;
            }
        }
        // a faísca vai na frente e some quando as duas se encontram
        let a = degrau(0.0, 0.10, self.andou) * degrau(1.0, 0.93, self.andou);
        let meio = PONTA * self.e / 2.0;
        for (p, s) in self.pontas.iter_mut().zip([w / 2.0 + l, w / 2.0 - l]) {
            let (x, y) = ponto(s, self.tam);
            p.plana(x - meio, y - meio, 1.0, a)?;
        }
        unsafe { self.motor.comp.Commit()? };
        Ok(self.andou > 0.0 && self.andou < 1.0)
    }
}

/// A roda que gira em volta do ícone do Claude, na ilha. É uma janelinha só dela: assim a ilha não
/// precisa se redesenhar a cada quadro.
struct Roda {
    motor: Motor,
    _peca: Peca,
    _tela: Camada,
    /// O meio dela na tela, e a escala com que foi desenhada.
    onde: (i32, i32),
    e: f32,
    tablado: Tablado,
}

impl Roda {
    fn nova((cx, cy): (i32, i32), e: f32, ilha: HWND) -> Result<Roda> {
        let l = (RODA * e).ceil();
        let (li, m) = (l as i32, l / 2.0);
        let motor = Motor::novo()?;
        let tablado = Tablado::novo(&motor, CLASSE, w!("Cais - roda"), RECT { left: cx - li / 2, top: cy - li / 2, right: cx - li / 2 + li, bottom: cy - li / 2 + li })?;
        deixar_passar(tablado.h);
        // com a ilha como dona, ela fica sempre logo acima dela
        unsafe { SetWindowLongPtrW(tablado.h, GWLP_HWNDPARENT, ilha.0 as isize) };
        // desenhada com o dobro do tamanho: girando, ela não serrilha
        let fita = pintura(li * 2, li * 2, |x, y| {
            let (dx, dy) = (x / 2.0 - m, y / 2.0 - m);
            // a cauda nasce do nada e a cabeça vai na frente, no sentido do relógio
            let g = (dy.atan2(dx) / TAU).rem_euclid(1.0);
            let r = (dx * dx + dy * dy).sqrt() / e;
            let traco = ((1.15 - (r - 12.6).abs()) * e + 0.5).clamp(0.0, 1.0);
            (cor_em(0.80 + 0.42 * g), traco * degrau(0.10, 0.75, g) * degrau(1.0, 0.985, g))
        })?;
        let mut peca = Peca::de_tela(&motor, tablado.h, &fita, RECT { left: 0, top: 0, right: li * 2, bottom: li * 2 }, (l, l))?;
        peca.plana(0.0, 0.0, 1.0, 1.0)?;
        unsafe {
            let (gira, eixo) = (motor.comp.CreateRotateTransform()?, motor.comp.CreateVisual()?);
            gira.SetCenterX2(m)?;
            gira.SetCenterY2(m)?;
            gira.SetAngle(&andar(&motor, 0.0, 360.0, 0.0, 1.25)?)?;
            eixo.SetTransform(&gira)?;
            eixo.AddVisual(&peca.visual, false, None)?;
            tablado.raiz.AddVisual(&eixo, false, None)?;
            motor.comp.Commit()?;
        }
        tablado.mostrar();
        Ok(Roda { motor, _peca: peca, _tela: fita, onde: (cx, cy), e, tablado })
    }

    fn ir(&mut self, (cx, cy): (i32, i32)) {
        if (cx, cy) == self.onde {
            return;
        }
        self.onde = (cx, cy);
        let l = (RODA * self.e).ceil() as i32;
        unsafe {
            let _ = SetWindowPos(self.tablado.h, None, cx - l / 2, cy - l / 2, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = self.motor.comp.Commit();
        }
    }
}

#[derive(Default)]
pub struct Luz {
    volta: Option<Volta>,
    roda: Option<Roda>,
    /// O Windows daqui não deixa montar a cena: fica só o que a ilha mostra.
    falhou: bool,
}

impl Luz {
    pub fn acesa(&self) -> bool {
        self.volta.as_ref().is_some_and(|v| v.acesa)
    }

    /// Acende, ou deixa a luz voltar para a ilha. Devolve `true` se uma janela nova apareceu.
    pub fn acender(&mut self, sim: bool, mon: &Monitor) -> bool {
        match &mut self.volta {
            Some(v) => v.acesa = sim,
            None if sim && !self.falhou => match Volta::nova(mon) {
                Ok(v) => {
                    self.volta = Some(v);
                    return true;
                }
                Err(e) => self.desistir(e),
            },
            None => {}
        }
        false
    }

    /// Apaga na hora.
    pub fn largar(&mut self) {
        (self.volta, self.roda) = (None, None);
    }

    fn desistir(&mut self, e: Error) {
        crate::log!("sem a luz do Claude: {e}");
        self.falhou = true;
        self.largar();
    }

    /// Põe a roda em volta deste ponto da ilha, ou tira.
    pub fn rodar(&mut self, onde: Option<(i32, i32)>, e: f32, ilha: HWND) {
        match (onde, &mut self.roda) {
            (Some(p), Some(r)) if r.e == e => r.ir(p),
            (Some(p), _) if !self.falhou => {
                self.roda = None;
                match Roda::nova(p, e, ilha) {
                    Ok(r) => self.roda = Some(r),
                    Err(e) => self.desistir(e),
                }
            }
            (Some(_), _) => {}
            (None, _) => self.roda = None,
        }
    }

    /// Avança a ida ou a volta. Devolve `true` enquanto algo se mexe por aqui.
    pub fn quadro(&mut self, dt: f32) -> bool {
        let Some(v) = &mut self.volta else { return false };
        if v.acesa && v.andou == 1.0 {
            return false;
        }
        match v.quadro(dt) {
            Ok(_) if !v.acesa && v.andou == 0.0 => {
                self.volta = None;
                false
            }
            Ok(mexe) => mexe,
            Err(e) => {
                self.desistir(e);
                false
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_volta_se_fecha() {
        let t = (1920.0, 1080.0);
        assert_eq!(ponto(0.0, t), (0.0, 0.0));
        assert_eq!(ponto(1920.0, t), (1920.0, 0.0));
        assert_eq!(ponto(3000.0, t), (1920.0, 1080.0));
        assert_eq!(ponto(4920.0, t), (0.0, 1080.0));
        assert_eq!(ponto(6000.0, t), (0.0, 0.0));
        assert_eq!(ponto(-100.0, t), (0.0, 100.0));
        // as duas pontas se encontram no meio de baixo
        assert_eq!((ponto(960.0 + 3000.0, t), ponto(960.0 - 3000.0, t)), ((960.0, 1080.0), (960.0, 1080.0)));
    }

    #[test]
    fn a_luz_acende_por_partes() {
        let t = (1000.0, 600.0);
        assert_eq!(acesos(0.0, t), [(500.0, 500.0), (0.0, 0.0), (0.0, 0.0), (1000.0, 1000.0), (600.0, 600.0)]);
        assert_eq!(acesos(300.0, t)[0], (200.0, 800.0));
        assert_eq!(acesos(700.0, t), [(0.0, 1000.0), (0.0, 200.0), (0.0, 0.0), (1000.0, 1000.0), (400.0, 600.0)]);
        // a volta inteira: nada fica apagado
        assert_eq!(acesos(1600.0, t), [(0.0, 1000.0), (0.0, 600.0), (0.0, 500.0), (500.0, 1000.0), (0.0, 600.0)]);
    }

    #[test]
    fn as_cores_emendam() {
        let (a, b) = (cor_em(0.0), cor_em(0.9999));
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0));
        assert_eq!(cor_em(1.25), cor_em(0.25));
    }
}
