//! O Faro: um farolzinho que mora na tela, conversa e ajuda. Só existe quando a pessoa liga.
//!
//! São três janelas: o corpo, que recebe o mouse; a luz, que fica atrás dele e deixa os cliques
//! passarem; e o balão, com um recado ou com a conversa inteira.
use std::f32::consts::TAU;
use std::time::{Duration, Instant};
use tiny_skia::*;
use windows::core::w;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};

use crate::anim::*;
use crate::config::Config;
use crate::grafico::*;
use crate::ilha::assistente::{Conversa, LARG};
use crate::ilha::A;
use crate::janela::{self, Camada, Monitor};
use crate::texto::*;
use crate::travessuras::{acaso, arco, faixa};
use crate::ui::*;
use crate::Estado;

/// Do chão à bolinha do telhado, em pontos.
const ALTO: f32 = 101.0;
/// Meia largura e altura da janela do corpo: sobra para os braços e para ele se inclinar.
const PALCO: (f32, f32) = (56.0, 118.0);
/// O mesmo, com as coisinhas que sobem em volta dele.
const PALCO_CHEIO: (f32, f32) = (72.0, 158.0);
/// A janela da luz, com e sem os fachos.
const CLARO: (f32, f32) = (72.0, 150.0);
const CLARO_LARGO: f32 = 132.0;
/// O meio da lanterna e o meio do rosto.
const LANTERNA: f32 = -71.5;
const ROSTO: f32 = -41.0;
/// Quanto ele desce quando uma janela cobre o lugar: ficam à vista a lanterna e os olhos.
const DESCE: f32 = 37.0;
/// Do ponto entre os pés até o pé da tela.
const PISO: f32 = 5.0;
/// Solto a até esta distância do chão, ele cai.
const QUEDA: f32 = 170.0;

const MARINHO: u32 = 0x26335F;
const CREME: u32 = 0xFFFBF3;
const SOMBRA_CREME: u32 = 0xEBDDC8;
const CORAL: u32 = 0xFF6A5C;
const CORAL_ESCURO: u32 = 0xDE473C;
const LUZ: u32 = 0xFFD75E;

/// Sem ninguém mexer no computador por este tempo, ele dorme.
const SONO: Duration = Duration::from_secs(150);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Parte {
    Corpo,
    Balao,
}

/// O que ele faz de vez em quando, ou quando pedem uma graça.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Graca {
    Acenar,
    Olhar,
    Pular,
    Bocejar,
    Varrer,
    Dancar,
}

impl Graca {
    fn dura(self) -> f32 {
        match self {
            Graca::Acenar => 2.0,
            Graca::Olhar => 3.0,
            Graca::Pular => 0.95,
            Graca::Bocejar => 2.5,
            Graca::Varrer => 2.9,
            Graca::Dancar => 6.6,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Que {
    Z,
    Nota,
    Brilho,
    Coracao,
}

/// Uma coisinha que sai dele e sobe até sumir.
struct Solto {
    que: Que,
    nasceu: Instant,
    x: f32,
    y: f32,
    n: u32,
}

const VIDA: f32 = 1.9;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Modo {
    Nada,
    Recado,
    Conversa,
}

struct Pego {
    /// Do mouse até o ponto entre os pés.
    dentro: (f32, f32),
    inicio: (i32, i32),
    andou: bool,
}

/// Como ele está neste instante. De 0 a 1, menos onde diz outra coisa.
#[derive(Clone, Copy, Debug)]
struct Pose {
    /// Largura e altura; 1 é o normal.
    estica: (f32, f32),
    /// Em graus, a partir dos pés.
    tomba: f32,
    /// Quanto está acima do chão, em pontos.
    salto: f32,
    /// Para onde olha, de -1 a 1.
    olhar: (f32, f32),
    /// Os olhos abertos.
    abre: f32,
    sono: f32,
    /// Olhos sorrindo.
    feliz: f32,
    triste: f32,
    susto: f32,
    riso: f32,
    /// A boca aberta.
    boca: f32,
    /// Em graus: 0 é caído ao lado do corpo, 90 na horizontal, 170 lá em cima.
    bracos: (f32, f32),
    luz: f32,
    /// O facho virado para quem olha.
    clarao: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose {
            estica: (1.0, 1.0),
            tomba: 0.0,
            salto: 0.0,
            olhar: (0.0, 0.0),
            abre: 1.0,
            sono: 0.0,
            feliz: 0.0,
            triste: 0.0,
            susto: 0.0,
            riso: 0.0,
            boca: 0.0,
            bracos: (0.0, 0.0),
            luz: 0.8,
            clarao: 0.0,
        }
    }
}

pub struct Mascote {
    corpo: Camada,
    luz: Camada,
    balao: Camada,
    /// O ponto entre os pés, em pixels da tela.
    x: f32,
    y: f32,
    vy: f32,
    caindo: bool,
    pego: Option<Pego>,
    com_mouse: bool,
    /// Carinho: para que lado o mouse ia, quantas vezes voltou e quando começou.
    carinho: (i32, i32, u32, Instant),
    amassa: Mola,
    tomba: Mola,
    abaixa: Mola,
    olhar: (Suave, Suave),
    sono: Suave,
    feliz: Suave,
    triste: Suave,
    susto: Suave,
    acesa: Suave,
    feixe: Suave,
    bracos: (Mola, Mola),
    giro: f32,
    piscou: Option<Instant>,
    piscar_em: Instant,
    graca: Option<(Graca, Instant)>,
    graca_em: Instant,
    feliz_ate: Option<Instant>,
    triste_ate: Option<Instant>,
    dormiu: Option<Instant>,
    fala_ate: Option<Instant>,
    soltos: Vec<Solto>,
    soltar_em: Instant,
    /// Uma janela cobre o lugar dele.
    pub coberto: bool,
    /// Há uma tela cheia: ele sai de vista.
    escondido: bool,

    modo: Modo,
    abre: Mola,
    alt: Mola,
    recado: String,
    linhas: Vec<String>,
    /// Até quando o recado fica. Sem hora, espera um clique.
    recado_ate: Option<Instant>,
    /// O recado segue a resposta que está chegando.
    acompanha: bool,
    teclado: bool,
    digitou: Instant,
    mouse: Option<(f32, f32)>,
    zonas: Vec<Zona<A>>,
    apertada: Option<A>,
    /// O balão dentro da janela dele, em pixels; e onde fica o zero do desenho.
    forma: Ret,
    zero: (f32, f32),
    eb: f32,
    /// O balão está à direita dele.
    a_direita: bool,
    /// Largura, altura e se é a conversa: vale também enquanto ele fecha.
    tamanho: (f32, f32, bool),

    /// O corpo sem o rosto, do último desenho, e de que jeito cada parte estava.
    fundo: Vec<u8>,
    era: [Vec<i32>; 3],

    n: u32,
    nasceu: Instant,
    desenhou: Instant,
    clicou: Instant,
    e: f32,
    pub sujo: bool,
    sujo_balao: bool,
}

fn caminho(f: impl FnOnce(&mut PathBuilder)) -> Option<Path> {
    let mut b = PathBuilder::new();
    f(&mut b);
    b.finish()
}

fn oval(cx: f32, cy: f32, rx: f32, ry: f32) -> Option<Path> {
    PathBuilder::from_oval(Rect::from_ltrb(cx - rx, cy - ry, cx + rx, cy + ry)?)
}

/// Desenha nas medidas do Faro: o zero fica entre os pés dele, e o alto é negativo.
struct Lapis<'l, 'a> {
    ui: &'l mut Ui<'a, A>,
    t: Transform,
}

impl Lapis<'_, '_> {
    fn cheio(&mut self, f: Option<Path>, c: Color) {
        if let Some(f) = f {
            self.ui.forma(&f, self.t, c);
        }
    }
    fn com(&mut self, f: Option<Path>, shader: Option<Shader>) {
        if let (Some(f), Some(shader)) = (f, shader) {
            let tinta = Paint { shader, anti_alias: true, ..Default::default() };
            self.ui.p.fill_path(&f, &tinta, FillRule::Winding, self.t, None);
        }
    }
    /// Uma cor passando para outra, de um ponto a outro.
    fn passagem(&mut self, f: Option<Path>, de: (f32, f32, Color), ate: (f32, f32, Color)) {
        let v = vec![GradientStop::new(0.0, de.2), GradientStop::new(1.0, ate.2)];
        self.com(f, LinearGradient::new(Point::from_xy(de.0, de.1), Point::from_xy(ate.0, ate.1), v, SpreadMode::Pad, Transform::identity()));
    }
    /// Um brilho redondo que some na beirada.
    fn brilho(&mut self, cx: f32, cy: f32, r: f32, c: u32, a: f32) {
        if a <= 0.004 || r < 0.5 {
            return;
        }
        let v = vec![GradientStop::new(0.0, cor(c, a)), GradientStop::new(0.45, cor(c, a * 0.38)), GradientStop::new(1.0, cor(c, 0.0))];
        let p = Point::from_xy(cx, cy);
        self.com(oval(cx, cy, r, r), RadialGradient::new(p, p, r, v, SpreadMode::Pad, Transform::identity()));
    }
    fn risco(&mut self, f: Option<Path>, larg: f32, c: Color) {
        if let Some(f) = f {
            let mut tinta = Paint { anti_alias: true, ..Default::default() };
            tinta.set_color(c);
            let s = Stroke { width: larg, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.ui.p.stroke_path(&f, &tinta, &s, self.t, None);
        }
    }
}

fn postura(base: Transform, p: &Pose) -> Transform {
    base.pre_translate(0.0, -p.salto).pre_rotate(p.tomba).pre_scale(p.estica.0, p.estica.1)
}

/// O corpo, menos o rosto e o que brilha em volta.
fn desenhar_corpo(ui: &mut Ui<A>, base: Transform, p: &Pose, acento: u32) {
    let mut l = Lapis { ui, t: postura(base, p) };
    let marinho = cor(MARINHO, 1.0);

    // os braços, atrás do corpo
    for (lado, a) in [(-1.0, p.bracos.0), (1.0, p.bracos.1)] {
        let (s, c) = (20.0 + a).to_radians().sin_cos();
        let (ox, oy) = (lado * 19.5, -35.0);
        let (mx, my) = (ox + lado * s * 15.5, oy + c * 15.5);
        l.risco(caminho(|b| { b.move_to(ox, oy); b.line_to(mx, my); }), 8.2, marinho);
        l.cheio(oval(mx, my, 4.7, 4.7), cor(SOMBRA_CREME, 1.0));
        l.cheio(oval(mx - 0.5, my - 0.6, 3.9, 3.9), cor(CREME, 1.0));
    }
    for lado in [-1.0, 1.0] {
        l.cheio(oval(lado * 10.5, -3.0, 8.4, 4.6), marinho);
    }

    // a torre
    let torre = || {
        caminho(|b| {
            b.move_to(-12.5, -4.0);
            b.line_to(12.5, -4.0);
            b.cubic_to(21.5, -4.0, 25.4, -9.5, 24.8, -17.5);
            b.cubic_to(23.6, -33.0, 20.6, -46.0, 18.6, -59.0);
            b.line_to(-18.6, -59.0);
            b.cubic_to(-20.6, -46.0, -23.6, -33.0, -24.8, -17.5);
            b.cubic_to(-25.4, -9.5, -21.5, -4.0, -12.5, -4.0);
            b.close();
        })
    };
    l.passagem(torre(), (-14.0, 0.0, cor(CREME, 1.0)), (26.0, 0.0, cor(SOMBRA_CREME, 1.0)));
    // o mar, na barra da torre
    let onda = |b: &mut PathBuilder, y: f32| {
        b.move_to(-24.75, y);
        b.quad_to(-18.5, y - 5.4, -12.3, y);
        b.quad_to(-6.2, y + 5.4, 0.0, y);
        b.quad_to(6.2, y - 5.4, 12.3, y);
        b.quad_to(18.5, y + 5.4, 24.75, y);
    };
    let mar = caminho(|b| {
        onda(b, -18.5);
        b.cubic_to(25.4, -9.5, 21.5, -4.0, 12.5, -4.0);
        b.line_to(-12.5, -4.0);
        b.cubic_to(-21.5, -4.0, -25.4, -9.5, -24.75, -18.5);
        b.close();
    });
    l.passagem(mar, (-12.0, -20.0, cor(entre(acento, 0xFFFFFF, 0.12), 1.0)), (20.0, 0.0, cor(entre(acento, 0x101840, 0.28), 1.0)));
    l.risco(caminho(|b| {
        b.move_to(-22.6, -22.4);
        b.quad_to(-17.8, -26.2, -12.3, -22.0);
        b.quad_to(-6.2, -17.4, 0.0, -22.0);
        b.quad_to(6.2, -26.6, 12.3, -22.0);
        b.quad_to(17.4, -18.2, 22.8, -21.6);
    }), 1.5, cor(entre(acento, 0xFFFFFF, 0.35), 0.75));
    l.risco(torre(), 0.8, cor(0x9C8A6C, 0.35));

    // a varanda com a grade, e a lanterna
    let acesa = degrau(0.0, 0.75, p.luz);
    let vidro = caminho(|b| {
        b.move_to(-13.2, -62.0);
        b.line_to(-13.2, -80.5);
        b.line_to(13.2, -80.5);
        b.line_to(13.2, -62.0);
        b.close();
    });
    let (claro, fundo) = (entre(0x6C7AA6, 0xFFF3C0, acesa), entre(0x46537F, 0xFFC64A, acesa));
    l.passagem(vidro, (0.0, -81.0, cor(fundo, 1.0)), (0.0, -66.0, cor(claro, 1.0)));
    l.cheio(oval(0.0, LANTERNA, 5.4, 5.4), cor(entre(0x8995B8, 0xFFFFFF, acesa), 1.0));
    for x in [-13.2, -6.4, 6.4, 13.2] {
        l.risco(caminho(|b| { b.move_to(x, -80.0); b.line_to(x, -63.0); }), 1.4, marinho);
    }
    if p.clarao > 0.01 {
        l.brilho(0.0, LANTERNA, 10.0 + 24.0 * p.clarao, 0xFFF6CF, p.clarao);
    }
    l.risco(caminho(|b| { b.move_to(-20.4, -68.0); b.line_to(20.4, -68.0); }), 1.5, marinho);
    for x in [-20.4, 20.4] {
        l.risco(caminho(|b| { b.move_to(x, -68.0); b.line_to(x, -62.0); }), 1.5, marinho);
    }
    let varanda = arredondado(Ret::novo(-22.8, -64.2, 45.6, 7.0), 3.4);
    l.passagem(varanda, (0.0, -64.0, cor(entre(MARINHO, 0xFFFFFF, 0.16), 1.0)), (0.0, -58.0, marinho));

    // o telhado
    let telhado = caminho(|b| {
        b.move_to(-17.8, -79.2);
        b.cubic_to(-16.0, -90.5, -7.5, -96.0, 0.0, -96.0);
        b.cubic_to(7.5, -96.0, 16.0, -90.5, 17.8, -79.2);
        b.quad_to(0.0, -76.0, -17.8, -79.2);
        b.close();
    });
    l.cheio(oval(0.0, -97.8, 3.0, 3.0), cor(CORAL_ESCURO, 1.0));
    l.passagem(telhado, (-8.0, -94.0, cor(CORAL, 1.0)), (15.0, -78.0, cor(CORAL_ESCURO, 1.0)));
    l.risco(caminho(|b| { b.move_to(-11.2, -86.0); b.quad_to(-8.6, -90.8, -3.8, -92.2); }), 2.0, branco(0.42));
}

/// Onde o rosto cabe, com os olhos virados para qualquer lado.
const AREA_DO_ROSTO: Ret = Ret { x: -21.5, y: -58.5, w: 43.0, h: 31.5 };

fn rosto(l: &mut Lapis, p: &Pose) {
    let tinta = cor(0x1C2444, 1.0);
    let (gx, gy) = (p.olhar.0.clamp(-1.0, 1.0) * 3.2, p.olhar.1.clamp(-1.0, 1.0) * 2.4);
    let feito = p.sono.max(p.feliz);
    for lado in [-1.0, 1.0] {
        // o olho do lado para onde ele olha chega mais perto da beirada e fica um pouco menor
        let (x, y) = (lado * 7.7 + gx, ROSTO - 2.0 + gy);
        let longe = 1.0 - 0.08 * (p.olhar.0 * lado).max(0.0);
        let abre = p.abre.clamp(0.0, 1.0) * (1.0 - degrau(0.25, 0.7, feito));
        if abre > 0.12 {
            let (rx, ry) = ((3.7 + 0.7 * p.susto) * longe, (5.0 + 1.0 * p.susto) * abre);
            l.cheio(oval(x, y, rx, ry), tinta);
            if abre > 0.55 {
                l.cheio(oval(x - 1.15, y - 1.9 * abre, 1.4, 1.4), branco(0.96));
                l.cheio(oval(x + 1.25, y + 1.7 * abre, 0.65, 0.65), branco(0.7));
            }
        } else if p.feliz > p.sono {
            l.risco(caminho(|b| { b.move_to(x - 3.7, y + 1.4); b.quad_to(x, y - 4.6, x + 3.7, y + 1.4); }), 2.0, tinta);
        } else {
            l.risco(caminho(|b| { b.move_to(x - 3.5, y + 0.4); b.quad_to(x, y + 2.9, x + 3.5, y + 0.4); }), 1.8, tinta);
        }
        if p.triste > 0.05 {
            let c = cor(0x1C2444, p.triste);
            l.risco(caminho(|b| { b.move_to(x - lado * 3.0, y - 9.6); b.line_to(x + lado * 2.8, y - 7.4); }), 1.5, c);
        }
        l.cheio(oval(lado * 13.4 + gx * 0.7, ROSTO + 4.8 + gy * 0.7, 3.1, 2.0), cor(0xFF8F8F, 0.42 + 0.25 * p.feliz.max(p.riso)));
    }
    let (x, y) = (gx * 0.9, ROSTO + 5.0 + gy * 0.9);
    if p.boca > 0.06 {
        let (rx, ry) = (2.3 + 1.5 * p.boca, 0.7 + 3.4 * p.boca);
        l.cheio(oval(x, y + 0.6, rx, ry), cor(0x5B1D30, 1.0));
        if p.boca > 0.3 {
            l.cheio(oval(x, y + 0.6 + ry * 0.5, rx * 0.66, ry * 0.42), cor(0xFF7C82, 1.0));
        }
    } else {
        let (larg, fundo) = (3.2 + 1.4 * p.riso.max(p.feliz), (2.7 + 1.7 * p.riso.max(p.feliz)) * (1.0 - 1.9 * p.triste) * (1.0 - 0.55 * p.sono));
        l.risco(caminho(|b| { b.move_to(x - larg, y - fundo * 0.32); b.quad_to(x, y + fundo, x + larg, y - fundo * 0.32); }), 1.7, tinta);
    }
}

/// O que fica atrás dele: a sombra no chão, o brilho da lanterna e os fachos.
fn desenhar_luz(ui: &mut Ui<A>, base: Transform, p: &Pose, (feixe, giro): (f32, f32), no_chao: bool) {
    let mut l = Lapis { ui, t: base };
    if no_chao {
        let longe = (p.salto / 40.0).clamp(0.0, 1.0);
        l.t = base.pre_scale(1.0, 0.17);
        l.brilho(0.0, 0.0, 38.0 - 11.0 * longe, 0x000000, 0.75 - 0.4 * longe);
    }
    l.t = postura(base, p);
    l.brilho(0.0, LANTERNA, 46.0, LUZ, 0.5 * p.luz.clamp(0.0, 1.0));
    if feixe > 0.01 {
        for k in 0..2 {
            let c = (giro + k as f32 * TAU / 2.0).cos();
            if c.abs() < 0.1 {
                continue;
            }
            let fim = c * 126.0;
            let larg = 9.0 + 15.0 * c.abs();
            let f = caminho(|b| {
                b.move_to(c * 6.0, LANTERNA - 3.0);
                b.line_to(fim, LANTERNA - larg);
                b.line_to(fim, LANTERNA + larg);
                b.line_to(c * 6.0, LANTERNA + 3.0);
                b.close();
            });
            let a = feixe * (0.25 + 0.5 * c.abs());
            l.passagem(f, (0.0, LANTERNA, cor(LUZ, a)), (fim, LANTERNA, cor(LUZ, 0.0)));
        }
    }
}

/// As coisinhas que saem dele e sobem.
fn desenhar_soltos(ui: &mut Ui<A>, base: Transform, soltos: &[Solto], agora: Instant) {
    let mut l = Lapis { ui, t: base };
    for s in soltos {
        let idade = agora.saturating_duration_since(s.nasceu).as_secs_f32() / VIDA;
        if !(0.0..1.0).contains(&idade) {
            continue;
        }
        let a = degrau(0.0, 0.18, idade) * (1.0 - degrau(0.6, 1.0, idade));
        let (r1, r2) = (acaso(s.n), acaso(s.n ^ 0x55));
        let x = s.x + (r1 - 0.5) * 16.0 * idade + (idade * 5.0 + r2 * TAU).sin() * 3.0;
        let y = s.y - 34.0 * idade;
        let k = 0.75 + 0.35 * idade.min(0.6);
        let aqui = base.pre_translate(x, y).pre_scale(k, k);
        // um contorno escuro deixa tudo legível em qualquer papel de parede
        match s.que {
            Que::Brilho => {
                l.t = aqui.pre_rotate(idade * 90.0);
                let estrela = || caminho(|b| {
                    b.move_to(0.0, -6.5);
                    b.quad_to(0.9, -0.9, 6.5, 0.0);
                    b.quad_to(0.9, 0.9, 0.0, 6.5);
                    b.quad_to(-0.9, 0.9, -6.5, 0.0);
                    b.quad_to(-0.9, -0.9, 0.0, -6.5);
                    b.close();
                });
                l.risco(estrela(), 1.6, cor(0x7A4A00, 0.35 * a));
                l.cheio(estrela(), cor(LUZ, a));
            }
            Que::Coracao => {
                l.t = aqui;
                let coracao = || caminho(|b| {
                    b.move_to(0.0, 5.4);
                    b.cubic_to(-8.6, -0.4, -5.4, -7.0, 0.0, -2.6);
                    b.cubic_to(5.4, -7.0, 8.6, -0.4, 0.0, 5.4);
                    b.close();
                });
                l.risco(coracao(), 1.8, branco(0.85 * a));
                l.cheio(coracao(), cor(CORAL, a));
            }
            Que::Z => {
                l.t = aqui;
                let z = || caminho(|b| {
                    b.move_to(-3.4, -3.8);
                    b.line_to(3.4, -3.8);
                    b.line_to(-3.4, 3.8);
                    b.line_to(3.4, 3.8);
                });
                l.risco(z(), 4.2, cor(MARINHO, 0.55 * a));
                l.risco(z(), 2.1, branco(a));
            }
            Que::Nota => {
                l.t = aqui;
                let haste = || caminho(|b| {
                    b.move_to(2.2, 3.4);
                    b.line_to(2.2, -6.4);
                    b.quad_to(3.6, -3.4, 6.6, -2.8);
                });
                l.risco(haste(), 3.8, cor(MARINHO, 0.5 * a));
                l.cheio(oval(-0.4, 4.0, 4.3, 3.5), cor(MARINHO, 0.5 * a));
                l.risco(haste(), 1.8, branco(a));
                l.cheio(oval(-0.4, 4.0, 3.0, 2.3), branco(a));
            }
        }
    }
}

/// O pedaço da janela, em pixels inteiros, que contém `r` depois de girado e esticado.
fn na_tela(r: Ret, t: Transform) -> RECT {
    let mut v = [(r.x, r.y), (r.x + r.w, r.y), (r.x, r.y + r.h), (r.x + r.w, r.y + r.h)].map(|p| Point::from_xy(p.0, p.1));
    t.map_points(&mut v);
    let menor = |f: fn(&Point) -> f32| v.iter().map(f).fold(f32::MAX, f32::min).floor() as i32 - 1;
    let maior = |f: fn(&Point) -> f32| v.iter().map(f).fold(f32::MIN, f32::max).ceil() as i32 + 1;
    RECT { left: menor(|p| p.x), top: menor(|p| p.y), right: maior(|p| p.x), bottom: maior(|p| p.y) }
}

impl Mascote {
    pub fn novo() -> windows::core::Result<Mascote> {
        let luz = Camada::nova(w!("CaisFaro"), w!("Cais - luz do Faro"))?;
        luz.deixar_passar();
        let agora = Instant::now();
        let s = |v, r| Suave::nova(v, r);
        Ok(Mascote {
            corpo: Camada::nova(w!("CaisFaro"), w!("Cais - Faro"))?,
            luz,
            balao: Camada::nova(w!("CaisFaro"), w!("Cais - balao do Faro"))?,
            x: f32::NAN,
            y: 0.0,
            vy: 0.0,
            caindo: false,
            pego: None,
            com_mouse: false,
            carinho: (0, 0, 0, agora),
            amassa: Mola::nova(0.0, 420.0, 17.0).fina(),
            tomba: Mola::nova(0.0, 150.0, 11.0),
            abaixa: Mola::nova(0.0, 170.0, 20.0).fina(),
            olhar: (s(0.0, 13.0), s(0.0, 13.0)),
            sono: s(0.0, 5.0),
            feliz: s(0.0, 14.0),
            triste: s(0.0, 9.0),
            susto: s(0.0, 16.0),
            acesa: s(0.8, 6.0),
            feixe: s(0.0, 6.0),
            bracos: (Mola::nova(0.0, 210.0, 17.0), Mola::nova(0.0, 210.0, 17.0)),
            giro: 0.6,
            piscou: None,
            piscar_em: agora + Duration::from_secs(2),
            graca: None,
            graca_em: agora + Duration::from_secs(25),
            feliz_ate: None,
            triste_ate: None,
            dormiu: None,
            fala_ate: None,
            soltos: vec![],
            soltar_em: agora,
            coberto: false,
            escondido: false,
            modo: Modo::Nada,
            abre: Mola::nova(0.0, 420.0, 34.0).fina(),
            alt: Mola::nova(60.0, 420.0, 36.0),
            recado: String::new(),
            linhas: vec![],
            recado_ate: None,
            acompanha: false,
            teclado: false,
            digitou: agora,
            mouse: None,
            zonas: vec![],
            apertada: None,
            forma: Ret::default(),
            zero: (0.0, 0.0),
            eb: 1.0,
            a_direita: false,
            tamanho: (60.0, 40.0, false),
            fundo: vec![],
            era: Default::default(),
            n: (agora.elapsed().as_nanos() as u32) ^ std::process::id(),
            nasceu: agora,
            desenhou: agora,
            clicou: agora - Duration::from_secs(1),
            e: 1.0,
            sujo: true,
            sujo_balao: false,
        })
    }

    pub fn dono(&self, h: HWND) -> Option<Parte> {
        match h {
            h if h == self.corpo.h => Some(Parte::Corpo),
            h if h == self.balao.h => Some(Parte::Balao),
            _ => None,
        }
    }

    fn sorte(&mut self) -> f32 {
        self.n = self.n.wrapping_add(1);
        acaso(self.n)
    }

    // ------------------------------------------------------------ lugar

    /// O chão: o pé da área livre da tela.
    fn chao(mon: &Monitor, e: f32) -> f32 {
        mon.livre.bottom as f32 - PISO * e
    }

    fn do_ajuste(cfg: &Config, mon: &Monitor, e: f32) -> (f32, f32) {
        let (l, t) = (cfg.faro_lugar, mon.livre);
        let x = if l.esquerda { t.left as f32 + l.x * e } else { t.right as f32 - l.x * e };
        let y = if l.baixo { Self::chao(mon, e) - l.y * e } else { t.top as f32 + l.y * e };
        (x.clamp(t.left as f32 + 30.0 * e, t.right as f32 - 30.0 * e), y.clamp(t.top as f32 + ALTO * e, Self::chao(mon, e)))
    }

    fn guardar(&self, cfg: &mut Config, mon: &Monitor) {
        let (t, e) = (mon.livre, self.e);
        let y = if self.caindo { Self::chao(mon, e) } else { self.y };
        let l = &mut cfg.faro_lugar;
        l.esquerda = self.x < (t.left + t.right) as f32 / 2.0;
        l.baixo = y > (t.top + t.bottom) as f32 / 2.0;
        l.x = if l.esquerda { self.x - t.left as f32 } else { t.right as f32 - self.x } / e;
        l.y = if l.baixo { Self::chao(mon, e) - y } else { y - t.top as f32 } / e;
    }

    fn no_chao(&self, mon: &Monitor) -> bool {
        self.pego.is_none() && !self.caindo && Self::chao(mon, self.e) - self.y < 3.0 * self.e
    }

    /// O pedaço da tela que ele ocupa de pé.
    pub fn lugar(&self) -> RECT {
        let e = self.e;
        RECT { left: (self.x - 26.0 * e) as i32, top: (self.y - ALTO * e) as i32, right: (self.x + 26.0 * e) as i32, bottom: self.y as i32 }
    }

    pub fn a_vista(&self) -> bool {
        !self.escondido
    }

    /// Uma tela cheia começou ou terminou.
    pub fn esconder(&mut self, sim: bool) {
        if self.escondido != sim {
            self.escondido = sim;
            self.sujo = true;
            if sim {
                self.fechar();
                self.abre.saltar(0.0);
                for c in [&mut self.corpo, &mut self.luz, &mut self.balao] {
                    c.mostrar(false);
                }
            }
        }
    }

    /// Há algo para desenhar?
    pub fn quer_quadro(&self) -> bool {
        self.sujo || self.sujo_balao
    }

    pub fn mudou(&mut self) {
        (self.sujo, self.sujo_balao) = (true, true);
    }

    // ------------------------------------------------------------ mouse e teclado

    pub fn moveu(&mut self, parte: Parte, x: i32, y: i32, cfg: &mut Config, mon: &Monitor) {
        if parte == Parte::Balao {
            self.mouse = Some(((x as f32 - self.zero.0) / self.eb, (y as f32 - self.zero.1) / self.eb));
            self.sujo_balao = true;
            return;
        }
        if !self.com_mouse {
            (self.com_mouse, self.sujo) = (true, true);
        }
        let m = janela::mouse();
        if self.pego.is_some() {
            return self.arrastar(cfg, mon);
        }
        // indo e voltando em cima dele: carinho
        let (antes, lado, voltas, desde) = &mut self.carinho;
        let d = m.0 - *antes;
        if d.abs() >= 3 {
            if d.signum() != *lado {
                *voltas = if desde.elapsed().as_millis() > 1600 { 1 } else { *voltas + 1 };
                if *voltas == 1 {
                    *desde = Instant::now();
                }
                *lado = d.signum();
            }
            *antes = m.0;
            if *voltas >= 5 {
                *voltas = 0;
                self.alegrar(Que::Coracao);
            }
        }
    }

    pub fn saiu(&mut self, parte: Parte) {
        match parte {
            Parte::Corpo => (self.com_mouse, self.sujo) = (false, true),
            Parte::Balao => (self.mouse, self.sujo_balao) = (None, true),
        }
    }

    pub fn baixo(&mut self, parte: Parte, x: i32, y: i32) {
        if parte == Parte::Balao {
            self.apertada = self.mouse.and_then(|p| self.zonas.iter().rev().find(|z| z.r.tem(p))).map(|z| z.acao);
            if self.modo == Modo::Conversa && !self.teclado {
                (self.teclado, self.digitou) = (true, Instant::now());
            }
            self.ordenar();
            return;
        }
        // o ponto do clique, na tela: o mouse já pode ter andado desde então
        let m = (self.corpo.x + x, self.corpo.y + y);
        self.pego = Some(Pego { dentro: (m.0 as f32 - self.x, m.1 as f32 - self.y), inicio: m, andou: false });
        self.amassa.ir(0.09);
        self.sujo = true;
    }

    fn arrastar(&mut self, cfg: &mut Config, mon: &Monitor) {
        let Some(p) = &mut self.pego else { return };
        let m = janela::mouse();
        p.andou |= (m.0 - p.inicio.0).abs().max((m.1 - p.inicio.1).abs()) > 5;
        if !p.andou {
            return;
        }
        let (e, t) = (self.e, mon.livre);
        let x = (m.0 as f32 - p.dentro.0).clamp(t.left as f32 + 30.0 * e, t.right as f32 - 30.0 * e);
        let y = (m.1 as f32 - p.dentro.1).clamp(t.top as f32 + ALTO * e, Self::chao(mon, e));
        // o corpo fica para trás do movimento, como quem é carregado pela cabeça
        self.tomba.empurrar(((x - self.x) / e * 5.0).clamp(-160.0, 160.0));
        (self.x, self.y, self.caindo, self.vy) = (x, y, false, 0.0);
        self.amassa.ir(-0.05);
        (self.sujo, self.sujo_balao) = (true, true);
        self.guardar(cfg, mon);
    }

    /// Devolve o que foi clicado no balão, e se ele mudou de lugar. Um clique no corpo abre ou fecha a
    /// conversa.
    pub fn cima(&mut self, parte: Parte, cfg: &mut Config, mon: &Monitor) -> (Option<A>, bool) {
        self.sujo = true;
        if parte == Parte::Balao {
            self.sujo_balao = true;
            let agora = self.mouse.and_then(|p| self.zonas.iter().rev().find(|z| z.r.tem(p))).map(|z| z.acao);
            if self.modo == Modo::Recado {
                self.conversar(true);
                return (None, false);
            }
            return (self.apertada.take().filter(|a| agora == Some(*a)), false);
        }
        self.arrastar(cfg, mon);
        self.amassa.ir(0.0);
        let Some(p) = self.pego.take() else { return (None, false) };
        if p.andou {
            let falta = Self::chao(mon, self.e) - self.y;
            self.caindo = falta > 1.0 && falta < QUEDA * self.e;
            self.guardar(cfg, mon);
            return (None, true);
        }
        // um clique duplo não abre e fecha em seguida
        if self.clicou.elapsed().as_millis() > 350 {
            self.clicou = Instant::now();
            match self.modo {
                Modo::Conversa => self.fechar(),
                _ => self.conversar(true),
            }
            self.amassa.empurrar(1.2);
        }
        (None, false)
    }

    /// Clicar fora fecha a conversa.
    pub fn clique_global(&mut self) {
        if self.modo != Modo::Conversa {
            return;
        }
        let (x, y) = janela::mouse();
        let no_balao = self.forma.tem(((x - self.balao.x) as f32, (y - self.balao.y) as f32));
        let r = self.lugar();
        let nele = x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if !no_balao && !nele {
            self.fechar();
        }
    }

    pub fn conversando(&self) -> bool {
        self.modo == Modo::Conversa
    }

    /// Há um campo de texto esperando digitação.
    pub fn quer_teclado(&self, est: &Estado) -> bool {
        self.modo == Modo::Conversa && self.teclado && est.ia_chave.is_some()
    }

    pub fn digitou(&mut self) {
        self.digitou = Instant::now();
        self.sujo_balao = true;
    }

    /// Outra janela ficou com o teclado. A conversa continua à vista até um clique fora dela.
    pub fn perdeu_teclado(&mut self) {
        (self.teclado, self.sujo_balao) = (false, true);
    }

    /// Dá ou devolve o teclado ao balão.
    pub fn focar(&mut self, sim: bool) {
        if self.balao.focar(sim) {
            // quem ganha o teclado sobe para a frente de todos
            self.ordenar();
        }
    }

    pub fn conversar(&mut self, teclado: bool) {
        (self.modo, self.teclado, self.acompanha) = (Modo::Conversa, teclado, false);
        self.digitou = Instant::now();
        self.acordar();
        self.mudou();
    }

    pub fn fechar(&mut self) {
        if self.modo != Modo::Nada {
            (self.modo, self.teclado) = (Modo::Nada, false);
            self.mudou();
        }
    }

    // ------------------------------------------------------------ o que ele sente

    /// Diz algo por conta própria. Sem `por`, fica até alguém clicar.
    pub fn avisar(&mut self, texto: &str, por: Option<Duration>) {
        self.acordar();
        (self.recado, self.linhas, self.acompanha) = (texto.into(), vec![], false);
        self.recado_ate = por.map(|d| Instant::now() + d);
        self.fala_ate = Some(Instant::now() + Duration::from_millis(1300));
        if self.modo != Modo::Conversa {
            self.modo = Modo::Recado;
        }
        self.mudou();
    }

    fn alegrar(&mut self, que: Que) {
        let agora = Instant::now();
        self.feliz_ate = Some(agora + Duration::from_millis(1500));
        for i in 0..5u32 {
            let (a, b) = (self.sorte(), self.sorte());
            self.soltos.push(Solto { que, nasceu: agora + Duration::from_millis(70 * i as u64), x: (a - 0.5) * 66.0, y: -58.0 - 40.0 * b, n: self.n });
        }
        self.sujo = true;
    }

    /// Terminou uma tarefa.
    pub fn conseguiu(&mut self) {
        self.alegrar(Que::Brilho);
        self.fazer(Graca::Pular);
    }

    pub fn entristecer(&mut self) {
        self.triste_ate = Some(Instant::now() + Duration::from_secs(4));
        self.sujo = true;
    }

    pub fn fazer(&mut self, g: Graca) {
        self.acordar();
        self.graca = Some((g, Instant::now()));
        self.sujo = true;
    }

    /// Uma graça qualquer, para quem pediu.
    pub fn qualquer_graca(&mut self, tocando: bool) {
        let v = [Graca::Acenar, Graca::Pular, Graca::Varrer, Graca::Dancar];
        let g = if tocando { Graca::Dancar } else { v[(self.sorte() * 3.99) as usize] };
        self.fazer(g);
    }

    /// Uma música nova começou: logo mais ele dança.
    pub fn ouviu_musica(&mut self) {
        if self.dormiu.is_none() {
            self.graca_em = Instant::now() + Duration::from_millis(1500);
        }
    }

    fn acordar(&mut self) {
        if self.dormiu.take().is_some() {
            self.sono.ir(0.0);
            self.amassa.empurrar(-2.2);
            self.soltos.retain(|s| s.que != Que::Z);
            self.piscar_em = Instant::now() + Duration::from_millis(500);
        }
        self.graca_em = Instant::now() + Duration::from_secs(20);
        self.sujo = true;
    }

    /// Acordado, ele olha em volta umas vinte vezes por segundo. Dormindo, não gasta nada.
    pub fn precisa_batida(&self) -> bool {
        !self.escondido && (self.dormiu.is_none() || self.recado_ate.is_some() || self.modo == Modo::Conversa)
    }

    /// De segundo em segundo: hora de dormir, de acordar ou de fazer uma graça.
    pub fn pulso(&mut self, parado: Duration, ocupado: bool, est: &Estado) {
        if self.escondido {
            return;
        }
        if self.dormiu.is_some() {
            if parado < Duration::from_millis(1500) {
                self.acordar();
            }
            return;
        }
        let quieto = !ocupado && self.modo == Modo::Nada && self.pego.is_none();
        if parado > SONO && quieto && !est.midia.tocando {
            self.graca = Some((Graca::Bocejar, Instant::now()));
            self.dormiu = Some(Instant::now());
            self.sono.ir(1.0);
            self.sujo = true;
            return;
        }
        // com uma janela em cima ele fica quieto, para não chamar atenção de quem trabalha
        if est.cfg.faro_gracas && quieto && !self.coberto && Instant::now() >= self.graca_em {
            let g = match self.sorte() {
                _ if est.midia.tocando => Graca::Dancar,
                r if r < 0.42 => Graca::Olhar,
                r if r < 0.62 => Graca::Acenar,
                r if r < 0.80 => Graca::Varrer,
                r if r < 0.92 => Graca::Pular,
                _ => Graca::Dancar,
            };
            self.graca = Some((g, Instant::now()));
            let r = self.sorte();
            self.graca_em = Instant::now() + Duration::from_secs_f32(28.0 + 45.0 * r);
            self.sujo = true;
        }
    }

    /// O que passa com o tempo enquanto ele está acordado.
    pub fn batida(&mut self) {
        let agora = Instant::now();
        // os olhos seguem o mouse
        let (mx, my) = janela::mouse();
        let e = self.e.max(0.1);
        let (dx, dy) = (mx as f32 - self.x, my as f32 - (self.y + (ROSTO + DESCE * self.abaixa.v) * e));
        let d = dx.hypot(dy).max(1.0);
        let k = (d / (210.0 * e)).min(1.0) / d;
        let (ax, ay) = (dx * k, dy * k);
        if (ax - self.olhar.0.alvo).abs() > 0.03 || (ay - self.olhar.1.alvo).abs() > 0.03 {
            self.olhar.0.ir(ax);
            self.olhar.1.ir(ay);
            self.sujo = true;
        }
        if agora >= self.piscar_em {
            self.piscou = Some(agora);
            let r = self.sorte();
            // de vez em quando, duas seguidas
            self.piscar_em = agora + Duration::from_secs_f32(if r > 0.86 { 0.32 } else { 2.2 + 4.2 * r });
            self.sujo = true;
        }
        for h in [&mut self.feliz_ate, &mut self.triste_ate, &mut self.fala_ate] {
            if h.is_some_and(|t| t <= agora) {
                *h = None;
                self.sujo = true;
            }
        }
        if self.modo == Modo::Recado && self.recado_ate.is_some_and(|t| t <= agora) {
            // com o mouse em cima, ainda está sendo lido
            if self.mouse.is_none() {
                self.recado_ate = None;
                self.fechar();
            }
        }
        if self.modo == Modo::Conversa && self.teclado {
            self.sujo_balao = true;
        }
    }

    // ------------------------------------------------------------ quadro a quadro

    /// Avança e desenha. `na_ilha`: a conversa está aberta no painel da ilha. Devolve `true` enquanto
    /// houver movimento.
    pub fn quadro(&mut self, est: &Estado, ia: &mut Conversa, na_ilha: bool, tipos: &Tipos, mon: &Monitor, dt: f32) -> bool {
        if self.escondido {
            return false;
        }
        let agora = Instant::now();
        self.e = mon.escala * est.cfg.faro_tam;
        let e = self.e;
        if self.x.is_nan() || (self.pego.is_none() && !self.caindo) {
            (self.x, self.y) = Self::do_ajuste(&est.cfg, mon, e);
        }
        let mut mexe = self.cair(mon, dt);
        self.seguir_conversa(ia, na_ilha);

        // para onde cada coisa vai
        let pensa = ia.ocupado && !ia.falando() && ia.pedindo().is_none();
        let ergue = self.pego.as_ref().is_some_and(|p| p.andou) || self.caindo;
        self.feixe.ir(if pensa || matches!(self.graca, Some((Graca::Varrer, _))) { 1.0 } else { 0.0 });
        self.feliz.ir(if self.feliz_ate.is_some() { 1.0 } else { 0.0 });
        self.triste.ir(if self.triste_ate.is_some() { 1.0 } else { 0.0 });
        self.susto.ir(if ergue { 1.0 } else { 0.0 });
        self.acesa.ir(match () {
            _ if self.dormiu.is_some() => 0.04,
            _ if self.triste_ate.is_some() => 0.35,
            _ if pensa => 1.0,
            _ => 0.8,
        });
        let quer = match () {
            _ if ergue => (126.0, 126.0),
            _ if self.feliz_ate.is_some() => (128.0, 128.0),
            _ if ia.pedindo().is_some() => (0.0, 132.0),
            _ if self.triste_ate.is_some() => (-8.0, -8.0),
            _ => (0.0, 0.0),
        };
        self.bracos.0.ir(quer.0);
        self.bracos.1.ir(quer.1);
        let abaixa = est.cfg.faro_abaixa && self.coberto && self.no_chao(mon) && self.modo == Modo::Nada && !self.com_mouse && !ia.ocupado && self.feliz_ate.is_none();
        self.abaixa.ir(if abaixa { 1.0 } else { 0.0 });

        // o que se mexe com calma: não precisa de mais de trinta quadros por segundo
        let mut calmo = false;
        for s in [&mut self.sono, &mut self.feliz, &mut self.triste, &mut self.acesa, &mut self.feixe, &mut self.olhar.0, &mut self.olhar.1] {
            calmo |= s.passo(dt);
        }
        mexe |= self.susto.passo(dt);
        for m in [&mut self.amassa, &mut self.tomba, &mut self.abaixa, &mut self.bracos.0, &mut self.bracos.1] {
            mexe |= m.passo(dt);
        }
        if self.feixe.v > 0.0 {
            self.giro = (self.giro + dt * 2.35) % TAU;
            calmo = true;
        }
        if let Some((g, t)) = self.graca {
            calmo = true;
            mexe |= g == Graca::Pular;
            if t.elapsed().as_secs_f32() > g.dura() {
                self.graca = None;
            }
        }
        let pisca = self.piscou.map(|t| t.elapsed().as_secs_f32() / 0.19);
        match pisca {
            Some(t) if t >= 1.0 => (self.piscou, self.sujo) = (None, true),
            Some(_) => mexe = true,
            None => {}
        }
        let fala = ia.falando() || self.fala_ate.is_some();
        calmo |= fala;
        self.soltar(agora, est.midia.tocando);
        self.soltos.retain(|s| agora.saturating_duration_since(s.nasceu).as_secs_f32() < VIDA);
        calmo |= !self.soltos.is_empty();

        let espera = if ergue { 6 } else if mexe { 15 } else { 31 };
        let cedo = self.desenhou.elapsed() < Duration::from_millis(espera);
        if (self.sujo || mexe || calmo) && !cedo {
            (self.sujo, self.desenhou) = (false, agora);
            let p = self.pose(pisca, pensa, fala);
            self.desenhar(&p, est.acento, mon, tipos, agora);
        }
        let b = self.quadro_do_balao(est, ia, tipos, mon, dt);
        // com o desenho adiado, volta logo mais
        mexe || calmo || b || self.sujo
    }

    /// Solto perto do chão, ele cai e quica um pouco.
    fn cair(&mut self, mon: &Monitor, dt: f32) -> bool {
        if !self.caindo {
            return false;
        }
        let (chao, e) = (Self::chao(mon, self.e), self.e);
        self.vy += 2900.0 * e * dt;
        self.y += self.vy * dt;
        if self.y >= chao {
            self.y = chao;
            let batida = self.vy / e;
            self.amassa.empurrar((batida / 260.0).clamp(0.6, 4.2));
            self.vy = -self.vy * 0.32;
            if self.vy.abs() < 130.0 * e {
                (self.vy, self.caindo) = (0.0, false);
            }
        }
        self.sujo_balao = true;
        true
    }

    /// Quando a conversa não está aberta, a resposta e os pedidos de permissão aparecem em um recado.
    fn seguir_conversa(&mut self, ia: &Conversa, na_ilha: bool) {
        if self.modo == Modo::Conversa || na_ilha {
            if na_ilha && self.modo == Modo::Recado && self.acompanha {
                self.fechar();
            }
            // o que já foi lido na conversa não volta como recado
            self.acompanha = ia.ocupado;
            return;
        }
        if !self.acompanha {
            return;
        }
        let (texto, ate) = if let Some(p) = ia.pedindo() {
            (format!("{p} Clique para responder."), None)
        } else if ia.falando() || !ia.ocupado {
            let Some((_, t)) = ia.ultima() else { return };
            // tempo para ler tudo com calma
            let ler = Duration::from_millis((4500 + 55 * t.chars().count() as u64).min(18_000));
            (t, (!ia.ocupado).then(|| Instant::now() + ler))
        } else {
            return;
        };
        if !ia.ocupado {
            self.acompanha = false;
        }
        if self.recado != texto || self.modo != Modo::Recado || ate.is_some() {
            (self.recado, self.linhas, self.modo) = (texto, vec![], Modo::Recado);
            self.recado_ate = ate;
            self.sujo_balao = true;
        }
    }

    fn soltar(&mut self, agora: Instant, tocando: bool) {
        if agora < self.soltar_em {
            return;
        }
        let dorme_faz = self.dormiu.map(|t| t.elapsed().as_secs_f32());
        let (que, x, y, espera) = match (dorme_faz, self.graca) {
            // depois de um tempo os "z" param, e ele não gasta mais nada
            (Some(t), _) if (2.8..24.0).contains(&t) => (Que::Z, 21.0, -72.0, 1.25),
            (None, Some((Graca::Dancar, _))) => (Que::Nota, if self.n % 2 == 0 { -30.0 } else { 30.0 }, -66.0, if tocando { 0.5 } else { 0.62 }),
            _ => return,
        };
        self.sorte();
        self.soltos.push(Solto { que, nasceu: agora, x, y, n: self.n });
        self.soltar_em = agora + Duration::from_secs_f32(espera);
    }

    fn pose(&self, pisca: Option<f32>, pensa: bool, fala: bool) -> Pose {
        let t = self.nasceu.elapsed().as_secs_f32();
        let a = self.amassa.v.clamp(-0.3, 0.35);
        let mut p = Pose {
            estica: (1.0 + a * 0.7, 1.0 - a),
            tomba: self.tomba.v.clamp(-24.0, 24.0),
            olhar: (self.olhar.0.v, self.olhar.1.v),
            abre: pisca.map_or(1.0, |t| (2.0 * t.clamp(0.0, 1.0) - 1.0).abs()),
            sono: self.sono.v,
            feliz: self.feliz.v,
            triste: self.triste.v,
            susto: self.susto.v,
            riso: if self.com_mouse { 0.7 } else { 0.0 },
            bracos: (self.bracos.0.v, self.bracos.1.v),
            luz: self.acesa.v,
            clarao: (self.giro.sin().abs().powi(9)) * self.feixe.v,
            ..Default::default()
        };
        if self.triste_ate.is_some() {
            // a luz falha
            p.luz *= 0.55 + 0.45 * (t * 17.0).sin().max((t * 5.3).sin());
        }
        if pensa {
            // pensando, olha para cima e balança de leve
            p.olhar = (0.45 * (t * 1.3).sin(), -0.85);
            p.tomba += 1.6 * (t * 1.9).sin();
        } else if self.digitou.elapsed().as_millis() < 1300 && self.modo == Modo::Conversa {
            // lê o que está sendo escrito
            p.olhar = (self.lado_do_balao() * 0.95, 0.15);
        }
        if fala {
            p.boca = (0.22 + 0.5 * (t * 13.0).sin().abs() * (0.55 + 0.45 * (t * 3.1).sin())).clamp(0.0, 0.8);
        }
        if p.susto > 0.3 {
            p.boca = p.boca.max(0.42 * p.susto);
        }
        if p.sono > 0.5 {
            p.olhar = (0.0, 0.55);
            p.tomba += 3.0 * p.sono;
            p.bracos = (p.bracos.0 - 4.0 * p.sono, p.bracos.1 - 4.0 * p.sono);
        }
        if let Some((g, desde)) = self.graca {
            fazer_graca(g, desde.elapsed().as_secs_f32(), &mut p);
        }
        p
    }

    fn lado_do_balao(&self) -> f32 {
        // o balão fica do lado com mais espaço
        if self.a_direita {
            1.0
        } else {
            -1.0
        }
    }

    fn desenhar(&mut self, p: &Pose, acento: u32, mon: &Monitor, tipos: &Tipos, agora: Instant) {
        let e = self.e;
        let y = self.y + DESCE * e * self.abaixa.v;
        // refaz só o que mudou de jeito: os olhos seguem o mouse o tempo todo, e o resto quase nunca muda
        let jeito = |v: &[f32]| v.iter().map(|x| (x * 400.0).round() as i32).collect::<Vec<i32>>();

        let soltos = std::mem::take(&mut self.soltos);
        let palco = if soltos.is_empty() { PALCO } else { PALCO_CHEIO };
        let (lp, ap) = ((palco.0 * 2.0 * e).ceil() as i32, ((palco.1 + PISO) * e).ceil() as i32);
        // o salto fica no lugar da janela, e não no desenho: assim ela não precisa ser alta
        let (px, py) = ((self.x - palco.0 * e).round() as i32, (y - palco.1 * e - p.salto * e).round() as i32);
        let base = Transform::from_row(e, 0.0, 0.0, e, palco.0 * e, palco.1 * e);
        let q = Pose { salto: 0.0, ..*p };
        let corpo = jeito(&[e, palco.0, acento as f32 / 400.0, p.estica.0, p.estica.1, p.tomba, p.bracos.0, p.bracos.1, p.luz, p.clarao]);
        let cara = jeito(&[p.olhar.0, p.olhar.1, p.abre, p.sono, p.feliz, p.triste, p.susto, p.riso, p.boca]);
        let t = postura(base, &q);
        if corpo != self.era[0] || !soltos.is_empty() {
            let fundo = &mut self.fundo;
            self.corpo.quadro(px, py, lp, ap, |m| {
                let mut ui: Ui<A> = Ui::nova(m, e, 0.0, 0.0, None, tipos);
                desenhar_corpo(&mut ui, base, &q, acento);
                fundo.clear();
                fundo.extend_from_slice(ui.p.data_mut());
                rosto(&mut Lapis { ui: &mut ui, t }, &q);
                // o salto leva o corpo, mas não o que já saiu dele
                desenhar_soltos(&mut ui, base.pre_translate(0.0, p.salto), &soltos, agora);
            });
            // com as coisinhas por cima, o desenho não serve para o próximo
            self.era[0] = if soltos.is_empty() { corpo } else { vec![] };
        } else if cara != self.era[1] {
            let r = na_tela(AREA_DO_ROSTO, t);
            let fundo = &self.fundo;
            (self.corpo.x, self.corpo.y) = (px, py);
            self.corpo.retocar(r, |m| {
                let mut ui: Ui<A> = Ui::nova(m, e, 0.0, 0.0, None, tipos);
                let d = ui.p.data_mut();
                for y in r.top.max(0)..r.bottom.min(ap) {
                    let (a, b) = (((y * lp + r.left.max(0)) * 4) as usize, ((y * lp + r.right.min(lp)) * 4) as usize);
                    d[a..b].copy_from_slice(&fundo[a..b]);
                }
                rosto(&mut Lapis { ui: &mut ui, t }, &q);
            });
        } else if (self.corpo.x, self.corpo.y) != (px, py) {
            self.corpo.mover(px, py);
        }
        self.era[1] = cara;
        self.soltos = soltos;

        let meia = if self.feixe.v > 0.0 { CLARO_LARGO } else { CLARO.0 };
        let (ll, al) = ((meia * 2.0 * e).ceil() as i32, ((CLARO.1 + 8.0) * e).ceil() as i32);
        let chao = Self::chao(mon, e);
        let no_chao = self.caindo || chao - self.y < 3.0 * e;
        // a sombra fica no chão enquanto ele cai
        let altura = if self.caindo { (chao - self.y) / e } else { 0.0 };
        let q = Pose { salto: p.salto + altura, ..*p };
        let ly = if self.caindo { chao } else { y };
        let (lx, ly) = ((self.x - meia * e).round() as i32, (ly - CLARO.1 * e).round() as i32);
        let luz = jeito(&[e, meia, p.estica.0, p.estica.1, p.tomba, p.luz, q.salto, self.feixe.v, if self.feixe.v > 0.0 { self.giro } else { 0.0 }, no_chao as i32 as f32]);
        if luz != self.era[2] {
            let (feixe, giro) = (self.feixe.v, self.giro);
            let base = Transform::from_row(e, 0.0, 0.0, e, meia * e, CLARO.1 * e);
            self.luz.quadro(lx, ly, ll, al, |m| {
                let mut ui: Ui<A> = Ui::nova(m, e, 0.0, 0.0, None, tipos);
                desenhar_luz(&mut ui, base, &q, (feixe, giro), no_chao);
            });
            self.era[2] = luz;
        } else if (self.luz.x, self.luz.y) != (lx, ly) {
            self.luz.mover(lx, ly);
        }
        if !self.corpo.visivel() {
            self.luz.mostrar(true);
            self.corpo.mostrar(true);
            self.ordenar();
        }
    }

    /// O corpo na frente, para receber os cliques; depois o balão; e a luz atrás dos dois, para os
    /// fachos não passarem por cima do texto.
    fn ordenar(&self) {
        for (h, atras_de) in [(self.balao.h, self.corpo.h), (self.luz.h, self.balao.h)] {
            unsafe {
                let _ = SetWindowPos(h, Some(atras_de), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    // ------------------------------------------------------------ o balão

    fn quadro_do_balao(&mut self, est: &Estado, ia: &mut Conversa, tipos: &Tipos, mon: &Monitor, dt: f32) -> bool {
        self.abre.ir(if self.modo == Modo::Nada { 0.0 } else { 1.0 });
        let mut mexe = self.abre.passo(dt);
        if self.modo == Modo::Nada && self.abre.v < 0.02 {
            self.abre.saltar(0.0);
            self.balao.mostrar(false);
            (self.mouse, self.zonas) = (None, vec![]);
            return false;
        }
        let e = mon.escala * est.cfg.tamanho;
        self.eb = e;
        let (w, h) = match self.modo {
            Modo::Conversa => {
                ia.medir(tipos);
                mexe |= ia.passo(dt);
                self.tamanho = (LARG, ia.altura(est), true);
                (LARG, ia.altura(est))
            }
            Modo::Recado => {
                if self.linhas.is_empty() {
                    self.linhas = tipos.quebrar(&self.recado, 13.5, NORMAL, 262.0, 7);
                }
                let l = self.linhas.iter().map(|l| tipos.larg(l, 13.5, NORMAL)).fold(20.0, f32::max).min(268.0);
                self.tamanho = (l + 32.0, 18.5 * self.linhas.len() as f32 + 23.0, false);
                (self.tamanho.0, self.tamanho.1)
            }
            // fechando: continua como estava
            Modo::Nada => (self.tamanho.0, self.tamanho.1),
        };
        if !self.balao.visivel() {
            self.alt.saltar(h);
        }
        self.alt.ir(h);
        mexe |= self.alt.passo(dt);
        if !(mexe || self.sujo_balao) {
            return false;
        }
        self.sujo_balao = false;

        // ao lado do rosto, do lado com mais espaço
        let t = mon.livre;
        let f = self.e;
        let direita = self.x < (t.left + t.right) as f32 / 2.0;
        self.a_direita = direita;
        let lado = if direita { 1.0 } else { -1.0 };
        let ponta_x = self.x + lado * (27.0 * f + 4.0 * e);
        let ponta_y = self.y + (DESCE * self.abaixa.v + ROSTO) * f;
        let (bico, alt) = (10.0 * e, self.alt.v.max(20.0));
        let x0 = if direita { ponta_x + bico } else { ponta_x - bico - w * e };
        let x0 = x0.clamp(t.left as f32 + 8.0 * e, (t.right as f32 - 8.0 * e - w * e).max(t.left as f32 + 8.0 * e));
        // cresce para cima, a partir de um pouco abaixo do rosto
        let pe = (ponta_y + 30.0 * e).clamp(t.top as f32 + 8.0 * e + h * e, (t.bottom as f32 - 8.0 * e).max(t.top as f32 + 8.0 * e + h * e));
        let y0 = pe - alt * e;
        let margem = 40.0 * e;
        let anda = (1.0 - self.abre.v) * 10.0 * e * -lado;
        let (jx, jy) = ((x0 - margem + anda).round(), (y0 - margem).round());
        let na_tela = Ret::novo(margem, margem, w * e, alt * e);
        self.forma = na_tela.folga(1.0);
        // o conteúdo se apoia no tamanho final: a beirada de cima é que corre
        let zero = (margem, margem + (alt - h) * e);
        self.zero = zero;
        let bico_y = (ponta_y - jy).clamp(margem + 20.0 * e, margem + alt * e - 18.0 * e);
        let (lp, ap) = ((w * e + 2.0 * margem).ceil() as i32, (alt * e + 2.0 * margem).ceil() as i32);
        let vista = self.abre.v.clamp(0.0, 1.0);
        let conversa = self.tamanho.2;
        let recorta = (alt - h).abs() > 0.3;
        let pisca = self.teclado.then(|| self.digitou.elapsed().as_millis() % 1060 < 560);
        let relogio = self.nasceu.elapsed().as_secs_f32();
        let (mouse, linhas) = (self.mouse, std::mem::take(&mut self.linhas));
        let mut zonas = vec![];
        self.balao.alfa = vista;
        self.balao.quadro(jx as i32, jy as i32, lp, ap, |mut q| {
            let raio = if conversa { 26.0 } else { 19.0 };
            sombra(&mut q, na_tela, raio * e, 30.0 * e, 8.0 * e, 0.40);
            let mut ui: Ui<A> = Ui::nova(q, e, zero.0, zero.1, mouse, tipos);
            let r = Ret::novo(0.0, h - alt, w, alt);
            let preto = cor(0x000000, 1.0);
            ui.caixa(r, raio, preto);
            ui.contorno(r, raio, 1.0, branco(0.13));
            // o bico, por cima do contorno para não deixar um risco no meio
            let (bx, dir) = if lado > 0.0 { (margem, -1.0) } else { (margem + w * e, 1.0) };
            let bico_f = caminho(|b| {
                b.move_to(bx - dir * 1.6, bico_y - 9.0 * e);
                b.quad_to(bx + dir * 1.5 * e, bico_y - 3.5 * e, bx + dir * bico, bico_y + 1.0 * e);
                b.quad_to(bx + dir * 1.5 * e, bico_y + 4.5 * e, bx - dir * 1.6, bico_y + 8.0 * e);
                b.close();
            });
            if let Some(f) = bico_f {
                ui.forma(&f, Transform::identity(), preto);
            }
            if recorta {
                if let Some(f) = arredondado(na_tela, raio * e) {
                    ui.recorte = mascara(lp as u32, ap as u32, &f);
                }
            }
            match conversa {
                true => ia.desenhar(&mut ui, est, (w, h), pisca, relogio),
                false => {
                    for (i, l) in linhas.iter().enumerate() {
                        ui.texto(l, 16.0, 12.0 + 18.5 * (i as f32 + 0.5), 13.5, NORMAL, branco(0.96), 270.0);
                    }
                }
            }
            zonas = std::mem::take(&mut ui.zonas);
        });
        (self.linhas, self.zonas) = (linhas, zonas);
        if !self.balao.visivel() {
            self.balao.mostrar(true);
            self.ordenar();
        }
        mexe
    }

    pub fn janelas(&self) -> [HWND; 3] {
        [self.corpo.h, self.luz.h, self.balao.h]
    }

    /// Uma janela "sempre por cima" apareceu, ou alguém mandou minimizar tudo.
    pub fn para_cima(&self) {
        if self.escondido {
            return;
        }
        self.corpo.restaurar();
        self.ordenar();
        self.balao.restaurar();
    }

    /// Quanto custa um quadro de cada tipo, em milésimos de segundo: o corpo, só o rosto e a luz.
    #[cfg(feature = "demo")]
    pub fn medir_custo(&mut self, mon: &Monitor, tipos: &Tipos, acento: u32) -> [f64; 3] {
        let mut r = [0.0; 3];
        for (k, r) in r.iter_mut().enumerate() {
            let t = Instant::now();
            for i in 0..60 {
                let v = 0.002 * (i + 1) as f32 * 10.0;
                let p = match k {
                    0 => Pose { bracos: (v * 10.0, 0.0), ..Default::default() },
                    1 => Pose { olhar: (v.min(1.0), 0.0), ..Default::default() },
                    _ => Pose { luz: 0.7, ..Default::default() },
                };
                if k == 2 {
                    (self.feixe.v, self.giro) = (1.0, v);
                }
                self.desenhar(&p, acento, mon, tipos, Instant::now());
            }
            *r = t.elapsed().as_secs_f64() * 1000.0 / 60.0;
        }
        self.feixe.v = 0.0;
        r
    }

    /// Põe ele em uma situação, para as cenas de teste.
    #[cfg(feature = "demo")]
    pub fn cena(&mut self, n: u32) {
        let agora = Instant::now();
        let ha = |ms: u64| agora - Duration::from_millis(ms);
        (self.graca, self.dormiu, self.feliz_ate, self.triste_ate, self.fala_ate, self.pego) = (None, None, None, None, None, None);
        (self.modo, self.com_mouse, self.piscou) = (Modo::Nada, false, None);
        self.piscar_em = agora + Duration::from_secs(60);
        self.soltos.clear();
        self.sono.ir(0.0);
        self.olhar.0.ir(0.0);
        self.olhar.1.ir(0.0);
        let solto = |que, ms, x, y, n| Solto { que, nasceu: ha(ms), x, y, n };
        match n {
            1 => self.olhar = (Suave::nova(-0.95, 13.0), Suave::nova(-0.3, 13.0)),
            2 => self.graca = Some((Graca::Acenar, ha(100))),
            4 => self.fala_ate = Some(agora + Duration::from_secs(9)),
            5 => {
                self.dormiu = Some(ha(60_000));
                self.sono.ir(1.0);
                self.soltos = vec![solto(Que::Z, 300, 21.0, -72.0, 5), solto(Que::Z, 800, 21.0, -72.0, 9)];
            }
            6 => self.triste_ate = Some(agora + Duration::from_secs(9)),
            7 => self.pego = Some(Pego { dentro: (0.0, 0.0), inicio: (0, 0), andou: true }),
            8 => {
                self.graca = Some((Graca::Dancar, ha(300)));
                self.soltos = vec![solto(Que::Nota, 200, 30.0, -66.0, 5), solto(Que::Nota, 500, -30.0, -66.0, 8)];
            }
            9 => {
                self.alegrar(Que::Brilho);
                self.feliz_ate = Some(agora + Duration::from_secs(9));
            }
            10 => self.graca = Some((Graca::Bocejar, ha(300))),
            11 => self.alegrar(Que::Coracao),
            12..=15 => self.giro = [0.0, 0.7, 1.25, 1.55][n as usize - 12],
            16 => self.coberto = true,
            _ => {}
        }
        self.sujo = true;
    }

    #[cfg(feature = "demo")]
    pub fn salvar(&mut self, nome: &str) {
        self.corpo.salvar(&format!("{nome}_corpo.bgra"));
        self.luz.salvar(&format!("{nome}_luz.bgra"));
    }

    #[cfg(feature = "demo")]
    pub fn salvar_balao(&mut self, nome: &str) {
        self.balao.salvar(&format!("{nome}.bgra"));
    }
}

/// Como a graça mexe na pose, `t` segundos depois de começar.
fn fazer_graca(g: Graca, t: f32, p: &mut Pose) {
    let m = |a: f32, b: f32, f: f32| mistura(a, b, f);
    match g {
        Graca::Acenar => {
            let f = faixa(t, 0.0, 1.6, 0.28);
            p.bracos.1 = m(p.bracos.1, 126.0 + 24.0 * (t * 12.5).sin(), f);
            p.tomba -= 4.0 * f;
            p.riso = p.riso.max(f);
        }
        Graca::Olhar => {
            let f = faixa(t, 0.0, 2.6, 0.35);
            let x = -faixa(t, 0.25, 1.15, 0.25) + faixa(t, 1.35, 2.3, 0.3);
            p.olhar = (m(p.olhar.0, x, f), m(p.olhar.1, -0.12, f));
            p.tomba += 3.0 * x;
        }
        Graca::Pular => {
            let sobe = arco(t, 0.14, 0.60);
            p.salto = 21.0 * sobe;
            let agacha = faixa(t, 0.0, 0.10, 0.07) + 0.9 * faixa(t, 0.60, 0.66, 0.05);
            let voa = faixa(t, 0.15, 0.48, 0.08);
            let s = -0.13 * agacha + 0.08 * voa;
            p.estica = (p.estica.0 * (1.0 - 0.7 * s), p.estica.1 * (1.0 + s));
            let f = faixa(t, 0.10, 0.58, 0.10);
            p.bracos = (m(p.bracos.0, 120.0, f), m(p.bracos.1, 120.0, f));
            p.riso = p.riso.max(faixa(t, 0.0, 0.8, 0.1));
        }
        Graca::Bocejar => {
            let f = faixa(t, 0.15, 1.6, 0.42);
            p.boca = p.boca.max(f);
            p.abre = p.abre.min(1.0 - f);
            p.bracos = (m(p.bracos.0, 138.0, f), m(p.bracos.1, 130.0, f));
            p.estica = (p.estica.0 * (1.0 - 0.035 * f), p.estica.1 * (1.0 + 0.055 * f));
            p.olhar.1 = m(p.olhar.1, -0.7, f);
        }
        Graca::Varrer => {
            let f = faixa(t, 0.1, 2.4, 0.3);
            p.olhar = (m(p.olhar.0, (t * 2.35).cos(), f), m(p.olhar.1, -0.2, f));
            p.luz = m(p.luz, 1.0, f);
        }
        Graca::Dancar => {
            let f = faixa(t, 0.0, 6.0, 0.4);
            let ph = t * TAU * 0.95;
            p.tomba += 8.5 * ph.sin() * f;
            let s = -0.055 * (ph * 2.0).cos().max(0.0) * f;
            p.estica = (p.estica.0 * (1.0 - 0.7 * s), p.estica.1 * (1.0 + s));
            p.bracos = (m(p.bracos.0, 92.0 + 48.0 * ph.sin(), f), m(p.bracos.1, 92.0 - 48.0 * ph.sin(), f));
            p.riso = p.riso.max(f);
            p.feliz = p.feliz.max(if (t * 0.5).fract() > 0.62 { f } else { 0.0 });
            p.olhar = (m(p.olhar.0, 0.4 * ph.sin(), f), m(p.olhar.1, 0.0, f));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn gracas_comecam_e_terminam_na_pose_normal() {
        for g in [Graca::Acenar, Graca::Olhar, Graca::Pular, Graca::Bocejar, Graca::Varrer, Graca::Dancar] {
            for t in [0.0, g.dura()] {
                let mut p = Pose::default();
                fazer_graca(g, t, &mut p);
                let d = Pose::default();
                let perto = (p.tomba - d.tomba).abs() < 0.1 && p.salto < 0.1 && (p.estica.1 - 1.0).abs() < 0.01 && p.bracos.0.abs() < 1.0 && p.bracos.1.abs() < 1.0 && (p.abre - 1.0).abs() < 0.02 && p.boca < 0.02;
                assert!(perto, "{g:?} em {t}: {p:?}");
            }
        }
    }

    #[test]
    fn cabe_no_palco() {
        // braços esticados e o corpo inclinado não passam da janela
        for g in [Graca::Acenar, Graca::Olhar, Graca::Pular, Graca::Bocejar, Graca::Varrer, Graca::Dancar] {
            for i in 0..200 {
                let mut p = Pose::default();
                fazer_graca(g, g.dura() * i as f32 / 200.0, &mut p);
                let (s, c) = p.tomba.to_radians().sin_cos();
                for (lado, a) in [(-1.0f32, p.bracos.0), (1.0, p.bracos.1)] {
                    let (sa, ca) = (20.0 + a).to_radians().sin_cos();
                    let (x, y) = ((lado * 19.5 + lado * sa * 15.5) * p.estica.0, (-35.0 + ca * 15.5) * p.estica.1);
                    assert!((x * c - y * s).abs() + 5.0 < PALCO.0, "{g:?}");
                }
                let topo = -ALTO * p.estica.1;
                assert!(-topo * c + 4.0 < PALCO.1 && (topo * s).abs() + 4.0 < PALCO.0, "{g:?}");
            }
        }
    }
}
