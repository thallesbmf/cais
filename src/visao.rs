//! A visão geral, no Windows+Tab: as janelas saem de onde estão e se espalham pela tela, cada uma
//! viva e inteira, sem que uma cubra a outra, como no Mission Control do Mac. As minimizadas ficam em
//! uma fileira embaixo, e as outras áreas de trabalho, no alto. Digitar deixa só as que combinam.
//!
//! Quem desenha é o Windows, na placa de vídeo (veja `composicao`). Daqui sai só onde cada coisa fica.
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::anim::{degrau, mistura, Mola, Suave};
use crate::apps;
use crate::busca::simples;
use crate::composicao::{cartaz, papel, tela, Motor, Peca, Tablado, PASSO};
use crate::grafico::*;
use crate::icones::Ico;
use crate::janela::{self, Camada, Monitor};
use crate::janelas_abertas::moldura;
use crate::mesas::Mesa;
use crate::registro;
use crate::texto::*;
use crate::troca::{parte_visivel, Janela};
use crate::ui::*;

pub const CLASSE: PCWSTR = w!("CaisVisao");

/// Tudo em pontos: a escala da tela entra na hora de usar.
const RAIO: f32 = 10.0;
/// O anel em volta da janela marcada.
const ANEL: f32 = 3.5;
/// Quanto a sombra passa da janela, e quanto ela desce.
const SOMBRA: f32 = 58.0;
const DESCE: f32 = 12.0;
/// O nome de cada janela, embaixo dela.
const NOME: f32 = 30.0;
const VAO_NOME: f32 = 9.0;
const VAO: f32 = 42.0;
/// A fileira das minimizadas.
const MINI: (f32, f32) = (136.0, 86.0);
/// As áreas de trabalho, no alto.
const MESA: (f32, f32) = (152.0, 85.5);
const VAO_MESA: f32 = 18.0;
const BOLA: f32 = 44.0;
const BUSCA: (f32, f32) = (330.0, 34.0);
/// Daqui para baixo na tela fica livre para a ilha.
const ALTO: f32 = 50.0;

/// Quanto a dock ocupa de cada lado, em pixels.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Beiradas {
    pub esquerda: f32,
    pub direita: f32,
    pub pe: f32,
}

/// O que a pessoa pediu.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pedido {
    Nada,
    Trazer(HWND),
    Fechar(HWND),
    /// Quantas áreas de trabalho para a direita; negativo, para a esquerda.
    Andar(i32),
    CriarMesa,
    /// Fecha a área que está na tela; as janelas dela passam para a vizinha.
    FecharMesa,
}

/// O que está embaixo do mouse.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Alvo {
    Carta(usize),
    Bola(usize),
    Mesa(usize),
    MaisMesa,
    /// O "x" da área que está na tela: o Windows só deixa fechar essa.
    FimDaMesa,
}

// ------------------------------------------------------------------ onde cada janela fica

/// Espalha janelas por uma área, em linhas, com todas do maior tamanho que couber e sem que uma cubra
/// a outra. Quem está mais alto na tela fica nas linhas de cima, e quem está mais à esquerda, à
/// esquerda: cada uma vai parar perto de onde estava. `alto` é a altura da tela.
fn espalhar(js: &[Ret], area: Ret, vao: (f32, f32), alto: f32, maximo: f32) -> Vec<Ret> {
    let n = js.len();
    // uma janela pequena encolhe menos que uma grande, para não virar um selo
    let tam: Vec<(f32, f32)> = js
        .iter()
        .map(|r| {
            let k = mistura(1.5, 1.0, (r.h / alto).clamp(0.0, 1.0));
            (r.w.max(1.0) * k, r.h.max(1.0) * k)
        })
        .collect();
    let mut altos: Vec<usize> = (0..n).collect();
    altos.sort_by(|a, b| js[*a].cy().total_cmp(&js[*b].cy()));
    let soma: f32 = tam.iter().map(|t| t.0).sum();
    let (mut melhor, mut escala) = (vec![], 0.0);
    for k in 1..=n {
        let ideal = soma / k as f32;
        let mut linhas: Vec<Vec<usize>> = vec![vec![]];
        let mut larg = 0.0;
        for i in &altos {
            let w = tam[*i].0;
            // muda de linha quando ficar nesta a deixaria mais longe do tamanho ideal
            if larg > 0.0 && linhas.len() < k && larg + w > ideal && larg + w - ideal > (larg - ideal).abs() {
                linhas.push(vec![]);
                larg = 0.0;
            }
            if let Some(l) = linhas.last_mut() {
                l.push(*i);
            }
            larg += w;
        }
        let altura: f32 = linhas.iter().map(|l| l.iter().map(|i| tam[*i].1).fold(0.0, f32::max)).sum();
        let mut s = ((area.h - vao.1 * (linhas.len() - 1) as f32) / altura).min(maximo);
        for l in &linhas {
            s = s.min((area.w - vao.0 * (l.len() - 1) as f32) / l.iter().map(|i| tam[*i].0).sum::<f32>());
        }
        if s > escala * 1.001 {
            (melhor, escala) = (linhas, s);
        }
    }
    let mut r = vec![Ret::default(); n];
    let altura = |l: &[usize]| l.iter().map(|i| tam[*i].1 * escala).fold(0.0, f32::max);
    let total: f32 = melhor.iter().map(|l| altura(l)).sum::<f32>() + vao.1 * melhor.len().saturating_sub(1) as f32;
    let mut y = area.y + (area.h - total) / 2.0;
    for mut l in melhor {
        l.sort_by(|a, b| js[*a].cx().total_cmp(&js[*b].cx()));
        let larg: f32 = l.iter().map(|i| tam[*i].0 * escala).sum::<f32>() + vao.0 * (l.len() - 1) as f32;
        let (mut x, h) = (area.x + (area.w - larg) / 2.0, altura(&l));
        for i in l {
            let (w, a) = (tam[i].0 * escala, tam[i].1 * escala);
            r[i] = Ret::novo(x, y + (h - a) / 2.0, w, a);
            x += w + vao.0;
        }
        y += h + vao.1;
    }
    r
}

/// A mais perto para o lado pedido, saindo do meio de `de`.
fn vizinha(rs: &[(usize, Ret)], de: Ret, (dx, dy): (f32, f32)) -> Option<usize> {
    let dist = |r: &Ret| {
        let (x, y) = (r.cx() - de.cx(), r.cy() - de.cy());
        let (frente, lado) = (x * dx + y * dy, (x * dy).abs() + (y * dx).abs());
        // precisa estar mesmo para lá, e quem está alinhada ganha de quem está na diagonal
        (frente > 4.0).then_some(frente + lado * 2.4)
    };
    rs.iter().filter_map(|(i, r)| Some((*i, dist(r)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
}

/// Onde uma janela minimizada vai aparecer quando voltar.
fn volta_para(h: HWND, mon: &Monitor) -> RECT {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    match unsafe { GetWindowPlacement(h, &mut p) } {
        Ok(()) if !p.flags.contains(WPF_RESTORETOMAXIMIZED) => p.rcNormalPosition,
        _ => mon.livre,
    }
}

fn em_ret(r: RECT) -> Ret {
    Ret::novo(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}

// ------------------------------------------------------------------ a cena

struct Carta {
    h: HWND,
    /// Título e nome do app, do jeito que a busca compara.
    achar: String,
    minimizada: bool,
    /// Onde ela está de verdade, e o raio dos cantos lá.
    real: Ret,
    raio: f32,
    /// O tamanho da imagem, antes da matriz.
    tam: (f32, f32),
    grupo: IDCompositionVisual2,
    corpo: Peca,
    sombra: Peca,
    rotulo: Peca,
    larg_rotulo: f32,
    _cartaz: Option<Camada>,
    /// O meio e a largura dela agora, em pixels da tela.
    lugar: [Mola; 3],
    marca: Suave,
    alfa: Suave,
}

impl Carta {
    fn agora(&self) -> Ret {
        let [cx, cy, w] = self.lugar.map(|m| m.v);
        let h = w * self.tam.1 / self.tam.0;
        Ret::novo(cx - w / 2.0, cy - h / 2.0, w, h)
    }

    fn vai(&mut self, r: Ret, ja: bool) {
        for (m, v) in self.lugar.iter_mut().zip([r.cx(), r.cy(), r.w]) {
            m.ir(v);
            if ja {
                m.saltar(v);
            }
        }
    }

    fn clicavel(&self) -> bool {
        self.alfa.alvo > 0.5
    }
}

/// As áreas de trabalho no alto, com as janelas de cada uma em miniatura.
struct Faixa {
    mesas: Vec<Mesa>,
    atual: usize,
    tela: Camada,
    peca: Peca,
    /// O canto da faixa na tela, em pixels, e cada área e o botão de mais, em pontos, a partir dele.
    canto: (f32, f32),
    cels: Vec<Ret>,
    mais: Ret,
    minis: Vec<(Peca, f32, f32)>,
    sob: Option<Alvo>,
}

struct Cena {
    motor: Motor,
    mon: Monitor,
    acento: u32,
    fundo: Peca,
    corpos: IDCompositionVisual2,
    /// Da que está mais em cima na tela para a mais embaixo.
    cartas: Vec<Carta>,
    /// De trás para a frente, como foram postas da última vez.
    ordem: Vec<usize>,
    anel: Peca,
    /// Em qual carta o anel está pendurado.
    anel_em: Option<usize>,
    bola: Peca,
    bola_tela: Camada,
    bola_sob: bool,
    /// O botão de fechar fica do lado das bolinhas das janelas.
    direita: bool,
    campo: Peca,
    campo_tela: Camada,
    busca: String,
    faixa: Faixa,
    /// 0: cada janela no lugar dela; 1: todas espalhadas.
    voo: Mola,
    marcada: Option<usize>,
    /// O mouse parado não marca nada: só depois de ele andar.
    mouse: (i32, i32),
    andou: bool,
    apertada: Option<Alvo>,
    fechando: Option<Option<HWND>>,
    /// Quantos quadros o voo levou, em quanto tempo, e o mais demorado. Vai para o diário.
    conta: (u32, f32, f32),
    _telas: Vec<Camada>,
    tablado: Tablado,
}

fn mola(v: f32) -> Mola {
    Mola::nova(v, 230.0, 29.0)
}

impl Cena {
    #[allow(clippy::too_many_arguments)]
    fn nova(js: Vec<Janela>, (mesas, atual): (Vec<Mesa>, usize), outras: &[(usize, HWND)], vidro: Option<&Pixmap>, mon: &Monitor, acento: u32, direita: bool, b: Beiradas, tipos: &Tipos) -> Result<Cena> {
        let (t, e) = (mon.tudo, mon.escala);
        let (w, h) = (t.right - t.left, t.bottom - t.top);
        let motor = Motor::novo()?;
        let tablado = Tablado::novo(&motor, CLASSE, w!("Cais - janelas"), t)?;
        let inteira = |c: &Camada, lw: i32, lh: i32, tam: (f32, f32)| Peca::de_tela(&motor, tablado.h, c, RECT { left: 0, top: 0, right: lw, bottom: lh }, tam);

        // um pouco mais escuro nas pontas, onde ficam a ilha e a dock
        let luz = |f: f32| 0.60 - 0.16 * degrau(0.16, 0.0, f) - 0.14 * degrau(0.80, 1.0, f);
        let (parede, fundo) = papel(&motor, tablado.h, CLASSE, vidro, (w, h), luz)?;
        let tinta = tela(CLASSE, 8, 8, |mut p| p.fill(cor(acento, 1.0)))?;
        let anel = Peca::nova(&motor, tablado.h, tinta.h, RECT { left: 0, top: 0, right: 8, bottom: 8 }, (w as f32 + 40.0, h as f32 + 40.0), 0.0)?;
        let lado = (BOLA * e).ceil();
        let bola_tela = tela(CLASSE, lado as i32, lado as i32, |p| pintar_bola(p, e, false, tipos))?;
        let mut bola = inteira(&bola_tela, lado as i32, lado as i32, (lado, lado))?;
        bola.plana(0.0, 0.0, 1.0, 0.0)?;
        let (lb, ab) = ((BUSCA.0 * e).ceil(), (BUSCA.1 * e).ceil());
        let campo_tela = tela(CLASSE, lb as i32, ab as i32, |p| pintar_busca(p, e, "", acento, tipos))?;
        let campo = inteira(&campo_tela, lb as i32, ab as i32, (lb, ab))?;
        let faixa = Faixa::nova(&motor, &tablado, mesas, atual, outras, &js, vidro, mon, acento, tipos)?;

        let corpos = unsafe {
            let corpos = motor.comp.CreateVisual()?;
            let r = &tablado.raiz;
            r.AddVisual(&fundo.visual, false, None)?;
            r.AddVisual(&faixa.peca.visual, true, &fundo.visual)?;
            let mut antes = &faixa.peca.visual;
            for (m, ..) in &faixa.minis {
                r.AddVisual(&m.visual, true, antes)?;
                antes = &m.visual;
            }
            r.AddVisual(&campo.visual, true, antes)?;
            r.AddVisual(&corpos, true, &campo.visual)?;
            r.AddVisual(&bola.visual, true, &corpos)?;
            corpos
        };
        let mut cena = Cena {
            motor,
            mon: *mon,
            acento,
            fundo,
            corpos,
            cartas: vec![],
            ordem: vec![],
            anel,
            anel_em: None,
            bola,
            bola_tela,
            bola_sob: false,
            direita,
            campo,
            campo_tela,
            busca: String::new(),
            faixa,
            voo: Mola::nova(0.0, 230.0, 29.0).fina(),
            marcada: None,
            mouse: janela::mouse(),
            andou: false,
            apertada: None,
            fechando: None,
            conta: (0, 0.0, 0.0),
            _telas: vec![parede, tinta],
            tablado,
        };
        cena.montar(js, b, tipos)?;
        Ok(cena)
    }

    /// Cria as cartas, cada uma do tamanho em que vai ficar.
    fn montar(&mut self, js: Vec<Janela>, b: Beiradas, tipos: &Tipos) -> Result<()> {
        let e = self.mon.escala;
        let reais: Vec<(Ret, bool, Option<RECT>)> = js
            .iter()
            .map(|j| {
                let mini = unsafe { IsIconic(j.h) }.as_bool();
                let corte = if mini { None } else { parte_visivel(j.h) };
                (em_ret(if mini { volta_para(j.h, &self.mon) } else { moldura(j.h) }), corte.is_none(), corte)
            })
            .collect();
        let quais: Vec<usize> = (0..js.len()).collect();
        let lugares = lugares(&reais.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), &quais, &self.mon, self.faixa.mesas.len() > 1, b);

        // as sombras e os nomes de todas ficam em duas telas só, um embaixo do outro
        let m = SOMBRA * e;
        let sombras: Vec<(i32, i32)> = lugares.iter().map(|r| (((r.w + 2.0 * m) / PASSO as f32).ceil() as i32, ((r.h + 2.0 * m) / PASSO as f32).ceil() as i32)).collect();
        let nomes: Vec<f32> = lugares.iter().zip(&reais).map(|(r, x)| if x.1 { r.w + 14.0 * e } else { (r.w + (VAO - 8.0) * e).clamp(150.0 * e, 430.0 * e) }.ceil()).collect();
        let an = (NOME * e).ceil() as i32;
        let atlas = tela(CLASSE, sombras.iter().map(|s| s.0).max().unwrap_or(1), sombras.iter().map(|s| s.1).sum::<i32>().max(1), |mut p| {
            let mut y = 0;
            for s in &sombras {
                let (k, d) = (m / PASSO as f32, DESCE * e / PASSO as f32);
                let r = Ret::novo(k, y as f32 + k, s.0 as f32 - 2.0 * k, s.1 as f32 - 2.0 * k);
                sombra(&mut p, r, RAIO * e / PASSO as f32, k - d - 0.5, d, 0.62);
                y += s.1;
            }
        })?;
        let textos = tela(CLASSE, nomes.iter().fold(1.0, |a: f32, b| a.max(*b)) as i32, (an * js.len() as i32).max(1), |p| {
            let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
            for (i, j) in js.iter().enumerate() {
                pintar_nome(&mut ui, j, Ret::novo(0.0, (an * i as i32) as f32 / e, nomes[i] / e, NOME));
            }
        })?;

        let dona = self.tablado.h;
        let mut y = 0;
        for (i, j) in js.into_iter().enumerate() {
            let ((real, mini, corte), lugar, s) = (reais[i], lugares[i], sombras[i]);
            let tam = (lugar.w.round().max(2.0), lugar.h.round().max(2.0));
            // de uma minimizada não há imagem viva, e uma ou outra janela não deixa copiar a dela
            let viva = corte.and_then(|c| Peca::nova(&self.motor, dona, j.h, c, tam, RAIO * e).ok());
            let (corpo, cartaz) = match viva {
                Some(p) => (p, None),
                None => {
                    let c = cartaz(CLASSE, &j.nome, j.icone.as_ref(), tam, e, tipos)?;
                    (Peca::nova(&self.motor, dona, c.h, RECT { left: 0, top: 0, right: tam.0 as i32, bottom: tam.1 as i32 }, tam, RAIO * e)?, Some(c))
                }
            };
            let sombra = Peca::de_tela(&self.motor, dona, &atlas, RECT { left: 0, top: y, right: s.0, bottom: y + s.1 }, (tam.0 + 2.0 * m, tam.1 + 2.0 * m))?;
            y += s.1;
            let n = an * i as i32;
            let rotulo = Peca::de_tela(&self.motor, dona, &textos, RECT { left: 0, top: n, right: nomes[i] as i32, bottom: n + an }, (nomes[i], an as f32))?;
            let grupo = unsafe {
                let g = self.motor.comp.CreateVisual()?;
                g.AddVisual(&sombra.visual, false, None)?;
                g.AddVisual(&corpo.visual, true, &sombra.visual)?;
                g.AddVisual(&rotulo.visual, true, &corpo.visual)?;
                g
            };
            let mut c = Carta {
                h: j.h,
                achar: simples(&format!("{} {}", apps::titulo(j.h), j.nome)),
                minimizada: mini,
                real,
                raio: if unsafe { IsZoomed(j.h) }.as_bool() { 0.0 } else { 8.0 * e },
                tam,
                grupo,
                corpo,
                sombra,
                rotulo,
                larg_rotulo: nomes[i],
                _cartaz: cartaz,
                lugar: [mola(0.0); 3],
                marca: Suave::nova(0.0, 20.0),
                alfa: Suave::nova(if mini { 0.0 } else { 1.0 }, 14.0),
            };
            // as vivas saem de onde estão; as minimizadas sobem um pouco no lugar delas
            c.vai(if mini { Ret { y: lugar.y + 26.0 * e, ..lugar } } else { real }, true);
            c.vai(lugar, false);
            c.alfa.ir(1.0);
            self.cartas.push(c);
        }
        self._telas.extend([atlas, textos]);
        self.voo.ir(1.0);
        Ok(())
    }

    /// Dá um lugar novo às que combinam com a busca; as outras somem.
    fn arrumar(&mut self, beiradas: Beiradas) {
        let b = simples(self.busca.trim());
        let quais: Vec<usize> = (0..self.cartas.len()).filter(|i| b.split_whitespace().all(|p| self.cartas[*i].achar.contains(p))).collect();
        let reais: Vec<(Ret, bool)> = self.cartas.iter().map(|c| (c.real, c.minimizada)).collect();
        let lugares = lugares(&reais, &quais, &self.mon, self.faixa.mesas.len() > 1, beiradas);
        for (i, c) in self.cartas.iter_mut().enumerate() {
            let fica = quais.contains(&i);
            c.alfa.ir(if fica { 1.0 } else { 0.0 });
            if fica {
                c.vai(lugares[i], false);
            }
        }
        if !b.is_empty() {
            self.marcar(quais.first().copied());
        } else if self.marcada.is_some_and(|i| !quais.contains(&i)) {
            self.marcar(None);
        }
    }

    fn marcar(&mut self, i: Option<usize>) {
        self.marcada = i;
        for (n, c) in self.cartas.iter_mut().enumerate() {
            c.marca.ir(if Some(n) == i { 1.0 } else { 0.0 });
        }
    }

    /// O canto da bola de fechar de uma janela marcada, em pixels da tela.
    fn lugar_da_bola(&self, r: Ret) -> (f32, f32) {
        let (l, d) = (BOLA * self.mon.escala, 5.0 * self.mon.escala);
        (if self.direita { r.x + r.w - d } else { r.x + d } - l / 2.0, r.y + d - l / 2.0)
    }

    fn sob(&self, x: i32, y: i32) -> Option<Alvo> {
        let p = (x as f32, y as f32);
        // no começo do voo elas ainda estão umas em cima das outras
        if self.voo.v < 0.55 {
            return None;
        }
        if let Some(i) = self.marcada {
            let (bx, by) = self.lugar_da_bola(self.cartas[i].agora());
            if Ret::novo(bx, by, BOLA * self.mon.escala, BOLA * self.mon.escala).folga(-8.0 * self.mon.escala).tem(p) {
                return Some(Alvo::Bola(i));
            }
        }
        if let Some(i) = self.ordem.iter().rev().copied().find(|i| self.cartas[*i].clicavel() && self.cartas[*i].agora().tem(p)) {
            return Some(Alvo::Carta(i));
        }
        let e = self.mon.escala;
        let q = ((p.0 - self.faixa.canto.0) / e, (p.1 - self.faixa.canto.1) / e);
        let f = &self.faixa;
        if f.mais.tem(q) {
            return Some(Alvo::MaisMesa);
        }
        if f.cels.get(f.atual).is_some_and(|c| fim_da_mesa(*c).folga(2.0).tem(q)) {
            return Some(Alvo::FimDaMesa);
        }
        f.cels.iter().position(|c| c.tem(q)).map(Alvo::Mesa)
    }

    fn quadro(&mut self, dt: f32) -> Result<bool> {
        let e = self.mon.escala;
        let t = self.mon.tudo;
        let (ox, oy) = (t.left as f32, t.top as f32);
        let mut mexe = self.voo.passo(dt);
        if mexe && dt > 0.0 {
            let (n, soma, pior) = self.conta;
            self.conta = (n + 1, soma + dt, pior.max(dt));
        } else if self.conta.0 > 0 {
            self.contar();
        }
        let v = self.voo.v.clamp(0.0, 1.0);
        let fechando = self.fechando.is_some();
        // o fundo cobre a tela logo no começo do voo, para as janelas de verdade não aparecerem embaixo
        unsafe { self.fundo.grupo.SetOpacity2(degrau(0.0, 0.36, v))? };
        let tarde = if fechando { degrau(0.55, 1.0, v) } else { degrau(0.35, 1.0, v) };
        for c in &mut self.cartas {
            for m in &mut c.lugar {
                mexe |= m.passo(dt);
            }
            mexe |= c.marca.passo(dt) | c.alfa.passo(dt);
            let r = c.agora();
            // a marcada boia um pouco
            let s = r.w / c.tam.0 * (1.0 + 0.022 * c.marca.v);
            let (w, h) = (c.tam.0 * s, c.tam.1 * s);
            let (x, y) = (r.cx() - w / 2.0 - ox, r.cy() - h / 2.0 - oy);
            let a = c.alfa.v * if c.minimizada && fechando && self.fechando != Some(Some(c.h)) { degrau(0.2, 0.9, v) } else { 1.0 };
            c.corpo.recortar(c.tam.0, c.tam.1, mistura(c.raio, RAIO * e, v) / s)?;
            c.corpo.plana(x, y, s, a)?;
            let m = SOMBRA * e * s;
            c.sombra.plana(x - m, y - m + 3.0 * e * c.marca.v, s, a * degrau(0.1, 0.9, v))?;
            c.rotulo.plana((r.cx() - ox - c.larg_rotulo / 2.0).round(), (r.y + r.h - oy + (VAO_NOME + 3.0 * c.marca.v) * e).round(), 1.0, a * tarde)?;
        }
        if let Some(i) = self.marcada {
            if self.anel_em != Some(i) {
                self.pendurar_anel(Some(i))?;
            }
            let c = &self.cartas[i];
            let r = c.agora();
            let k = 1.0 + 0.022 * c.marca.v;
            let (w, h, b) = (r.w * k, r.h * k, ANEL * e);
            self.anel.recortar(w + 2.0 * b, h + 2.0 * b, RAIO * e + b)?;
            self.anel.plana(r.cx() - w / 2.0 - b - ox, r.cy() - h / 2.0 - b - oy, 1.0, c.marca.v * c.alfa.v * tarde)?;
            let (bx, by) = self.lugar_da_bola(Ret::novo(r.cx() - w / 2.0, r.cy() - h / 2.0, w, h));
            self.bola.plana((bx - ox).round(), (by - oy).round(), 1.0, c.marca.v * c.alfa.v * tarde)?;
        } else if self.anel_em.is_some() {
            self.pendurar_anel(None)?;
            self.bola.plana(0.0, 0.0, 1.0, 0.0)?;
        }
        // a busca e as áreas descem do alto
        let sobe = 22.0 * e * (1.0 - tarde);
        let lb = (BUSCA.0 * e).ceil();
        self.campo.plana(((t.right - t.left) as f32 / 2.0 - lb / 2.0).round(), (ALTO * e - sobe).round(), 1.0, tarde)?;
        let f = &mut self.faixa;
        f.peca.plana((f.canto.0 - ox).round(), (f.canto.1 - oy - sobe).round(), 1.0, tarde)?;
        for (p, x, y) in &mut f.minis {
            p.plana(*x - ox, *y - oy - sobe, 1.0, tarde)?;
        }
        // a de trás primeiro; por cima de todas, a escolhida
        let escolhida = self.fechando.flatten().and_then(|h| self.cartas.iter().position(|c| c.h == h));
        let mut ordem: Vec<usize> = (0..self.cartas.len()).rev().filter(|i| Some(*i) != escolhida).collect();
        ordem.extend(escolhida);
        unsafe {
            if ordem != self.ordem {
                self.corpos.RemoveAllVisuals()?;
                let mut antes: Option<&IDCompositionVisual> = None;
                for i in &ordem {
                    let g = &self.cartas[*i].grupo;
                    self.corpos.AddVisual(g, antes.is_some(), antes)?;
                    antes = Some(g);
                }
                self.ordem = ordem;
            }
            self.motor.comp.Commit()?;
        }
        Ok(mexe)
    }

    /// O anel é um só: vai para trás da janela marcada, na frente da sombra dela.
    fn pendurar_anel(&mut self, i: Option<usize>) -> Result<()> {
        unsafe {
            if let Some(c) = self.anel_em.take().and_then(|k| self.cartas.get(k)) {
                let _ = c.grupo.RemoveVisual(&self.anel.visual);
            }
            if let Some(c) = i.and_then(|k| self.cartas.get(k)) {
                c.grupo.AddVisual(&self.anel.visual, true, &c.sombra.visual)?;
                self.anel_em = i;
            }
        }
        Ok(())
    }

    fn contar(&mut self) {
        let (n, soma, pior) = std::mem::take(&mut self.conta);
        if n == 0 {
            return;
        }
        registro::detalhar(|| format!("visão geral: voo de {n} quadros em {:.0} ms, o mais demorado com {:.0} ms", soma * 1000.0, pior * 1000.0));
    }

    fn acabou(&self) -> bool {
        self.fechando.is_some() && self.voo.v < 0.004 && self.cartas.iter().all(|c| c.lugar.iter().all(|m| (m.v - m.alvo).abs() < 0.6))
    }
}

/// O lugar de cada janela da lista `quais`: as vivas no meio, as minimizadas em uma fileira embaixo.
fn lugares(js: &[(Ret, bool)], quais: &[usize], mon: &Monitor, tem_mesas: bool, b: Beiradas) -> Vec<Ret> {
    let (t, e) = (mon.tudo, mon.escala);
    let (tw, th) = ((t.right - t.left) as f32, (t.bottom - t.top) as f32);
    let mut r = vec![Ret::default(); js.len()];
    let vivas: Vec<usize> = quais.iter().copied().filter(|i| !js[*i].1).collect();
    let paradas: Vec<usize> = quais.iter().copied().filter(|i| js[*i].1).collect();
    let (esq, dir) = ((b.esquerda + 16.0 * e).max(58.0 * e), (b.direita + 16.0 * e).max(58.0 * e));
    let larg = tw - esq - dir;
    let topo = (ALTO + BUSCA.1 + 22.0 + if tem_mesas { MESA.1 + 44.0 } else { 0.0 }) * e;
    let nome = (VAO_NOME + NOME) * e;
    let mut base = th - b.pe - 14.0 * e;
    if !paradas.is_empty() && !vivas.is_empty() {
        // cabem todas: se forem muitas, encolhem
        let (n, v) = (paradas.len() as f32, 22.0 * e);
        let w = (MINI.0 * e).min((larg - v * (n - 1.0)) / n);
        let h = w * MINI.1 / MINI.0;
        let mut x = esq + (larg - w * n - v * (n - 1.0)) / 2.0;
        for i in paradas {
            r[i] = Ret::novo(t.left as f32 + x, t.top as f32 + base - nome - h, w, h);
            x += w + v;
        }
        base -= nome + MINI.1 * e + 20.0 * e;
    } else if !paradas.is_empty() {
        // só há minimizadas: elas ficam com o meio
        let js: Vec<Ret> = paradas.iter().map(|_| Ret::novo(0.0, 0.0, 420.0 * e, 264.0 * e)).collect();
        let area = Ret::novo(esq, topo, larg, base - nome - topo);
        for (i, q) in paradas.iter().zip(espalhar(&js, area, (VAO * e, nome + 24.0 * e), th, 0.7)) {
            r[*i] = Ret { x: q.x + t.left as f32, y: q.y + t.top as f32, ..q };
        }
    }
    let js: Vec<Ret> = vivas.iter().map(|i| js[*i].0).collect();
    let area = Ret::novo(esq, topo, larg, (base - nome - topo).max(80.0));
    for (i, q) in vivas.iter().zip(espalhar(&js, area, (VAO * e, nome + 24.0 * e), th, 0.8)) {
        r[*i] = Ret { x: q.x + t.left as f32, y: q.y + t.top as f32, ..q };
    }
    r
}

// ------------------------------------------------------------------ o que é pintado

fn pintar_nome(ui: &mut Ui<()>, j: &Janela, r: Ret) {
    let t = apps::titulo(j.h);
    let t = if t.is_empty() { &j.nome } else { &t };
    let (lado, vao) = (18.0, 7.0);
    let max = r.w - lado - vao - 4.0;
    let l = ui.tipos.linha(t, 13.0, MEDIO, max).larg;
    let x = r.cx() - (l + lado + vao) / 2.0;
    if let Some(i) = &j.icone {
        ui.imagem(i.para(lado * ui.e), Ret::novo(x, r.cy() - lado / 2.0, lado, lado), 0.0);
    }
    ui.texto(t, x + lado + vao, r.cy(), 13.0, MEDIO, branco(0.96), max);
}

fn pintar_bola(mut p: tiny_skia::PixmapMut, e: f32, sob: bool, tipos: &Tipos) {
    let c = BOLA / 2.0;
    sombra(&mut p, Ret::novo((c - 11.0) * e, (c - 11.0) * e, 22.0 * e, 22.0 * e), 11.0 * e, 8.0 * e, 2.0 * e, 0.45);
    let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
    ui.circulo(c, c, 11.5, branco(0.92));
    ui.circulo(c, c, 10.2, cor(if sob { 0xE0443E } else { 0xFF5F57 }, 1.0));
    ui.icone(Ico::Fechar, c, c, 11.5, cor(0x4A0A06, if sob { 1.0 } else { 0.85 }));
}

fn pintar_busca(p: tiny_skia::PixmapMut, e: f32, texto: &str, acento: u32, tipos: &Tipos) {
    let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
    let r = Ret::novo(0.0, 0.0, BUSCA.0, BUSCA.1);
    let vazio = texto.is_empty();
    ui.caixa(r, r.h / 2.0, branco(if vazio { 0.10 } else { 0.20 }));
    if vazio {
        let (t, l) = ("Digite para achar uma janela", 16.0 + 7.0);
        let lt = ui.tipos.linha(t, 12.5, NORMAL, r.w).larg;
        let x = r.cx() - (lt + l) / 2.0;
        ui.icone(Ico::Lupa, x + 8.0, r.cy(), 14.0, branco(0.62));
        ui.texto(t, x + l, r.cy(), 12.5, NORMAL, branco(0.66), r.w);
        return;
    }
    ui.icone(Ico::Lupa, 20.0, r.cy(), 15.0, branco(0.92));
    let l = ui.texto(texto, 36.0, r.cy(), 14.0, MEDIO, branco(1.0), r.w - 56.0);
    ui.caixa(Ret::novo(38.0 + l, r.cy() - 9.0, 1.8, 18.0), 0.9, cor(acento, 1.0));
}

/// O "x" que fecha a área que está na tela, no canto dela.
fn fim_da_mesa(c: Ret) -> Ret {
    Ret::novo(c.x + c.w - 21.0, c.y + 4.0, 17.0, 17.0)
}

impl Faixa {
    #[allow(clippy::too_many_arguments)]
    fn nova(motor: &Motor, tablado: &Tablado, mesas: Vec<Mesa>, atual: usize, outras: &[(usize, HWND)], js: &[Janela], vidro: Option<&Pixmap>, mon: &Monitor, acento: u32, tipos: &Tipos) -> Result<Faixa> {
        let (t, e) = (mon.tudo, mon.escala);
        let tw = (t.right - t.left) as f32;
        let n = mesas.len();
        // com uma área só, basta o botão de criar outra, no canto
        let (canto, cels, mais, tam) = if n < 2 {
            let mais = Ret::novo(0.0, 0.0, 118.0, 34.0);
            ((t.left as f32 + tw - (118.0 + 34.0) * e, t.top as f32 + ALTO * e), vec![], mais, (118.0, 34.0))
        } else {
            let w = MESA.0.min((tw / e - 200.0) / n as f32 - VAO_MESA);
            let h = w * MESA.1 / MESA.0;
            let cels: Vec<Ret> = (0..n).map(|i| Ret::novo(4.0 + (w + VAO_MESA) * i as f32, 4.0, w, h)).collect();
            let fim = 4.0 + (w + VAO_MESA) * n as f32;
            let tam = (fim + 44.0, h + 34.0);
            let x = t.left as f32 + (tw - (fim - VAO_MESA + 4.0) * e) / 2.0;
            ((x, t.top as f32 + (ALTO + BUSCA.1 + 14.0) * e), cels, Ret::novo(fim, 4.0 + h / 2.0 - 18.0, 36.0, 36.0), tam)
        };
        let (lw, lh) = ((tam.0 * e).ceil(), (tam.1 * e).ceil());
        let mut f_tela = tela(CLASSE, lw as i32, lh as i32, |_| {})?;
        pintar_faixa(&mut f_tela, &mesas, atual, &cels, mais, None, vidro, acento, e, tipos);
        let peca = Peca::de_tela(motor, tablado.h, &f_tela, RECT { left: 0, top: 0, right: lw as i32, bottom: lh as i32 }, (lw, lh))?;
        // as janelas de cada área, de baixo para cima
        let mut minis = vec![];
        let minhas = js.iter().filter(|j| !unsafe { IsIconic(j.h) }.as_bool()).map(|j| (atual, j.h));
        let todas: Vec<(usize, HWND)> = if n < 2 { vec![] } else { minhas.chain(outras.iter().copied().filter(|o| !unsafe { IsIconic(o.1) }.as_bool())).collect() };
        for (k, h) in todas.into_iter().rev() {
            let (Some(c), Some(corte)) = (cels.get(k), parte_visivel(h)) else { continue };
            let (r, z) = (em_ret(moldura(h)), c.w * e / tw);
            let m = (r.w * z, r.h * z);
            // o que passa da área fica de fora
            let (x, y) = (canto.0 + c.x * e + (r.x - t.left as f32) * z, canto.1 + c.y * e + (r.y - t.top as f32) * z);
            let cabe = Ret::novo(canto.0 + c.x * e - 1.0, canto.1 + c.y * e - 1.0, c.w * e + 2.0, c.h * e + 2.0);
            if m.0 < 3.0 || m.1 < 3.0 || !cabe.tem((x, y)) || !cabe.tem((x + m.0 - 0.5, y + m.1 - 0.5)) {
                continue;
            }
            if let Ok(p) = Peca::nova(motor, tablado.h, h, corte, m, 2.5 * e) {
                minis.push((p, x, y));
            }
        }
        Ok(Faixa { mesas, atual, tela: f_tela, peca, canto, cels, mais, minis, sob: None })
    }
}

#[allow(clippy::too_many_arguments)]
fn pintar_faixa(c: &mut Camada, mesas: &[Mesa], atual: usize, cels: &[Ret], mais: Ret, sob: Option<Alvo>, vidro: Option<&Pixmap>, acento: u32, e: f32, tipos: &Tipos) {
    let q = cels.first().map_or((mais.w, mais.h), |c| (mais.x + 44.0, c.h + 34.0));
    c.quadro(0, 0, (q.0 * e).ceil() as i32, (q.1 * e).ceil() as i32, |p| {
        let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
        for (i, r) in cels.iter().enumerate() {
            match vidro {
                Some(v) => ui.imagem(v, *r, 8.0),
                None => ui.caixa(*r, 8.0, cor(0x3A3E4A, 1.0)),
            }
            let marcada = sob == Some(Alvo::Mesa(i));
            if i == atual {
                ui.contorno(r.folga(3.0), 11.0, 2.4 * e, cor(acento, 1.0));
            } else {
                ui.contorno(*r, 8.0, 1.0 * e, branco(if marcada { 0.9 } else { 0.28 }));
            }
            if i == atual && (marcada || sob == Some(Alvo::FimDaMesa)) {
                let b = fim_da_mesa(*r);
                ui.circulo(b.cx(), b.cy(), b.w / 2.0, branco(0.92));
                ui.circulo(b.cx(), b.cy(), b.w / 2.0 - 1.2, cor(if sob == Some(Alvo::FimDaMesa) { 0xE0443E } else { 0x55585F }, 1.0));
                ui.icone(Ico::Fechar, b.cx(), b.cy(), 9.0, branco(1.0));
            }
            ui.texto_meio(&mesas[i].nome, r.cx(), r.y + r.h + 16.0, 12.5, if i == atual { FORTE } else { MEDIO }, branco(if i == atual || marcada { 1.0 } else { 0.76 }), r.w);
        }
        let s = sob == Some(Alvo::MaisMesa);
        ui.caixa(mais, mais.h / 2.0, branco(if s { 0.28 } else { 0.13 }));
        if cels.is_empty() {
            ui.icone(Ico::Mais, 21.0, mais.cy(), 13.0, branco(0.9));
            ui.texto("Nova área", 34.0, mais.cy(), 12.5, MEDIO, branco(0.9), 90.0);
        } else {
            ui.icone(Ico::Mais, mais.cx(), mais.cy(), 16.0, branco(0.92));
        }
    });
}

// ------------------------------------------------------------------ a visão

pub struct Visao {
    cena: Option<Cena>,
    /// Quem tinha o teclado antes.
    antes: Option<HWND>,
    beiradas: Beiradas,
    vidro: Option<Arc<Pixmap>>,
    /// Uma janela a que se pediu para fechar, e quando.
    pedi: Option<(HWND, Instant)>,
}

impl Visao {
    pub fn nova() -> Visao {
        Visao { cena: None, antes: None, beiradas: Beiradas::default(), vidro: None, pedi: None }
    }

    /// Aberta de verdade: não conta a volta das janelas ao lugar.
    pub fn aberta(&self) -> bool {
        self.cena.as_ref().is_some_and(|c| c.fechando.is_none())
    }

    pub fn na_tela(&self) -> bool {
        self.cena.is_some()
    }

    pub fn e_minha(&self, h: HWND) -> bool {
        self.cena.as_ref().is_some_and(|c| c.tablado.h == h)
    }

    /// A janela com o anel em volta.
    pub fn marcada(&self) -> Option<HWND> {
        self.cena.as_ref().filter(|c| c.fechando.is_none()).and_then(|c| Some(c.cartas.get(c.marcada?)?.h))
    }

    /// `js` vem na ordem em que elas estão na tela, da de cima para a de baixo.
    #[allow(clippy::too_many_arguments)]
    pub fn abrir(&mut self, js: Vec<Janela>, mesas: (Vec<Mesa>, usize), outras: &[(usize, HWND)], vidro: Option<Arc<Pixmap>>, mon: &Monitor, acento: u32, direita: bool, b: Beiradas, tipos: &Tipos) -> Result<()> {
        let mut c = Cena::nova(js, mesas, outras, vidro.as_deref(), mon, acento, direita, b, tipos)?;
        c.quadro(0.0)?;
        c.tablado.mostrar();
        (self.beiradas, self.vidro, self.pedi) = (b, vidro, None);
        janela::tomar_teclado(c.tablado.h, &mut self.antes, true);
        self.cena = Some(c);
        Ok(())
    }

    /// Cada janela volta para o lugar, com a escolhida por cima. Quem traz ela para a frente é quem
    /// chamou.
    pub fn fechar(&mut self, escolhida: Option<HWND>) {
        let Some(c) = self.cena.as_mut().filter(|c| c.fechando.is_none()) else { return };
        c.fechando = Some(escolhida);
        for k in &mut c.cartas {
            if escolhida == Some(k.h) {
                k.alfa.ir(1.0);
            }
            if !k.minimizada && unsafe { IsWindow(Some(k.h)).as_bool() && !IsIconic(k.h).as_bool() } {
                k.real = em_ret(moldura(k.h));
            }
            if !k.minimizada || escolhida == Some(k.h) {
                let r = k.real;
                k.vai(r, k.alfa.v < 0.05);
            }
        }
        c.marcar(None);
        c.voo.ir(0.0);
        match escolhida {
            Some(_) => janela::soltar_teclado(c.tablado.h, &mut self.antes),
            None => _ = janela::tomar_teclado(c.tablado.h, &mut self.antes, false),
        }
    }

    /// Some na hora, sem voo.
    pub fn largar(&mut self) {
        if let Some(c) = self.cena.take() {
            janela::soltar_teclado(c.tablado.h, &mut self.antes);
        }
        self.vidro = None;
    }

    // -------------------------------------------------------- mouse e teclado

    pub fn moveu(&mut self, tipos: &Tipos) {
        let Some(c) = self.cena.as_mut().filter(|c| c.fechando.is_none()) else { return };
        let (x, y) = janela::mouse();
        if !c.andou && (x - c.mouse.0).abs().max((y - c.mouse.1).abs()) < 4 {
            return;
        }
        c.andou = true;
        let a = c.sob(x, y);
        if let Some(Alvo::Carta(i) | Alvo::Bola(i)) = a {
            if c.marcada != Some(i) {
                c.marcar(Some(i));
            }
        } else if c.busca.is_empty() && c.voo.v > 0.55 && c.marcada.is_some() {
            c.marcar(None);
        }
        let na_bola = matches!(a, Some(Alvo::Bola(_)));
        let e = c.mon.escala;
        if na_bola != c.bola_sob {
            c.bola_sob = na_bola;
            let l = (BOLA * e).ceil() as i32;
            c.bola_tela.quadro(0, 0, l, l, |p| pintar_bola(p, e, na_bola, tipos));
        }
        let f = a.filter(|a| matches!(a, Alvo::Mesa(_) | Alvo::MaisMesa | Alvo::FimDaMesa));
        if f != c.faixa.sob {
            let x = &mut c.faixa;
            x.sob = f;
            pintar_faixa(&mut x.tela, &x.mesas, x.atual, &x.cels, x.mais, f, self.vidro.as_deref(), c.acento, e, tipos);
        }
    }

    pub fn baixo(&mut self) {
        if let Some(c) = &mut self.cena {
            let (x, y) = janela::mouse();
            c.apertada = c.sob(x, y);
        }
    }

    pub fn cima(&mut self) -> Pedido {
        let Some(c) = self.cena.as_mut().filter(|c| c.fechando.is_none()) else { return Pedido::Nada };
        let (x, y) = janela::mouse();
        let (antes, a) = (c.apertada.take(), c.sob(x, y));
        match a {
            _ if a != antes => Pedido::Nada,
            Some(Alvo::Carta(i)) => Pedido::Trazer(c.cartas[i].h),
            Some(Alvo::Bola(i)) => self.pedir_para_fechar(i),
            Some(Alvo::Mesa(i)) if i == c.faixa.atual => {
                self.fechar(None);
                Pedido::Nada
            }
            Some(Alvo::Mesa(i)) => Pedido::Andar(i as i32 - c.faixa.atual as i32),
            Some(Alvo::MaisMesa) => Pedido::CriarMesa,
            Some(Alvo::FimDaMesa) => Pedido::FecharMesa,
            // em volta das janelas não há nada: volta tudo como estava
            None if c.voo.v > 0.55 => {
                self.fechar(None);
                Pedido::Nada
            }
            None => Pedido::Nada,
        }
    }

    /// O botão do meio fecha a janela que está embaixo dele.
    pub fn meio(&mut self) -> Pedido {
        let (x, y) = janela::mouse();
        match self.cena.as_ref().filter(|c| c.fechando.is_none()).and_then(|c| c.sob(x, y)) {
            Some(Alvo::Carta(i) | Alvo::Bola(i)) => self.pedir_para_fechar(i),
            _ => Pedido::Nada,
        }
    }

    fn pedir_para_fechar(&mut self, i: usize) -> Pedido {
        let Some(h) = self.cena.as_ref().and_then(|c| c.cartas.get(i)).map(|c| c.h) else { return Pedido::Nada };
        self.pedi = Some((h, Instant::now()));
        Pedido::Fechar(h)
    }

    pub fn tecla(&mut self, k: VIRTUAL_KEY, tipos: &Tipos) -> Pedido {
        let Some(c) = self.cena.as_mut().filter(|c| c.fechando.is_none()) else { return Pedido::Nada };
        let vistas: Vec<(usize, Ret)> = c.cartas.iter().enumerate().filter(|(_, k)| k.clicavel()).map(|(i, k)| (i, Ret::novo(k.lugar[0].alvo, k.lugar[1].alvo, 0.0, 0.0))).collect();
        let lado = match k {
            VK_LEFT => (-1.0, 0.0),
            VK_RIGHT => (1.0, 0.0),
            VK_UP => (0.0, -1.0),
            VK_DOWN => (0.0, 1.0),
            _ => (0.0, 0.0),
        };
        match k {
            VK_ESCAPE if !c.busca.is_empty() => {
                c.busca.clear();
                self.buscou(tipos);
            }
            VK_ESCAPE => self.fechar(None),
            VK_BACK if c.busca.pop().is_some() => self.buscou(tipos),
            VK_RETURN => {
                if let Some(h) = self.marcada() {
                    return Pedido::Trazer(h);
                }
            }
            VK_DELETE => {
                if let Some(i) = c.marcada {
                    return self.pedir_para_fechar(i);
                }
            }
            VK_TAB if !vistas.is_empty() => {
                let n = vistas.len();
                let k = vistas.iter().position(|v| Some(v.0) == c.marcada);
                let volta = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                // a primeira é a que já está na frente: começa pela anterior, como no Alt+Tab
                let novo = match (k, volta) {
                    (None, false) => 1 % n,
                    (None, true) => n - 1,
                    (Some(k), false) => (k + 1) % n,
                    (Some(k), true) => (k + n - 1) % n,
                };
                c.marcar(Some(vistas[novo].0));
            }
            _ if lado != (0.0, 0.0) => {
                let novo = match c.marcada.and_then(|m| vistas.iter().find(|v| v.0 == m)) {
                    Some(de) => vizinha(&vistas, de.1, lado),
                    None => vistas.first().map(|v| v.0),
                };
                if let Some(i) = novo {
                    c.marcar(Some(i));
                }
            }
            _ => {}
        }
        Pedido::Nada
    }

    pub fn letra(&mut self, l: char, tipos: &Tipos) {
        if let Some(c) = self.cena.as_mut().filter(|c| c.fechando.is_none() && c.busca.chars().count() < 40) {
            if l != ' ' || !c.busca.is_empty() {
                c.busca.push(l);
                self.buscou(tipos);
            }
        }
    }

    fn buscou(&mut self, tipos: &Tipos) {
        let Some(c) = &mut self.cena else { return };
        let (e, a) = (c.mon.escala, c.acento);
        c.campo_tela.quadro(0, 0, (BUSCA.0 * e).ceil() as i32, (BUSCA.1 * e).ceil() as i32, |p| pintar_busca(p, e, &c.busca, a, tipos));
        c.arrumar(self.beiradas);
    }

    // -------------------------------------------------------- o tempo passando

    /// Chamada 20 vezes por segundo enquanto está aberta. Devolve uma janela a que se pediu para fechar
    /// e que continua ali: ela está perguntando algo ("Salvar antes de sair?"), e a pergunta fica
    /// embaixo da visão, onde ninguém a veria.
    pub fn batida(&mut self) -> Option<HWND> {
        let c = self.cena.as_mut().filter(|c| c.fechando.is_none())?;
        let some = |k: &Carta| unsafe { !IsWindow(Some(k.h)).as_bool() || !IsWindowVisible(k.h).as_bool() };
        if c.cartas.iter().any(some) {
            let marcada = c.marcada.map(|i| c.cartas[i].h);
            let _ = c.pendurar_anel(None);
            unsafe {
                let _ = c.corpos.RemoveAllVisuals();
            }
            c.ordem.clear();
            c.cartas.retain(|k| !some(k));
            c.apertada = None;
            c.marcada = None;
            c.arrumar(self.beiradas);
            if let Some(i) = c.cartas.iter().position(|k| Some(k.h) == marcada) {
                c.marcar(Some(i));
            }
        }
        let (h, quando) = self.pedi?;
        if !c.cartas.iter().any(|k| k.h == h) {
            self.pedi = None;
            return None;
        }
        // quem abre uma janela de pergunta trava a principal; quem pergunta por dentro só demora
        let trancada = !unsafe { IsWindowEnabled(h) }.as_bool();
        let espera = Duration::from_millis(if trancada { 300 } else { 1500 });
        (quando.elapsed() > espera).then_some(h).inspect(|_| self.pedi = None)
    }

    pub fn quadro(&mut self, dt: f32) -> bool {
        let Some(c) = &mut self.cena else { return false };
        let r = c.quadro(dt);
        if let Err(e) = &r {
            crate::log!("visão geral: {e}");
        }
        if r.is_err() || c.acabou() {
            c.contar();
            self.largar();
            return false;
        }
        r.unwrap_or(false) || self.cena.as_ref().is_some_and(|c| c.fechando.is_some())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cruza(a: Ret, b: Ret) -> bool {
        a.x < b.x + b.w - 0.01 && b.x < a.x + a.w - 0.01 && a.y < b.y + b.h - 0.01 && b.y < a.y + a.h - 0.01
    }

    #[test]
    fn espalhadas_sem_se_cobrir() {
        let area = Ret::novo(58.0, 106.0, 1804.0, 780.0);
        let cheia = Ret::novo(0.0, 0.0, 1920.0, 1040.0);
        let janelas = [cheia, Ret::novo(100.0, 80.0, 900.0, 600.0), cheia, Ret::novo(1200.0, 500.0, 420.0, 300.0), Ret::novo(0.0, 0.0, 960.0, 1040.0), Ret::novo(300.0, 700.0, 1400.0, 260.0), cheia];
        for n in 0..=janelas.len() {
            let r = espalhar(&janelas[..n], area, (42.0, 60.0), 1080.0, 0.8);
            assert_eq!(r.len(), n);
            for (i, a) in r.iter().enumerate() {
                assert!(a.x >= area.x - 0.5 && a.y >= area.y - 0.5 && a.x + a.w <= area.x + area.w + 0.5 && a.y + a.h <= area.y + area.h + 0.5, "{n} janelas, a {i} saiu da área: {a:?}");
                assert!((a.w / a.h - janelas[i].w / janelas[i].h).abs() < 0.01, "a {i} entortou");
                assert!(r[..i].iter().all(|b| !cruza(*a, *b)), "{n} janelas, a {i} cobre outra");
            }
        }
        // muitas também cabem
        let r = espalhar(&[cheia; 24], area, (42.0, 60.0), 1080.0, 0.8);
        assert!(r.iter().all(|a| a.w > 180.0) && (1..24).all(|i| r[..i].iter().all(|b| !cruza(r[i], *b))));
    }

    #[test]
    fn perto_de_onde_estavam() {
        let area = Ret::novo(0.0, 0.0, 1800.0, 800.0);
        // duas lado a lado continuam na mesma ordem, e quem está em cima fica em cima
        let r = espalhar(&[Ret::novo(1000.0, 100.0, 800.0, 800.0), Ret::novo(50.0, 100.0, 800.0, 800.0)], area, (40.0, 60.0), 1080.0, 0.8);
        assert!(r[1].x < r[0].x);
        let v = [Ret::novo(500.0, 700.0, 900.0, 300.0), Ret::novo(500.0, 0.0, 900.0, 300.0), Ret::novo(500.0, 350.0, 900.0, 300.0)];
        let r = espalhar(&v, area, (40.0, 60.0), 1080.0, 0.8);
        assert!(r[1].y <= r[2].y && r[2].y <= r[0].y);
        // uma sozinha fica no meio, sem encher a tela
        let r = espalhar(&[Ret::novo(0.0, 0.0, 1920.0, 1080.0)], area, (40.0, 60.0), 1080.0, 0.8);
        assert!((r[0].cx() - 900.0).abs() < 0.5 && (r[0].cy() - 400.0).abs() < 0.5 && r[0].h <= 800.0);
    }

    #[test]
    fn setas_vao_para_a_vizinha() {
        let p = |x: f32, y: f32| Ret::novo(x, y, 0.0, 0.0);
        let v = [(0, p(100.0, 100.0)), (1, p(500.0, 100.0)), (2, p(900.0, 110.0)), (3, p(300.0, 500.0)), (4, p(620.0, 500.0))];
        assert_eq!(vizinha(&v, v[0].1, (1.0, 0.0)), Some(1));
        assert_eq!(vizinha(&v, v[2].1, (-1.0, 0.0)), Some(1));
        assert_eq!(vizinha(&v, v[0].1, (0.0, 1.0)), Some(3));
        assert_eq!(vizinha(&v, v[4].1, (0.0, -1.0)), Some(1));
        assert_eq!(vizinha(&v, v[0].1, (-1.0, 0.0)), None);
    }
}
