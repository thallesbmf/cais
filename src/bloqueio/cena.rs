//! O que aparece na maré: o relógio, a data, a música e os anéis que o mouse deixa na água.
use std::collections::VecDeque;
use std::time::Instant;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use windows::core::*;
use windows::Win32::Foundation::RECT;

use crate::anim::{degrau, Suave};
use crate::config::Config;
use crate::grafico::{branco, cor, Ret};
use crate::icones::Ico;
use crate::mare::{Agua, Dados, Pintor, ALTURA, PISO};
use crate::midia::{Cmd, Midia};
use crate::numeros;
use crate::sistema;
use crate::texto::*;
use crate::ui::Ui;

/// Quanto tempo um algarismo leva para virar o outro.
const VIRADA: f32 = 0.75;
/// Depois disso o relógio das ondas recomeça: com números grandes demais, elas andariam aos trancos.
const CANSA: f32 = 3.0 * 3600.0;
const CARTAO: (f32, f32) = (348.0, 97.0);
const CARTAO_Y: f32 = 722.0;

pub enum Toque {
    Musica(Cmd),
    /// Em cima do cartão, mas em botão nenhum.
    Cartao,
}

/// Onde cada coisa fica, na tela imaginária de 819 de altura.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Medidas {
    larg: f32,
    altura: f32,
    raio: f32,
    /// O alto dos números.
    topo: f32,
    /// O meio da linha da data.
    data: f32,
}

impl Medidas {
    pub fn novas(larg: f32, c: &Config) -> Medidas {
        // em um monitor em pé, o relógio encolhe para caber
        let altura = (214.0 * c.mare_tam).min(larg * 0.235);
        let raio = altura * 0.092 * c.mare_traco;
        let topo = PISO - c.mare_vao - raio - altura;
        Medidas { larg, altura, raio, topo, data: topo - raio - 67.0 }
    }
}

pub struct Cena {
    pub pintor: Pintor,
    tipos: Tipos,
    cfg: Config,
    med: Medidas,
    /// Pixels em cada unidade no monitor do relógio.
    e: f32,
    hora: String,
    virou: Option<(String, Instant)>,
    caixa: [f32; 4],
    data: String,
    onde_data: [f32; 4],
    midia: Midia,
    onde_cartao: [f32; 4],
    pub cartao: f32,
    /// Como se entra, no pé da tela, por uns segundos depois de mexer no mouse.
    texto_da_dica: &'static str,
    dica: Suave,
    dica_ate: Option<Instant>,
    /// A opacidade da dica que está desenhada no cartão.
    dica_feita: f32,
    refazer: bool,
    pingos: VecDeque<(f32, f32, Instant, f32)>,
    ultimo: ((f32, f32), Instant),
    t0: Instant,
    ondas: Suave,
    /// Quando a hora foi conferida pela última vez.
    olhou: Option<Instant>,
}

/// O papel de parede do jeito que ele cobre um monitor.
pub fn papel(r: RECT) -> Pixmap {
    let (w, h) = ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32);
    let img = crate::vidro::arquivo(r).and_then(|a| crate::imagens::do_arquivo(&a, w.max(h) * 2).inspect_err(|e| crate::log!("papel de parede: {e}")).ok());
    img.and_then(|i| cobrir(&i, w, h)).unwrap_or_else(lisa)
}

fn cobrir(i: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let (iw, ih) = (i.width() as f32, i.height() as f32);
    // um pixel a mais de cada lado: a beirada da imagem se mistura com o nada e sairia escura
    let k = ((w + 2) as f32 / iw).max((h + 2) as f32 / ih);
    let mut p = Pixmap::new(w, h)?;
    let t = Transform::from_row(k, 0.0, 0.0, k, (w as f32 - iw * k) / 2.0, (h as f32 - ih * k) / 2.0);
    p.draw_pixmap(0, 0, i.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, t, None);
    // aqui nada pode ser transparente, nem uma imagem que era
    p.data_mut().chunks_exact_mut(4).for_each(|p| p[3] = 255);
    Some(p)
}

/// Sem papel de parede, só uma cor: ela mesma, um pouco mais clara no alto.
fn lisa() -> Pixmap {
    let c = unsafe { windows::Win32::Graphics::Gdi::GetSysColor(windows::Win32::Graphics::Gdi::COLOR_BACKGROUND) };
    let mut p = Pixmap::new(64, 64).expect("tamanho fixo");
    for (y, l) in p.data_mut().chunks_exact_mut(64 * 4).enumerate() {
        let k = 0.34 * (1.0 - y as f32 / 63.0);
        let v = |d: u32| (((c >> d) & 255) as f32 * (1.0 - k) + 120.0 * k) as u8;
        l.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[v(16), v(8), v(0), 255]));
    }
    p
}

/// De 0 a 1, quanto o papel de parede é claro atrás do relógio.
pub fn claridade(p: &Pixmap) -> f32 {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let (mut soma, mut n) = (0.0f32, 0.0f32);
    for y in (h / 5..h * 7 / 10).step_by((h / 40).max(1)) {
        for x in (w / 5..w * 4 / 5).step_by((w / 40).max(1)) {
            let q = &p.data()[(y * w + x) * 4..][..3];
            soma += 0.114 * q[0] as f32 + 0.587 * q[1] as f32 + 0.299 * q[2] as f32;
            n += 255.0;
        }
    }
    degrau(0.55, 0.90, soma / n.max(1.0))
}

fn hora() -> String {
    sistema::hora(false).chars().filter(|c| c.is_ascii_digit() || *c == ':').collect()
}

impl Cena {
    pub fn nova(cfg: &Config) -> Result<Cena> {
        Ok(Cena {
            pintor: Pintor::novo()?,
            tipos: Tipos::novo()?,
            cfg: cfg.clone(),
            med: Medidas::novas(1456.0, cfg),
            e: 1.0,
            hora: String::new(),
            virou: None,
            caixa: [0.0; 4],
            data: String::new(),
            onde_data: [0.0; 4],
            midia: Midia::default(),
            onde_cartao: [0.0; 4],
            cartao: 0.0,
            texto_da_dica: "",
            dica: Suave::nova(0.0, 6.0),
            dica_ate: None,
            dica_feita: 0.0,
            refazer: true,
            pingos: VecDeque::new(),
            ultimo: ((0.0, 0.0), Instant::now()),
            t0: Instant::now(),
            ondas: Suave::nova(1.0, 1.4),
            olhou: None,
        })
    }

    /// Ajusta tudo ao monitor em que o relógio vai ficar.
    pub fn medir(&mut self, r: RECT) {
        self.e = (r.bottom - r.top).max(1) as f32 / ALTURA;
        self.med = Medidas::novas((r.right - r.left) as f32 / self.e, &self.cfg);
        (self.refazer, self.virou) = (true, None);
    }

    pub fn musica(&mut self, m: Midia) {
        (self.midia, self.refazer) = (m, true);
    }

    pub fn dizer(&mut self, dica: &'static str) {
        self.texto_da_dica = dica;
    }

    /// Mostra por uns segundos como se entra.
    pub fn dica(&mut self) {
        self.dica_ate = Some(Instant::now() + std::time::Duration::from_secs(4));
    }

    /// Ninguém está vendo: bom momento para zerar o relógio das ondas.
    pub fn recomecar(&mut self) {
        self.t0 = Instant::now();
        self.pingos.clear();
    }

    /// Anda o que se mexe sozinho. Devolve `true` se algo além da água ainda está mudando.
    pub fn passo(&mut self, dt: f32) -> bool {
        self.dica.ir(if self.dica_ate.is_some_and(|d| d > Instant::now()) { 1.0 } else { 0.0 });
        if self.t0.elapsed().as_secs_f32() > CANSA {
            self.ondas.ir(0.0);
            if self.ondas.v < 0.01 {
                self.recomecar();
            }
        } else {
            self.ondas.ir(1.0);
        }
        self.ondas.passo(dt);
        self.dica.passo(dt) || self.virou.is_some()
    }

    // ------------------------------------------------------------ o mouse

    fn pingar(&mut self, p: (f32, f32), forca: f32) {
        if self.pingos.len() == 6 {
            self.pingos.pop_front();
        }
        self.pingos.push_back((p.0, p.1, Instant::now(), forca));
        self.ultimo = (p, Instant::now());
    }

    pub fn moveu(&mut self, p: (f32, f32)) {
        let (o, quando) = self.ultimo;
        let (andou, tempo) = ((p.0 - o.0).hypot(p.1 - o.1), quando.elapsed().as_secs_f32());
        if p.1 > PISO + 4.0 && tempo > 0.13 && andou > 26.0 {
            self.pingar(p, (0.25 + andou / tempo.min(0.4) / 1400.0).min(0.75));
        }
    }

    pub fn clicou(&mut self, p: (f32, f32)) -> Option<Toque> {
        let (x, y) = (p.0 - (self.med.larg - CARTAO.0) / 2.0, p.1 - CARTAO_Y);
        if self.midia.ativa && self.cartao > 0.5 && (0.0..CARTAO.0).contains(&x) && (0.0..64.0).contains(&y) {
            return Some(match x {
                232.0..264.0 => Toque::Musica(Cmd::Anterior),
                264.0..302.0 => {
                    (self.midia.tocando, self.refazer) = (!self.midia.tocando, true);
                    Toque::Musica(Cmd::Alternar)
                }
                302.0..338.0 => Toque::Musica(Cmd::Proxima),
                _ => Toque::Cartao,
            });
        }
        if p.1 > PISO {
            self.pingar(p, 1.5);
        }
        None
    }

    // ------------------------------------------------------------ as imagens

    /// Refaz o que mudou desde o quadro anterior: quase sempre, nada.
    pub fn preparar(&mut self) -> Result<()> {
        if self.olhou.is_none_or(|t| t.elapsed().as_millis() > 200) {
            self.olhou = Some(Instant::now());
            let agora = hora();
            if agora != self.hora {
                let velha = std::mem::replace(&mut self.hora, agora);
                self.virou = (!velha.is_empty()).then(|| (velha, Instant::now()));
                self.refazer |= self.virou.is_none();
            }
            let data = sistema::data(None, "dddd, d 'de' MMMM");
            self.refazer |= data != self.data;
            self.data = data;
        }
        if let Some((velha, desde)) = &self.virou {
            let k = (desde.elapsed().as_secs_f32() / VIRADA).min(1.0);
            // passa um pouquinho do ponto e volta
            let passa = 1.0 - (1.0 - k).powi(3) * (1.0 - 1.6 * k);
            let velha = velha.clone();
            self.por_hora(Some(&velha), if k < 1.0 { passa } else { 1.0 })?;
            if k >= 1.0 {
                self.virou = None;
            }
        } else if self.refazer {
            self.por_hora(None, 1.0)?;
        }
        if self.refazer {
            self.por_data()?;
        }
        if self.refazer || (self.dica.v - self.dica_feita).abs() > 0.08 || (self.dica.v == 0.0) != (self.dica_feita == 0.0) {
            self.por_cartao()?;
        }
        self.refazer = false;
        Ok(())
    }

    fn por_hora(&mut self, velha: Option<&str>, k: f32) -> Result<()> {
        let m = numeros::mapa(&self.hora, velha, k, self.med.altura, self.med.raio, 2.0);
        self.caixa = [self.med.larg / 2.0 + m.canto.0, self.med.topo + m.canto.1, m.tam.0, m.tam.1];
        self.pintor.placa.mapa(&mut self.pintor.numeros, &m)
    }

    /// Uma folha para desenhar, já na grade de pixels do monitor, e onde ela fica.
    fn folha(&self, x: f32, y: f32, w: f32, h: f32) -> Option<(Pixmap, [f32; 4])> {
        let e = self.e;
        let p = Pixmap::new((w * e).ceil().max(1.0) as u32, (h * e).ceil().max(1.0) as u32)?;
        let onde = [(x * e).round() / e, (y * e).round() / e, p.width() as f32 / e, p.height() as f32 / e];
        Some((p, onde))
    }

    fn por_data(&mut self) -> Result<()> {
        let w = (self.med.larg - 40.0).min(760.0);
        let (mut p, onde) = self.folha((self.med.larg - w) / 2.0, self.med.data - 22.0, w, 44.0).ok_or_else(Error::empty)?;
        let mut ui = Ui::<()>::nova(p.as_mut(), self.e, 0.0, 0.0, None, &self.tipos);
        ui.texto_meio(&self.data, w / 2.0, 22.0, 25.0, FORTE, branco(0.92), w);
        self.onde_data = onde;
        self.pintor.placa.imagem(&mut self.pintor.data, &p)
    }

    fn por_cartao(&mut self) -> Result<()> {
        let (w, h) = CARTAO;
        let (mut p, onde) = self.folha((self.med.larg - w) / 2.0, CARTAO_Y, w, h).ok_or_else(Error::empty)?;
        let mut ui = Ui::<()>::nova(p.as_mut(), self.e, 0.0, 0.0, None, &self.tipos);
        let m = &self.midia;
        if m.ativa {
            let r = Ret::novo(0.0, 0.0, w, 64.0);
            ui.caixa(r, 32.0, cor(0x04050E, 0.59));
            ui.contorno(r, 32.0, 1.0, branco(0.16));
            let capa = Ret::novo(10.0, 10.0, 44.0, 44.0);
            match &m.capa {
                Some(c) => ui.imagem(c, capa, 22.0),
                None => {
                    ui.caixa(capa, 22.0, branco(0.12));
                    ui.icone(Ico::Notas, 32.0, 32.0, 18.0, branco(0.7));
                }
            }
            if m.artista.is_empty() {
                ui.texto(&m.titulo, 66.0, 32.0, 14.5, FORTE, branco(0.96), 164.0);
            } else {
                ui.texto(&m.titulo, 66.0, 23.5, 14.5, FORTE, branco(0.96), 164.0);
                ui.texto(&m.artista, 66.0, 43.0, 12.5, MEDIO, branco(0.65), 164.0);
            }
            ui.icone(Ico::Anterior, 248.0, 32.0, 17.0, branco(0.94));
            ui.icone(if m.tocando { Ico::Pausar } else { Ico::Tocar }, 283.0, 32.0, 20.0, branco(0.94));
            ui.icone(Ico::Proxima, 318.0, 32.0, 17.0, branco(0.94));
        }
        self.dica_feita = self.dica.v;
        if self.dica.v > 0.0 {
            ui.texto_meio(self.texto_da_dica, w / 2.0, 78.0, 13.0, MEDIO, branco(0.62 * self.dica.v), w);
        }
        self.onde_cartao = onde;
        self.pintor.placa.imagem(&mut self.pintor.cartao, &p)
    }

    // ------------------------------------------------------------ o quadro

    /// Tudo o que o desenho precisa saber para um monitor, neste instante.
    pub fn dados(&self, tam: (u32, u32), agua: Agua, principal: bool, claro: f32, recuo: f32, transparente: bool) -> Dados {
        let (e, t, calma) = (tam.1 as f32 / ALTURA, self.t0.elapsed().as_secs_f32(), self.ondas.v);
        let mut d = Dados {
            tela: [tam.0 as f32 / e, ALTURA, t, e],
            agua: [agua.linha, agua.balanco, if agua.cena { 1.0 } else { 0.0 }, self.cfg.mare_ondas * calma],
            numero: [self.med.raio, 0.52, 0.0, claro],
            geral: [0.0, if transparente { 1.0 } else { 0.0 }, recuo, 0.0],
            pingos: [[0.0, 0.0, 9.0, 0.0]; 6],
            ..Default::default()
        };
        if principal {
            // os números boiam devagar, sem sair do lugar
            let boia = 3.2 * (t * 1.25).sin() * calma;
            d.caixa = [self.caixa[0], self.caixa[1] + boia, self.caixa[2], self.caixa[3]];
            (d.onde_data, d.onde_cartao) = (self.onde_data, self.onde_cartao);
            (d.numero[2], d.geral[0]) = (1.0, self.cartao);
            for (v, p) in d.pingos.iter_mut().zip(&self.pingos) {
                *v = [p.0, p.1, p.2.elapsed().as_secs_f32().min(9.0), p.3];
            }
        }
        d
    }

    /// A foto para a tela de bloqueio do Windows: a água e o papel de parede, sem relógio, que lá quem
    /// mostra a hora é ele.
    pub fn retrato(&self, tam: (u32, u32), papel: &Pixmap, claro: f32) -> Result<Pixmap> {
        let mut i = None;
        self.pintor.placa.imagem(&mut i, papel)?;
        let mut d = self.dados(tam, Agua { linha: 590.0, balanco: 1.2, cena: true }, false, claro, 0.0, false);
        d.tela[2] = 6.3;
        self.pintor.retrato(tam, i.as_ref(), &d)
    }

    /// Um minuto virando, parado no meio do caminho.
    #[cfg(feature = "demo")]
    pub fn virando(&mut self, velha: &str, nova: &str, k: f32) -> Result<()> {
        (self.hora, self.olhou, self.virou) = (nova.into(), Some(Instant::now()), None);
        self.por_hora(Some(velha), k)
    }

    /// Um instante qualquer da tela inteira, para conferir o desenho sem abrir janela nenhuma.
    #[cfg(feature = "demo")]
    pub fn instante(&mut self, r: RECT, agua: Agua, t: f32, recuo: f32, pingos: &[(f32, f32, f32, f32)]) -> Result<Pixmap> {
        let papel = papel(r);
        let claro = claridade(&papel);
        self.preparar()?;
        let mut i = None;
        self.pintor.placa.imagem(&mut i, &papel)?;
        let tam = (papel.width(), papel.height());
        let mut d = self.dados(tam, agua, true, claro, recuo, false);
        d.tela[2] = t;
        d.caixa[1] = self.caixa[1] + 3.2 * (t * 1.25).sin();
        for (v, p) in d.pingos.iter_mut().zip(pingos) {
            *v = [p.0, p.1, p.2, p.3];
        }
        self.pintor.retrato(tam, i.as_ref(), &d)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_relogio_cabe_na_tela() {
        for (tam, traco, vao) in [(1.0, 1.0, 56.0), (1.35, 1.5, 120.0), (0.6, 0.6, 10.0)] {
            let c = Config { mare_tam: tam, mare_traco: traco, mare_vao: vao, ..Default::default() };
            // deitado, ultralargo, em pé e 4:3
            for larg in [1456.0, 1911.0, 460.7, 1092.0] {
                let m = Medidas::novas(larg, &c);
                let comprido = 3.34 * m.altura + 2.0 * m.raio;
                assert!(comprido < larg * 0.92, "{larg}: {m:?}");
                assert!(m.data > 16.0, "a data sairia da tela: {m:?}");
                assert!((PISO - (m.topo + m.altura + m.raio) - vao).abs() < 0.01);
            }
        }
    }

    #[test]
    fn papel_cobre_sem_esticar() {
        let mut i = Pixmap::new(200, 100).unwrap();
        i.data_mut().fill(200);
        let p = cobrir(&i, 160, 90).unwrap();
        assert_eq!((p.width(), p.height()), (160, 90));
        assert!(p.data().chunks_exact(4).all(|c| c[3] == 255));
        assert!(claridade(&p) > 0.5);
        assert!(claridade(&Pixmap::new(50, 50).unwrap()) == 0.0);
    }
}
