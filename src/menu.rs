//! O menu que abre com o botão direito na dock.
use windows::Win32::Foundation::HWND;

use crate::anim::*;
use crate::grafico::*;
use crate::icones::Ico;
use crate::janela::{self, Camada, Monitor};
use crate::texto::*;
use crate::ui::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum M {
    Janela(HWND),
    Nova(u32),
    Fixar(u32),
    Soltar(u32),
    Fechar(u32),
    AbrirLixeira,
    /// Ações sobre um app do menu Iniciar.
    AppAbrir(usize),
    AppAdmin(usize),
    AppFixar(usize),
    AppPasta(usize),
    AppRemover,
    Bloquear,
    Suspender,
    Reiniciar,
    Desligar,
    Esvaziar,
    Ajustes,
    /// Dos widgets. No de bateria, `true` é o formato em fila.
    WidgetFormato(bool),
    WidgetSegundos,
    WidgetAjustes,
    /// Do Faro.
    FaroConversar,
    FaroGraca,
    FaroAjustes,
    FaroEsconder,
    WidgetTirar(crate::widget::Qual),
    Sair,
}

/// Para que lado o menu se abre, a partir do ponto pedido.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Para {
    Cima,
    Direita,
    Esquerda,
}

pub enum Linha {
    Opcao { texto: String, icone: Option<Ico>, acao: M, perigo: bool },
    Risco,
}

impl Linha {
    pub fn nova(texto: impl Into<String>, icone: Option<Ico>, acao: M) -> Linha {
        Linha::Opcao { texto: texto.into(), icone, acao, perigo: false }
    }
    pub fn perigo(texto: impl Into<String>, icone: Option<Ico>, acao: M) -> Linha {
        Linha::Opcao { texto: texto.into(), icone, acao, perigo: true }
    }
}

const L: f32 = 31.0;
const R: f32 = 11.0;
const F: f32 = 6.0;
const MARGEM: f32 = 34.0;

pub struct Menu {
    pub cam: Camada,
    linhas: Vec<Linha>,
    aparece: Mola,
    aberto: bool,
    de: (i32, i32),
    para: Para,
    mouse: Option<(f32, f32)>,
    zonas: Vec<Zona<M>>,
    larg: f32,
    e: f32,
    forma: Ret,
    pub sujo: bool,
}

impl Menu {
    pub fn novo(cam: Camada) -> Menu {
        Menu {
            cam,
            linhas: vec![],
            aparece: Mola::nova(0.0, 520.0, 38.0).fina(),
            aberto: false,
            de: (0, 0),
            para: Para::Cima,
            mouse: None,
            zonas: vec![],
            larg: 0.0,
            e: 1.0,
            forma: Ret::default(),
            sujo: false,
        }
    }

    pub fn aberto(&self) -> bool {
        self.aberto
    }

    /// Abre encostado neste ponto da tela, em pixels.
    pub fn abrir(&mut self, linhas: Vec<Linha>, de: (i32, i32), para: Para, tipos: &Tipos) {
        self.larg = linhas
            .iter()
            .map(|l| match l {
                Linha::Opcao { texto, .. } => tipos.linha(texto, 13.0, NORMAL, 290.0).larg + 62.0,
                Linha::Risco => 0.0,
            })
            .fold(168.0, f32::max);
        self.linhas = linhas;
        (self.de, self.para) = (de, para);
        self.aberto = true;
        self.mouse = None;
        self.aparece.saltar(0.0);
        self.aparece.ir(1.0);
        self.sujo = true;
    }

    pub fn fechar(&mut self) {
        self.aberto = false;
        self.aparece.ir(0.0);
        self.sujo = true;
    }

    fn altura(&self) -> f32 {
        self.linhas.iter().map(|l| if matches!(l, Linha::Risco) { R } else { L }).sum::<f32>() + 2.0 * F
    }

    fn em_pontos(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.e, y as f32 / self.e)
    }

    pub fn moveu(&mut self, x: i32, y: i32) {
        self.mouse = Some(self.em_pontos(x, y));
        self.sujo = true;
    }

    pub fn saiu(&mut self) {
        self.mouse = None;
        self.sujo = true;
    }

    pub fn cima(&mut self, x: i32, y: i32) -> Option<M> {
        let p = self.em_pontos(x, y);
        let a = self.zonas.iter().find(|z| z.r.tem(p)).map(|z| z.acao)?;
        self.fechar();
        Some(a)
    }

    pub fn clique_global(&mut self) {
        let (x, y) = janela::mouse();
        if self.aberto && !self.forma.tem(((x - self.cam.x) as f32, (y - self.cam.y) as f32)) {
            self.fechar();
        }
    }

    pub fn quadro(&mut self, acento: u32, tipos: &Tipos, mon: &Monitor, dt: f32) -> bool {
        self.e = mon.escala;
        let e = self.e;
        let mexe = self.aparece.passo(dt);
        let (w, h) = (self.larg, self.altura());
        let t = self.aparece.v.clamp(0.0, 1.0);
        let (lp, ap) = (((w + 2.0 * MARGEM) * e) as i32, ((h + 2.0 * MARGEM) * e) as i32);
        let px = |v: f32| (v * e) as i32;
        let anda = px((1.0 - self.aparece.v) * 8.0);
        let (x, y) = match self.para {
            Para::Cima => {
                // sem espaço em cima, abre para baixo
                let alto = self.de.1 - px(h + 10.0);
                (self.de.0 - px(w / 2.0), if alto < mon.tudo.top + px(8.0) { self.de.1 + px(4.0) - anda } else { alto + anda })
            }
            Para::Direita => (self.de.0 + px(10.0) - anda, self.de.1 - px(h / 2.0)),
            Para::Esquerda => (self.de.0 - px(w + 10.0) + anda, self.de.1 - px(h / 2.0)),
        };
        // não deixa sair da tela
        let (tela, f) = (mon.tudo, px(8.0));
        let x = x.clamp(tela.left + f, (tela.right - f - px(w)).max(tela.left + f)) - px(MARGEM);
        let y = y.clamp(tela.top + f, (tela.bottom - f - px(h)).max(tela.top + f)) - px(MARGEM);
        let r = Ret::novo(MARGEM, MARGEM, w, h);
        self.forma = Ret::novo(r.x * e, r.y * e, r.w * e, r.h * e);
        let mouse = self.mouse;
        let mut zonas = vec![];
        let aberto = self.aberto;
        let linhas = &self.linhas;
        self.cam.quadro(x, y, lp, ap, |mut p| {
            sombra(&mut p, self.forma, 14.0 * e, 26.0 * e, 7.0 * e, 0.40 * t);
            let mut ui = Ui::nova(p, e, 0.0, 0.0, mouse, tipos);
            ui.alfa = t;
            ui.clicavel = aberto;
            ui.caixa(r, 14.0, cor(0x1B1B1F, 0.97));
            ui.contorno(r, 14.0, 1.0, branco(0.13));
            let mut y = r.y + F;
            for l in linhas {
                match l {
                    Linha::Risco => {
                        ui.caixa(Ret::novo(r.x + 14.0, y + R / 2.0 - 0.5, w - 28.0, 1.0), 0.0, branco(0.11));
                        y += R;
                    }
                    Linha::Opcao { texto, icone, acao, perigo } => {
                        let q = Ret::novo(r.x + F, y, w - 2.0 * F, L);
                        let s = ui.zona(q, *acao);
                        if s {
                            ui.caixa(q, 9.0, if *perigo { cor(0xE5382F, 1.0) } else { cor(acento, 1.0) });
                        }
                        let c = match (s, perigo) {
                            (true, true) => 0xFFFFFF,
                            (true, false) => tinta_sobre(acento),
                            (false, true) => 0xFF8A80,
                            _ => 0xF2F2F4,
                        };
                        if let Some(i) = icone {
                            ui.icone(*i, q.x + 17.0, q.cy(), 15.0, cor(c, 0.95));
                        }
                        ui.texto(texto, q.x + 34.0, q.cy(), 13.0, NORMAL, cor(c, 1.0), 290.0);
                        y += L;
                    }
                }
            }
            zonas = std::mem::take(&mut ui.zonas);
        });
        self.zonas = zonas;
        self.sujo = false;
        if !self.aberto && self.aparece.parada() {
            self.cam.mostrar(false);
        }
        mexe
    }
}
