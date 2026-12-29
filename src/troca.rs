//! O Alt+Tab do Cais: as janelas abertas lado a lado, cada uma com a miniatura viva dela.
//!
//! Quem desenha as miniaturas é o próprio Windows, na placa de vídeo. Cada uma é uma janelinha
//! por cima da placa; ícones, títulos e o realce são nossos, na placa de baixo.
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::anim::{Mola, Suave};
use crate::apps;
use crate::config::Jeito;
use crate::cristal::{Cristal, Placa};
use crate::grafico::*;
use crate::imagens::Icone;
use crate::janela::{mouse, Camada, Monitor};
use crate::janelas_abertas::moldura;
use crate::texto::*;
use crate::ui::*;

mod palco;
use palco::{Fonte, Palco};

const CLASSE_MINI: PCWSTR = w!("CaisMiniatura");
const MARGEM: f32 = 44.0;
const RAIO: f32 = 26.0;
const BORDA: f32 = 14.0;
/// Folga entre a beirada do cartão e a miniatura.
const FOLGA: f32 = 10.0;
const CABECA: f32 = 28.0;
const MAX: usize = 24;
/// Quem só quer voltar para a janela anterior solta o Alt antes disso, e nada pisca na tela.
const ESPERA: Duration = Duration::from_millis(110);

// ------------------------------------------------------------------ miniatura

struct Mini {
    h: HWND,
    id: isize,
    /// Onde está agora, e com que força.
    agora: Option<(RECT, u8)>,
}

unsafe extern "system" fn da_mini(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // o mouse é da placa que está embaixo
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

impl Mini {
    fn nova(fonte: HWND) -> Option<Mini> {
        unsafe {
            let inst = GetModuleHandleW(None).ok()?;
            let c = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(da_mini),
                hInstance: inst.into(),
                lpszClassName: CLASSE_MINI,
                ..Default::default()
            };
            RegisterClassExW(&c);
            let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let h = CreateWindowExW(ex, CLASSE_MINI, w!("Cais - miniatura"), WS_POPUP, 0, 0, 1, 1, None, None, Some(inst.into()), None).ok()?;
            let por = |a: DWMWINDOWATTRIBUTE, v: u32| _ = DwmSetWindowAttribute(h, a, &v as *const u32 as *const _, 4);
            por(DWMWA_TRANSITIONS_FORCEDISABLED, 1);
            por(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
            por(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
            match DwmRegisterThumbnail(h, fonte) {
                Ok(id) => Some(Mini { h, id, agora: None }),
                Err(_) => {
                    let _ = DestroyWindow(h);
                    None
                }
            }
        }
    }

    /// `r` é o lugar na tela; `corte`, a parte da janela que interessa (sem a borda invisível).
    fn por(&mut self, r: RECT, corte: Option<RECT>, alfa: f32) {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let alfa = (alfa.clamp(0.0, 1.0) * 255.0) as u8;
        let antes = self.agora.replace((r, alfa));
        if antes == self.agora {
            return;
        }
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | corte.map_or(0, |_| DWM_TNP_RECTSOURCE),
            rcDestination: RECT { left: 0, top: 0, right: w, bottom: h },
            rcSource: corte.unwrap_or_default(),
            opacity: alfa,
            fVisible: true.into(),
            fSourceClientAreaOnly: false.into(),
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(self.id, &p);
            if antes.is_none_or(|a| a.0 != r) {
                let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), r.left, r.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    }
}

impl Drop for Mini {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.id);
            let _ = DestroyWindow(self.h);
        }
    }
}

/// A parte visível da janela, contada a partir do canto dela.
pub fn parte_visivel(h: HWND) -> Option<RECT> {
    let (mut t, v) = (RECT::default(), moldura(h));
    unsafe {
        GetWindowRect(h, &mut t).ok()?;
    }
    let r = RECT { left: v.left - t.left, top: v.top - t.top, right: v.right - t.left, bottom: v.bottom - t.top };
    (r.right > r.left && r.bottom > r.top && r.left >= 0 && r.top >= 0).then_some(r)
}

/// Largura dividida pela altura da janela, mesmo minimizada.
fn proporcao(h: HWND) -> f32 {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let mut r = moldura(h);
    unsafe {
        if IsIconic(h).as_bool() && GetWindowPlacement(h, &mut p).is_ok() {
            r = p.rcNormalPosition;
        }
    }
    let (w, a) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w > 8.0 && a > 8.0 { (w / a).clamp(0.45, 2.6) } else { 1.5 }
}

// ------------------------------------------------------------------ arrumação

/// Reparte cartões de várias larguras em linhas de no máximo `max`.
fn linhas(larguras: &[f32], max: f32) -> Vec<std::ops::Range<usize>> {
    let (mut r, mut ini, mut soma) = (vec![], 0, 0.0);
    for (i, w) in larguras.iter().enumerate() {
        if i > ini && soma + w > max {
            r.push(ini..i);
            (ini, soma) = (i, 0.0);
        }
        soma += w;
    }
    if ini < larguras.len() {
        r.push(ini..larguras.len());
    }
    r
}

struct Cartao {
    h: HWND,
    titulo: String,
    nome: String,
    icone: Option<Arc<Icone>>,
    prop: f32,
    minimizada: bool,
    corte: Option<RECT>,
    mini: Option<Mini>,
    /// O cartão inteiro e a miniatura dentro dele, em pontos, a partir do canto da placa.
    r: Ret,
    foto: Ret,
    linha: usize,
}

/// Uma janela para mostrar.
pub struct Janela {
    pub h: HWND,
    pub nome: String,
    pub icone: Option<Arc<Icone>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Passo {
    Proxima,
    Anterior,
    Acima,
    Abaixo,
}

pub struct Troca {
    pub cam: Camada,
    pub cristal: Option<Cristal>,
    pub aberta: bool,
    cartoes: Vec<Cartao>,
    escolhido: usize,
    desde: Instant,
    /// Já passou da espera: a placa pode aparecer.
    a_vista: bool,
    aparece: Suave,
    realce: [Mola; 4],
    tam: (f32, f32),
    zonas: Vec<Zona<usize>>,
    apertada: Option<usize>,
    /// Onde o mouse estava ao abrir: parado, ele não escolhe nada.
    mouse0: (i32, i32),
    jeito: Jeito,
    palco: Option<Palco>,
    e: f32,
    pub sujo: bool,
}

impl Troca {
    pub fn nova(cam: Camada) -> Troca {
        Troca {
            cam,
            cristal: None,
            aberta: false,
            cartoes: vec![],
            escolhido: 0,
            desde: Instant::now(),
            a_vista: false,
            aparece: Suave::nova(0.0, 26.0),
            realce: [Mola::nova(0.0, 900.0, 54.0); 4],
            tam: (0.0, 0.0),
            zonas: vec![],
            apertada: None,
            mouse0: (0, 0),
            jeito: Jeito::Miniaturas,
            palco: None,
            e: 1.0,
            sujo: false,
        }
    }

    /// Começa uma troca. A primeira da lista é a mais recente.
    pub fn abrir(&mut self, janelas: Vec<Janela>, frente: HWND, volta: bool, jeito: Jeito, mon: &Monitor) {
        self.palco = None;
        self.cartoes = janelas
            .into_iter()
            .take(MAX)
            .map(|j| Cartao {
                titulo: apps::titulo(j.h),
                prop: proporcao(j.h),
                minimizada: unsafe { IsIconic(j.h) }.as_bool(),
                corte: None,
                mini: None,
                r: Ret::default(),
                foto: Ret::default(),
                linha: 0,
                h: j.h,
                nome: j.nome,
                icone: j.icone,
            })
            .collect();
        let n = self.cartoes.len();
        if n == 0 {
            return;
        }
        self.escolhido = match volta {
            true => n - 1,
            // com a área de trabalho na frente, a primeira já é "a anterior"
            false => (self.cartoes[0].h == frente && n > 1) as usize,
        };
        (self.aberta, self.a_vista, self.jeito, self.apertada) = (true, false, jeito, None);
        (self.desde, self.mouse0) = (Instant::now(), mouse());
        self.aparece.saltar(0.0);
        self.arrumar(mon);
        self.realcar(true);
    }

    pub fn andar(&mut self, p: Passo) {
        let n = self.cartoes.len();
        if n == 0 {
            return;
        }
        let k = self.escolhido;
        // no palco há uma fila só
        let p = match p {
            Passo::Abaixo if self.palco.is_some() => Passo::Proxima,
            Passo::Acima if self.palco.is_some() => Passo::Anterior,
            p => p,
        };
        self.escolhido = match p {
            Passo::Proxima => (k + 1) % n,
            Passo::Anterior => (k + n - 1) % n,
            Passo::Acima | Passo::Abaixo => {
                let total = self.cartoes[n - 1].linha + 1;
                let quer = (self.cartoes[k].linha + if p == Passo::Abaixo { 1 } else { total - 1 }) % total;
                let cx = self.cartoes[k].r.cx();
                let perto = |i: &usize| (self.cartoes[*i].r.cx() - cx).abs();
                (0..n).filter(|i| self.cartoes[*i].linha == quer).min_by(|a, b| perto(a).total_cmp(&perto(b))).unwrap_or(k)
            }
        };
        self.realcar(false);
    }

    /// Solta o Alt: devolve a janela escolhida.
    pub fn escolher(&mut self) -> Option<HWND> {
        let h = self.aberta.then(|| self.cartoes.get(self.escolhido).map(|c| c.h)).flatten();
        if let (Some(p), Some(_)) = (&mut self.palco, h) {
            p.fechar(Some(self.escolhido));
        }
        self.fechar();
        h
    }

    /// Qual está marcada agora, pela ordem.
    pub fn marcada(&self) -> Option<usize> {
        self.aberta.then_some(self.escolhido)
    }

    pub fn escolhida(&self) -> Option<HWND> {
        self.cartoes.get(self.escolhido).filter(|_| self.aberta).map(|c| c.h)
    }

    pub fn fechar(&mut self) {
        if let Some(p) = &mut self.palco {
            p.fechar(None);
        }
        self.aberta = false;
        self.aparece.ir(0.0);
        self.sujo = true;
    }

    fn realcar(&mut self, ja: bool) {
        if let Some(p) = &mut self.palco {
            p.ir(self.escolhido);
        }
        if let Some(c) = self.cartoes.get(self.escolhido) {
            for (m, v) in self.realce.iter_mut().zip([c.r.x, c.r.y, c.r.w, c.r.h]) {
                m.ir(v);
                if ja {
                    m.saltar(v);
                }
            }
        }
        self.sujo = true;
    }

    /// Chamada 20 vezes por segundo enquanto a troca está aberta.
    pub fn batida(&mut self, mon: &Monitor, tipos: &Tipos, vidro: Option<&Pixmap>) {
        if !self.a_vista && self.desde.elapsed() >= ESPERA {
            (self.a_vista, self.sujo) = (true, true);
            self.aparece.ir(1.0);
            if self.jeito == Jeito::Palco {
                self.montar_palco(mon, tipos, vidro);
            }
            if self.jeito == Jeito::Miniaturas {
                for c in &mut self.cartoes {
                    // de uma janela minimizada o Windows não guarda a imagem: fica o ícone
                    if !c.minimizada {
                        (c.mini, c.corte) = (Mini::nova(c.h), parte_visivel(c.h));
                    }
                }
            }
        }
        // janelas que fecharam enquanto a troca estava aberta
        let vivas: Vec<bool> = self.cartoes.iter().map(|c| unsafe { IsWindow(Some(c.h)).as_bool() && IsWindowVisible(c.h).as_bool() }).collect();
        if vivas.contains(&false) {
            let mut v = vivas.iter();
            self.cartoes.retain(|_| *v.next().unwrap_or(&true));
            if let Some(p) = &mut self.palco {
                p.manter(&vivas);
            }
            if self.cartoes.is_empty() {
                return self.fechar();
            }
            // a escolhida continua a mesma quando some uma que vinha antes dela
            let sairam = vivas.iter().take(self.escolhido).filter(|v| !**v).count();
            self.escolhido = (self.escolhido - sairam).min(self.cartoes.len() - 1);
            self.arrumar(mon);
            self.realcar(false);
        }
    }

    /// Onde o Windows não deixa montar o palco, ficam as miniaturas comuns.
    fn montar_palco(&mut self, mon: &Monitor, tipos: &Tipos, vidro: Option<&Pixmap>) {
        let v: Vec<Fonte> = self
            .cartoes
            .iter()
            .map(|c| Fonte { h: c.h, nome: c.nome.clone(), icone: c.icone.clone(), corte: if c.minimizada { None } else { parte_visivel(c.h) }, prop: c.prop, minimizada: c.minimizada })
            .collect();
        match Palco::novo(w!("CaisTroca"), &v, self.escolhido, vidro, mon, tipos) {
            Ok(mut p) => {
                p.abrir();
                self.palco = Some(p);
            }
            Err(e) => {
                crate::log!("sem o Alt+Tab em 3D: {e}");
                self.jeito = Jeito::Miniaturas;
                self.arrumar(mon);
                self.realcar(true);
            }
        }
    }

    pub fn em_3d(&self) -> bool {
        self.palco.is_some()
    }

    pub fn e_minha(&self, h: HWND) -> bool {
        h == self.cam.h || self.palco.as_ref().is_some_and(|p| p.e_minha(h))
    }

    /// Dá lugar a cada cartão: se não couberem em três linhas, as miniaturas encolhem.
    fn arrumar(&mut self, mon: &Monitor) {
        let e = mon.escala;
        let max = ((mon.tudo.right - mon.tudo.left) as f32 / e * 0.88).min(1560.0) - 2.0 * BORDA;
        let so_icones = self.jeito == Jeito::Icones;
        let mut alt = if so_icones { 76.0 } else { [220.0, 220.0, 220.0, 190.0, 170.0][self.cartoes.len().min(4)] };
        let (larguras, linhas) = loop {
            let l: Vec<f32> = self
                .cartoes
                .iter()
                .map(|c| if so_icones { alt + 20.0 } else { (alt * c.prop).clamp(118.0, alt * 1.85) + 2.0 * FOLGA })
                .collect();
            let v = linhas(&l, max);
            if v.len() <= 3 || alt < 70.0 {
                break (l, v);
            }
            alt *= 0.88;
        };
        let cabeca = if so_icones { 0.0 } else { CABECA };
        let alt_cartao = cabeca + alt + 2.0 * FOLGA;
        let w = linhas.iter().map(|l| larguras[l.clone()].iter().sum::<f32>()).fold(0.0, f32::max);
        for (n, l) in linhas.iter().enumerate() {
            let mut x = BORDA + (w - larguras[l.clone()].iter().sum::<f32>()) / 2.0;
            let y = BORDA + alt_cartao * n as f32;
            for i in l.clone() {
                let c = &mut self.cartoes[i];
                c.linha = n;
                c.r = Ret::novo(x, y, larguras[i], alt_cartao);
                let (lw, lh) = (larguras[i] - 2.0 * FOLGA, alt);
                // janelas muito largas ou muito estreitas ficam inteiras, com sobra em volta
                let (fw, fh) = if so_icones { (alt, alt) } else if lw / lh > c.prop { (lh * c.prop, lh) } else { (lw, lw / c.prop) };
                c.foto = Ret::novo(x + FOLGA + (lw - fw) / 2.0, y + FOLGA + cabeca + (lh - fh) / 2.0, fw, fh);
                x += larguras[i];
            }
        }
        // com só ícones, o nome do escolhido vai embaixo
        let pe = if so_icones { 24.0 } else { 0.0 };
        self.tam = (w + 2.0 * BORDA, alt_cartao * linhas.len() as f32 + 2.0 * BORDA + pe);
        self.sujo = true;
    }

    #[cfg(feature = "demo")]
    pub fn fingir(&mut self, v: Vec<(&str, f32, Option<Arc<Icone>>)>, jeito: Jeito, mon: &Monitor) {
        self.cartoes = v
            .into_iter()
            .map(|(t, prop, icone)| Cartao {
                h: HWND::default(),
                titulo: t.into(),
                nome: t.into(),
                icone,
                prop,
                minimizada: false,
                corte: None,
                mini: None,
                r: Ret::default(),
                foto: Ret::default(),
                linha: 0,
            })
            .collect();
        (self.aberta, self.a_vista, self.jeito, self.escolhido) = (true, true, jeito, 1);
        self.aparece.saltar(1.0);
        self.arrumar(mon);
        self.realcar(true);
    }

    // ------------------------------------------------------------ mouse

    fn sob(&self, x: i32, y: i32) -> Option<usize> {
        if let Some(p) = &self.palco {
            let (x, y) = mouse();
            return p.sob(x, y);
        }
        let p = (x as f32 / self.e - MARGEM, y as f32 / self.e - MARGEM);
        self.zonas.iter().find(|z| z.r.tem(p)).map(|z| z.acao).filter(|i| *i < self.cartoes.len())
    }

    pub fn moveu(&mut self, x: i32, y: i32) {
        // no palco tudo anda quando a escolha muda: passar por cima não escolhe
        if self.palco.is_some() {
            return;
        }
        let (mx, my) = mouse();
        if (mx - self.mouse0.0).abs().max((my - self.mouse0.1).abs()) < 4 {
            return;
        }
        if let Some(i) = self.sob(x, y).filter(|i| *i != self.escolhido) {
            self.escolhido = i;
            self.realcar(false);
        }
    }

    pub fn baixo(&mut self, x: i32, y: i32) {
        self.apertada = self.sob(x, y);
    }

    /// Clique em um cartão escolhe ele na hora.
    pub fn cima(&mut self, x: i32, y: i32) -> Option<HWND> {
        let i = self.apertada.take()?;
        if self.sob(x, y) != Some(i) {
            return None;
        }
        self.escolhido = i;
        self.escolher()
    }

    /// Botão do meio fecha a janela do cartão.
    pub fn meio(&self, x: i32, y: i32) -> Option<HWND> {
        self.sob(x, y).map(|i| self.cartoes[i].h)
    }

    // ------------------------------------------------------------ desenho

    pub fn na_tela(&self) -> bool {
        self.a_vista && (self.aberta || self.aparece.v > 0.01 || self.palco.is_some())
    }

    pub fn quadro(&mut self, acento: u32, escuro: bool, tipos: &Tipos, mon: &Monitor, dt: f32) -> bool {
        self.sujo = false;
        if !self.na_tela() {
            self.cam.mostrar(false);
            if !self.aberta {
                self.cartoes.clear();
                self.cristal = None;
            }
            return false;
        }
        if let Some(p) = &mut self.palco {
            self.aparece.passo(dt);
            // todas as janelas fecharam no meio do caminho
            let Some(c) = self.cartoes.get(self.escolhido) else {
                self.palco = None;
                return false;
            };
            let mexe = p.quadro(self.escolhido, || (&c.titulo, &c.nome, c.icone.as_ref()), tipos, dt);
            if p.acabou() {
                self.palco = None;
                self.cartoes.clear();
                return false;
            }
            return mexe;
        }
        self.e = mon.escala;
        let e = self.e;
        let mut mexe = self.aparece.passo(dt);
        for m in &mut self.realce {
            mexe |= m.passo(dt);
        }
        let t = self.aparece.v.clamp(0.0, 1.0);
        let (w, h) = self.tam;
        let (lp, ap) = (((w + 2.0 * MARGEM) * e).ceil() as i32, ((h + 2.0 * MARGEM) * e).ceil() as i32);
        let (px, py) = (mon.cx() - lp / 2, (mon.tudo.top + mon.tudo.bottom) / 2 - ap / 2);
        if let Some(c) = &mut self.cristal {
            let p = Placa {
                x: px as f32 + MARGEM * e + 0.5,
                y: py as f32 + MARGEM * e + 0.5,
                w: w * e - 1.0,
                h: h * e - 1.0,
                raio: RAIO * e,
                alfa: t,
            };
            c.por(RECT { left: px, top: py, right: px + lp, bottom: py + ap }, p, self.cam.h);
        }
        let mut cam = std::mem::replace(&mut self.cam, Camada::vazia());
        cam.alfa = t;
        let mut zonas = vec![];
        cam.quadro(px, py, lp, ap, |mut p| {
            let placa = Ret::novo(MARGEM * e, MARGEM * e, w * e, h * e);
            match self.cristal.is_some() {
                true => sombra_oca(&mut p, placa, RAIO * e, 36.0 * e, 10.0 * e, 0.40),
                false => sombra(&mut p, placa, RAIO * e, 36.0 * e, 10.0 * e, 0.40),
            }
            let mut ui: Ui<usize> = Ui::nova(p, e, MARGEM * e, MARGEM * e, None, tipos);
            zonas = self.pintar(&mut ui, acento, escuro);
        });
        cam.mostrar(true);
        self.cam = cam;
        self.zonas = zonas;
        for c in &mut self.cartoes {
            if let Some(m) = &mut c.mini {
                let (x, y) = (px as f32 + (MARGEM + c.foto.x) * e, py as f32 + (MARGEM + c.foto.y) * e);
                let r = RECT { left: x.round() as i32, top: y.round() as i32, right: (x + c.foto.w * e).round() as i32, bottom: (y + c.foto.h * e).round() as i32 };
                m.por(r, c.corte, t);
            }
        }
        mexe
    }

    fn pintar(&self, ui: &mut Ui<usize>, acento: u32, escuro: bool) -> Vec<Zona<usize>> {
        let (w, h) = self.tam;
        let vidro = self.cristal.is_some();
        let tudo = Ret::novo(0.0, 0.0, w, h);
        // o claro do vidro muda com o que está atrás; a tinta escura garante a leitura
        ui.caixa(tudo, RAIO, cor(0x111116, if vidro { if escuro { 0.52 } else { 0.58 } } else { 0.96 }));
        ui.contorno(tudo, RAIO, 1.0, branco(0.16));
        let [x, y, l, a] = self.realce.map(|m| m.v);
        let r = Ret::novo(x, y, l, a);
        ui.caixa(r, 16.0, branco(0.15));
        ui.contorno(r, 16.0, 1.6 * ui.e, cor(acento, 0.95));
        for (n, c) in self.cartoes.iter().enumerate() {
            ui.zona(c.r, n);
            let forte = n == self.escolhido;
            if self.jeito == Jeito::Icones {
                figura(ui, c, c.foto);
                if forte {
                    let t = if c.titulo.is_empty() { &c.nome } else { &c.titulo };
                    let l = ui.tipos.larg(t, 13.0, MEDIO).min(w - 40.0);
                    let cx = c.r.cx().clamp(20.0 + l / 2.0, w - 20.0 - l / 2.0);
                    ui.texto_meio(t, cx, h - 21.0, 13.0, MEDIO, branco(0.96), w - 40.0);
                }
                continue;
            }
            let yc = c.r.y + FOLGA + CABECA / 2.0 - 3.0;
            figura(ui, c, Ret::novo(c.r.x + FOLGA, yc - 9.0, 18.0, 18.0));
            ui.texto(&c.titulo, c.r.x + FOLGA + 25.0, yc, 12.5, if forte { FORTE } else { MEDIO }, branco(if forte { 1.0 } else { 0.78 }), c.r.w - 2.0 * FOLGA - 25.0);
            if c.mini.is_none() {
                ui.caixa(c.foto, 8.0, branco(0.07));
                let lado = (c.foto.h.min(c.foto.w) * 0.42).min(72.0);
                figura(ui, c, Ret::novo(c.foto.cx() - lado / 2.0, c.foto.cy() - lado / 2.0, lado, lado));
            }
        }
        std::mem::take(&mut ui.zonas)
    }
}

fn figura(ui: &mut Ui<usize>, c: &Cartao, r: Ret) {
    match &c.icone {
        Some(i) => ui.imagem(i.para(r.w * ui.e), r, 0.0),
        None => {
            ui.caixa(r, r.w * 0.24, branco(0.16));
            let l: String = c.nome.chars().take(1).flat_map(|c| c.to_uppercase()).collect();
            ui.texto_meio(&l, r.cx(), r.cy(), r.w * 0.5, FORTE, branco(0.9), r.w);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::linhas;

    #[test]
    fn cartoes_em_linhas() {
        assert_eq!(linhas(&[100.0; 3], 400.0), [0..3]);
        assert_eq!(linhas(&[100.0; 5], 250.0), [0..2, 2..4, 4..5]);
        // um cartão mais largo que a linha fica sozinho, e nada se perde
        assert_eq!(linhas(&[500.0, 100.0, 100.0], 250.0), [0..1, 1..3]);
        assert!(linhas(&[], 100.0).is_empty());
    }
}
