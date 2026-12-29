//! As bobagens que o ponteiro faz quando fica sozinho: dança, pesca, corre atrás do próprio rabo.
//!
//! Cada número é uma conta feita só com o tempo: dado o instante, diz onde a seta está e o que há
//! em volta dela. Nada fica guardado de um quadro para o outro, então dá para parar em qualquer
//! ponto. As medidas são em pontos, a partir de onde o mouse está; a seta tem uns 19 de altura.
use std::f32::consts::TAU;
use tiny_skia::*;

use crate::grafico::cor;

/// Metade do lado do palco: nada sai dele.
pub const PALCO: f32 = 108.0;
/// O meio do corpo da seta, contado a partir da ponta.
pub const MEIO: (f32, f32) = (5.2, 9.2);
/// Onde fica o chão, quando a seta está parada.
const CHAO: f32 = 19.0;

const ROSA: u32 = 0xFF6FA8;
const AZUL: u32 = 0x4FA9FF;
const AMARELO: u32 = 0xFFC63A;
const VERDE: u32 = 0x3FCB78;
const ROXO: u32 = 0xA278FF;
const LARANJA: u32 = 0xFF8B3D;
const VERMELHO: u32 = 0xFF4F4F;
const FESTA: [u32; 6] = [ROSA, AZUL, AMARELO, VERDE, ROXO, LARANJA];

// ------------------------------------------------------------------ contas

fn mistura(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// 0 até 1, saindo e chegando devagar.
fn liso(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

/// 0 antes de `a`, 1 depois de `b`.
fn entre(t: f32, a: f32, b: f32) -> f32 {
    liso((t - a) / (b - a))
}

/// Quanto do trecho já passou, sem suavizar.
fn parte(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

/// Um pulo: 0 nas pontas do trecho, 1 no meio.
pub fn arco(t: f32, a: f32, b: f32) -> f32 {
    let u = parte(t, a, b);
    4.0 * u * (1.0 - u)
}

/// Liga em `a`, desliga em `b`; `r` é o tempo de ligar e de desligar.
pub fn faixa(t: f32, a: f32, b: f32, r: f32) -> f32 {
    entre(t, a, a + r) * (1.0 - entre(t, b, b + r))
}

/// Uma mola solta em `a`: balança `f` vezes por segundo e vai parando.
fn treme(t: f32, a: f32, f: f32, para: f32) -> f32 {
    if t < a {
        return 0.0;
    }
    (-(t - a) * para).exp() * (TAU * f * (t - a)).sin()
}

/// Um número de 0 a 1 que parece ao acaso, sempre o mesmo para o mesmo `n`.
pub fn acaso(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x5BD1_E995;
    x = (x ^ (x >> 15)).wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 13)).wrapping_mul(0xC2B2_AE35);
    ((x ^ (x >> 16)) & 0xFFFF) as f32 / 65535.0
}

/// Passa macio por pontos com hora marcada: (hora, x, y).
fn trilho(t: f32, p: &[(f32, f32, f32)]) -> (f32, f32) {
    let n = p.len();
    if t <= p[0].0 {
        return (p[0].1, p[0].2);
    }
    if t >= p[n - 1].0 {
        return (p[n - 1].1, p[n - 1].2);
    }
    let i = p.windows(2).position(|w| t < w[1].0).unwrap_or(n - 2);
    let (a, b) = (p[i], p[i + 1]);
    let (antes, depois) = (p[i.saturating_sub(1)], p[(i + 2).min(n - 1)]);
    let d = b.0 - a.0;
    let u = (t - a.0) / d;
    let eixo = |v: fn(&(f32, f32, f32)) -> f32| {
        let m0 = (v(&b) - v(&antes)) / (b.0 - antes.0).max(0.01) * d;
        let m1 = (v(&depois) - v(&a)) / (depois.0 - a.0).max(0.01) * d;
        let (u2, u3) = (u * u, u * u * u);
        (2.0 * u3 - 3.0 * u2 + 1.0) * v(&a) + (u3 - 2.0 * u2 + u) * m0 + (3.0 * u2 - 2.0 * u3) * v(&b) + (u3 - u2) * m1
    };
    (eixo(|p| p.1), eixo(|p| p.2))
}

/// Quanto girar para o bico apontar para onde se vai.
fn bico(vx: f32, vy: f32) -> f32 {
    let g = vy.atan2(vx).to_degrees() + 120.5;
    (g + 180.0).rem_euclid(360.0) - 180.0
}

/// O giro de quem anda por `f`, com o bico na frente.
fn rumo(f: impl Fn(f32) -> (f32, f32), t: f32) -> f32 {
    let (a, b) = (f(t - 0.02), f(t + 0.02));
    if (b.0 - a.0).hypot(b.1 - a.1) < 0.05 {
        return 0.0;
    }
    bico(b.0 - a.0, b.1 - a.1)
}

/// O mesmo, contando as voltas inteiras desde `t0`: não pula ao passar da meia volta.
fn rumo_corrido(f: impl Fn(f32) -> (f32, f32), t0: f32, t: f32) -> f32 {
    let mut g = rumo(&f, t0);
    let n = ((t - t0) / 0.04).ceil().max(0.0) as i32;
    for i in 1..=n {
        let d = rumo(&f, (t0 + 0.04 * i as f32).min(t)) - g;
        g += (d + 180.0).rem_euclid(360.0) - 180.0;
    }
    g
}

// ------------------------------------------------------------------ o que aparece na cena

/// Onde e como a seta está. O giro é em graus, em volta do meio dela.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub giro: f32,
    pub sx: f32,
    pub sy: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose { x: 0.0, y: 0.0, giro: 0.0, sx: 1.0, sy: 1.0 }
    }
}

impl Pose {
    /// Achata (ou estica, se negativo) com os pés no chão.
    fn achatar(&mut self, q: f32) {
        let sy = (1.0 - q).max(0.02);
        self.y += (1.0 - sy) * 9.5;
        (self.sx, self.sy) = (self.sx * (1.0 + q * 0.75), self.sy * sy);
    }

    /// Um ponto preso no corpo da seta, onde ele está agora.
    fn preso(&self, x: f32, y: f32) -> (f32, f32) {
        let (s, c) = self.giro.to_radians().sin_cos();
        let (px, py) = ((x - MEIO.0) * self.sx, (y - MEIO.1) * self.sy);
        (self.x + MEIO.0 + px * c - py * s, self.y + MEIO.1 + px * s + py * c)
    }
    fn ponta(&self) -> (f32, f32) {
        self.preso(0.0, 0.0)
    }
    fn rabo(&self) -> (f32, f32) {
        self.preso(7.5, 18.4)
    }

    /// Entre esta pose e outra.
    pub fn ate(&self, o: &Pose, t: f32) -> Pose {
        let volta = (o.giro - self.giro + 180.0).rem_euclid(360.0) - 180.0;
        Pose {
            x: mistura(self.x, o.x, t),
            y: mistura(self.y, o.y, t),
            giro: self.giro + volta * t,
            sx: mistura(self.sx, o.sx, t),
            sy: mistura(self.sy, o.sy, t),
        }
    }
}

/// Um enfeite: forma pronta, cor e força. `fora` é a grossura do contorno branco.
pub struct Coisa {
    forma: Path,
    cor: u32,
    alfa: f32,
    fora: f32,
}

#[derive(Default)]
pub struct Cena {
    pub pose: Pose,
    pub atras: Vec<Coisa>,
    pub frente: Vec<Coisa>,
}

fn circulo(x: f32, y: f32, r: f32) -> Option<Path> {
    PathBuilder::from_circle(x, y, r.max(0.05))
}

fn elipse(x: f32, y: f32, rx: f32, ry: f32) -> Option<Path> {
    PathBuilder::from_oval(Rect::from_ltrb(x - rx.max(0.05), y - ry.max(0.05), x + rx.max(0.05), y + ry.max(0.05))?)
}

fn risco(p: &[(f32, f32)], g: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    b.move_to(p[0].0, p[0].1);
    p[1..].iter().for_each(|p| b.line_to(p.0, p.1));
    let s = Stroke { width: g, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    b.finish()?.stroke(&s, 4.0)
}

fn poligono(p: &[(f32, f32)]) -> Option<Path> {
    let mut b = PathBuilder::new();
    b.move_to(p[0].0, p[0].1);
    p[1..].iter().for_each(|p| b.line_to(p.0, p.1));
    b.close();
    b.finish()
}

fn estrela(x: f32, y: f32, r: f32, graus: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    let em = |k: usize, r: f32| {
        let a = (graus + k as f32 * 45.0).to_radians();
        (x + r * a.sin(), y - r * a.cos())
    };
    let p = em(0, r);
    b.move_to(p.0, p.1);
    for k in 0..4 {
        let (m, f) = (em(k * 2 + 1, r * 0.22), em(k * 2 + 2, r));
        b.quad_to(m.0, m.1, f.0, f.1);
    }
    b.close();
    b.finish()
}

fn coracao(x: f32, y: f32, r: f32, graus: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    b.move_to(0.0, 0.95);
    b.cubic_to(-1.25, 0.05, -1.15, -0.95, -0.52, -0.95);
    b.cubic_to(-0.2, -0.95, 0.0, -0.72, 0.0, -0.5);
    b.cubic_to(0.0, -0.72, 0.2, -0.95, 0.52, -0.95);
    b.cubic_to(1.15, -0.95, 1.25, 0.05, 0.0, 0.95);
    b.close();
    b.finish()?.transform(Transform::from_scale(r, r).post_rotate(graus).post_translate(x, y))
}

fn posta(p: Option<Path>, x: f32, y: f32, k: f32, graus: f32) -> Option<Path> {
    p?.transform(Transform::from_scale(k, k).post_rotate(graus).post_translate(x, y))
}

impl Cena {
    fn por(&mut self, frente: bool, f: Option<Path>, c: u32, alfa: f32, fora: f32) {
        if let Some(forma) = f.filter(|_| alfa > 0.01) {
            if frente { &mut self.frente } else { &mut self.atras }.push(Coisa { forma, cor: c, alfa: alfa.min(1.0), fora });
        }
    }
    /// Com o contorno branco, como o da seta: dá para ver em qualquer fundo.
    fn figura(&mut self, f: Option<Path>, c: u32, alfa: f32) {
        self.por(true, f, c, alfa, 1.7);
    }
    fn detalhe(&mut self, f: Option<Path>, c: u32, alfa: f32) {
        self.por(true, f, c, alfa, 0.0);
    }

    fn sombra(&mut self, altura: f32) {
        let k = (1.0 - altura / 70.0).clamp(0.25, 1.0);
        let x = self.pose.x + MEIO.0 + 0.6;
        self.por(false, elipse(x, CHAO + 0.6, 7.6 * k, 1.9 * k), 0x000000, 0.20 * k, 0.0);
    }

    /// Estrelinhas que saltam de um ponto.
    fn brilhos(&mut self, t: f32, quando: f32, em: (f32, f32), n: u32, longe: f32, semente: u32) {
        let u = (t - quando) / 0.75;
        if !(0.0..1.0).contains(&u) {
            return;
        }
        for i in 0..n {
            let (a, l) = (TAU * (i as f32 + acaso(semente + i) * 0.7) / n as f32, 0.55 + 0.45 * acaso(semente + 40 + i));
            let d = longe * l * (1.0 - (1.0 - u).powi(3));
            let r = 5.4 * l * (1.0 - u * u) * (0.4 + u * 4.0).min(1.0);
            self.figura(estrela(em.0 + d * a.cos(), em.1 + d * a.sin() + 7.0 * u * u, r, 60.0 * u), FESTA[(semente + i) as usize % 6], 1.0 - u * 0.4);
        }
    }

    /// Nuvenzinhas de poeira. `lado` empurra para a esquerda ou para a direita.
    fn poeira(&mut self, t: f32, quando: f32, em: (f32, f32), lado: f32, semente: u32) {
        let u = (t - quando) / 0.6;
        if !(0.0..1.0).contains(&u) {
            return;
        }
        for i in 0..4 {
            let k = acaso(semente + i);
            let x = em.0 + (lado * 12.0 + (k - 0.5) * 16.0) * (1.0 - (1.0 - u).powi(2));
            let y = em.1 - (2.0 + 6.0 * acaso(semente + 9 + i)) * u;
            self.por(false, circulo(x, y, (1.6 + 2.2 * k) * (0.6 + u)), 0xAAB2C0, 0.85 * (1.0 - u), 0.8);
        }
    }

    /// Um "!" que salta.
    fn susto(&mut self, t: f32, quando: f32, dura: f32, em: (f32, f32), c: u32) {
        let k = entre(t, quando, quando + 0.12) * (1.0 - entre(t, quando + dura, quando + dura + 0.15)) * (1.0 + 0.5 * treme(t, quando, 3.4, 7.0));
        if k > 0.02 {
            let (x, y) = em;
            self.figura(risco(&[(x, y - 9.0 * k), (x, y - 3.6 * k)], 2.7 * k), c, 1.0);
            self.figura(circulo(x, y, 1.5 * k), c, 1.0);
        }
    }

    /// Um "?".
    fn duvida(&mut self, k: f32, em: (f32, f32), graus: f32) {
        if k > 0.02 {
            let mut b = PathBuilder::new();
            b.move_to(-2.9, -7.4);
            b.cubic_to(-2.9, -11.6, 3.2, -11.6, 3.0, -7.6);
            b.cubic_to(2.9, -5.6, 0.0, -5.6, 0.0, -3.3);
            let s = Stroke { width: 2.1, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            let f = b.finish().and_then(|p| p.stroke(&s, 4.0));
            self.figura(posta(f, em.0, em.1, k, graus), AZUL, 1.0);
            self.figura(posta(circulo(0.0, 0.0, 1.3), em.0, em.1, k, graus), AZUL, 1.0);
        }
    }

    fn nota(&mut self, em: (f32, f32), k: f32, graus: f32, c: u32, alfa: f32) {
        let p = |f| posta(f, em.0, em.1, k, graus);
        self.figura(p(elipse(-1.7, 3.0, 2.2, 1.7)), c, alfa);
        self.figura(p(risco(&[(0.1, 2.6), (0.1, -4.6), (3.1, -2.7)], 1.25)), c, alfa);
        self.detalhe(p(elipse(-1.7, 3.0, 2.2, 1.7)), c, alfa);
    }

    fn borboleta(&mut self, em: (f32, f32), bate: f32, graus: f32, c: u32) {
        // de lado a lado as asas abrem e fecham; o corpo fica
        let a = 0.22 + 0.78 * bate.abs();
        for l in [-1.0, 1.0] {
            let asa = |x: f32, y: f32, rx: f32, ry: f32| posta(elipse(l * x * a, y, rx * a, ry), em.0, em.1, 1.0, graus);
            self.figura(asa(3.6, -2.1, 3.5, 3.1), c, 1.0);
            self.figura(asa(2.8, 2.5, 2.5, 2.1), crate::grafico::entre(c, 0xFFFFFF, 0.25), 1.0);
            self.detalhe(asa(4.1, -2.3, 1.2, 1.1), 0xFFFFFF, 0.85);
        }
        self.detalhe(posta(risco(&[(0.0, -3.2), (0.0, 3.6)], 1.3), em.0, em.1, 1.0, graus), 0x3A2A4A, 1.0);
        self.detalhe(posta(risco(&[(-1.8, -5.6), (0.0, -3.2), (1.8, -5.6)], 0.6), em.0, em.1, 1.0, graus), 0x3A2A4A, 1.0);
    }

    /// `lado` é para onde ele olha; `asa` vai de -1 (embaixo) a 1.
    fn passaro(&mut self, em: (f32, f32), lado: f32, asa: f32, graus: f32) {
        let p = |f: Option<Path>| {
            f.and_then(|f| f.transform(Transform::from_scale(lado, 1.0).post_rotate(graus * lado).post_translate(em.0, em.1)))
        };
        self.figura(p(poligono(&[(-4.0, -0.4), (-9.2, -2.4), (-8.4, 1.6)])), 0x2E86DE, 1.0);
        self.figura(p(elipse(0.0, 0.0, 5.0, 4.2)), AZUL, 1.0);
        self.figura(p(poligono(&[(6.0, -3.4), (9.6, -2.2), (6.0, -1.0)])), LARANJA, 1.0);
        self.figura(p(circulo(3.6, -2.6, 3.1)), AZUL, 1.0);
        self.detalhe(p(elipse(1.0, 1.6, 3.0, 2.0)), 0xE8F4FF, 1.0);
        self.detalhe(p(poligono(&[(-2.6, -0.8), (1.6, -0.4), (-1.6, -0.8 - 6.0 * asa)])), 0x2E86DE, 1.0);
        self.detalhe(p(circulo(4.5, -3.2, 0.75)), 0x10131A, 1.0);
    }

    fn peixe(&mut self, em: (f32, f32), graus: f32, k: f32) {
        let p = |f| posta(f, em.0, em.1, k, graus);
        self.figura(p(poligono(&[(-3.6, 0.0), (-8.0, -3.4), (-7.0, 0.0), (-8.0, 3.4)])), LARANJA, 1.0);
        self.figura(p(elipse(0.0, 0.0, 5.0, 3.1)), LARANJA, 1.0);
        self.detalhe(p(elipse(0.6, 1.0, 3.2, 1.3)), 0xFFD9B0, 1.0);
        self.detalhe(p(circulo(2.7, -0.7, 0.75)), 0x10131A, 1.0);
    }

    fn bola(&mut self, em: (f32, f32), r: f32, giro: f32) {
        self.figura(circulo(em.0, em.1, r), 0xFFFFFF, 1.0);
        self.detalhe(circulo(em.0, em.1, r), 0x1C2026, 1.0);
        self.detalhe(circulo(em.0, em.1, r - 0.7), 0xFFFFFF, 1.0);
        self.detalhe(circulo(em.0, em.1, r * 0.34), 0x1C2026, 1.0);
        for k in 0..5 {
            let (s, c) = (giro + 72.0 * k as f32).to_radians().sin_cos();
            self.detalhe(circulo(em.0 + c * r * 0.76, em.1 + s * r * 0.76, r * 0.21), 0x1C2026, 1.0);
        }
    }
}

/// Desenha enfeites. `t` leva dos pontos do palco para os pixels.
pub fn pintar(pix: &mut PixmapMut, v: &[Coisa], t: Transform, alfa: f32) {
    let tinta = |c: u32, a: f32| {
        let mut p = Paint { anti_alias: true, ..Default::default() };
        p.set_color(cor(c, a * alfa));
        p
    };
    for c in v {
        if c.fora > 0.0 {
            let s = Stroke { width: c.fora, line_join: LineJoin::Round, ..Default::default() };
            pix.stroke_path(&c.forma, &tinta(0xFFFFFF, c.alfa * 0.92), &s, t, None);
        }
        pix.fill_path(&c.forma, &tinta(c.cor, c.alfa), FillRule::Winding, t, None);
    }
}

/// Embaralha os números: ninguém se repete antes de todos saírem, e os raros aparecem de vez em
/// quando.
pub struct Sorteio {
    semente: u32,
    comuns: Vec<usize>,
    raros: Vec<usize>,
    ate_raro: u32,
    ultimo: usize,
}

impl Sorteio {
    pub fn novo(semente: u32) -> Sorteio {
        Sorteio { semente: semente | 1, comuns: vec![], raros: vec![], ate_raro: 3, ultimo: usize::MAX }
    }

    fn dado(&mut self, n: usize) -> usize {
        self.semente ^= self.semente << 13;
        self.semente ^= self.semente >> 17;
        self.semente ^= self.semente << 5;
        self.semente as usize % n.max(1)
    }

    /// O próximo número, e para que lado ele sai.
    pub fn proximo(&mut self) -> (usize, f32) {
        let raro = self.ate_raro == 0;
        self.ate_raro = if raro { 2 + self.dado(3) as u32 } else { self.ate_raro - 1 };
        let mut saco = std::mem::take(if raro { &mut self.raros } else { &mut self.comuns });
        if saco.is_empty() {
            saco = (0..NUMEROS.len()).filter(|i| NUMEROS[*i].raro == raro && *i != self.ultimo).collect();
        }
        let k = self.dado(saco.len());
        self.ultimo = saco.swap_remove(k);
        *(if raro { &mut self.raros } else { &mut self.comuns }) = saco;
        (self.ultimo, if self.dado(2) == 0 { 1.0 } else { -1.0 })
    }

    /// Quanto descansar antes do próximo, em segundos.
    pub fn descanso(&mut self) -> f32 {
        0.15 + self.dado(100) as f32 * 0.006
    }
}

// ------------------------------------------------------------------ os números

pub struct Numero {
    pub nome: &'static str,
    pub dura: f32,
    /// Aparece menos: os mais elaborados.
    pub raro: bool,
    faz: fn(&mut Cena, f32, f32),
}

const fn n(nome: &'static str, dura: f32, raro: bool, faz: fn(&mut Cena, f32, f32)) -> Numero {
    Numero { nome, dura, raro, faz }
}

pub const NUMEROS: [Numero; 32] = [
    n("flutuar", 4.8, false, flutuar),
    n("espiar", 4.0, false, espiar),
    n("pular", 3.0, false, pular),
    n("pirueta", 2.6, false, pirueta),
    n("esconder", 4.4, false, esconder),
    n("dancar", 5.0, false, dancar),
    n("orbitar", 4.4, false, orbitar),
    n("espreguicar", 3.8, false, espreguicar),
    n("correrias", 3.7, false, correrias),
    n("joaninha", 4.4, false, joaninha),
    n("foguete", 5.6, false, foguete),
    n("borboleta", 7.6, false, borboleta),
    n("passarinho", 7.4, false, passarinho),
    n("dormir", 12.0, false, dormir),
    n("espirrar", 4.0, false, espirrar),
    n("bolhas", 6.2, false, bolhas),
    n("rabo", 5.2, false, rabo),
    n("susto", 5.0, false, assustar),
    n("elastico", 4.8, false, elastico),
    n("reverencia", 3.8, false, reverencia),
    n("bumerangue", 4.0, false, bumerangue),
    n("vidraca", 4.8, false, vidraca),
    n("vagalume", 6.4, false, vagalume),
    n("embaixadinhas", 6.2, false, embaixadinhas),
    n("malabares", 6.2, true, malabares),
    n("pescar", 8.4, true, pescar),
    n("cama_elastica", 5.8, true, cama_elastica),
    n("fogos", 5.6, true, fogos),
    n("coracao", 6.2, true, desenhar_coracao),
    n("pouso", 7.2, true, pouso),
    n("teclado", 6.4, true, teclado),
    n("pipa", 7.4, true, pipa),
];

/// A cena de um número no instante `t`. `lado` é 1 ou -1: metade das vezes sai espelhado.
pub fn cena(qual: usize, t: f32, lado: f32) -> Cena {
    let mut c = Cena::default();
    let q = &NUMEROS[qual % NUMEROS.len()];
    (q.faz)(&mut c, t.clamp(0.0, q.dura), lado);
    c
}

/// Estrelinhas em volta da cabeça de quem girou demais. `k` é a força, de 0 a 1.
pub fn tontura(t: f32, k: f32) -> Cena {
    let mut c = Cena::default();
    for i in 0..4 {
        let a = TAU * (t * 0.95 + i as f32 / 4.0);
        let f = estrela(3.0 + 14.0 * a.cos(), -7.0 + 4.0 * a.sin(), 4.4 * k, 40.0 * t);
        c.por(a.sin() > 0.0, f, AMARELO, 1.0, 1.7);
    }
    c
}

fn flutuar(c: &mut Cena, t: f32, l: f32) {
    let k = faixa(t, 0.0, 4.0, 0.7);
    let a = TAU * t / 4.8;
    c.pose.x = l * 36.0 * a.sin() * k;
    c.pose.y = (-20.0 + 15.0 * (2.0 * a).sin()) * k;
    c.pose.giro = l * 17.0 * a.cos() * k;
    c.pose.sx = 1.0 + 0.06 * (2.0 * a).cos() * k;
    c.pose.sy = 2.0 - c.pose.sx;
    for i in 0..6 {
        let q = 0.7 + 0.55 * i as f32;
        let a = TAU * q / 4.8;
        c.brilhos(t, q, (l * 36.0 * a.sin() + 8.0, 4.0 + 15.0 * (2.0 * a).sin()), 2, 8.0, i * 7);
    }
}

fn espiar(c: &mut Cena, t: f32, l: f32) {
    let (a, b) = (faixa(t, 0.2, 1.25, 0.28), faixa(t, 1.75, 3.0, 0.28));
    c.pose.x = l * (14.0 * b - 11.0 * a);
    c.pose.giro = l * (32.0 * b - 27.0 * a) + l * 4.0 * (t * 9.0).sin() * (a + b);
    c.pose.achatar(-0.10 * (a + b));
    c.duvida(faixa(t, 1.95, 2.95, 0.18), (l * 14.0 + 7.0 + l * 17.0, -7.0 + 1.5 * (t * 6.0).sin()), l * 12.0);
    c.pose.y -= 9.0 * arco(t, 3.35, 3.7);
    c.pose.achatar(0.22 * faixa(t, 3.70, 3.74, 0.08));
    c.sombra(0.0);
}

fn pular(c: &mut Cena, t: f32, l: f32) {
    let alvos = [0.0, 26.0, -18.0, 0.0];
    let mut alto = 0.0;
    for i in 0..3 {
        let q = 0.15 + 0.86 * i as f32;
        let (sai, chega) = (q + 0.18, q + 0.60);
        if t > sai {
            c.pose.x = l * mistura(alvos[i], alvos[i + 1], parte(t, sai, chega));
        }
        alto += 32.0 * arco(t, sai, chega);
        let d = l * (alvos[i + 1] - alvos[i]).signum();
        c.pose.giro += d * 16.0 * arco(t, sai, chega);
        c.pose.achatar(0.26 * faixa(t, q, sai - 0.05, 0.08) - 0.16 * arco(t, sai, chega - 0.1) + 0.30 * faixa(t, chega - 0.02, chega + 0.03, 0.06));
        c.poeira(t, chega, (l * alvos[i + 1] + 6.0, CHAO), 0.0, i as u32 * 11);
    }
    c.pose.giro += 9.0 * treme(t, 2.5, 5.0, 7.0);
    c.pose.y -= alto;
    c.sombra(alto);
}

fn pirueta(c: &mut Cena, t: f32, l: f32) {
    let alto = 52.0 * arco(t, 0.52, 1.36);
    c.pose.giro = l * 360.0 * entre(t, 0.56, 1.28) + l * 15.0 * treme(t, 1.38, 3.0, 4.5);
    c.pose.achatar(0.36 * faixa(t, 0.05, 0.42, 0.14) - 0.20 * faixa(t, 0.52, 0.62, 0.12) + 0.34 * faixa(t, 1.34, 1.40, 0.09));
    c.pose.y -= alto;
    c.sombra(alto);
    c.brilhos(t, 0.92, (6.0, -42.0), 7, 26.0, 3);
    c.poeira(t, 1.36, (6.0, CHAO), 0.0, 5);
}

fn esconder(c: &mut Cena, t: f32, l: f32) {
    let buraco = faixa(t, 0.12, 3.5, 0.2);
    c.por(false, elipse(6.0, CHAO + 0.4, 12.5 * buraco, 3.6 * buraco), 0x15171C, 0.85, 1.2);
    let some = entre(t, 0.35, 0.55) * (1.0 - entre(t, 3.12, 3.24));
    let (a, b) = (faixa(t, 1.0, 1.55, 0.14), faixa(t, 2.05, 2.65, 0.14));
    c.pose.x = l * (5.0 * b - 5.0 * a) * some;
    c.pose.giro = l * (13.0 * b - 13.0 * a) + l * 3.0 * (t * 16.0).sin() * (a + b);
    c.pose.achatar((some * (1.0 - 0.55 * a - 0.68 * b)).min(0.985));
    let alto = 30.0 * arco(t, 3.16, 3.62);
    c.pose.y -= alto;
    c.pose.achatar(-0.16 * faixa(t, 3.16, 3.3, 0.1) + 0.28 * faixa(t, 3.6, 3.64, 0.08));
    c.pose.giro += l * 14.0 * treme(t, 3.66, 4.4, 5.0);
    c.susto(t, 3.2, 0.5, (20.0, -14.0), LARANJA);
    if some < 0.5 {
        c.sombra(alto);
    }
}

fn dancar(c: &mut Cena, t: f32, l: f32) {
    let k = faixa(t, 0.1, 3.8, 0.25);
    let b = t * 2.1;
    let bate = (TAU * b).cos();
    c.pose.x = l * 12.0 * (TAU * b / 2.0).sin() * k;
    c.pose.giro = l * 21.0 * (TAU * b / 2.0).sin() * k * if t > 2.0 { 1.0 + 0.3 * (TAU * b).sin().abs() } else { 1.0 };
    let alto = 6.5 * (TAU * b / 2.0).sin().abs() * k + 26.0 * arco(t, 4.0, 4.4);
    c.pose.achatar(0.12 * bate * k + 0.26 * faixa(t, 4.38, 4.42, 0.08) + 0.22 * faixa(t, 3.86, 3.95, 0.07));
    c.pose.y -= alto;
    c.pose.giro -= l * 16.0 * faixa(t, 4.45, 4.8, 0.12);
    c.sombra(alto);
    for i in 0..7 {
        let q = 0.3 + 0.52 * i as f32;
        let u = (t - q) / 1.25;
        if (0.0..1.0).contains(&u) {
            let s = if i % 2 == 0 { 1.0 } else { -1.0 };
            let em = (6.0 + s * (17.0 + 7.0 * u + 3.0 * (u * 9.0).sin()), 6.0 - 38.0 * u);
            c.nota(em, (u * 5.0).min(1.0), 14.0 * (u * 8.0).sin(), FESTA[i as usize % 6], 1.0 - liso((u - 0.6) / 0.4));
        }
    }
    c.brilhos(t, 4.2, (6.0, -16.0), 9, 30.0, 17);
}

fn orbitar(c: &mut Cena, t: f32, l: f32) {
    let onde = |t: f32| {
        let k = faixa(t, 0.0, 3.8, 0.55);
        let a = TAU * (1.35 * t / 4.4);
        let r = 44.0 * (0.60 + 0.40 * (3.0 * a).cos()) * k;
        (l * r * a.sin(), -10.0 * k - r * 0.85 * a.cos() + 0.0)
    };
    (c.pose.x, c.pose.y) = onde(t);
    // sai de pé, voa com o bico na frente e termina de pé, sem desfazer as voltas
    let voltas = 360.0 * (rumo_corrido(onde, 0.2, 3.7) / 360.0).round();
    let g = rumo_corrido(onde, 0.2, t.clamp(0.2, 4.1));
    c.pose.giro = if t < 2.0 { g * entre(t, 0.15, 0.7) } else { mistura(g, voltas, entre(t, 3.55, 4.15)) };
    for i in 0..12 {
        let q = 0.35 + 0.3 * i as f32;
        let p = onde(q);
        c.brilhos(t, q, (p.0 + 5.0, p.1 + 9.0), 1, 5.0, i * 5);
    }
}

fn espreguicar(c: &mut Cena, t: f32, l: f32) {
    let estica = faixa(t, 0.45, 1.55, 0.32);
    c.pose.x = estica * 0.7 * (t * 60.0).sin();
    c.pose.giro = -l * 10.0 * estica;
    c.pose.achatar(0.24 * faixa(t, 0.0, 0.32, 0.18) - 0.56 * estica);
    let s = faixa(t, 2.05, 2.75, 0.18);
    c.pose.giro += 30.0 * (TAU * 7.0 * t).sin() * s;
    c.pose.achatar(0.08 * s);
    c.sombra(0.0);
    for i in 0..12 {
        let q = 2.12 + 0.055 * i as f32;
        let u = (t - q) / 0.5;
        if (0.0..1.0).contains(&u) {
            let a = TAU * acaso(i + 70);
            let d = 9.0 + 24.0 * u;
            c.figura(circulo(5.0 + d * a.cos(), 8.0 + d * a.sin() * 0.8 + 9.0 * u * u, 1.7 * (1.0 - u * 0.6)), AZUL, 1.0 - u);
        }
    }
}

fn correrias(c: &mut Cena, t: f32, l: f32) {
    let x = |t: f32| {
        trilho(t, &[(0.0, 0.0, 0.0), (0.55, -7.0, 0.0), (0.66, -7.0, 0.0), (0.86, 66.0, 0.0), (1.05, 72.0, 0.0), (1.22, 70.0, 0.0), (1.44, -62.0, 0.0), (1.64, -69.0, 0.0), (1.82, -67.0, 0.0), (2.04, 6.0, 0.0), (2.22, 5.0, 0.0), (2.6, 0.0, 0.0)]).0
    };
    c.pose.x = l * x(t);
    let v = (x(t + 0.012) - x(t - 0.012)) / 0.024;
    let corre = (v / 600.0).clamp(-1.0, 1.0);
    c.pose.giro = l * (38.0 * corre) + 6.0 * (TAU * 9.0 * t).sin() * faixa(t, 0.15, 0.5, 0.1);
    c.pose.sx *= 1.0 + 0.35 * corre.abs();
    c.pose.sy *= 1.0 - 0.16 * corre.abs();
    c.pose.achatar(0.18 * faixa(t, 0.1, 0.58, 0.12));
    // derrapa ao frear
    for (i, (q, em, d)) in [(0.90, 68.0, 1.0), (1.48, -64.0, -1.0), (2.06, 6.0, 1.0)].into_iter().enumerate() {
        c.pose.giro -= l * d * 24.0 * faixa(t, q, q + 0.10, 0.1);
        c.poeira(t, q, (l * em + 6.0, CHAO), l * d, 20 + i as u32 * 13);
    }
    for i in 0..4 {
        let y = 3.0 + 4.6 * i as f32;
        let a = corre.abs();
        let atras = c.pose.x + 5.0 - l * corre.signum() * (15.0 + 5.0 * acaso(i + 3));
        let comp = (16.0 + 14.0 * acaso(i + 8)) * a;
        c.por(false, risco(&[(atras, y), (atras - l * corre.signum() * comp, y)], 1.3), 0x9AA3B2, 0.75 * liso(a * 1.4 - 0.4), 0.8);
    }
    // cansou
    c.pose.achatar(0.07 * (TAU * 4.6 * t).sin() * faixa(t, 2.5, 3.4, 0.15));
    c.sombra(0.0);
}

fn joaninha(c: &mut Cena, t: f32, l: f32) {
    let voa = parte(t, 2.45, 3.7);
    let em = (l * (44.0 + 34.0 * voa * voa) + 5.0, 14.5 - 84.0 * liso(voa) + 3.0 * (t * 14.0).sin() * (voa > 0.0) as i32 as f32);
    let toque = arco(t, 1.35, 1.62) + arco(t, 1.85, 2.1);
    c.pose.x = l * (23.0 * entre(t, 0.35, 1.2) * (1.0 - entre(t, 2.42, 2.78)) + 9.0 * toque);
    c.pose.giro = l * (26.0 * faixa(t, 0.4, 2.35, 0.3) + 10.0 * toque) + 2.5 * (t * 13.0).sin() * faixa(t, 0.35, 1.05, 0.1);
    let alto = 17.0 * arco(t, 2.42, 2.78);
    c.pose.achatar(0.10 * faixa(t, 0.35, 1.2, 0.15) - 0.14 * arco(t, 2.42, 2.7) + 0.24 * faixa(t, 2.77, 2.81, 0.07));
    c.pose.y -= alto;
    c.sombra(alto);
    c.susto(t, 2.45, 0.55, (l * 6.0 + 18.0, -13.0), VERMELHO);
    // acompanha com o bico quem vai embora
    c.pose.giro += l * 20.0 * faixa(t, 2.95, 3.8, 0.25);
    let some = 1.0 - liso((voa - 0.8) / 0.2);
    let chega = entre(t, 0.0, 0.25);
    let k = 1.0 + 0.22 * toque;
    let p = |x: f32, y: f32| (em.0 + x * k, em.1 + y * k);
    if voa > 0.0 {
        for s in [-1.0, 1.0] {
            let a = p(s * (4.0 + 1.2 * (t * 90.0).sin()), -4.0);
            c.figura(elipse(a.0, a.1, 3.6, 1.8), 0xDDE8F6, 0.85 * some);
        }
    }
    let cabeca = p(-l * 4.2, 0.3);
    c.figura(circulo(cabeca.0, cabeca.1, 2.1 * k), 0x1C1F26, some * chega);
    c.figura(elipse(em.0, em.1, 4.6 * k, 4.0 * k), VERMELHO, some * chega);
    c.detalhe(risco(&[p(0.0, -3.9), p(0.0, 3.9)], 0.8), 0x1C1F26, some * chega);
    for (x, y) in [(-2.3, -1.5), (2.3, -1.5), (-2.0, 1.7), (2.0, 1.7)] {
        let a = p(x, y);
        c.detalhe(circulo(a.0, a.1, 0.85), 0x1C1F26, some * chega);
    }
}

fn foguete(c: &mut Cena, t: f32, l: f32) {
    let onde = |t: f32| {
        let (x, y) = trilho(
            t,
            &[(1.1, 0.0, 0.0), (1.55, 4.0, -58.0), (2.0, 40.0, -80.0), (2.5, 74.0, -44.0), (2.95, 36.0, -8.0), (3.4, -34.0, -22.0), (3.85, -56.0, -66.0), (4.25, -10.0, -78.0), (4.75, 0.0, 0.0)],
        );
        (l * x, y)
    };
    (c.pose.x, c.pose.y) = onde(t);
    let voa = faixa(t, 1.1, 4.45, 0.22);
    let g = rumo(onde, t);
    c.pose.giro = g * voa + 3.0 * (t * 70.0).sin() * faixa(t, 0.2, 1.0, 0.5);
    c.pose.achatar(0.20 * faixa(t, 0.3, 1.0, 0.4) + 0.34 * faixa(t, 4.74, 4.79, 0.08) + 0.0);
    c.pose.giro += l * 12.0 * treme(t, 4.8, 3.6, 5.0);
    c.pose.x += 0.8 * (t * 85.0).sin() * faixa(t, 0.2, 1.0, 0.5);
    // fumaça que ficou para trás
    for i in 0..26 {
        let q = 0.45 + 0.155 * i as f32;
        let u = (t - q) / 0.85;
        if (0.0..1.0).contains(&u) && q < 4.6 {
            let p = Pose { x: onde(q).0, y: onde(q).1, giro: if q > 1.1 { rumo(onde, q) } else { 0.0 }, ..Default::default() }.rabo();
            let k = acaso(i + 31);
            c.por(false, circulo(p.0 + (k - 0.5) * 7.0 * u, p.1 + if q < 1.1 { 1.0 - 4.0 * u } else { 3.0 * u }, (2.0 + 2.4 * k) * (0.7 + 0.8 * u)), 0xAAB2C0, 0.8 * (1.0 - u), 0.8);
        }
    }
    let fogo = faixa(t, 0.7, 4.3, 0.15);
    if fogo > 0.05 {
        let k = fogo * (1.0 + 0.25 * (t * 55.0).sin());
        let p = c.pose;
        let f = |a: f32, b: f32| p.preso(7.4 + a, 18.6 + b);
        for (tam, cr) in [(1.0, LARANJA), (0.55, AMARELO)] {
            let v = [f(-2.6 * tam, 0.0), f(-1.9 * tam, 5.0 * tam * k), f(1.0, 11.5 * tam * k), f(2.9 * tam, 5.0 * tam * k), f(2.4 * tam, 0.0)];
            c.por(false, poligono(&v), cr, 1.0, if tam == 1.0 { 1.4 } else { 0.0 });
        }
    }
    c.poeira(t, 1.12, (6.0, CHAO), 0.0, 50);
    c.poeira(t, 4.76, (6.0, CHAO), 0.0, 60);
    c.brilhos(t, 4.85, (6.0, 2.0), 6, 24.0, 61);
    c.sombra(-c.pose.y.min(0.0));
}

fn borboleta(c: &mut Cena, t: f32, l: f32) {
    let voo = |t: f32| {
        let (x, y) = trilho(
            t,
            &[(0.0, 98.0, -74.0), (1.0, 46.0, -34.0), (1.7, 30.0, -22.0), (2.45, 38.0, -26.0), (2.9, 20.0, -62.0), (3.6, -30.0, -44.0), (4.1, -44.0, -30.0), (4.6, -52.0, -66.0), (5.3, 4.0, -58.0), (5.9, 26.0, -46.0), (6.4, 60.0, -78.0), (7.0, 104.0, -104.0)],
        );
        (l * x + 3.0 * (t * 7.0).sin(), y + 4.0 * (t * 9.0).cos())
    };
    // três botes, cada um para onde ela estava um instante antes
    let mut alto = 0.0;
    for (i, (q, de, para, h)) in [(2.45, 0.0, 30.0, 34.0), (4.1, 30.0, -40.0, 38.0), (5.65, -40.0, 0.0, 44.0)].into_iter().enumerate() {
        if t > q {
            c.pose.x = l * mistura(de, para, liso(parte(t, q, q + 0.5) * 0.9 + 0.05));
        }
        alto += h * arco(t, q, q + 0.52);
        let d = l * (para - de as f32).signum();
        c.pose.giro += d * 24.0 * arco(t, q, q + 0.52);
        // rebola antes do bote, como gato
        c.pose.giro += 7.0 * (TAU * 6.5 * t).sin() * faixa(t, q - 0.5, q - 0.12, 0.08);
        c.pose.achatar(0.24 * faixa(t, q - 0.5, q - 0.06, 0.1) - 0.2 * arco(t, q, q + 0.4) + 0.3 * faixa(t, q + 0.51, q + 0.55, 0.07));
        c.poeira(t, q + 0.52, (l * para + 6.0, CHAO), 0.0, 80 + i as u32 * 9);
    }
    c.pose.y -= alto;
    let b = voo(t);
    // o bico segue a borboleta
    let olha = faixa(t, 0.5, 6.7, 0.4) * (1.0 - (alto / 20.0).min(1.0));
    c.pose.giro += ((b.0 - c.pose.x) * 0.36).clamp(-30.0, 30.0) * olha;
    c.susto(t, 0.75, 0.6, (l * -4.0 + 18.0, -14.0), ROSA);
    c.sombra(alto);
    c.borboleta(b, (t * 15.0).sin(), l * 10.0 * (t * 3.0).sin(), ROSA);
}

fn passarinho(c: &mut Cena, t: f32, l: f32) {
    let voo = |t: f32| {
        let (x, y) = trilho(t, &[(0.0, 104.0, -88.0), (0.9, 56.0, 0.0), (1.05, 54.0, 13.0), (1.5, 54.0, 13.0), (1.75, 42.0, 13.0), (2.05, 42.0, 13.0), (2.3, 30.0, 13.0), (4.15, 30.0, 13.0), (4.5, 44.0, -20.0), (5.0, 10.0, -64.0), (5.6, -50.0, -48.0), (6.1, -70.0, -80.0), (6.6, -112.0, -112.0)]);
        (l * x + 5.0, y)
    };
    let mut b = voo(t);
    b.1 -= 6.0 * arco(t, 1.5, 1.75) + 6.0 * arco(t, 2.05, 2.3);
    let no_chao = t > 1.0 && t < 4.15;
    let bica = arco(t, 2.7, 2.86) + arco(t, 3.0, 3.16) + arco(t, 3.55, 3.75);
    b.0 -= l * 5.0 * bica;
    let asa = if no_chao { -0.25 } else { (t * 26.0).sin() };
    // olha de lado, leva as bicadas e sai correndo atrás
    c.pose.giro = l * (18.0 * faixa(t, 1.1, 2.6, 0.3) - 9.0 * arco(t, 2.72, 2.95) - 9.0 * arco(t, 3.02, 3.25));
    let pulo = 22.0 * arco(t, 3.62, 4.02);
    c.pose.giro -= l * 14.0 * arco(t, 3.62, 4.02);
    let caca = |t: f32| trilho(t, &[(4.35, 0.0, 0.0), (4.7, 26.0, -14.0), (5.1, 8.0, -46.0), (5.6, -40.0, -38.0), (6.0, -46.0, -20.0), (6.7, 0.0, 0.0)]);
    let (x, y) = caca(t);
    (c.pose.x, c.pose.y) = (l * x, y);
    let k = faixa(t, 4.35, 5.75, 0.2);
    let g = rumo(|t| (l * caca(t).0, caca(t).1), t);
    c.pose.giro = c.pose.giro * (1.0 - k) + g * k;
    c.pose.achatar(0.16 * faixa(t, 4.1, 4.3, 0.1) + 0.26 * faixa(t, 6.68, 6.72, 0.08) + 0.24 * faixa(t, 4.0, 4.04, 0.06) - 0.12 * arco(t, 3.62, 3.95));
    c.pose.y -= pulo;
    c.sombra(pulo - y);
    c.susto(t, 3.62, 0.5, (-l * 12.0 + 6.0, -15.0), VERMELHO);
    // uma pena que ficou
    let u = parte(t, 5.6, 7.2);
    if u > 0.0 && u < 1.0 {
        let em = (l * -30.0 + 9.0 * (u * 13.0).sin(), -44.0 + 58.0 * u);
        c.figura(posta(elipse(0.0, 0.0, 4.4, 1.5), em.0, em.1, 1.0, 35.0 * (u * 13.0).cos()), AZUL, 1.0 - liso((u - 0.8) / 0.2));
    }
    c.passaro(b, if t < 4.15 || t > 7.0 { -l } else { -l * (voo(t - 0.05).0 - voo(t + 0.05).0).signum() * l }, asa, 26.0 * bica);
}

fn dormir(c: &mut Cena, t: f32, l: f32) {
    // bocejo, deita, ressona e acorda de um pulo
    let boceja = faixa(t, 0.2, 1.2, 0.35);
    c.pose.achatar(-0.30 * boceja);
    c.pose.giro = -l * 8.0 * boceja;
    let deita = entre(t, 1.7, 2.7) * (1.0 - entre(t, 9.6, 9.75));
    let folego = (TAU * (t - 2.7) / 2.3).sin();
    c.pose.giro += l * 68.0 * deita;
    c.pose.y += 4.6 * deita;
    c.pose.x += l * 3.0 * deita;
    let k = 1.0 + 0.055 * folego * deita;
    (c.pose.sx, c.pose.sy) = (c.pose.sx * k, c.pose.sy * k);
    let alto = 20.0 * arco(t, 9.62, 10.0);
    c.pose.y -= alto;
    c.pose.achatar(0.26 * faixa(t, 9.98, 10.03, 0.08));
    c.pose.giro += 26.0 * (TAU * 6.5 * t).sin() * faixa(t, 10.5, 11.1, 0.18);
    c.sombra(alto);
    c.susto(t, 9.62, 0.6, (l * -3.0 + 17.0, -13.0), LARANJA);
    let nariz = c.pose.ponta();
    for i in 0..9 {
        let q = 2.9 + 0.76 * i as f32;
        let u = (t - q) / 2.1;
        if (0.0..1.0).contains(&u) && t < 9.62 {
            let r = 1.7 + 2.3 * u;
            let em = (nariz.0 + l * (4.0 + 15.0 * u) + 3.0 * (u * 8.0).sin(), nariz.1 - 7.0 - 38.0 * u);
            let z = risco(&[(-r, -r), (r, -r), (-r, r), (r, r)], 1.25 + 0.5 * u);
            c.figura(posta(z, em.0, em.1, 1.0, 10.0 * (u * 7.0).sin()), ROXO, (u * 6.0).min(1.0) * (1.0 - liso((u - 0.6) / 0.4)));
        }
    }
    // a bolha do nariz, que estoura quando ele acorda
    let b = deita * entre(t, 3.0, 3.6) * (2.6 + 2.0 * folego.max(-0.7));
    if b > 0.3 && t < 9.62 {
        c.figura(circulo(nariz.0 + l * b * 0.7, nariz.1 + b * 0.6, b), 0xBFE3FF, 0.85);
        c.detalhe(circulo(nariz.0 + l * b * 0.4, nariz.1 + b * 0.2, b * 0.26), 0xFFFFFF, 1.0);
    }
}

fn espirrar(c: &mut Cena, t: f32, l: f32) {
    for (i, q) in [0.3, 0.95, 1.6].into_iter().enumerate() {
        let k = faixa(t, q, q + 0.28, 0.16) * (0.5 + 0.3 * i as f32);
        c.pose.achatar(-0.26 * k);
        c.pose.giro += l * 17.0 * k;
        c.pose.sx *= 1.0 + 0.10 * k;
    }
    // atchim!
    let foi = entre(t, 2.12, 2.24) * (1.0 - entre(t, 2.75, 3.25));
    c.pose.x = l * 32.0 * foi;
    c.pose.giro -= l * 52.0 * faixa(t, 2.08, 2.2, 0.08);
    c.pose.achatar(0.30 * faixa(t, 2.06, 2.16, 0.06));
    c.pose.x += 1.2 * (t * 75.0).sin() * faixa(t, 2.35, 2.9, 0.15);
    c.poeira(t, 2.2, (l * 30.0 + 6.0, CHAO), l, 90);
    for i in 0..14 {
        let u = (t - 2.10 - 0.012 * i as f32) / 0.62;
        if (0.0..1.0).contains(&u) {
            let (a, v) = ((acaso(i + 100) - 0.5) * 1.1, 34.0 + 40.0 * acaso(i + 120));
            let d = v * (1.0 - (1.0 - u).powi(3));
            let em = (-l * (6.0 + d * a.cos()), 1.0 + d * a.sin() + 10.0 * u * u);
            c.figura(circulo(em.0, em.1, (1.0 + 1.5 * acaso(i + 140)) * (1.0 - 0.5 * u)), if i % 3 == 0 { 0xBFE3FF } else { AZUL }, 1.0 - liso((u - 0.5) / 0.5));
        }
    }
    c.pose.giro += 9.0 * treme(t, 3.3, 5.0, 6.0);
    c.sombra(0.0);
}

fn bolhas(c: &mut Cena, t: f32, l: f32) {
    c.pose.giro = l * 26.0 * faixa(t, 0.1, 4.2, 0.3);
    for i in 0..5 {
        let q = 0.5 + 0.78 * i as f32;
        c.pose.sx *= 1.0 + 0.20 * faixa(t, q - 0.28, q - 0.02, 0.14);
        c.pose.achatar(-0.10 * faixa(t, q, q + 0.12, 0.08));
        // sai pelo bico, sobe dançando e estoura
        let vida = 2.0 + 0.4 * acaso(i + 5);
        let u = (t - q) / vida;
        let r = 3.4 + 3.4 * acaso(i + 11);
        let em = |u: f32| (l * (8.0 + (14.0 + 26.0 * acaso(i + 21)) * u) + 4.0 * (u * 9.0 + i as f32).sin(), -6.0 - 62.0 * u);
        if (0.0..1.0).contains(&u) {
            let r = r * liso(u * 7.0);
            let (x, y) = em(u);
            let ondula = 0.10 * (t * 9.0 + i as f32).sin();
            let cr = [0x8FD0FF, 0xFFB3D4, 0xC9B4FF, 0xA9EDC6, 0xFFE29A][i as usize];
            c.figura(elipse(x, y, r * (1.0 + ondula), r * (1.0 - ondula)), cr, 0.72);
            c.detalhe(elipse(x - r * 0.35, y - r * 0.38, r * 0.28, r * 0.2), 0xFFFFFF, 0.95);
        }
        let p = (t - q - vida) / 0.28;
        if (0.0..1.0).contains(&p) {
            let (x, y) = em(1.0);
            for k in 0..6 {
                let a = TAU * k as f32 / 6.0;
                let (r0, r1) = (r * (0.7 + 0.9 * p), r * (1.0 + 1.1 * p));
                c.figura(risco(&[(x + r0 * a.cos(), y + r0 * a.sin()), (x + r1 * a.cos(), y + r1 * a.sin())], 1.1), AZUL, 1.0 - p);
            }
        }
    }
    c.pose.y -= 10.0 * arco(t, 5.2, 5.5);
    c.brilhos(t, 5.35, (6.0, -6.0), 6, 22.0, 130);
    c.sombra(0.0);
}

fn rabo(c: &mut Cena, t: f32, l: f32) {
    // olha para trás, dispara e gira até ficar tonto
    c.pose.giro = -l * 34.0 * faixa(t, 0.2, 0.75, 0.2);
    let u = parte(t, 0.95, 3.15);
    let voltas = 6.0 * (u * u * (3.0 - 2.0 * u));
    c.pose.giro += l * 360.0 * voltas;
    let k = faixa(t, 0.95, 2.9, 0.3);
    let a = TAU * voltas * 0.5;
    c.pose.x = 7.0 * a.cos() * k - 7.0 * k + 7.0 * k;
    c.pose.y = -3.0 * k + 4.0 * a.sin() * k;
    // o rastro do giro
    for i in 0..3 {
        let g = c.pose.giro - l * (40.0 + 34.0 * i as f32);
        let p = Pose { giro: g, ..c.pose };
        let r = [p.preso(8.4, 20.5), Pose { giro: g - l * 14.0, ..p }.preso(8.4, 20.5), Pose { giro: g - l * 28.0, ..p }.preso(8.4, 20.5)];
        c.por(false, risco(&r, 1.3), 0x9AA3B2, 0.8 * faixa(t, 1.4, 2.7, 0.25) * (1.0 - 0.25 * i as f32), 0.8);
    }
    let tonto = faixa(t, 3.15, 4.6, 0.2);
    c.pose.giro += 17.0 * (TAU * 1.5 * (t - 3.15)).sin() * tonto;
    c.pose.x += 5.0 * (TAU * 0.75 * (t - 3.15)).sin() * tonto;
    c.pose.achatar(0.08 * tonto);
    let cabeca = c.pose.ponta();
    for i in 0..4 {
        let a = TAU * (t * 0.9 + i as f32 / 4.0);
        let em = (cabeca.0 + 3.0 + 13.0 * a.cos(), cabeca.1 - 6.0 + 3.8 * a.sin());
        let f = estrela(em.0, em.1, 3.4 * tonto, 40.0 * t);
        c.por(a.sin() > 0.0, f, AMARELO, 1.0, 1.7);
    }
    c.sombra(0.0);
}

fn assustar(c: &mut Cena, t: f32, l: f32) {
    // na ponta dos pés, bem devagar... e BU!
    let anda = entre(t, 0.2, 1.9);
    let passo = (TAU * 2.6 * t).sin() * faixa(t, 0.2, 1.75, 0.15);
    let volta = entre(t, 3.7, 4.4);
    c.pose.x = l * 34.0 * anda * (1.0 - volta);
    c.pose.giro = l * 14.0 * faixa(t, 0.2, 2.15, 0.2) + 4.0 * passo;
    c.pose.achatar(0.26 * faixa(t, 0.1, 2.3, 0.3) + 0.05 * passo + 0.2 * faixa(t, 2.15, 2.36, 0.1));
    let bu = faixa(t, 2.44, 3.0, 0.09);
    let alto = 24.0 * arco(t, 2.44, 2.92);
    let k = 1.0 + 0.62 * bu + 0.25 * treme(t, 2.5, 4.5, 6.0);
    (c.pose.sx, c.pose.sy) = (c.pose.sx * k, c.pose.sy * k);
    c.pose.y -= alto + 7.0 * bu;
    let centro = (c.pose.x + 5.0, c.pose.y + 9.0);
    let r = entre(t, 2.44, 2.62);
    let some = 1.0 - entre(t, 2.8, 3.1);
    for i in 0..10 {
        let a = TAU * i as f32 / 10.0 + 0.2;
        let (d0, d1) = (20.0 + 8.0 * r, 20.0 + 19.0 * r);
        if r > 0.0 {
            c.figura(risco(&[(centro.0 + d0 * a.cos(), centro.1 + d0 * a.sin()), (centro.0 + d1 * a.cos(), centro.1 + d1 * a.sin())], 1.8), AMARELO, some * r);
        }
    }
    // e morre de rir
    let ri = faixa(t, 3.1, 3.75, 0.1);
    c.pose.giro += 8.0 * (TAU * 6.0 * t).sin() * ri;
    c.pose.y -= 3.0 * (TAU * 6.0 * t).sin().abs() * ri;
    c.pose.giro -= l * 9.0 * arco(t, 3.75, 4.35);
    c.sombra(alto);
}

fn elastico(c: &mut Cena, t: f32, l: f32) {
    // um elástico preso no alto: cai, volta e balança até parar
    let topo = (5.0, -64.0);
    let sobe = entre(t, 0.15, 0.8);
    let solta = 1.05;
    let y = if t < solta {
        -50.0 * sobe
    } else {
        let u = t - solta;
        -22.0 - 28.0 * (TAU * 0.92 * u).cos() * (-u * 0.55).exp() + 6.0 * (1.0 - (-u * 0.55).exp())
    };
    let fim = entre(t, 4.05, 4.5);
    c.pose.y = y * (1.0 - fim);
    c.pose.x = l * 9.0 * (TAU * 0.46 * (t - solta)).sin() * faixa(t, solta, 3.8, 0.4);
    let v = if t > solta { (TAU * 0.92 * (t - solta)).sin() * (-(t - solta) * 0.55).exp() } else { 0.0 };
    c.pose.sy = 1.0 + 0.22 * v.abs() * (1.0 - fim);
    c.pose.sx = 2.0 - c.pose.sy;
    c.pose.giro = l * 13.0 * (TAU * 0.46 * (t - solta) + 0.8).sin() * faixa(t, solta, 3.8, 0.4) - l * 10.0 * faixa(t, 0.1, 0.7, 0.15);
    let k = faixa(t, 0.35, 3.95, 0.15);
    let p = c.pose.preso(5.2, 6.0);
    let folgado = (1.0 - (p.1 - topo.1) / 46.0).max(0.0);
    let meio = ((topo.0 + p.0) / 2.0 + l * 16.0 * folgado, (topo.1 + p.1) / 2.0 + 10.0 * folgado);
    let mut linha = vec![];
    for i in 0..=12 {
        let u = i as f32 / 12.0;
        let q = |a: f32, m: f32, b: f32| (1.0 - u) * (1.0 - u) * a + 2.0 * u * (1.0 - u) * m + u * u * b;
        linha.push((q(topo.0, meio.0, p.0), q(topo.1, meio.1, p.1)));
    }
    c.por(false, risco(&linha, 1.9), ROSA, k, 1.3);
    c.por(false, elipse(topo.0, topo.1 - 1.0, 5.0 * k, 2.2 * k), 0x7C8596, k, 1.4);
    c.susto(t, solta + 0.12, 0.4, (l * -16.0 + 5.0, -22.0), AZUL);
    c.pose.achatar(0.18 * faixa(t, 4.42, 4.48, 0.08));
}

fn reverencia(c: &mut Cena, t: f32, l: f32) {
    c.pose.achatar(-0.12 * faixa(t, 0.1, 0.5, 0.2) + 0.12 * faixa(t, 0.9, 2.0, 0.3));
    let curva = faixa(t, 0.8, 2.05, 0.4);
    c.pose.giro = -l * 10.0 * faixa(t, 0.1, 0.5, 0.2) + l * 58.0 * curva;
    c.pose.x = l * 5.0 * curva;
    c.pose.y += 3.0 * curva;
    // flores jogadas da plateia
    for i in 0..6 {
        let q = 1.2 + 0.2 * i as f32;
        let u = (t - q) / 0.8;
        let s = if i % 2 == 0 { 1.0 } else { -1.0 };
        let cai = (6.0 + s * (16.0 + 9.0 * acaso(i + 55)), CHAO - 1.0);
        if u > 0.0 {
            let v = u.min(1.0);
            let em = (mistura(6.0 + s * 78.0, cai.0, v), mistura(-20.0, cai.1, v) - 46.0 * 4.0 * v * (1.0 - v) * 0.6);
            let some = 1.0 - entre(t, 3.2, 3.6);
            flor(c, em, 200.0 * (1.0 - v) * s, [ROSA, AMARELO, ROXO][i as usize % 3], some);
        }
    }
    c.pose.y -= 11.0 * arco(t, 2.75, 3.05);
    c.pose.achatar(0.2 * faixa(t, 3.04, 3.08, 0.07));
    c.sombra(0.0);
}

fn flor(c: &mut Cena, em: (f32, f32), giro: f32, cr: u32, alfa: f32) {
    for k in 0..5 {
        let a = (giro + 72.0 * k as f32).to_radians();
        c.figura(circulo(em.0 + 2.1 * a.cos(), em.1 + 2.1 * a.sin(), 1.6), cr, alfa);
    }
    for k in 0..5 {
        let a = (giro + 72.0 * k as f32).to_radians();
        c.detalhe(circulo(em.0 + 2.1 * a.cos(), em.1 + 2.1 * a.sin(), 1.6), cr, alfa);
    }
    c.detalhe(circulo(em.0, em.1, 1.3), if cr == AMARELO { LARANJA } else { AMARELO }, alfa);
}

fn bumerangue(c: &mut Cena, t: f32, l: f32) {
    let carga = faixa(t, 0.1, 0.62, 0.2);
    let u = parte(t, 0.78, 2.9);
    let a = TAU * liso(u * 0.94 + 0.03);
    c.pose.x = l * (74.0 * (0.5 - 0.5 * a.cos()) - 12.0 * carga * (t < 0.8) as i32 as f32 * (1.0 - entre(t, 0.7, 0.8)));
    c.pose.y = -34.0 * a.sin() - 14.0 * (0.5 - 0.5 * a.cos());
    c.pose.giro = -l * 40.0 * carga * (1.0 - entre(t, 0.7, 0.82)) + l * 360.0 * 7.0 * (u - 0.06 * (TAU * u).sin() / TAU);
    if t >= 2.9 {
        c.pose.giro = l * 24.0 * treme(t, 2.9, 3.2, 4.2);
    }
    for i in 0..3 {
        let g = c.pose.giro - l * (46.0 + 40.0 * i as f32);
        let p = Pose { giro: g, ..c.pose };
        let r = [p.preso(8.4, 21.0), Pose { giro: g - l * 20.0, ..p }.preso(8.4, 21.0), Pose { giro: g - l * 40.0, ..p }.preso(8.4, 21.0)];
        c.por(false, risco(&r, 1.4), AZUL, 0.85 * faixa(t, 0.85, 2.7, 0.15) * (1.0 - 0.25 * i as f32), 0.9);
    }
    // a pegada: escorrega para trás e se apruma
    c.pose.x -= l * 13.0 * faixa(t, 2.9, 3.0, 0.12);
    c.poeira(t, 2.92, (-l * 8.0 + 6.0, CHAO), -l, 150);
    c.brilhos(t, 3.35, (6.0, -4.0), 6, 22.0, 151);
    c.sombra(-c.pose.y.min(0.0));
}

fn vidraca(c: &mut Cena, t: f32, l: f32) {
    // vem voando na direção de quem olha e bate no vidro da tela
    let recua = faixa(t, 0.1, 0.62, 0.25) * (1.0 - entre(t, 0.62, 0.8));
    let vem = entre(t, 0.66, 0.95) * (1.0 - entre(t, 3.0, 3.35));
    let k = 1.0 - 0.45 * recua + 1.45 * vem;
    (c.pose.sx, c.pose.sy) = (k, k);
    c.pose.y = -16.0 * vem + 30.0 * entre(t, 1.35, 2.95) * vem;
    let bate = faixa(t, 0.95, 2.95, 0.05);
    c.pose.sx *= 1.0 + 0.26 * bate + 0.12 * treme(t, 0.95, 8.0, 9.0);
    c.pose.sy *= 1.0 - 0.10 * bate;
    c.pose.giro = l * (18.0 * bate + 5.0 * treme(t, 0.95, 7.0, 6.0) + 9.0 * entre(t, 1.3, 2.9) * vem);
    // o susto da batida e o rastro de quem escorrega
    let r = entre(t, 0.95, 1.1);
    let some = 1.0 - entre(t, 1.25, 1.6);
    for i in 0..8 {
        let a = TAU * i as f32 / 8.0 + 0.3;
        let (d0, d1) = (30.0 + 5.0 * r, 30.0 + 17.0 * r);
        if r > 0.0 {
            c.por(false, risco(&[(5.0 + d0 * a.cos(), -6.0 + d0 * a.sin()), (5.0 + d1 * a.cos(), -6.0 + d1 * a.sin())], 1.8), LARANJA, some, 1.4);
        }
    }
    let cai = 30.0 * entre(t, 1.35, 2.95);
    let marca = faixa(t, 1.4, 3.1, 0.3);
    for i in 0..3 {
        let x = 5.0 + (i as f32 - 1.0) * 13.0;
        c.por(false, risco(&[(x, -24.0), (x, -24.0 + cai)], 2.4), 0xBFD3E6, 0.6 * marca * (cai > 1.0) as i32 as f32, 0.0);
    }
    // esfrega o nariz
    c.pose.giro += 11.0 * (TAU * 5.0 * t).sin() * faixa(t, 3.5, 4.2, 0.15);
    c.pose.achatar(0.22 * faixa(t, 3.32, 3.4, 0.08));
    if vem < 0.05 {
        c.sombra(0.0);
    }
    let tonto = faixa(t, 3.4, 4.4, 0.2);
    for i in 0..3 {
        let a = TAU * (t * 1.1 + i as f32 / 3.0);
        c.por(a.sin() > 0.0, estrela(4.0 + 12.0 * a.cos(), -7.0 + 3.4 * a.sin(), 3.0 * tonto, 50.0 * t), AMARELO, 1.0, 1.7);
    }
}

fn vagalume(c: &mut Cena, t: f32, l: f32) {
    let voo = |t: f32| {
        let k = entre(t, 0.0, 0.9) * (1.0 - entre(t, 5.4, 6.3));
        let a = TAU * 0.44 * t + 0.6;
        let r = mistura(118.0, 27.0, k);
        (5.0 + l * r * a.cos(), -4.0 - 16.0 * k + r * 0.55 * a.sin() + 4.0 * (t * 5.0).sin())
    };
    let em = voo(t);
    let toques = [1.9, 3.2, 4.5];
    let mut alto = 0.0;
    let mut acende = 0.35 + 0.25 * (t * 6.0).sin();
    for q in toques {
        alto += 24.0 * arco(t, q, q + 0.42);
        c.pose.achatar(0.22 * faixa(t, q - 0.2, q - 0.05, 0.08) - 0.14 * arco(t, q, q + 0.36) + 0.22 * faixa(t, q + 0.41, q + 0.45, 0.06));
        acende += 1.4 * faixa(t, q + 0.14, q + 0.3, 0.12);
        let alvo = voo(q + 0.2);
        c.pose.x += (alvo.0 - 5.0) * 0.55 * arco(t, q, q + 0.42);
        c.brilhos(t, q + 0.2, alvo, 5, 17.0, 170 + (q * 10.0) as u32);
    }
    c.pose.y -= alto;
    let olha = faixa(t, 0.4, 5.5, 0.4) * (1.0 - (alto / 16.0).min(1.0));
    c.pose.giro = ((em.0 - 5.0) * 0.8).clamp(-26.0, 26.0) * olha + ((em.0 - 5.0) * 0.9).clamp(-20.0, 20.0) * (alto / 24.0);
    c.sombra(alto);
    let f = acende.clamp(0.15, 1.4);
    for (r, a) in [(12.0, 0.10), (8.0, 0.16), (5.0, 0.30)] {
        c.detalhe(circulo(em.0, em.1 + 1.6, r * (0.6 + 0.6 * f)), 0xFFD84A, a * f);
    }
    for s in [-1.0, 1.0] {
        c.figura(elipse(em.0 + s * (2.7 + 0.8 * (t * 80.0).sin()), em.1 - 2.2, 2.6, 1.3), 0xDDE8F6, 0.9);
    }
    c.figura(elipse(em.0, em.1 - 0.4, 1.7, 2.3), 0x3B3F4A, 1.0);
    c.detalhe(circulo(em.0, em.1 + 1.9, 1.8), crate::grafico::entre(0xD9A520, 0xFFF3A0, f.min(1.0)), 1.0);
}

fn embaixadinhas(c: &mut Cena, t: f32, l: f32) {
    // a bola sobe a cada toque; no último, chute para longe
    let toques = [0.7, 1.25, 1.8, 2.35, 3.0, 3.6, 4.2, 4.95];
    let alturas = [22.0, 24.0, 22.0, 40.0, 26.0, 26.0, 48.0];
    let lados = [9.0, -5.0, 10.0, 0.0, -7.0, 9.0, 0.0, 4.0];
    let base = -7.0;
    let mut bola = (l * mistura(92.0, 9.0, parte(t, 0.0, 0.7)) + 5.0, mistura(-40.0, base, parte(t, 0.0, 0.7).powi(2)));
    for i in 0..7 {
        let (a, b) = (toques[i], toques[i + 1]);
        if t >= a && t < b {
            let u = parte(t, a, b);
            bola = (5.0 + l * mistura(lados[i], lados[i + 1], u), base - alturas[i] * 4.0 * u * (1.0 - u));
        }
    }
    if t >= 4.95 {
        let u = t - 4.95;
        bola = (5.0 + l * (4.0 + 130.0 * u), base - 150.0 * u + 95.0 * u * u);
    }
    let mut alto = 0.0;
    for (i, q) in toques.into_iter().enumerate() {
        let k = faixa(t, q - 0.1, q + 0.02, 0.09);
        c.pose.x += l * (lados[i] * 0.55) * faixa(t, q - 0.25, q + 0.12, 0.2);
        alto += if i == 7 { 14.0 } else { 6.0 } * arco(t, q - 0.13, q + 0.16);
        c.pose.giro += l * k * if i % 2 == 0 { 13.0 } else { -13.0 } * if i == 7 { 2.4 } else { 1.0 };
        c.pose.achatar(0.14 * faixa(t, q - 0.26, q - 0.16, 0.08) - 0.10 * k);
    }
    c.pose.y -= alto;
    c.sombra(alto);
    // acompanha a bola com o bico
    c.pose.giro += l * 24.0 * faixa(t, 5.2, 5.9, 0.2);
    if (bola.0 - 5.0).abs() < 104.0 && bola.1 > -106.0 {
        c.bola(bola, 5.2, l * t * 260.0);
    }
    c.brilhos(t, 4.98, (5.0 + l * 6.0, -8.0), 5, 18.0, 190);
}

fn malabares(c: &mut Cena, t: f32, l: f32) {
    let k = faixa(t, 0.35, 5.0, 0.2);
    c.pose.x = l * 5.0 * (TAU * t / 0.9).sin() * k;
    c.pose.giro = l * 9.0 * (TAU * t / 0.9).cos() * k;
    c.pose.achatar(0.07 * (TAU * t / 0.45).sin() * k);
    let cai = 5.0;
    for i in 0..3 {
        let fase = t / 1.35 + i as f32 / 3.0;
        let (n, u) = (fase.floor(), fase.fract());
        let s = if (n as i32 + i) % 2 == 0 { 1.0 } else { -1.0 };
        let mut em = (5.0 + s * mistura(-20.0, 20.0, u), -8.0 - 50.0 * 4.0 * u * (1.0 - u));
        let nasce = entre(t, 0.2 + 0.25 * i as f32, 0.45 + 0.25 * i as f32);
        if t > cai {
            // a última cai na cabeça; as outras, no chão
            let v = (t - cai) / 0.45;
            em = match i {
                0 => (mistura(em.0, 3.0, v.min(1.0)), if v < 1.0 { mistura(-58.0, -5.0, v * v) } else { -5.0 - 22.0 * arco(t, cai + 0.45, cai + 0.95) + 24.0 * entre(t, cai + 0.7, cai + 0.95) }),
                _ => (em.0 + s * 10.0 * v.min(1.6), mistura(-30.0, CHAO - 3.0, (v * v).min(1.0)) - 7.0 * arco(t, cai + 0.45, cai + 0.8)),
            };
        }
        let some = 1.0 - entre(t, 5.85, 6.1);
        c.figura(circulo(em.0, em.1, 4.2 * nasce), [ROSA, AMARELO, AZUL][i as usize], some);
        c.detalhe(circulo(em.0 - 1.3, em.1 - 1.4, 1.2 * nasce), 0xFFFFFF, 0.8 * some);
    }
    c.pose.achatar(0.36 * faixa(t, 5.43, 5.5, 0.07));
    c.pose.giro += l * 12.0 * treme(t, 5.5, 4.0, 5.0);
    c.susto(t, 5.45, 0.35, (22.0, -12.0), LARANJA);
    c.sombra(0.0);
}

fn pescar(c: &mut Cena, t: f32, l: f32) {
    let poca = (5.0 + l * 46.0, CHAO + 2.0);
    let k = faixa(t, 0.1, 7.7, 0.3);
    c.por(false, elipse(poca.0, poca.1, 25.0 * k, 7.0 * k), 0x4FA9FF, 0.75, 1.4);
    c.por(false, elipse(poca.0 - 6.0, poca.1 - 2.4, 9.0 * k, 1.5 * k), 0xCFE8FF, 0.8, 0.0);
    for i in 0..3 {
        let u = (t * 0.7 + i as f32 / 3.0).fract();
        c.por(false, posta(elipse(0.0, 0.0, 19.0 * u, 5.2 * u).and_then(|p| p.stroke(&Stroke { width: 0.8, ..Default::default() }, 4.0)), poca.0, poca.1, 1.0, 0.0), 0xFFFFFF, 0.55 * (1.0 - u) * k, 0.0);
    }
    // arma, lança, espera, e puxa quando morde
    let lanca = entre(t, 0.95, 1.25);
    let belisca = arco(t, 2.7, 2.9) + arco(t, 3.35, 3.55);
    let puxa = faixa(t, 4.0, 5.25, 0.12);
    c.pose.giro = l * (-30.0 * faixa(t, 0.5, 0.92, 0.18) + 30.0 * faixa(t, 0.95, 3.95, 0.2) + 7.0 * belisca - 34.0 * puxa);
    c.pose.x = -l * 7.0 * puxa + 1.1 * (t * 58.0).sin() * faixa(t, 4.05, 5.1, 0.1);
    c.pose.achatar(0.18 * faixa(t, 0.45, 0.9, 0.15) + 0.13 * puxa + 0.04 * (t * 21.0).sin() * puxa);
    c.susto(t, 3.95, 0.5, (-l * 10.0 + 5.0, -14.0), VERMELHO);
    let peixe = parte(t, 5.3, 6.5);
    let (px, py) = (mistura(poca.0, 5.0 - l * 2.0, liso(peixe)), poca.1 - 78.0 * 4.0 * peixe * (1.0 - peixe) * (1.0 - 0.25 * peixe));
    let ponta = c.pose.ponta();
    let isca = if peixe > 0.0 && peixe < 0.62 { (px, py) } else { (poca.0 + 1.5 * (t * 40.0).sin() * puxa, poca.1 - 1.0 + 3.5 * belisca + 3.0 * puxa) };
    let fim = (mistura(ponta.0, isca.0, lanca), mistura(ponta.1 - 2.0, isca.1, lanca) - 26.0 * arco(t, 0.95, 1.25));
    if t > 0.95 && peixe < 0.62 {
        let bamba = 9.0 * (1.0 - puxa) * (peixe == 0.0) as i32 as f32 * lanca;
        let mut v = vec![];
        for i in 0..=10 {
            let u = i as f32 / 10.0;
            v.push((mistura(ponta.0, fim.0, u), mistura(ponta.1, fim.1, u) + bamba * 4.0 * u * (1.0 - u)));
        }
        c.por(true, risco(&v, 1.0), 0x59616F, 1.0, 1.0);
        if peixe == 0.0 {
            c.figura(circulo(fim.0, fim.1 - 1.6, 2.6), VERMELHO, 1.0);
            c.detalhe(elipse(fim.0, fim.1 - 0.5, 2.5, 1.2), 0xFFFFFF, 1.0);
        }
    }
    for (q, s) in [(1.25, 210), (5.3, 220)] {
        let u = (t - q) / 0.5;
        if (0.0..1.0).contains(&u) {
            for i in 0..7 {
                let a = (-1.0 + 2.0 * i as f32 / 6.0) * 0.9;
                let d = (14.0 + 9.0 * acaso(s + i)) * u;
                c.figura(circulo(poca.0 + d * a.sin() * 1.3, poca.1 - d * a.cos() * 1.5 + 22.0 * u * u, 1.7 * (1.0 - u * 0.5)), 0x8FD0FF, 1.0 - u);
            }
        }
    }
    if peixe > 0.0 && t < 7.1 {
        let some = 1.0 - entre(t, 6.95, 7.1);
        // cai no colo dele e dá uns pulinhos
        let fica = t >= 6.5;
        let em = if fica { (5.0 - l * 2.0 + l * 15.0 * entre(t, 6.5, 6.7), CHAO - 3.0 - 7.0 * (TAU * 2.6 * (t - 6.5)).sin().abs()) } else { (px, py) };
        let g = if fica { 24.0 * (t * 30.0).sin() } else { -l * 90.0 + l * 260.0 * peixe };
        c.peixe(em, g, some);
    }
    let alto = 17.0 * arco(t, 6.55, 6.9) + 17.0 * arco(t, 7.0, 7.35);
    c.pose.y -= alto;
    c.pose.giro += l * 360.0 * entre(t, 7.0, 7.33);
    c.pose.achatar(0.22 * faixa(t, 6.89, 6.94, 0.06) + 0.24 * faixa(t, 7.34, 7.39, 0.07));
    c.brilhos(t, 6.55, (6.0, -12.0), 9, 32.0, 230);
    c.sombra(alto);
}

fn cama_elastica(c: &mut Cena, t: f32, l: f32) {
    let k = faixa(t, 0.1, 5.25, 0.25);
    let pano = CHAO + 6.0;
    let pulos = [(0.6, 1.25, 30.0, 0.0), (1.25, 2.1, 50.0, 360.0), (2.1, 3.1, 66.0, 720.0), (3.1, 4.1, 70.0, -720.0), (4.1, 4.75, 26.0, 0.0)];
    let (mut alto, mut afunda) = (0.0, 0.0);
    for (i, (a, b, h, g)) in pulos.into_iter().enumerate() {
        alto += h * arco(t, a, b);
        afunda += faixa(t, b - 0.05, b + 0.04, 0.06) * (4.0 + h * 0.08);
        c.pose.giro += l * g * entre(t, a + (b - a) * 0.14, b - (b - a) * 0.12);
        c.pose.achatar(-0.18 * faixa(t, a, a + 0.14, 0.09) + 0.24 * faixa(t, b - 0.02, b + 0.03, 0.05));
        c.brilhos(t, mistura(a, b, 0.5), (6.0, 4.0 - h), if h > 45.0 { 6 } else { 0 }, 22.0, 240 + i as u32 * 8);
    }
    afunda += 4.0 * faixa(t, 0.4, 0.56, 0.1);
    c.pose.giro = c.pose.giro.rem_euclid(360.0);
    c.pose.y += -alto + afunda + 1.6 * k;
    let ex = |x: f32| 6.0 + x * k;
    for s in [-1.0, 1.0] {
        c.por(false, risco(&[(ex(s * 19.0), pano - 3.0), (ex(s * 22.0), pano + 9.0)], 1.9), 0x7C8596, k, 1.2);
    }
    let mut v = vec![];
    for i in 0..=12 {
        let x = -1.0 + i as f32 / 6.0;
        v.push((ex(x * 21.0), pano - 3.0 + (afunda + 1.0) * (1.0 - x * x)));
    }
    c.por(false, risco(&v, 2.6), ROXO, k, 1.5);
    c.pose.y += 0.0;
}

fn fogos(c: &mut Cena, t: f32, l: f32) {
    for (i, (q, x, y)) in [(0.6, 26.0, -62.0), (1.9, -30.0, -54.0), (3.2, 4.0, -76.0)].into_iter().enumerate() {
        c.pose.achatar(0.26 * faixa(t, q - 0.35, q - 0.08, 0.12) - 0.16 * faixa(t, q, q + 0.08, 0.08));
        c.pose.y += 5.0 * arco(t, q, q + 0.25);
        let (x, y) = (l * x + 5.0, y);
        let sobe = parte(t, q, q + 0.5);
        let em = |u: f32| (mistura(0.0, x, u), mistura(-3.0, y, 1.0 - (1.0 - u).powi(2)));
        if sobe > 0.0 && sobe < 1.0 {
            for j in 0..5 {
                let p = em((sobe - 0.07 * j as f32).max(0.0));
                c.figura(circulo(p.0, p.1, 1.9 - 0.32 * j as f32), if j == 0 { 0xFFF3C0 } else { AMARELO }, 1.0 - 0.18 * j as f32);
            }
        }
        let u = (t - q - 0.5) / 1.25;
        if (0.0..1.0).contains(&u) {
            c.detalhe(circulo(x, y, 14.0 * (1.0 - u) * (u * 14.0).min(1.0)), 0xFFFFFF, 0.55 * (1.0 - u * 3.0).max(0.0));
            for j in 0..22 {
                let anel = if j % 2 == 0 { 1.0 } else { 0.62 };
                let a = TAU * j as f32 / 22.0 + i as f32;
                let d = 34.0 * anel * (1.0 - (1.0 - u).powi(3));
                let p = (x + d * a.cos(), y + d * a.sin() + 20.0 * u * u);
                let cr = [[ROSA, AMARELO], [AZUL, VERDE], [ROXO, LARANJA]][i][j % 2];
                let pisca = if u > 0.55 { 0.55 + 0.45 * (t * 40.0 + j as f32).sin() } else { 1.0 };
                c.figura(circulo(p.0, p.1, 1.9 * (1.0 - u * 0.65)), cr, (1.0 - liso((u - 0.45) / 0.55)) * pisca);
            }
        }
        // acompanha com o bico
        c.pose.giro += l * [22.0, -14.0, 12.0][i] * faixa(t, q + 0.1, q + 1.0, 0.22);
    }
    c.pose.y -= 13.0 * arco(t, 4.85, 5.15);
    c.pose.achatar(0.2 * faixa(t, 5.14, 5.18, 0.07));
    c.sombra(0.0);
}

fn desenhar_coracao(c: &mut Cena, t: f32, l: f32) {
    // a ponta é a caneta
    let forma = |u: f32| {
        let a = TAU * u;
        let x = 16.0 * a.sin().powi(3);
        let y = -(13.0 * a.cos() - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos());
        (l * x * 1.75, y * 1.75 - 22.0)
    };
    let (ini, fim) = (0.7, 3.4);
    let u = parte(t, ini, fim);
    let caneta = if t < ini {
        let k = entre(t, 0.15, ini);
        (forma(0.0).0 * k, forma(0.0).1 * k)
    } else if t < fim {
        forma(u)
    } else {
        let k = 1.0 - entre(t, fim, fim + 0.5);
        (forma(0.0).0 * k, forma(0.0).1 * k)
    };
    (c.pose.x, c.pose.y) = caneta;
    // o corpo fica para o lado de fora do traço, sem cobrir a ponta
    c.pose.giro = 9.0 * (t * 8.0).sin() * faixa(t, ini, fim, 0.2);
    let p = c.pose.ponta();
    c.pose.x += caneta.0 - p.0;
    c.pose.y += caneta.1 - p.1;
    let bate = 1.0 + 0.16 * faixa(t, 3.95, 4.05, 0.1) + 0.16 * faixa(t, 4.35, 4.45, 0.1);
    let some = 1.0 - entre(t, 5.2, 5.8);
    let sobe = 26.0 * entre(t, 4.7, 5.8);
    if u > 0.01 {
        let n = (u * 60.0) as usize + 1;
        let v: Vec<_> = (0..=n).map(|i| forma((i as f32 / 60.0).min(u))).map(|q| (q.0 * bate, (q.1 + 22.0) * bate - 22.0 - sobe)).collect();
        if t >= fim {
            c.por(false, poligono(&v), ROSA, 0.85 * entre(t, fim, fim + 0.35) * some, 0.0);
        }
        c.por(false, risco(&v, 3.0), VERMELHO, some, 1.6);
    }
    for i in 0..12 {
        let q = ini + (fim - ini) * i as f32 / 12.0;
        c.brilhos(t, q, forma(i as f32 / 12.0), 2, 9.0, 260 + i * 3);
    }
    c.brilhos(t, 4.0, (0.0, -22.0), 8, 44.0, 300);
}

fn pouso(c: &mut Cena, t: f32, l: f32) {
    // fica bem quietinho para ela não ir embora
    let chega = |t: f32| {
        let (x, y) = trilho(t, &[(0.0, -96.0, -70.0), (0.9, -34.0, -46.0), (1.6, 26.0, -36.0), (2.2, 8.0, -24.0), (2.7, 0.0, -4.0)]);
        (l * x, y)
    };
    c.pose.giro = l * ((chega(t).0 * l * 0.35).clamp(-20.0, 20.0)) * faixa(t, 0.3, 2.3, 0.3);
    let quieto = faixa(t, 2.6, 5.2, 0.3);
    c.pose.achatar(0.10 * faixa(t, 2.68, 2.78, 0.08) + 0.03 * (t * 5.0).sin() * quieto);
    c.pose.x += 0.5 * (t * 40.0).sin() * faixa(t, 3.6, 4.6, 0.3);
    let p = c.pose.ponta();
    let vai = parte(t, 5.2, 6.6);
    let em = if t < 2.7 {
        let q = chega(t);
        (q.0 + 3.0 * (t * 8.0).sin() * (1.0 - parte(t, 2.0, 2.7)), q.1 + 3.0 * (t * 9.0).cos() * (1.0 - parte(t, 2.0, 2.7)))
    } else {
        (p.0 + l * 92.0 * vai * vai + 5.0 * (vai * 12.0).sin(), p.1 - 4.0 - 90.0 * vai)
    };
    let bate = if t > 2.75 && t < 5.2 { 0.62 + 0.38 * (t * 3.6).sin() } else { (t * 15.0).sin() };
    c.sombra(0.0);
    c.borboleta(em, bate, l * 8.0, ROXO);
    // corações de quem gostou
    for i in 0..4 {
        let q = 3.1 + 0.5 * i as f32;
        let u = (t - q) / 1.3;
        if (0.0..1.0).contains(&u) {
            let s = if i % 2 == 0 { 1.0 } else { -1.0 };
            let em = (5.0 + s * (13.0 + 5.0 * u) + 2.5 * (u * 9.0).sin(), 2.0 - 34.0 * u);
            c.figura(coracao(em.0, em.1, 3.6 * liso(u * 5.0), 12.0 * (u * 7.0).sin()), ROSA, 1.0 - liso((u - 0.6) / 0.4));
        }
    }
    c.pose.giro += l * 18.0 * faixa(t, 5.4, 6.5, 0.25);
    c.pose.y -= 8.0 * arco(t, 6.7, 7.0);
}

fn teclado(c: &mut Cena, t: f32, l: f32) {
    // uma melodia pulando de tecla em tecla
    let k = faixa(t, 0.1, 5.7, 0.3);
    let toques: [(f32, i32); 11] = [(0.75, 0), (1.15, 2), (1.55, 4), (1.95, 2), (2.35, 5), (2.75, 4), (3.15, 6), (3.45, 5), (3.75, 4), (4.15, 2), (4.75, 3)];
    let x_da = |n: i32| (n as f32 - 3.0) * 11.0;
    let topo = CHAO + 3.0;
    let mut alto = 0.0;
    let mut descendo = [0f32; 7];
    c.pose.x = 0.0;
    let mut antes = (0.35, 3);
    for (i, (q, n)) in toques.into_iter().enumerate() {
        if t > antes.0 {
            c.pose.x = mistura(x_da(antes.1), x_da(n), liso(parte(t, antes.0 + 0.04, q)));
        }
        alto += (13.0 + 5.0 * (n - antes.1).abs() as f32) * arco(t, antes.0 + 0.04, q);
        c.pose.giro += 13.0 * (n - antes.1).signum() as f32 * arco(t, antes.0 + 0.04, q);
        c.pose.achatar(0.22 * faixa(t, q - 0.02, q + 0.03, 0.05));
        descendo[n as usize] += faixa(t, q - 0.02, q + if i == 10 { 0.4 } else { 0.12 }, 0.05);
        let u = (t - q) / 1.1;
        if (0.0..1.0).contains(&u) {
            let em = (x_da(n) + 5.0 + 5.0 * (u * 7.0 + i as f32).sin(), -8.0 - 46.0 * u);
            c.nota(em, liso(u * 6.0), 12.0 * (u * 8.0).sin(), FESTA[n as usize % 6], 1.0 - liso((u - 0.55) / 0.45));
        }
        antes = (q, n);
    }
    let volta = entre(t, 5.2, 5.6);
    c.pose.x = l * c.pose.x * (1.0 - volta);
    c.pose.giro *= l;
    c.pose.y -= alto + 12.0 * arco(t, 5.2, 5.6);
    let fundo = descendo.iter().enumerate().filter(|(n, _)| (l * x_da(*n as i32) - c.pose.x).abs() < 6.0).map(|(_, d)| *d).fold(0.0, f32::max);
    c.pose.y += 3.2 * k + 2.2 * fundo * (alto < 1.0) as i32 as f32 - 3.2 * k * volta;
    let base = Rect::from_xywh(5.0 - 41.0 * k, topo - 2.0, 82.0 * k.max(0.01), 21.0).map(PathBuilder::from_rect);
    c.por(false, base, 0x23262E, k, 1.6);
    for n in 0..7 {
        let d = descendo[n as usize].min(1.0);
        let r = Rect::from_xywh(5.0 + (l * x_da(n) - 5.0) * k, topo + 2.2 * d, 10.0 * k.max(0.01), 17.0).map(PathBuilder::from_rect);
        c.por(false, r, crate::grafico::entre(0xFFFFFF, FESTA[n as usize % 6], 0.75 * d), k, 0.0);
    }
    for n in [0, 1, 3, 4, 5] {
        let x = (l * x_da(n) + l * x_da(n + 1)) / 2.0;
        let r = Rect::from_xywh(5.0 + (x - 2.9) * k, topo, 5.8 * k.max(0.01), 9.6).map(PathBuilder::from_rect);
        c.por(false, r, 0x23262E, k, 0.0);
    }
    c.brilhos(t, 4.8, (5.0, -12.0), 8, 30.0, 320);
}

fn pipa(c: &mut Cena, t: f32, l: f32) {
    let solta = entre(t, 0.4, 1.7) * (1.0 - entre(t, 6.1, 6.9));
    let vento = (t * 1.7).sin();
    let em = (5.0 + l * (54.0 * solta + 13.0 * vento * solta), 2.0 - (68.0 + 9.0 * (t * 2.3).cos()) * solta);
    let mergulho = faixa(t, 3.4, 3.9, 0.3);
    let em = (em.0 - l * 26.0 * mergulho, em.1 + 30.0 * mergulho);
    // dá linha, puxa, dá linha
    let puxa = faixa(t, 1.9, 2.1, 0.15) + faixa(t, 2.7, 2.9, 0.15) + faixa(t, 3.95, 4.5, 0.15) + faixa(t, 5.2, 5.4, 0.15);
    c.pose.giro = l * (30.0 * solta - 24.0 * puxa + 4.0 * vento * solta);
    c.pose.x = -l * 6.0 * puxa;
    c.pose.achatar(0.12 * puxa);
    c.pose.y -= 9.0 * arco(t, 3.95, 4.25);
    c.susto(t, 3.45, 0.4, (-l * 12.0 + 5.0, -13.0), LARANJA);
    c.sombra(0.0);
    let k = entre(t, 0.05, 0.4) * (1.0 - entre(t, 6.8, 7.2));
    let mao = c.pose.ponta();
    let barriga = 13.0 * (1.0 - 0.8 * puxa.min(1.0)) * solta;
    let v: Vec<_> = (0..=14)
        .map(|i| {
            let u = i as f32 / 14.0;
            (mistura(mao.0, em.0, u) + l * barriga * 0.5 * 4.0 * u * (1.0 - u), mistura(mao.1, em.1, u) + barriga * 4.0 * u * (1.0 - u))
        })
        .collect();
    c.por(true, risco(&v, 0.9), 0x6B7383, k, 0.9);
    // rabiola, papel e varetas
    let g = l * (18.0 + 14.0 * vento + 30.0 * mergulho);
    let (s, co) = g.to_radians().sin_cos();
    let p = |x: f32, y: f32| (em.0 + (x * co - y * s) * k, em.1 + (x * s + y * co) * k);
    let rabiola: Vec<_> = (0..=10)
        .map(|i| {
            let u = i as f32 / 10.0;
            let b = p(0.0, 11.0 + 24.0 * u);
            (b.0 + 5.5 * u * (t * 7.0 - u * 6.0).sin(), b.1 - 3.0 * u)
        })
        .collect();
    c.por(true, risco(&rabiola, 1.1), 0x6B7383, k, 0.9);
    for i in [3usize, 6, 9] {
        c.figura(circulo(rabiola[i].0, rabiola[i].1, 1.9 * k), [ROSA, AMARELO, VERDE][i / 3 - 1], 1.0);
    }
    c.figura(poligono(&[p(0.0, -13.0), p(9.5, -1.5), p(0.0, 11.5), p(-9.5, -1.5)]), VERMELHO, 1.0);
    c.detalhe(poligono(&[p(0.0, -13.0), p(9.5, -1.5), p(0.0, -1.5)]), AMARELO, 1.0);
    c.detalhe(poligono(&[p(0.0, 11.5), p(-9.5, -1.5), p(0.0, -1.5)]), AMARELO, 1.0);
    c.detalhe(risco(&[p(0.0, -12.0), p(0.0, 10.5)], 0.7), 0x5A2A1A, 0.8);
    c.detalhe(risco(&[p(-8.6, -1.5), p(8.6, -1.5)], 0.7), 0x5A2A1A, 0.8);
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Todo número começa e termina com a seta no lugar: um emenda no outro sem salto.
    #[test]
    fn comeca_e_termina_em_casa() {
        for (i, q) in NUMEROS.iter().enumerate() {
            for l in [1.0, -1.0] {
                for t in [0.0, q.dura] {
                    let p = cena(i, t, l).pose;
                    let g = (p.giro + 180.0).rem_euclid(360.0) - 180.0;
                    let fora = p.x.abs() > 0.6 || p.y.abs() > 0.6 || g.abs() > 2.0 || (p.sx - 1.0).abs() > 0.03 || (p.sy - 1.0).abs() > 0.03;
                    assert!(!fora, "{} em {t}: {p:?}", q.nome);
                }
            }
        }
    }

    #[test]
    fn todos_saem_antes_de_repetir() {
        let mut s = Sorteio::novo(12345);
        let comuns = NUMEROS.iter().filter(|q| !q.raro).count();
        let mut vistos = vec![];
        while vistos.len() < comuns {
            let (n, l) = s.proximo();
            assert!(l.abs() == 1.0);
            if !NUMEROS[n].raro {
                assert!(!vistos.contains(&n), "repetiu {}", NUMEROS[n].nome);
                vistos.push(n);
            }
        }
        let raros = (0..400).filter(|_| NUMEROS[s.proximo().0].raro).count();
        assert!((60..160).contains(&raros), "{raros}");
    }

    /// Nada pula de um lugar para outro nem sai do palco.
    #[test]
    fn anda_sem_saltos_e_cabe_no_palco() {
        for (i, q) in NUMEROS.iter().enumerate() {
            let mut antes = cena(i, 0.0, 1.0).pose;
            let n = (q.dura * 120.0) as i32;
            for k in 1..=n {
                let p = cena(i, k as f32 / 120.0, 1.0).pose;
                let d = (p.x - antes.x).hypot(p.y - antes.y);
                assert!(d < 9.0, "{} em {}: salto de {d}", q.nome, k as f32 / 120.0);
                let g = ((p.giro - antes.giro + 180.0).rem_euclid(360.0) - 180.0).abs();
                assert!(g < 22.0, "{} em {}: giro de {g}", q.nome, k as f32 / 120.0);
                assert!(p.x.abs() < 92.0 && p.y > -98.0 && p.y < 50.0, "{} em {}: {p:?}", q.nome, k as f32 / 120.0);
                assert!(p.sx > 0.0 && p.sy > 0.0 && p.sx < 3.4 && p.sy < 3.4, "{} em {}: {p:?}", q.nome, k as f32 / 120.0);
                antes = p;
            }
        }
    }
}
