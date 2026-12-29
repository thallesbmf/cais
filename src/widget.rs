//! Widget na área de trabalho: as rodinhas de bateria, como as do iPhone. Ele fica logo acima do
//! papel de parede, por baixo das janelas, e vai para onde a pessoa arrastar.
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
use crate::texto::*;
use crate::ui::*;
use crate::vidro;

const LADO: f32 = 158.0;
const RAIO: f32 = 26.0;
/// Espaço em volta para a sombra.
const FOLGA: f32 = 26.0;
/// Quantos aparelhos cabem em cada formato.
const NO_PEQUENO: usize = 4;
const NO_MEDIO: usize = 6;

const VERDE: u32 = 0x30D158;
const AMARELO: u32 = 0xFFD60A;
const VERMELHO: u32 = 0xFF453A;

struct Roda {
    c: Carga,
    /// O quanto do anel está pintado.
    cheio: Mola,
}

pub struct Widget {
    pub cam: Camada,
    rodas: Vec<Roda>,
    /// O papel de parede desfocado, o mesmo da dock.
    pub vidro: Option<Arc<Pixmap>>,
    mouse: bool,
    /// Com o mouse em cima, no pequeno, a porcentagem toma o lugar do desenho.
    numeros: Suave,
    /// Onde o mouse segurou, e se já andou o bastante para ser um arrasto.
    pego: Option<((i32, i32), bool)>,
    pub sujo: bool,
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

impl Widget {
    pub fn novo(cam: Camada) -> Widget {
        Widget { cam, rodas: vec![], vidro: None, mouse: false, numeros: Suave::nova(0.0, 16.0), pego: None, sujo: false }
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
        self.sujo = true;
    }

    pub fn quantos(&self) -> usize {
        self.rodas.len()
    }

    fn tamanho(&self, cfg: &Config) -> (f32, f32) {
        match cfg.bateria_medio {
            true => (30.0 + 76.0 * self.rodas.len().clamp(2, NO_MEDIO) as f32, 144.0),
            false => (LADO, LADO),
        }
    }

    /// O canto do widget na tela. Ele guarda a distância até o alto e até a direita: trocar de
    /// formato ou de monitor não joga ele para fora.
    fn canto(&self, cfg: &Config, mon: &Monitor, e: f32) -> (i32, i32) {
        let (w, h) = self.tamanho(cfg);
        let (w, h) = ((w * e) as i32, (h * e) as i32);
        let t = mon.livre;
        let (d, a) = cfg.bateria_lugar;
        let x = t.right - (d * mon.escala) as i32 - w;
        let y = t.top + (a * mon.escala) as i32;
        (x.clamp(t.left, (t.right - w).max(t.left)), y.clamp(t.top, (t.bottom - h).max(t.top)))
    }

    // ------------------------------------------------------------ mouse

    pub fn moveu(&mut self, cfg: &mut Config, mon: &Monitor) {
        self.mouse = true;
        let agora = janela::mouse();
        if let Some((de, andou)) = self.pego {
            let (dx, dy) = (agora.0 - de.0, agora.1 - de.1);
            if andou || dx.abs().max(dy.abs()) > 4 {
                self.pego = Some((agora, true));
                cfg.bateria_lugar.0 -= dx as f32 / mon.escala;
                cfg.bateria_lugar.1 += dy as f32 / mon.escala;
            }
        }
        self.sujo = true;
    }

    pub fn saiu(&mut self) {
        self.mouse = false;
        self.sujo = true;
    }

    pub fn baixo(&mut self) {
        self.pego = Some((janela::mouse(), false));
    }

    /// Devolve `true` se o widget mudou de lugar.
    pub fn cima(&mut self, cfg: &mut Config, mon: &Monitor) -> bool {
        let andou = self.pego.take().is_some_and(|p| p.1);
        if andou {
            // guarda o lugar onde ele parou de verdade, sem o que passou da beirada
            let e = mon.escala * cfg.bateria_tam;
            let (x, y) = self.canto(cfg, mon, e);
            let w = (self.tamanho(cfg).0 * e) as i32;
            cfg.bateria_lugar = ((mon.livre.right - x - w) as f32 / mon.escala, (y - mon.livre.top) as f32 / mon.escala);
        }
        andou
    }

    // ------------------------------------------------------------ desenho

    /// Avança e desenha. Devolve `true` se ainda há movimento.
    pub fn quadro(&mut self, cfg: &Config, escuro: bool, tipos: &Tipos, mon: &Monitor, dt: f32) -> bool {
        self.numeros.ir(if self.mouse && self.pego.is_none() { 1.0 } else { 0.0 });
        let mut mexe = self.numeros.passo(dt);
        for r in &mut self.rodas {
            mexe |= r.cheio.passo(dt);
        }
        let e = mon.escala * cfg.bateria_tam;
        let (w, h) = self.tamanho(cfg);
        let (x, y) = self.canto(cfg, mon, e);
        let folga = (FOLGA * e).ceil();
        let (lp, ap) = ((w * e + 2.0 * folga) as i32, (h * e + 2.0 * folga) as i32);
        let na_tela = Ret::novo(folga, folga, w * e, h * e);
        let mut cam = std::mem::replace(&mut self.cam, Camada::vazia());
        cam.quadro(x - folga as i32, y - folga as i32, lp, ap, |mut p| {
            sombra(&mut p, na_tela, RAIO * e, 18.0 * e, 5.0 * e, 0.26);
            let mut ui: Ui<()> = Ui::nova(p, e, folga, folga, None, tipos);
            let r = Ret::novo(0.0, 0.0, w, h);
            let (tinta, forca) = crate::dock::tinta_do_vidro(escuro);
            match &self.vidro {
                Some(v) => {
                    let k = vidro::PASSO as f32;
                    let (vx, vy) = ((mon.tudo.left - x) as f32 + folga, (mon.tudo.top - y) as f32 + folga);
                    ui.preencher(r, RAIO, v, Transform::from_row(k, 0.0, 0.0, k, vx, vy));
                    ui.caixa(r, RAIO, cor(tinta, forca));
                }
                None => ui.caixa(r, RAIO, cor(tinta, 0.94)),
            }
            ui.contorno(r, RAIO, 1.0, branco(if escuro { 0.14 } else { 0.40 }));
            let letra = |a: f32| if escuro { branco(a) } else { cor(0x101014, a) };
            match (cfg.bateria_medio, self.rodas.len()) {
                (_, 0) => {
                    ui.icone(Ico::BateriaVazia, w / 2.0, h / 2.0 - 16.0, 34.0, letra(0.5));
                    ui.texto_meio("Nenhuma bateria", w / 2.0, h / 2.0 + 14.0, 12.5, MEDIO, letra(0.8), w - 20.0);
                    ui.texto_meio("por perto", w / 2.0, h / 2.0 + 30.0, 12.5, MEDIO, letra(0.8), w - 20.0);
                }
                (true, n) => {
                    let n = n.min(NO_MEDIO);
                    let vao = (w - 30.0) / n as f32;
                    for (i, q) in self.rodas.iter().take(n).enumerate() {
                        let cx = 15.0 + vao * (i as f32 + 0.5);
                        self.roda(&mut ui, q, cx, 50.0, 27.0, 0.0, &letra);
                        self.legenda(&mut ui, q, cx, 101.0, vao - 6.0, &letra);
                    }
                }
                (_, 1) => {
                    let q = &self.rodas[0];
                    self.roda(&mut ui, q, w / 2.0, 58.0, 37.0, 0.0, &letra);
                    self.legenda(&mut ui, q, w / 2.0, 117.0, w - 24.0, &letra);
                }
                _ => {
                    for i in 0..NO_PEQUENO {
                        let (cx, cy) = (46.5 + 65.0 * (i % 2) as f32, 46.5 + 65.0 * (i / 2) as f32);
                        match self.rodas.get(i) {
                            Some(q) => self.roda(&mut ui, q, cx, cy, 26.0, self.numeros.v, &letra),
                            None => ui.arco(cx, cy, 26.0, 0.0, 1.0, 6.5, letra(0.10)),
                        }
                    }
                }
            }
        });
        self.cam = cam;
        self.sujo = false;
        mexe
    }

    fn legenda(&self, ui: &mut Ui<()>, q: &Roda, cx: f32, y: f32, larg: f32, letra: &dyn Fn(f32) -> Color) {
        ui.texto_meio(&format!("{}%", (q.c.nivel * 100.0).round() as i32), cx, y, 17.0, FORTE, letra(1.0), larg);
        let velha = idade(&q.c);
        ui.texto_meio(velha.as_deref().unwrap_or(&q.c.nome), cx, y + 18.0, 11.0, NORMAL, letra(0.62), larg);
    }

    /// Um anel com o desenho do aparelho. `numero`: 0 mostra o desenho; 1, a porcentagem.
    #[allow(clippy::too_many_arguments)]
    fn roda(&self, ui: &mut Ui<()>, q: &Roda, cx: f32, cy: f32, raio: f32, numero: f32, letra: &dyn Fn(f32) -> Color) {
        let g = raio * 0.25;
        // carregando, o raio fica em uma abertura no alto do anel
        let vao = if q.c.carregando { 0.075 } else { 0.0 };
        let velha = idade(&q.c).is_some();
        let forca = if velha { 0.55 } else { 1.0 };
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

/// Põe o widget logo acima da área de trabalho. O Windows+D traz ela para a frente de tudo, e o
/// widget precisa ir junto.
pub fn assentar(w: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let Some(d) = area_de_trabalho() else { return };
    unsafe {
        let acima = GetWindow(d, GW_HWNDPREV).ok();
        if acima == Some(w) {
            return;
        }
        // pôr atrás de uma janela "sempre por cima" deixaria o widget sempre por cima também
        let alta = acima.is_some_and(|a| GetWindowLongW(a, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0);
        let atras_de = if alta { None } else { acima }.unwrap_or(HWND_TOP);
        let _ = SetWindowPos(w, Some(atras_de), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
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
}
