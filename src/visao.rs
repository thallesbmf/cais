//! A visão geral, no Windows+Tab: as janelas saem de onde estão e se espalham pela tela, cada uma
//! viva e inteira, sem que uma cubra a outra, como no Mission Control do Mac. As minimizadas ficam em
//! uma fileira embaixo, e as outras áreas de trabalho, no alto. Digitar deixa só as que combinam, e
//! arrastar uma janela até uma área a leva para lá.
//!
//! Quem desenha é o Windows, na placa de vídeo (veja `composicao`). Daqui sai só onde cada coisa fica.
use std::rc::Rc;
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
use crate::composicao::{cartaz, papel, pintar_cartaz, tela, Motor, Peca, Tablado, PASSO};
use crate::grafico::*;
use crate::icones::Ico;
use crate::imagens::Icone;
use crate::janela::{self, Camada, Monitor};
use crate::janelas_abertas::{escondida_pelo_sistema, moldura};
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
    /// Fecha esta área; as janelas dela passam para a vizinha.
    FecharMesa(GUID),
    /// Leva uma janela para esta área ou, sem nenhuma, para uma nova.
    Levar(HWND, Option<GUID>),
}

/// O que está embaixo do mouse.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Alvo {
    Carta(usize),
    Bola(usize),
    Mesa(usize),
    MaisMesa,
    /// O "x" no canto de uma área.
    FimDaMesa(usize),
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
    nome: String,
    icone: Option<Arc<Icone>>,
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
    /// A linha do nome dela na tela dos nomes.
    linha: usize,
    cartaz: Option<Camada>,
    /// O meio e a largura dela agora, em pixels da tela.
    lugar: [Mola; 3],
    marca: Suave,
    alfa: Suave,
    /// 1: na mão, ou a caminho de outra área.
    solta: Suave,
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

    /// Para onde ela vai, ou onde já está.
    fn casa(&self) -> Ret {
        let [cx, cy, w] = self.lugar.map(|m| m.alvo);
        let h = w * self.tam.1 / self.tam.0;
        Ret::novo(cx - w / 2.0, cy - h / 2.0, w, h)
    }

    fn clicavel(&self) -> bool {
        self.alfa.alvo > 0.5 && self.solta.alvo < 0.5
    }
}

/// Uma janela em miniatura, dentro da área dela.
struct Mini {
    h: HWND,
    area: usize,
    peca: Peca,
    /// A mesma janela em uma imagem maior, que aguenta crescer na mão, e quantas vezes maior.
    grande: Option<(Peca, f32)>,
    casa: Ret,
    /// O meio e o tamanho dela agora, em pixels da tela e em vezes o lugar.
    lugar: [Mola; 3],
    solta: bool,
}

impl Mini {
    fn agora(&self) -> Ret {
        let [cx, cy, z] = self.lugar.map(|m| m.v);
        Ret::novo(cx - self.casa.w * z / 2.0, cy - self.casa.h * z / 2.0, self.casa.w * z, self.casa.h * z)
    }

    fn vai(&mut self, r: Ret) {
        self.lugar.iter_mut().zip([r.cx(), r.cy(), r.w / self.casa.w]).for_each(|(m, v)| m.ir(v));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pega {
    Carta(usize),
    /// Uma das miniaturas nas áreas.
    Mini(usize),
}

/// A janela que o mouse está levando.
struct Mao {
    qual: Pega,
    /// Em que parte dela o mouse pegou, de 0 a 1.
    ponto: (f32, f32),
    /// De onde ela saiu.
    casa: Ret,
    /// A área em que ela cairia, se fosse solta agora.
    onde: Option<Alvo>,
    /// O mouse saiu da faixa das áreas.
    fora: bool,
}

/// As áreas de trabalho no alto, com as janelas de cada uma em miniatura.
struct Faixa {
    mesas: Vec<Mesa>,
    atual: usize,
    tela: Camada,
    peca: Peca,
    /// O que fica por cima das janelas em miniatura: os contornos e os botões de fechar.
    marcas: Camada,
    marcas_peca: Peca,
    /// O canto da faixa na tela, em pixels, e cada área e o botão de mais, em pontos, a partir dele.
    canto: (f32, f32),
    cels: Vec<Ret>,
    mais: Ret,
    /// De baixo para cima.
    minis: Vec<Mini>,
    sob: Option<Alvo>,
    /// Há uma janela na mão, procurando uma área.
    na_mao: bool,
}

struct Cena {
    motor: Rc<Motor>,
    raiz: IDCompositionVisual2,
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
    /// Onde o botão do mouse desceu.
    desceu: (i32, i32),
    mao: Option<Mao>,
    /// A última que esteve na mão passa por cima das outras.
    por_cima: Option<usize>,
    fechando: Option<Option<HWND>>,
    /// Quantos quadros o voo levou, em quanto tempo, e o mais demorado. Vai para o diário.
    conta: (u32, f32, f32),
    /// Os nomes de todas, um embaixo do outro, e o tamanho dessa tela.
    nomes: Option<(Camada, i32, i32)>,
    _telas: Vec<Camada>,
    tablado: Rc<Tablado>,
}

fn mola(v: f32) -> Mola {
    Mola::nova(v, 230.0, 29.0)
}

impl Cena {
    /// Com uma cena `velha`, a nova entra no lugar dela, na mesma janela.
    #[allow(clippy::too_many_arguments)]
    fn nova(velha: Option<&Cena>, js: Vec<Janela>, (mesas, atual): (Vec<Mesa>, usize), outras: &[(usize, HWND)], vidro: Option<&Pixmap>, mon: &Monitor, acento: u32, direita: bool, b: Beiradas, tipos: &Tipos) -> Result<Cena> {
        let (t, e) = (mon.tudo, mon.escala);
        let (w, h) = (t.right - t.left, t.bottom - t.top);
        let (motor, tablado) = match velha {
            Some(v) => (v.motor.clone(), v.tablado.clone()),
            None => {
                let m = Motor::novo()?;
                let t = Tablado::novo(&m, CLASSE, w!("Cais - janelas"), t)?;
                (Rc::new(m), Rc::new(t))
            }
        };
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
        let campo_tela = tela(CLASSE, lb as i32, ab as i32, |p| pintar_busca(p, e, "", DICA, acento, tipos))?;
        let campo = inteira(&campo_tela, lb as i32, ab as i32, (lb, ab))?;
        let faixa = Faixa::nova(&motor, &tablado, mesas, atual, outras, &js, vidro, mon, acento, tipos)?;

        let (raiz, corpos) = unsafe {
            let (r, corpos) = (motor.comp.CreateVisual()?, motor.comp.CreateVisual()?);
            r.AddVisual(&fundo.visual, false, None)?;
            r.AddVisual(&faixa.peca.visual, true, &fundo.visual)?;
            let mut antes = &faixa.peca.visual;
            for m in &faixa.minis {
                r.AddVisual(&m.peca.visual, true, antes)?;
                antes = &m.peca.visual;
            }
            r.AddVisual(&faixa.marcas_peca.visual, true, antes)?;
            r.AddVisual(&campo.visual, true, &faixa.marcas_peca.visual)?;
            r.AddVisual(&corpos, true, &campo.visual)?;
            r.AddVisual(&bola.visual, true, &corpos)?;
            (r, corpos)
        };
        let mut cena = Cena {
            motor,
            raiz,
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
            desceu: (0, 0),
            mao: None,
            por_cima: None,
            fechando: None,
            conta: (0, 0.0, 0.0),
            nomes: None,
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
        let (larg, alt) = (nomes.iter().fold(1.0, |a: f32, b| a.max(*b)) as i32, (an * js.len() as i32).max(1));
        let textos = tela(CLASSE, larg, alt, |_| {})?;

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
                nome: j.nome,
                icone: j.icone,
                minimizada: mini,
                real,
                raio: if unsafe { IsZoomed(j.h) }.as_bool() { 0.0 } else { 8.0 * e },
                tam,
                grupo,
                corpo,
                sombra,
                rotulo,
                larg_rotulo: nomes[i],
                linha: i,
                cartaz,
                lugar: [mola(0.0); 3],
                marca: Suave::nova(0.0, 20.0),
                alfa: Suave::nova(if mini { 0.0 } else { 1.0 }, 14.0),
                solta: Suave::nova(0.0, 16.0),
            };
            // as vivas saem de onde estão; as minimizadas sobem um pouco no lugar delas
            c.vai(if mini { Ret { y: lugar.y + 26.0 * e, ..lugar } } else { real }, true);
            c.vai(lugar, false);
            c.alfa.ir(1.0);
            self.cartas.push(c);
        }
        self._telas.push(atlas);
        self.nomes = Some((textos, larg, alt));
        self.pintar_nomes(tipos);
        self.voo.ir(1.0);
        Ok(())
    }

    fn pintar_nomes(&mut self, tipos: &Tipos) {
        let (e, cartas) = (self.mon.escala, &self.cartas);
        let Some((c, larg, alt)) = &mut self.nomes else { return };
        c.quadro(0, 0, *larg, *alt, |p| {
            let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
            for c in cartas {
                let y = (NOME * e).ceil() * c.linha as f32 / e;
                pintar_nome(&mut ui, c, Ret::novo(0.0, y, c.larg_rotulo / e, NOME));
            }
        });
    }

    /// Continua de onde outra cena parou: cada janela sai do ponto em que estava nela, e quem chegou
    /// agora aparece já no lugar.
    fn suceder(&mut self, a: &Cena) {
        self.voo.saltar(1.0);
        for c in &mut self.cartas {
            let casa = c.casa();
            let mini = a.faixa.minis.iter().find(|m| m.h == c.h && m.solta).map(Mini::agora);
            let (de, alfa, solta, marca) = match (a.cartas.iter().find(|k| k.h == c.h), mini) {
                (Some(k), _) => (k.agora(), k.alfa.v, k.solta.v, k.marca.v),
                (_, Some(r)) => (r, 1.0, 1.0, 0.0),
                _ => (casa.folga(-0.04 * casa.w), 0.0, 0.0, 0.0),
            };
            c.vai(de, true);
            c.vai(casa, false);
            (c.alfa.v, c.solta.v, c.marca.v) = (alfa, solta, marca);
        }
        (self.mouse, self.andou) = (a.mouse, a.andou);
        self.marcar(a.marcada.and_then(|i| self.cartas.iter().position(|c| c.h == a.cartas[i].h)));
    }

    /// Para os testes saberem onde clicar.
    #[cfg(feature = "demo")]
    fn dizer_lugares(&self) {
        let (f, e) = (&self.faixa, self.mon.escala);
        let meio = |r: &Ret| format!("{:.0},{:.0}", f.canto.0 + r.cx() * e, f.canto.1 + r.cy() * e);
        let cartas: Vec<String> = self.cartas.iter().map(|c| (c.h.0 as usize, c.casa())).map(|(h, r)| format!("{h}={:.0},{:.0}", r.cx(), r.cy())).collect();
        let areas: Vec<String> = f.cels.iter().map(meio).collect();
        registro::detalhar(|| format!("lugares: cartas {}; areas {}; mais {}", cartas.join(" "), areas.join(" "), meio(&f.mais)));
    }

    // ---------------------------------------------------------- na mão

    /// A janela que estava embaixo do mouse sai do lugar e passa a ir com ele.
    fn pegar(&mut self) {
        let p = (self.desceu.0 as f32, self.desceu.1 as f32);
        let (qual, r, casa) = match self.apertada {
            Some(Alvo::Carta(i)) => {
                let c = &mut self.cartas[i];
                c.solta.ir(1.0);
                self.por_cima = Some(i);
                (Pega::Carta(i), self.cartas[i].agora(), self.cartas[i].casa())
            }
            Some(Alvo::Mesa(k)) => {
                let Some(i) = self.faixa.minis.iter().rposition(|m| m.area == k && m.casa.tem(p)) else { return };
                let _ = self.levantar(i);
                (Pega::Mini(i), self.faixa.minis[i].agora(), self.faixa.minis[i].casa)
            }
            _ => return,
        };
        let ponto = ((p.0 - r.x) / r.w, (p.1 - r.y) / r.h);
        self.mao = Some(Mao { qual, ponto: (ponto.0.clamp(0.0, 1.0), ponto.1.clamp(0.0, 1.0)), casa, onde: None, fora: false });
        self.marcar(None);
    }

    /// Uma miniatura vai para a frente de tudo. A imagem maior leva alguns quadros para aparecer: a
    /// pequena continua embaixo dela.
    fn levantar(&mut self, i: usize) -> Result<()> {
        const N: f32 = 3.0;
        let m = &mut self.faixa.minis[i];
        m.solta = true;
        unsafe {
            self.raiz.RemoveVisual(&m.peca.visual)?;
            self.raiz.AddVisual(&m.peca.visual, true, &self.corpos)?;
            if let (None, Some(c)) = (&m.grande, parte_visivel(m.h)) {
                let p = Peca::nova(&self.motor, self.tablado.h, m.h, c, (m.casa.w * N, m.casa.h * N), 2.5 * N * self.mon.escala)?;
                self.raiz.AddVisual(&p.visual, true, &m.peca.visual)?;
                m.grande = Some((p, N));
            }
        }
        Ok(())
    }

    /// Perto das áreas ela encolhe até caber em uma. Devolve a área em que cairia.
    fn levar(&mut self, x: i32, y: i32) -> Option<Alvo> {
        let (f, e) = (&mut self.faixa, self.mon.escala);
        let m = self.mao.as_mut()?;
        let p = (x as f32, y as f32);
        let z = f.zona(e);
        let fora = |p: f32, a: f32, b: f32| (a - p).max(p - b).max(0.0);
        let longe = fora(p.0, z.x, z.x + z.w).hypot(fora(p.1, z.y, z.y + z.h));
        let perto = degrau(200.0 * e, 20.0 * e, longe);
        m.fora = longe > 40.0 * e;
        let de = match m.qual {
            Pega::Carta(i) => {
                let c = &mut self.cartas[i];
                let cel = f.cels.first().map_or(MESA.0, |c| c.w) * e;
                let mini = (c.real.w * cel / (self.mon.tudo.right - self.mon.tudo.left) as f32).clamp(64.0 * e, cel).min(c.tam.0);
                c.lugar[2].ir(mistura(c.tam.0, mini, perto));
                f.atual
            }
            Pega::Mini(i) => {
                f.minis[i].lugar[2].ir(mistura(3.0, 1.0, perto));
                f.minis[i].area
            }
        };
        let q = ((p.0 - f.canto.0) / e, (p.1 - f.canto.1) / e);
        m.onde = if f.mais.folga(9.0).tem(q) {
            Some(Alvo::MaisMesa)
        } else {
            let cel = f.cels.iter().position(|c| c.folga(VAO_MESA / 2.0 - 1.0).tem(q));
            // fora da faixa, uma janela de outra área cai nesta
            cel.or(m.fora.then_some(f.atual)).filter(|i| *i != de).map(Alvo::Mesa)
        };
        m.onde
    }

    /// Solta a janela: ela entra na área, se houver uma embaixo, ou volta para o lugar.
    fn soltar(&mut self) -> Pedido {
        self.apertada = None;
        let Some(m) = self.mao.take() else { return Pedido::Nada };
        let (f, e) = (&mut self.faixa, self.mon.escala);
        let area = |f: &Faixa| if let Some(Alvo::Mesa(k)) = m.onde { Some(f.mesas[k].id) } else { None };
        let no_mais = Ret::novo(f.canto.0 + (f.mais.cx() - 12.0) * e, f.canto.1 + f.mais.cy() * e, 24.0 * e, 0.0);
        match m.qual {
            Pega::Carta(i) => {
                let c = &mut self.cartas[i];
                match m.onde {
                    None => {
                        c.solta.ir(0.0);
                        c.vai(m.casa, false);
                        return Pedido::Nada;
                    }
                    Some(Alvo::Mesa(k)) => c.vai(mini_em(f.canto, f.cels[k], c.real, &self.mon), false),
                    Some(_) => c.vai(no_mais, false),
                }
                // as minimizadas não aparecem nas áreas
                if area(f).is_none() || c.minimizada {
                    c.alfa.ir(0.0);
                }
                Pedido::Levar(c.h, area(f))
            }
            Pega::Mini(i) => {
                let destino = match m.onde {
                    None => Some(m.casa),
                    // solta no meio da tela, ela cresce dali mesmo até o lugar que vai ter nesta área
                    Some(Alvo::Mesa(_)) if m.fora => None,
                    Some(Alvo::Mesa(k)) => Some(mini_em(f.canto, f.cels[k], em_ret(moldura(f.minis[i].h)), &self.mon)),
                    Some(_) => Some(no_mais),
                };
                let (a, k) = (area(f), &mut f.minis[i]);
                k.solta = m.onde.is_some();
                destino.into_iter().for_each(|r| k.vai(r));
                if k.solta { Pedido::Levar(k.h, a) } else { Pedido::Nada }
            }
        }
    }

    /// Acende o que está embaixo do mouse na faixa das áreas.
    fn apontar(&mut self, sob: Option<Alvo>, vidro: Option<&Pixmap>, tipos: &Tipos) {
        let na_mao = self.mao.is_some();
        let f = &mut self.faixa;
        if (sob, na_mao) == (f.sob, f.na_mao) {
            return;
        }
        let (e, a) = (self.mon.escala, self.acento);
        if na_mao != f.na_mao {
            let dica = match na_mao {
                true if f.cels.is_empty() => "Solte em Nova área para levar a janela",
                true => "Solte em uma área para levar a janela",
                false => DICA,
            };
            self.campo_tela.quadro(0, 0, (BUSCA.0 * e).ceil() as i32, (BUSCA.1 * e).ceil() as i32, |p| pintar_busca(p, e, if na_mao { "" } else { &self.busca }, dica, a, tipos));
        }
        (f.sob, f.na_mao) = (sob, na_mao);
        f.pintar(vidro, a, e, tipos);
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
        if let Some(i) = f.cels.iter().position(|c| fim_da_mesa(*c).folga(-3.0).tem(q)) {
            return Some(Alvo::FimDaMesa(i));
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
            mexe |= c.marca.passo(dt) | c.alfa.passo(dt) | c.solta.passo(dt);
        }
        for m in &mut self.faixa.minis {
            mexe |= m.lugar.iter_mut().fold(false, |a, k| k.passo(dt) | a);
        }
        if let Some(m) = &self.mao {
            let (x, y) = janela::mouse();
            let (r, lugar) = match m.qual {
                Pega::Carta(i) => (self.cartas[i].agora(), &mut self.cartas[i].lugar),
                Pega::Mini(i) => (self.faixa.minis[i].agora(), &mut self.faixa.minis[i].lugar),
            };
            lugar[0].saltar(x as f32 + (0.5 - m.ponto.0) * r.w);
            lugar[1].saltar(y as f32 + (0.5 - m.ponto.1) * r.h);
        }
        for c in &mut self.cartas {
            let r = c.agora();
            // a marcada boia um pouco
            let s = r.w / c.tam.0 * (1.0 + 0.022 * c.marca.v);
            let (w, h) = (c.tam.0 * s, c.tam.1 * s);
            let (x, y) = (r.cx() - w / 2.0 - ox, r.cy() - h / 2.0 - oy);
            let a = c.alfa.v * if c.minimizada && fechando && self.fechando != Some(Some(c.h)) { degrau(0.2, 0.9, v) } else { 1.0 };
            // em miniatura, um canto do mesmo tamanho pareceria redondo demais
            let miuda = degrau(1.0, 0.2, r.w / c.tam.0);
            c.corpo.recortar(c.tam.0, c.tam.1, mistura(mistura(c.raio, RAIO * e, v), 3.0 * e, miuda) / s)?;
            c.corpo.plana(x, y, s, a)?;
            let m = SOMBRA * e * s;
            c.sombra.plana(x - m, y - m + 3.0 * e * c.marca.v, s, a * degrau(0.1, 0.9, v))?;
            c.rotulo.plana((r.cx() - ox - c.larg_rotulo / 2.0).round(), (r.y + r.h - oy + (VAO_NOME + 3.0 * c.marca.v) * e).round(), 1.0, a * tarde * (1.0 - c.solta.v))?;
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
        for p in [&mut f.peca, &mut f.marcas_peca] {
            p.plana((f.canto.0 - ox).round(), (f.canto.1 - oy - sobe).round(), 1.0, tarde)?;
        }
        for m in &mut f.minis {
            let (r, z) = (m.agora(), m.lugar[2].v);
            m.peca.plana(r.x - ox, r.y - oy - sobe, z, tarde)?;
            if let Some((p, n)) = &mut m.grande {
                p.plana(r.x - ox, r.y - oy - sobe, z / *n, tarde)?;
            }
        }
        // a de trás primeiro; por cima de todas, a escolhida, ou a que está na mão
        let escolhida = self.fechando.flatten().and_then(|h| self.cartas.iter().position(|c| c.h == h)).or(self.por_cima);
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

fn pintar_nome(ui: &mut Ui<()>, j: &Carta, r: Ret) {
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

fn pintar_busca(p: tiny_skia::PixmapMut, e: f32, texto: &str, dica: &str, acento: u32, tipos: &Tipos) {
    let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
    let r = Ret::novo(0.0, 0.0, BUSCA.0, BUSCA.1);
    let vazio = texto.is_empty();
    ui.caixa(r, r.h / 2.0, branco(if vazio { 0.10 } else { 0.20 }));
    if vazio {
        let l = if dica == DICA { 16.0 + 7.0 } else { 0.0 };
        let lt = ui.tipos.linha(dica, 12.5, NORMAL, r.w).larg;
        let x = r.cx() - (lt + l) / 2.0;
        if l > 0.0 {
            ui.icone(Ico::Lupa, x + 8.0, r.cy(), 14.0, branco(0.62));
        }
        ui.texto(dica, x + l, r.cy(), 12.5, NORMAL, branco(if l > 0.0 { 0.66 } else { 0.92 }), r.w);
        return;
    }
    ui.icone(Ico::Lupa, 20.0, r.cy(), 15.0, branco(0.92));
    let l = ui.texto(texto, 36.0, r.cy(), 14.0, MEDIO, branco(1.0), r.w - 56.0);
    ui.caixa(Ret::novo(38.0 + l, r.cy() - 9.0, 1.8, 18.0), 0.9, cor(acento, 1.0));
}

/// O "x" que fecha uma área, no canto dela.
fn fim_da_mesa(c: Ret) -> Ret {
    Ret::novo(c.x + c.w - 21.0, c.y + 4.0, 17.0, 17.0)
}

/// Onde uma janela aparece na miniatura da área `c`, em pixels da tela.
fn mini_em(canto: (f32, f32), c: Ret, real: Ret, mon: &Monitor) -> Ret {
    let (t, e) = (mon.tudo, mon.escala);
    let z = c.w * e / (t.right - t.left) as f32;
    Ret::novo(canto.0 + c.x * e + (real.x - t.left as f32) * z, canto.1 + c.y * e + (real.y - t.top as f32) * z, real.w * z, real.h * z)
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
        let camada = || -> Result<(Camada, Peca)> {
            let c = tela(CLASSE, lw as i32, lh as i32, |_| {})?;
            let p = Peca::de_tela(motor, tablado.h, &c, RECT { left: 0, top: 0, right: lw as i32, bottom: lh as i32 }, (lw, lh))?;
            Ok((c, p))
        };
        let ((f_tela, peca), (marcas, marcas_peca)) = (camada()?, camada()?);
        // as janelas de cada área, de baixo para cima
        let mut minis = vec![];
        let minhas = js.iter().filter(|j| !unsafe { IsIconic(j.h) }.as_bool()).map(|j| (atual, j.h));
        let todas: Vec<(usize, HWND)> = if n < 2 { vec![] } else { minhas.chain(outras.iter().copied().filter(|o| !unsafe { IsIconic(o.1) }.as_bool())).collect() };
        for (k, h) in todas.into_iter().rev() {
            let (Some(c), Some(corte)) = (cels.get(k), parte_visivel(h)) else { continue };
            let m = mini_em(canto, *c, em_ret(moldura(h)), mon);
            // o que passa da área fica de fora
            let cabe = Ret::novo(canto.0 + c.x * e - 1.0, canto.1 + c.y * e - 1.0, c.w * e + 2.0, c.h * e + 2.0);
            if m.w < 3.0 || m.h < 3.0 || !cabe.tem((m.x, m.y)) || !cabe.tem((m.x + m.w - 0.5, m.y + m.h - 0.5)) {
                continue;
            }
            if let Ok(peca) = Peca::nova(motor, tablado.h, h, corte, (m.w, m.h), 2.5 * e) {
                minis.push(Mini { h, area: k, peca, grande: None, casa: m, lugar: [mola(m.cx()), mola(m.cy()), mola(1.0).fina()], solta: false });
            }
        }
        let mut f = Faixa { mesas, atual, tela: f_tela, peca, marcas, marcas_peca, canto, cels, mais, minis, sob: None, na_mao: false };
        f.pintar(vidro, acento, e, tipos);
        Ok(f)
    }

    /// A parte da tela em que as áreas estão.
    fn zona(&self, e: f32) -> Ret {
        let (a, b) = self.cels.first().map_or((self.mais, self.mais.h), |c| (*c, c.h));
        Ret::novo(self.canto.0 + a.x * e, self.canto.1 + a.y * e, (self.mais.x + self.mais.w - a.x) * e, b * e)
    }

    fn pintar(&mut self, vidro: Option<&Pixmap>, acento: u32, e: f32, tipos: &Tipos) {
        let Faixa { mesas, atual, tela, marcas, cels, mais, sob, na_mao, .. } = self;
        let (atual, mais, sob, na_mao) = (*atual, *mais, *sob, *na_mao);
        let q = cels.first().map_or((mais.w, mais.h), |c| (mais.x + 44.0, c.h + 34.0));
        let (w, h) = ((q.0 * e).ceil() as i32, (q.1 * e).ceil() as i32);
        tela.quadro(0, 0, w, h, |p| {
            let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
            for (i, r) in cels.iter().enumerate() {
                match vidro {
                    Some(v) => ui.imagem(v, *r, 8.0),
                    None => ui.caixa(*r, 8.0, cor(0x3A3E4A, 1.0)),
                }
                let forte = i == atual || sob == Some(Alvo::Mesa(i));
                ui.texto_meio(&mesas[i].nome, r.cx(), r.y + r.h + 16.0, 12.5, if i == atual { FORTE } else { MEDIO }, branco(if forte { 1.0 } else { 0.76 }), r.w);
            }
            let s = sob == Some(Alvo::MaisMesa);
            ui.caixa(mais, mais.h / 2.0, if s && na_mao { cor(acento, 1.0) } else { branco(if s || na_mao { 0.28 } else { 0.13 }) });
            if cels.is_empty() {
                ui.icone(Ico::Mais, 21.0, mais.cy(), 13.0, branco(0.9));
                ui.texto("Nova área", 34.0, mais.cy(), 12.5, MEDIO, branco(0.9), 90.0);
            } else {
                ui.icone(Ico::Mais, mais.cx(), mais.cy(), 16.0, branco(0.92));
            }
        });
        marcas.quadro(0, 0, w, h, |p| {
            let mut ui: Ui<()> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
            for (i, r) in cels.iter().enumerate() {
                let marcada = sob == Some(Alvo::Mesa(i));
                if marcada && na_mao {
                    ui.caixa(*r, 8.0, branco(0.24));
                }
                if i == atual || marcada && na_mao {
                    ui.contorno(r.folga(3.0), 11.0, 2.4 * e, if na_mao && !marcada { branco(0.4) } else { cor(acento, 1.0) });
                } else {
                    ui.contorno(*r, 8.0, 1.0 * e, branco(if marcada { 0.9 } else { 0.28 }));
                }
                if na_mao {
                    continue;
                }
                // sempre à vista: escondido, ninguém acha
                let (b, fim) = (fim_da_mesa(*r), sob == Some(Alvo::FimDaMesa(i)));
                ui.circulo(b.cx(), b.cy(), b.w / 2.0, branco(if fim || marcada { 0.95 } else { 0.8 }));
                ui.circulo(b.cx(), b.cy(), b.w / 2.0 - 1.2, cor(if fim { 0xE0443E } else { 0x55585F }, 1.0));
                ui.icone(Ico::Fechar, b.cx(), b.cy(), 9.0, branco(1.0));
            }
        });
    }
}

// ------------------------------------------------------------------ a visão

const DICA: &str = "Digite para achar uma janela";

/// Uma cena que está dando lugar a outra. As imagens de uma cena nova levam alguns quadros para
/// aparecer: até lá, esta continua na frente, parada.
struct Velha {
    cena: Cena,
    quadros: u32,
    desde: Instant,
    /// Já saiu da frente. As imagens dela ainda duram um pouco: sumir junto faria a tela piscar.
    saiu: bool,
}

impl Velha {
    fn sair(&mut self) {
        if !std::mem::replace(&mut self.saiu, true) {
            self.desde = Instant::now();
            let _ = unsafe { self.cena.tablado.raiz.RemoveVisual(&self.cena.raiz) };
        }
    }
}

impl Drop for Velha {
    fn drop(&mut self) {
        self.sair();
    }
}

pub struct Visao {
    cena: Option<Cena>,
    velha: Option<Velha>,
    /// Quem tinha o teclado antes.
    antes: Option<HWND>,
    beiradas: Beiradas,
    vidro: Option<Arc<Pixmap>>,
    /// Uma janela a que se pediu para fechar, e quando.
    pedi: Option<(HWND, Instant)>,
}

impl Visao {
    pub fn nova() -> Visao {
        Visao { cena: None, velha: None, antes: None, beiradas: Beiradas::default(), vidro: None, pedi: None }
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

    /// As que apareceram sem ícone, porque ele ainda não tinha chegado.
    pub fn sem_icone(&self) -> impl Iterator<Item = HWND> + '_ {
        self.cena.iter().filter(|c| c.fechando.is_none()).flat_map(|c| &c.cartas).filter(|c| c.icone.is_none()).map(|c| c.h)
    }

    pub fn chegou_icone(&mut self, h: HWND, nome: String, icone: Arc<Icone>, tipos: &Tipos) {
        let Some(c) = &mut self.cena else { return };
        let Some(k) = c.cartas.iter_mut().find(|k| k.h == h) else { return };
        if let Some(t) = &mut k.cartaz {
            t.quadro(0, 0, k.tam.0 as i32, k.tam.1 as i32, |p| pintar_cartaz(p, &nome, Some(&icone), k.tam, c.mon.escala, tipos));
        }
        (k.nome, k.icone) = (nome, Some(icone));
        c.pintar_nomes(tipos);
    }

    /// O mouse está nas áreas, ou leva uma janela: logo vem um pedido para mexer nelas.
    pub fn nas_areas(&self) -> bool {
        self.cena.as_ref().is_some_and(|c| c.fechando.is_none() && (c.mao.is_some() || c.faixa.sob.is_some()))
    }

    /// Há uma janela na mão, ou entrando em outra área: ainda não é hora de refazer tudo.
    pub fn ocupada(&self) -> bool {
        let voam = |c: &Cena| {
            let voa = |l: &[Mola; 3]| l.iter().any(|m| (m.v - m.alvo).abs() > 5.0 * c.mon.escala);
            c.cartas.iter().any(|k| k.solta.alvo > 0.5 && k.alfa.v > 0.15 && voa(&k.lugar)) || c.faixa.minis.iter().any(|m| m.solta && voa(&m.lugar))
        };
        let entrando = self.velha.as_ref().is_some_and(|v| !v.saiu);
        self.cena.as_ref().is_some_and(|c| c.fechando.is_none() && (entrando || c.mao.is_some() || voam(c)))
    }

    /// A janela com o anel em volta.
    pub fn marcada(&self) -> Option<HWND> {
        self.cena.as_ref().filter(|c| c.fechando.is_none()).and_then(|c| Some(c.cartas.get(c.marcada?)?.h))
    }

    /// `js` vem na ordem em que elas estão na tela, da de cima para a de baixo. Com `ja`, tudo aparece
    /// direto no lugar: é a mesma visão, refeita.
    #[allow(clippy::too_many_arguments)]
    pub fn abrir(&mut self, mut js: Vec<Janela>, mesas: (Vec<Mesa>, usize), outras: &[(usize, HWND)], vidro: Option<Arc<Pixmap>>, mon: &Monitor, acento: u32, direita: bool, b: Beiradas, ja: bool, tipos: &Tipos) -> Result<()> {
        let primeira = js.first().map(|j| j.h);
        let velha = self.cena.take().filter(|_| ja);
        // quem mudou de área fica um instante sem ícone na dock
        for j in js.iter_mut().filter(|j| j.icone.is_none()) {
            if let Some(c) = velha.iter().flat_map(|v| &v.cartas).find(|c| c.h == j.h) {
                (j.nome, j.icone) = (c.nome.clone(), c.icone.clone());
            }
        }
        let mut c = Cena::nova(velha.as_ref(), js, mesas, outras, vidro.as_deref(), mon, acento, direita, b, tipos)?;
        if let Some(a) = &velha {
            c.suceder(a);
        }
        // sem vizinha, isto quer dizer embaixo de todas: a que está na tela continua na frente
        unsafe { c.tablado.raiz.AddVisual(&c.raiz, true, None)? };
        c.quadro(0.0)?;
        (self.beiradas, self.vidro, self.pedi) = (b, vidro, None);
        #[cfg(feature = "demo")]
        c.dizer_lugares();
        let h = c.tablado.h;
        self.cena = Some(c);
        let Some(mut velha) = velha else {
            self.cena.iter().for_each(|c| c.tablado.mostrar());
            janela::tomar_teclado(h, &mut self.antes, true);
            return Ok(());
        };
        let busca = std::mem::take(&mut velha.busca);
        self.velha = Some(Velha { cena: velha, quadros: 0, desde: Instant::now(), saiu: false });
        if let Some(c) = self.cena.as_mut().filter(|_| !busca.is_empty()) {
            c.busca = busca;
            self.buscou(tipos);
        }
        // o Windows pode ter passado a vez para uma janela da outra área
        let antes = self.antes.take();
        janela::tomar_teclado(h, &mut self.antes, true);
        let vale = |h: &HWND| unsafe { IsWindow(Some(*h)) }.as_bool() && !escondida_pelo_sistema(*h);
        self.antes = antes.filter(vale).or(primeira).or(Some(unsafe { GetShellWindow() }));
        Ok(())
    }

    /// Cada janela volta para o lugar, com a escolhida por cima. Quem traz ela para a frente é quem
    /// chamou.
    pub fn fechar(&mut self, escolhida: Option<HWND>) {
        let Some(c) = self.cena.as_mut().filter(|c| c.fechando.is_none()) else { return };
        c.fechando = Some(escolhida);
        c.mao = None;
        for k in &mut c.cartas {
            k.solta.ir(0.0);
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
        (self.vidro, self.velha) = (None, None);
    }

    // -------------------------------------------------------- mouse e teclado

    pub fn moveu(&mut self, tipos: &Tipos) {
        let Some(c) = self.cena.as_mut().filter(|c| c.fechando.is_none()) else { return };
        let (x, y) = janela::mouse();
        let longe = (x - c.desceu.0).abs().max((y - c.desceu.1).abs()) as f32 > 6.0 * c.mon.escala;
        if longe && c.mao.is_none() {
            c.pegar();
        }
        if c.mao.is_some() {
            let a = c.levar(x, y);
            return c.apontar(a, self.vidro.as_deref(), tipos);
        }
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
        let f = a.filter(|a| matches!(a, Alvo::Mesa(_) | Alvo::MaisMesa | Alvo::FimDaMesa(_)));
        c.apontar(f, self.vidro.as_deref(), tipos);
    }

    pub fn baixo(&mut self) {
        if let Some(c) = &mut self.cena {
            c.desceu = janela::mouse();
            c.apertada = c.sob(c.desceu.0, c.desceu.1);
        }
    }

    pub fn cima(&mut self, tipos: &Tipos) -> Pedido {
        let Some(c) = self.cena.as_mut().filter(|c| c.fechando.is_none()) else { return Pedido::Nada };
        if c.mao.is_some() {
            let p = c.soltar();
            c.apontar(None, self.vidro.as_deref(), tipos);
            return p;
        }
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
            Some(Alvo::FimDaMesa(i)) => Pedido::FecharMesa(c.faixa.mesas[i].id),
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
        if let Some(m) = &mut c.mao {
            // com uma janela na mão, só dá para desistir
            if k == VK_ESCAPE {
                m.onde = None;
                c.soltar();
                c.apontar(None, self.vidro.as_deref(), tipos);
            }
            return Pedido::Nada;
        }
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
        if let Some(c) = self.cena.as_mut().filter(|c| c.fechando.is_none() && c.mao.is_none() && c.busca.chars().count() < 40) {
            if l != ' ' || !c.busca.is_empty() {
                c.busca.push(l);
                self.buscou(tipos);
            }
        }
    }

    fn buscou(&mut self, tipos: &Tipos) {
        let Some(c) = &mut self.cena else { return };
        let (e, a) = (c.mon.escala, c.acento);
        c.campo_tela.quadro(0, 0, (BUSCA.0 * e).ceil() as i32, (BUSCA.1 * e).ceil() as i32, |p| pintar_busca(p, e, &c.busca, DICA, a, tipos));
        c.arrumar(self.beiradas);
    }

    // -------------------------------------------------------- o tempo passando

    /// Chamada 20 vezes por segundo enquanto está aberta. Devolve uma janela a que se pediu para fechar
    /// e que continua ali: ela está perguntando algo ("Salvar antes de sair?"), e a pergunta fica
    /// embaixo da visão, onde ninguém a veria.
    pub fn batida(&mut self) -> Option<HWND> {
        self.largar_a_velha();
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
            (c.apertada, c.marcada, c.mao, c.por_cima) = (None, None, None, None);
            c.cartas.iter_mut().for_each(|k| k.solta.ir(0.0));
            for m in &mut c.faixa.minis {
                m.solta = false;
                m.vai(m.casa);
            }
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

    fn largar_a_velha(&mut self) {
        self.velha = self.velha.take().filter(|v| !v.saiu || v.desde.elapsed() < Duration::from_millis(120));
    }

    pub fn quadro(&mut self, mut dt: f32) -> bool {
        self.largar_a_velha();
        let mut espera = false;
        if let Some(v) = self.velha.as_mut().filter(|v| !v.saiu) {
            v.quadros += 1;
            espera = v.quadros < 5 || v.desde.elapsed() < Duration::from_millis(60);
            if espera {
                dt = 0.0;
            } else {
                v.sair();
            }
        }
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
        espera || r.unwrap_or(false) || self.cena.as_ref().is_some_and(|c| c.fechando.is_some())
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
