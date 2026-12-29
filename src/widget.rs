//! Widgets na área de trabalho, no jeito do Mac: bateria, relógio, calendário e música. Eles ficam
//! logo acima do papel de parede, por baixo das janelas, e vão para onde a pessoa arrastar.
use std::sync::Arc;
use tiny_skia::{Color, Pixmap, Transform};
use windows::Win32::Foundation::HWND;

use crate::anim::*;
use crate::baterias::{Carga, De};
use crate::bluetooth::Tipo;
use crate::config::Config;
use crate::grafico::*;
use crate::icones::Ico;
use crate::janela::{self, Camada, Monitor};
use crate::sistema;
use crate::texto::*;
use crate::ui::*;
use crate::vidro;
use crate::Estado;

const LADO: f32 = 158.0;
const RAIO: f32 = 26.0;
/// Espaço em volta para a sombra.
const FOLGA: f32 = 26.0;
/// Distância entre dois widgets encaixados, e a que distância um puxa o outro.
const VAO: f32 = 14.0;
const PUXA: f32 = 11.0;
/// Quantos aparelhos cabem em cada formato do de bateria.
const NO_PEQUENO: usize = 4;
const NO_MEDIO: usize = 6;

const VERDE: u32 = 0x30D158;
const AMARELO: u32 = 0xFFD60A;
const VERMELHO: u32 = 0xFF453A;
const LARANJA: u32 = 0xFF9F0A;

/// Quantos tipos de widget existem.
pub const TIPOS: usize = 4;

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(usize)]
pub enum Qual {
    Bateria,
    Relogio,
    Calendario,
    Musica,
}

pub const TODOS: [Qual; TIPOS] = [Qual::Bateria, Qual::Relogio, Qual::Calendario, Qual::Musica];

/// O que dá para clicar dentro de um widget.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Toque {
    Anterior,
    Tocar,
    Proxima,
}

struct Roda {
    c: Carga,
    /// O quanto do anel está pintado.
    cheio: Mola,
}

struct Widget {
    qual: Qual,
    cam: Camada,
    mouse: Option<(f32, f32)>,
    zonas: Vec<Zona<Toque>>,
    apertado: Option<Toque>,
    /// De onde, dentro do widget, o mouse segurou; e se ele já andou o bastante para ser um arrasto.
    pego: Option<((i32, i32), (i32, i32), bool)>,
    sujo: bool,
    e: f32,
}

pub struct Widgets {
    v: Vec<Widget>,
    rodas: Vec<Roda>,
    /// O papel de parede desfocado, o mesmo da dock.
    pub vidro: Option<Arc<Pixmap>>,
    /// Com o mouse em cima, no de bateria pequeno, a porcentagem toma o lugar do desenho.
    numeros: Suave,
}

fn desenho_de(c: &Carga) -> Ico {
    match c.de {
        De::Notebook => Ico::Notebook,
        De::Bluetooth(t) => match t {
            Tipo::Som => Ico::Fone,
            Tipo::Celular => Ico::Celular,
            Tipo::Computador => Ico::Notebook,
            Tipo::Mouse => Ico::Mouse,
            Tipo::Teclado => Ico::Teclado,
            Tipo::Joystick => Ico::Joystick,
            Tipo::Relogio => Ico::Relogio,
            Tipo::Outro => Ico::Bluetooth,
        },
    }
}

/// Verde; amarela perto do fim; vermelha quando é hora de carregar.
fn cor_da_carga(c: &Carga) -> u32 {
    match c.nivel {
        _ if c.carregando => VERDE,
        n if n <= 0.10 => VERMELHO,
        n if n <= 0.20 => AMARELO,
        _ => VERDE,
    }
}

/// "há 5 min", só quando a leitura já não é de agora.
fn idade(c: &Carga) -> Option<String> {
    let s = c.lida?.elapsed().ok()?.as_secs();
    match s {
        0..=299 => None,
        300..=3599 => Some(format!("há {} min", s / 60)),
        _ => Some(format!("há {} h", s / 3600)),
    }
}

/// Encosta `r` nos vizinhos e nas beiradas quando passa perto. Tudo em pixels; `r` é (x, y, w, h).
fn encaixar(r: (i32, i32, i32, i32), vizinhos: &[(i32, i32, i32, i32)], vao: i32, puxa: i32) -> (i32, i32) {
    let (x, y, w, h) = r;
    let (mut mx, mut my) = ((puxa + 1, x), (puxa + 1, y));
    let tenta = |m: &mut (i32, i32), de: i32, para: i32| {
        if (de - para).abs() < m.0 {
            *m = ((de - para).abs(), para);
        }
    };
    for &(vx, vy, vw, vh) in vizinhos {
        // só interessa quem está ao lado ou logo acima ou abaixo
        let perto_v = y < vy + vh + vao + puxa && vy < y + h + vao + puxa;
        let perto_h = x < vx + vw + vao + puxa && vx < x + w + vao + puxa;
        if !(perto_v && perto_h) {
            continue;
        }
        for para in [vx, vx + vw - w, vx + vw + vao, vx - vao - w] {
            tenta(&mut mx, x, para);
        }
        for para in [vy, vy + vh - h, vy + vh + vao, vy - vao - h] {
            tenta(&mut my, y, para);
        }
    }
    (mx.1, my.1)
}

impl Widgets {
    pub fn novos(mut cria: impl FnMut(Qual) -> windows::core::Result<Camada>) -> windows::core::Result<Widgets> {
        let mut v = vec![];
        for qual in TODOS {
            v.push(Widget { qual, cam: cria(qual)?, mouse: None, zonas: vec![], apertado: None, pego: None, sujo: false, e: 1.0 });
        }
        Ok(Widgets { v, rodas: vec![], vidro: None, numeros: Suave::nova(0.0, 16.0) })
    }

    pub fn dono(&self, h: HWND) -> Option<Qual> {
        self.v.iter().find(|w| w.cam.h == h).map(|w| w.qual)
    }

    fn a_vista(&self, q: Qual, cfg: &Config) -> bool {
        // sem nenhuma bateria por perto, não há o que mostrar
        cfg.widgets[q as usize].ligado && (q != Qual::Bateria || !self.rodas.is_empty())
    }

    /// Mostra, esconde e manda redesenhar conforme os ajustes.
    pub fn rever(&mut self, cfg: &Config) {
        for i in 0..TIPOS {
            let sim = self.a_vista(TODOS[i], cfg);
            self.v[i].sujo = sim;
            if !sim {
                self.v[i].cam.mostrar(false);
            }
        }
    }

    pub fn sujar(&mut self, q: Qual) {
        let w = &mut self.v[q as usize];
        w.sujo |= w.cam.visivel();
    }

    pub fn sujar_todos(&mut self) {
        TODOS.into_iter().for_each(|q| self.sujar(q));
    }

    /// De segundo em segundo: o ponteiro do relógio e o andamento da música.
    pub fn pulso(&mut self, est: &Estado, virou_o_minuto: bool) {
        if virou_o_minuto || est.cfg.ponteiro {
            self.sujar(Qual::Relogio);
        }
        if virou_o_minuto {
            // o dia pode ter virado, e a idade das leituras também aparece
            self.sujar(Qual::Calendario);
            self.sujar(Qual::Bateria);
        }
        if est.midia.tocando {
            self.sujar(Qual::Musica);
        }
    }

    pub fn sujo(&self) -> bool {
        self.v.iter().any(|w| w.sujo)
    }

    /// Mantém todos logo acima do papel de parede.
    pub fn assentar(&self) {
        let v: Vec<HWND> = self.v.iter().filter(|w| w.cam.visivel()).map(|w| w.cam.h).collect();
        if !v.is_empty() {
            assentar(&v);
        }
    }

    pub fn chegaram(&mut self, v: Vec<Carga>) {
        let antes = std::mem::take(&mut self.rodas);
        self.rodas = v
            .into_iter()
            .map(|c| {
                let mut cheio = antes.iter().find(|r| r.c.nome == c.nome && r.c.de == c.de).map_or(Mola::nova(0.0, 60.0, 14.0).fina(), |r| r.cheio);
                cheio.ir(c.nivel);
                Roda { c, cheio }
            })
            .collect();
    }

    fn tamanho(&self, q: Qual, cfg: &Config) -> (f32, f32) {
        match q {
            Qual::Bateria if cfg.bateria_medio => (30.0 + 75.0 * self.rodas.len().clamp(2, NO_MEDIO) as f32, LADO),
            Qual::Musica => (2.0 * LADO + VAO, LADO),
            _ => (LADO, LADO),
        }
    }

    /// Onde o widget fica na tela, em pixels: x, y, largura e altura.
    fn lugar(&self, q: Qual, cfg: &Config, mon: &Monitor) -> (i32, i32, i32, i32) {
        let e = mon.escala * cfg.widgets_tam;
        let (w, h) = self.tamanho(q, cfg);
        let (w, h) = ((w * e) as i32, (h * e) as i32);
        let (t, l) = (mon.livre, cfg.widgets[q as usize]);
        let (dx, dy) = ((l.x * e).round() as i32, (l.y * e).round() as i32);
        let x = if l.esquerda { t.left + dx } else { t.right - dx - w };
        let y = if l.baixo { t.bottom - dy - h } else { t.top + dy };
        (x.clamp(t.left, (t.right - w).max(t.left)), y.clamp(t.top, (t.bottom - h).max(t.top)), w, h)
    }

    // ------------------------------------------------------------ mouse

    pub fn moveu(&mut self, q: Qual, x: i32, y: i32, cfg: &mut Config, mon: &Monitor) {
        let w = &mut self.v[q as usize];
        w.sujo = true;
        w.mouse = Some((x as f32 / w.e - FOLGA, y as f32 / w.e - FOLGA));
        self.arrastar(q, cfg, mon);
    }

    /// Leva o widget para onde o mouse está, se ele foi pego.
    fn arrastar(&mut self, q: Qual, cfg: &mut Config, mon: &Monitor) {
        let aqui = self.lugar(q, cfg, mon);
        let vizinhos: Vec<_> = TODOS.into_iter().filter(|o| *o != q && self.a_vista(*o, cfg)).map(|o| self.lugar(o, cfg, mon)).collect();
        let e = mon.escala * cfg.widgets_tam;
        let Some((dentro, inicio, andou)) = &mut self.v[q as usize].pego else { return };
        let m = janela::mouse();
        *andou |= (m.0 - inicio.0).abs().max((m.1 - inicio.1).abs()) > 4;
        if !*andou {
            return;
        }
        let r = (m.0 - dentro.0, m.1 - dentro.1, aqui.2, aqui.3);
        let (nx, ny) = encaixar(r, &vizinhos, (VAO * e) as i32, (PUXA * mon.escala) as i32);
        let t = mon.livre;
        let nx = nx.clamp(t.left, (t.right - r.2).max(t.left));
        let ny = ny.clamp(t.top, (t.bottom - r.3).max(t.top));
        let l = &mut cfg.widgets[q as usize];
        (l.esquerda, l.baixo) = (nx + r.2 / 2 < (t.left + t.right) / 2, ny + r.3 / 2 > (t.top + t.bottom) / 2);
        l.x = if l.esquerda { nx - t.left } else { t.right - nx - r.2 } as f32 / e;
        l.y = if l.baixo { t.bottom - ny - r.3 } else { ny - t.top } as f32 / e;
    }

    pub fn saiu(&mut self, q: Qual) {
        let w = &mut self.v[q as usize];
        (w.mouse, w.sujo) = (None, true);
    }

    /// `px` e `py`: o ponto do clique dentro da janela. O mouse já pode ter andado desde então.
    pub fn baixo(&mut self, q: Qual, px: i32, py: i32, cfg: &Config, mon: &Monitor) {
        let (x, y, ..) = self.lugar(q, cfg, mon);
        let w = &mut self.v[q as usize];
        w.apertado = w.mouse.and_then(|p| w.zonas.iter().find(|z| z.r.tem(p))).map(|z| z.acao);
        if w.apertado.is_none() {
            let folga = (FOLGA * w.e).ceil() as i32;
            let dentro = (px - folga, py - folga);
            w.pego = Some((dentro, (x + dentro.0, y + dentro.1), false));
        }
    }

    /// Devolve o botão clicado, e se o widget mudou de lugar.
    pub fn cima(&mut self, q: Qual, cfg: &mut Config, mon: &Monitor) -> (Option<Toque>, bool) {
        // o último pedaço do caminho pode não ter virado um aviso de movimento
        self.arrastar(q, cfg, mon);
        let w = &mut self.v[q as usize];
        w.sujo = true;
        let andou = w.pego.take().is_some_and(|p| p.2);
        let agora = w.mouse.and_then(|p| w.zonas.iter().find(|z| z.r.tem(p))).map(|z| z.acao);
        (w.apertado.take().filter(|a| agora == Some(*a)), andou)
    }

    // ------------------------------------------------------------ desenho

    /// Avança e desenha os que mudaram. Devolve `true` se ainda há movimento.
    pub fn quadro(&mut self, est: &Estado, tipos: &Tipos, mon: &Monitor, dt: f32) -> bool {
        let b = &self.v[Qual::Bateria as usize];
        self.numeros.ir(if b.mouse.is_some() && b.pego.is_none() { 1.0 } else { 0.0 });
        let mut mexe = false;
        if self.a_vista(Qual::Bateria, &est.cfg) {
            mexe = self.numeros.passo(dt);
            for r in &mut self.rodas {
                mexe |= r.cheio.passo(dt);
            }
            self.v[Qual::Bateria as usize].sujo |= mexe;
        }
        for i in 0..TIPOS {
            if !self.v[i].sujo {
                continue;
            }
            self.v[i].sujo = false;
            if self.a_vista(TODOS[i], &est.cfg) {
                self.desenhar(i, est, tipos, mon);
                self.v[i].cam.mostrar(true);
            }
        }
        mexe
    }

    fn desenhar(&mut self, i: usize, est: &Estado, tipos: &Tipos, mon: &Monitor) {
        let (q, cfg) = (TODOS[i], &est.cfg);
        let e = mon.escala * cfg.widgets_tam;
        let (w, h) = self.tamanho(q, cfg);
        let (x, y, ..) = self.lugar(q, cfg, mon);
        let folga = (FOLGA * e).ceil();
        let (lp, ap) = ((w * e + 2.0 * folga) as i32, (h * e + 2.0 * folga) as i32);
        let na_tela = Ret::novo(folga, folga, w * e, h * e);
        let mouse = self.v[i].mouse;
        let mut zonas = vec![];
        let mut cam = std::mem::replace(&mut self.v[i].cam, Camada::vazia());
        cam.quadro(x - folga as i32, y - folga as i32, lp, ap, |mut p| {
            sombra(&mut p, na_tela, RAIO * e, 18.0 * e, 5.0 * e, 0.26);
            let mut ui: Ui<Toque> = Ui::nova(p, e, folga, folga, mouse, tipos);
            let r = Ret::novo(0.0, 0.0, w, h);
            let (tinta, forca) = crate::dock::tinta_do_vidro(est.escuro);
            match &self.vidro {
                Some(v) => {
                    let k = vidro::PASSO as f32;
                    let (vx, vy) = ((mon.tudo.left - x) as f32 + folga, (mon.tudo.top - y) as f32 + folga);
                    ui.preencher(r, RAIO, v, Transform::from_row(k, 0.0, 0.0, k, vx, vy));
                    ui.caixa(r, RAIO, cor(tinta, forca));
                }
                None => ui.caixa(r, RAIO, cor(tinta, 0.94)),
            }
            ui.contorno(r, RAIO, 1.0, branco(if est.escuro { 0.14 } else { 0.40 }));
            let letra = |a: f32| if est.escuro { branco(a) } else { cor(0x101014, a) };
            match q {
                Qual::Bateria => self.bateria(&mut ui, cfg, w, &letra),
                Qual::Relogio => relogio(&mut ui, est, &letra),
                Qual::Calendario => calendario(&mut ui, &letra),
                Qual::Musica => musica(&mut ui, est, w, &letra),
            }
            zonas = std::mem::take(&mut ui.zonas);
        });
        let v = &mut self.v[i];
        (v.cam, v.zonas, v.e) = (cam, zonas, e);
    }

    fn bateria(&self, ui: &mut Ui<Toque>, cfg: &Config, w: f32, letra: &dyn Fn(f32) -> Color) {
        match (cfg.bateria_medio, self.rodas.len()) {
            (true, n) => {
                let n = n.min(NO_MEDIO);
                let vao = (w - 30.0) / n.max(1) as f32;
                for (i, q) in self.rodas.iter().take(n).enumerate() {
                    let cx = 15.0 + vao * (i as f32 + 0.5);
                    roda(ui, q, cx, 57.0, 27.0, 0.0, letra);
                    legenda(ui, q, cx, 109.0, vao - 6.0, letra);
                }
            }
            (_, 1) => {
                roda(ui, &self.rodas[0], w / 2.0, 58.0, 37.0, 0.0, letra);
                legenda(ui, &self.rodas[0], w / 2.0, 117.0, w - 24.0, letra);
            }
            _ => {
                for i in 0..NO_PEQUENO {
                    let (cx, cy) = (46.5 + 65.0 * (i % 2) as f32, 46.5 + 65.0 * (i / 2) as f32);
                    match self.rodas.get(i) {
                        Some(q) => roda(ui, q, cx, cy, 26.0, self.numeros.v, letra),
                        None => ui.arco(cx, cy, 26.0, 0.0, 1.0, 6.5, letra(0.10)),
                    }
                }
            }
        }
    }

    #[cfg(feature = "demo")]
    pub fn salvar(&mut self, q: Qual, nome: &str) {
        self.v[q as usize].cam.salvar(nome);
    }
}

fn legenda(ui: &mut Ui<Toque>, q: &Roda, cx: f32, y: f32, larg: f32, letra: &dyn Fn(f32) -> Color) {
    ui.texto_meio(&format!("{}%", (q.c.nivel * 100.0).round() as i32), cx, y, 17.0, FORTE, letra(1.0), larg);
    let velha = idade(&q.c);
    ui.texto_meio(velha.as_deref().unwrap_or(&q.c.nome), cx, y + 18.0, 11.0, NORMAL, letra(0.62), larg);
}

/// Um anel com o desenho do aparelho. `numero`: 0 mostra o desenho; 1, a porcentagem.
fn roda(ui: &mut Ui<Toque>, q: &Roda, cx: f32, cy: f32, raio: f32, numero: f32, letra: &dyn Fn(f32) -> Color) {
    let g = raio * 0.25;
    // carregando, o raio fica em uma abertura no alto do anel
    let vao = if q.c.carregando { 0.075 } else { 0.0 };
    let forca = if idade(&q.c).is_some() { 0.55 } else { 1.0 };
    ui.arco(cx, cy, raio, vao, 1.0 - vao, g, letra(0.13));
    let fim = vao + (1.0 - 2.0 * vao) * q.cheio.v.clamp(0.0, 1.0);
    if q.cheio.v > 0.004 {
        ui.arco(cx, cy, raio, vao, fim, g, cor(cor_da_carga(&q.c), forca));
    }
    if q.c.carregando {
        ui.icone(Ico::Raio, cx, cy - raio, g * 2.3, letra(1.0));
    }
    let a = ui.alfa;
    ui.alfa = a * (1.0 - numero);
    ui.icone(desenho_de(&q.c), cx, cy, raio * 0.92, letra(0.94));
    ui.alfa = a * numero;
    ui.texto_meio(&format!("{}", (q.c.nivel * 100.0).round() as i32), cx, cy, raio * 0.60, FORTE, letra(1.0), raio * 2.0);
    ui.alfa = a;
}

/// Relógio de ponteiros.
fn relogio(ui: &mut Ui<Toque>, est: &Estado, letra: &dyn Fn(f32) -> Color) {
    let (c, r) = (LADO / 2.0, 66.0);
    ui.circulo(c, c, r, letra(0.09));
    let em = |volta: f32, d: f32| {
        let (s, k) = (volta * std::f32::consts::TAU).sin_cos();
        (c + d * s, c - d * k)
    };
    for m in 0..60 {
        let v = m as f32 / 60.0;
        if m % 5 != 0 {
            let (a, b) = (em(v, r - 3.5), em(v, r - 6.0));
            ui.traco(a.0, a.1, b.0, b.1, 0.9, letra(0.30));
            continue;
        }
        let (a, b) = (em(v, r - 3.5), em(v, r - 8.0));
        ui.traco(a.0, a.1, b.0, b.1, 1.8, letra(0.62));
        let n = if m == 0 { 12 } else { m / 5 };
        let p = em(v, r - 18.0);
        ui.texto_meio(&n.to_string(), p.0, p.1, 12.5, if n % 3 == 0 { FORTE } else { MEDIO }, letra(if n % 3 == 0 { 0.95 } else { 0.55 }), 30.0);
    }
    let t = sistema::agora();
    let (s, m, h) = (t.wSecond as f32, t.wMinute as f32, (t.wHour % 12) as f32);
    let mut ponteiro = |volta: f32, tras: f32, d: f32, g: f32, c: Color| {
        let (a, b) = (em(volta, -tras), em(volta, d));
        ui.traco(a.0, a.1, b.0, b.1, g, c);
    };
    ponteiro((h + m / 60.0) / 12.0, 0.0, 33.0, 5.2, letra(1.0));
    ponteiro((m + s / 60.0) / 60.0, 0.0, 51.0, 4.0, letra(1.0));
    if est.cfg.ponteiro {
        ponteiro(s / 60.0, 10.0, 56.0, 1.6, cor(LARANJA, 1.0));
        ui.circulo(c, c, 4.2, cor(LARANJA, 1.0));
        ui.circulo(c, c, 1.6, letra(1.0));
    }
}

/// O mês, com o dia de hoje marcado.
fn calendario(ui: &mut Ui<Toque>, letra: &dyn Fn(f32) -> Color) {
    let t = sistema::agora();
    let (ano, mes, hoje) = (t.wYear as i32, t.wMonth as u32, t.wDay as u32);
    let nome = sistema::data(Some(t), "MMMM");
    let nome = nome.chars().take(1).flat_map(char::to_uppercase).chain(nome.chars().skip(1)).collect::<String>();
    ui.texto(&nome, 17.0, 24.0, 13.5, FORTE, cor(VERMELHO, 1.0), 90.0);
    ui.texto_dir(&hoje.to_string(), LADO - 17.0, 24.0, 13.5, FORTE, letra(0.95), 40.0);
    let (cel, x0, ini) = (18.6, 14.0, sistema::primeiro_dia_semana());
    for d in 0..7 {
        let l = ["D", "S", "T", "Q", "Q", "S", "S"][((ini + d) % 7) as usize];
        ui.texto_meio(l, x0 + cel * (d as f32 + 0.5), 43.0, 9.5, FORTE, letra(0.42), cel);
    }
    let vazios = (sistema::dia_semana(ano, mes, 1) + 7 - ini) % 7;
    let total = sistema::dias_no_mes(ano, mes);
    let linhas = (vazios + total).div_ceil(7);
    // mês com seis linhas fica um pouco mais apertado
    let alt = 94.0 / linhas.max(5) as f32;
    for d in 1..=total {
        let n = vazios + d - 1;
        let (cx, cy) = (x0 + cel * ((n % 7) as f32 + 0.5), 54.0 + alt * ((n / 7) as f32 + 0.5));
        let e_hoje = d == hoje;
        if e_hoje {
            ui.circulo(cx, cy, 8.6, cor(VERMELHO, 1.0));
        }
        let fim_de_semana = matches!((ini + n) % 7, 0 | 6);
        let c = if e_hoje { branco(1.0) } else { letra(if fim_de_semana { 0.50 } else { 0.92 }) };
        ui.texto_meio(&d.to_string(), cx, cy, 10.5, if e_hoje { FORTE } else { MEDIO }, c, cel);
    }
}

/// A música que está tocando, com os botões.
fn musica(ui: &mut Ui<Toque>, est: &Estado, w: f32, letra: &dyn Fn(f32) -> Color) {
    let m = &est.midia;
    let q = Ret::novo(16.0, 16.0, 76.0, 76.0);
    match m.capa.as_ref().filter(|_| m.ativa) {
        Some(c) => ui.imagem(c, q, 13.0),
        None => {
            ui.caixa(q, 13.0, letra(0.12));
            ui.icone(Ico::Notas, q.cx(), q.cy(), 34.0, letra(0.6));
        }
    }
    let (x, larg) = (106.0, w - 106.0 - 18.0);
    let (titulo, artista) = if m.ativa { (m.titulo.as_str(), m.artista.as_str()) } else { ("Nada tocando", "Dê play em um app") };
    ui.texto(titulo, x, 44.0, 15.5, FORTE, letra(1.0), larg);
    ui.texto(artista, x, 65.0, 13.0, NORMAL, letra(0.62), larg);
    if m.ativa && m.dur > 0.0 {
        let b = Ret::novo(16.0, 105.0, w - 32.0, 4.0);
        ui.caixa(b, 2.0, letra(0.18));
        let v = (m.agora() / m.dur) as f32;
        ui.caixa(Ret { w: (b.w * v.clamp(0.0, 1.0)).max(4.0), ..b }, 2.0, letra(0.85));
    }
    let a = ui.alfa;
    ui.alfa = if m.ativa { a } else { a * 0.35 };
    for (dx, i, tam, t) in [(-54.0, Ico::Anterior, 19.0, Toque::Anterior), (0.0, if m.tocando { Ico::Pausar } else { Ico::Tocar }, 25.0, Toque::Tocar), (54.0, Ico::Proxima, 19.0, Toque::Proxima)] {
        let r = Ret::novo(w / 2.0 + dx - 17.0, 132.0 - 17.0, 34.0, 34.0);
        if m.ativa && ui.zona(r, t) {
            ui.circulo(r.cx(), r.cy(), 17.0, letra(0.13));
        }
        ui.icone(i, r.cx(), r.cy(), tam, letra(0.95));
    }
    ui.alfa = a;
}

/// A janela em que os ícones da área de trabalho moram.
fn area_de_trabalho() -> Option<HWND> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let tem = |h: HWND| FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok();
        let p = FindWindowW(w!("Progman"), None).ok();
        if let Some(p) = p.filter(|p| tem(*p)) {
            return Some(p);
        }
        let mut h = None;
        while let Ok(n) = FindWindowExW(None, h, w!("WorkerW"), PCWSTR::null()) {
            if tem(n) {
                return Some(n);
            }
            h = Some(n);
        }
        p
    }
}

/// Põe os widgets logo acima da área de trabalho. O Windows+D traz ela para a frente de tudo, e
/// eles precisam ir junto.
pub fn assentar(v: &[HWND]) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let Some(d) = area_de_trabalho() else { return };
    unsafe {
        // os que já estão lá, colados acima dela
        let (mut acima, mut certos) = (GetWindow(d, GW_HWNDPREV).ok(), 0);
        while let Some(a) = acima.filter(|a| v.contains(a)) {
            certos += 1;
            acima = GetWindow(a, GW_HWNDPREV).ok();
        }
        if certos == v.len() {
            return;
        }
        // pôr atrás de uma janela "sempre por cima" deixaria o widget sempre por cima também
        let alta = acima.is_some_and(|a| GetWindowLongW(a, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0);
        let atras_de = if alta { None } else { acima }.unwrap_or(HWND_TOP);
        for h in v {
            let _ = SetWindowPos(*h, Some(atras_de), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn cor_e_idade() {
        let c = |nivel: f32, carregando: bool, seg: u64| Carga { nome: "x".into(), de: De::Notebook, nivel, carregando, lida: Some(SystemTime::now() - Duration::from_secs(seg)) };
        assert_eq!([0.8, 0.2, 0.1].map(|n| cor_da_carga(&c(n, false, 0))), [VERDE, AMARELO, VERMELHO]);
        assert_eq!(cor_da_carga(&c(0.05, true, 0)), VERDE);
        assert_eq!([10, 400, 7300].map(|s| idade(&c(0.5, false, s))), [None, Some("há 6 min".into()), Some("há 2 h".into())]);
    }

    #[test]
    fn um_encaixa_no_outro() {
        let v = [(100, 100, 158, 158)];
        // perto da direita dele e quase na mesma altura: cola ao lado e alinha
        assert_eq!(encaixar((278, 106, 158, 158), &v, 14, 11), (272, 100));
        // embaixo, quase alinhado
        assert_eq!(encaixar((95, 277, 158, 158), &v, 14, 11), (100, 272));
        // longe, fica onde está
        assert_eq!(encaixar((600, 104, 158, 158), &v, 14, 11), (600, 104));
        assert_eq!(encaixar((300, 140, 158, 158), &v, 14, 11), (300, 140));
    }
}
