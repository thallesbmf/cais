//! Bolinhas no lugar dos botões de minimizar, maximizar e fechar das janelas.
//!
//! Nada é colocado dentro dos outros programas: cada janela ganha uma janelinha nossa por cima
//! do lugar dos botões, pintada com a cor da barra de título dela. Um clique vira o mesmo pedido
//! que o botão de verdade faria.
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CAPTION_BUTTON_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, VK_LBUTTON, VK_LWIN, VK_Z};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::anim::*;
use crate::config::Config;
use crate::grafico::*;
use crate::janela::Camada;
use crate::janelas_abertas::{classe, escondida_pelo_sistema, moldura, transparente};
use crate::luz::Luz;
use crate::olho::{Foto, Pedido, Procura};
use crate::texto::Tipos;
use crate::trabalho::Tarefa;
use crate::ui::*;
use crate::Servicos;

pub const CLASSE: PCWSTR = w!("CaisBotoes");

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum B {
    Fechar,
    Minimizar,
    Maximizar,
}

/// Onde ficam os botões de verdade de uma janela, contando do canto de cima à direita.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Medida {
    pub esquerda: i32,
    pub direita: i32,
    pub alto: i32,
    pub minimiza: bool,
    pub maximiza: bool,
}

/// O que se descobriu de uma janela.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Achado {
    Botoes(Medida),
    /// Não tem botões do Windows, ou eles são desenhados pelo próprio programa.
    Nada,
    /// Não respondeu a tempo; vale perguntar de novo depois.
    Ocupada,
}

fn botao(v: u32) -> bool {
    matches!(v, HTCLOSE | HTMAXBUTTON | HTMINBUTTON)
}

fn perguntar(h: HWND, l: LPARAM) -> std::result::Result<u32, Achado> {
    let mut v = 0usize;
    unsafe {
        SetLastError(WIN32_ERROR(0));
        if SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), l, SMTO_ABORTIFHUNG, 80, Some(&mut v)).0 != 0 {
            return Ok(v as u32);
        }
        // programas abertos como administrador não aceitam perguntas de quem não é
        Err(if GetLastError() == ERROR_ACCESS_DENIED { Achado::Nada } else { Achado::Ocupada })
    }
}

/// O que há neste ponto da tela, segundo a janela ou o pedaço dela que cuida dali.
fn em(h: HWND, x: i32, y: i32) -> std::result::Result<u32, Achado> {
    let l = LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as isize);
    let v = perguntar(h, l)?;
    if botao(v) {
        return Ok(v);
    }
    let mut p = POINT { x, y };
    let f = unsafe {
        let _ = ScreenToClient(h, &mut p);
        ChildWindowFromPointEx(h, p, CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT)
    };
    if f.is_invalid() || f == h {
        return Ok(v);
    }
    perguntar(f, l)
}

/// Pergunta para a janela o que há em cada ponto do canto. Fica no fio de trabalho: uma janela
/// ocupada pode demorar para responder.
pub fn medir(h: isize) -> Achado {
    varrer(HWND(h as *mut _)).unwrap_or_else(|a| a)
}

fn varrer(h: HWND) -> std::result::Result<Achado, Achado> {
    let r = moldura(h);
    let e = unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0;
    let px = |v: f32| (v * e) as i32;
    let y = r.top + px(14.0);
    // de 8 em 8 pontos, da direita para a esquerda
    let (mut achados, mut vazios) = (vec![], 0);
    let mut x = r.right - px(6.0);
    while x > r.left + px(24.0) && x > r.right - px(260.0) {
        match em(h, x, y)? {
            v if botao(v) => {
                achados.push((x, v));
                vazios = 0;
            }
            _ if achados.is_empty() && x < r.right - px(60.0) => return Ok(Achado::Nada),
            _ => vazios += 1,
        }
        if vazios > 3 && !achados.is_empty() {
            break;
        }
        x -= px(8.0).max(4);
    }
    let (Some(&(xf, _)), Some(&(mut esq, _)), Some(&(mut dir, _))) = (achados.iter().find(|a| a.1 == HTCLOSE), achados.last(), achados.first()) else {
        return Ok(Achado::Nada);
    };
    // acerta as pontas pixel a pixel
    while esq > r.left && botao(em(h, esq - 1, y)?) {
        esq -= 1;
    }
    while dir + 1 < r.right && botao(em(h, dir + 1, y)?) {
        dir += 1;
    }
    let mut baixo = y;
    while baixo < r.top + px(60.0) && em(h, xf, baixo + 1)? == HTCLOSE {
        baixo += 1;
    }
    let tem = |q: u32| achados.iter().any(|a| a.1 == q);
    let (mut largo, mut alto) = (r.right - esq, baixo + 1 - r.top);
    // em janelas comuns, quem desenha os botões é o Windows, e os desenha maiores do que a
    // janela responde
    let (mut b, mut w) = (RECT::default(), RECT::default());
    unsafe {
        let sabe = DwmGetWindowAttribute(h, DWMWA_CAPTION_BUTTON_BOUNDS, &mut b as *mut RECT as *mut _, size_of::<RECT>() as u32).is_ok();
        if sabe && b.right > b.left && GetWindowRect(h, &mut w).is_ok() {
            let (l, a) = (r.right - w.left - b.left, w.top + b.bottom - r.top);
            if l > largo && l < largo * 2 {
                largo = l;
            }
            if a > alto && a < alto * 2 {
                alto = a;
            }
        }
    }
    let m = Medida {
        esquerda: largo,
        direita: (r.right - dir - 1).max(0),
        alto,
        minimiza: tem(HTMINBUTTON),
        maximiza: tem(HTMAXBUTTON),
    };
    // coisas estranhas (barras de ferramentas, botões gigantes) ficam como estão
    let normal = m.alto >= px(16.0) && m.alto <= px(56.0) && m.esquerda >= px(20.0) && m.esquerda <= px(240.0);
    Ok(if normal { Achado::Botoes(m) } else { Achado::Nada })
}

// ------------------------------------------------------------------ botões desenhados pelo programa

/// Uma mancha de pixels diferentes do fundo: um sinal, uma letra.
#[derive(Clone, Copy, Debug)]
struct Mancha {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Mancha {
    fn larg(&self) -> f32 {
        (self.x1 - self.x0 + 1) as f32
    }
    fn alt(&self) -> f32 {
        (self.y1 - self.y0 + 1) as f32
    }
    fn cx(&self) -> f32 {
        (self.x0 + self.x1) as f32 / 2.0
    }
    fn cy(&self) -> f32 {
        (self.y0 + self.y1) as f32 / 2.0
    }
}

/// Alguns programas desenham os próprios botões, e o Windows não sabe onde eles ficam. Aqui eles
/// são achados olhando: um traço, um quadrado e um "x", nessa ordem e à mesma distância um do
/// outro. A imagem é o canto de cima à direita da janela.
fn achar_desenhados(bgra: &[u8], w: i32, h: i32, e: f32) -> Option<Medida> {
    let cor = |x: i32, y: i32| {
        let i = ((y * w + x) * 4) as usize;
        (bgra[i + 2] as u32) << 16 | (bgra[i + 1] as u32) << 8 | bgra[i] as u32
    };
    // o que se destaca do fundo da própria linha
    let mut aceso = vec![false; (w * h) as usize];
    for y in 0..h {
        let mut c: Vec<u32> = (0..w).map(|x| cor(x, y)).collect();
        c.sort_unstable_by_key(|p| (p >> 16) * 3 + (p >> 8 & 255) * 6 + (p & 255));
        let fundo = c[c.len() / 2];
        (0..w).for_each(|x| aceso[(y * w + x) as usize] = longe(cor(x, y), fundo) > 44);
    }
    let ve = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && aceso[(y * w + x) as usize];
    // junta os pixels vizinhos, até dois de distância, em manchas
    let (mut visto, mut manchas) = (vec![false; aceso.len()], vec![]);
    for i in 0..aceso.len() {
        if !aceso[i] || visto[i] {
            continue;
        }
        let (x, y) = (i as i32 % w, i as i32 / w);
        let mut m = Mancha { x0: x, y0: y, x1: x, y1: y };
        let mut pilha = vec![(x, y)];
        visto[i] = true;
        while let Some((x, y)) = pilha.pop() {
            (m.x0, m.y0, m.x1, m.y1) = (m.x0.min(x), m.y0.min(y), m.x1.max(x), m.y1.max(y));
            for (dx, dy) in (-2..=2).flat_map(|a| (-2..=2).map(move |b| (a, b))) {
                let j = ((y + dy) * w + x + dx) as usize;
                if ve(x + dx, y + dy) && !visto[j] {
                    visto[j] = true;
                    pilha.push((x + dx, y + dy));
                }
            }
        }
        manchas.push(m);
    }
    let sinal = |m: &Mancha| (6.5 * e..=19.0 * e).contains(&m.larg()) && m.alt() <= 19.0 * e && (5.0 * e..=36.0 * e).contains(&m.cy());
    manchas.retain(sinal);
    let xis = |m: &Mancha| {
        let (cx, cy, r) = (m.cx().round() as i32, m.cy().round() as i32, (m.larg() * 0.16).round().max(1.0) as i32);
        let perto = |x: i32, y: i32, r: i32| (-r..=r).any(|a| (-r..=r).any(|b| ve(x + a, y + b)));
        let meio = perto(cx, cy, 1);
        let pontas = [(m.x0, m.y0), (m.x1, m.y0), (m.x0, m.y1), (m.x1, m.y1)].iter().filter(|p| perto(p.0, p.1, r)).count();
        // no meio de cada lado um "x" é vazio; uma letra ou um ícone cheio não
        let lados = [(cx, m.y0), (cx, m.y1), (m.x0, cy), (m.x1, cy)].iter().filter(|p| perto(p.0, p.1, 0)).count();
        meio && pontas >= 3 && lados <= 1 && (m.larg() - m.alt()).abs() <= 3.0 * e && m.larg() >= 7.0 * e
    };
    for a in manchas.iter().filter(|m| xis(m)) {
        let sobra = w as f32 - a.cx();
        if !(7.0 * e..=40.0 * e).contains(&sobra) {
            continue;
        }
        let quadrado = |m: &&Mancha| (m.larg() - m.alt()).abs() <= 4.0 * e && m.alt() >= 6.5 * e && (m.cy() - a.cy()).abs() <= 3.5 * e;
        for b in manchas.iter().filter(quadrado) {
            let d = a.cx() - b.cx();
            if !(18.0 * e..=62.0 * e).contains(&d) {
                continue;
            }
            let traco = |m: &&Mancha| m.alt() <= 3.6 * e && (b.cx() - m.cx() - d).abs() <= 3.5 * e && (m.cy() - a.cy()).abs() <= 8.0 * e;
            let Some(c) = manchas.iter().find(traco) else { continue };
            let meio = (d / 2.0).min(23.0 * e);
            return Some(Medida {
                esquerda: (w as f32 - c.cx() + meio).round() as i32,
                direita: (sobra - meio).max(0.0).round() as i32,
                alto: ((a.cy() * 2.0).round() as i32 + 1).max(a.y1 + 3),
                minimiza: true,
                maximiza: true,
            });
        }
    }
    None
}

/// Tamanho do canto que é olhado, em pontos.
const CANTO: (f32, f32) = (230.0, 46.0);

fn canto(r: &RECT, e: f32) -> RECT {
    RECT { left: r.right - (CANTO.0 * e) as i32, top: r.top, right: r.right, bottom: r.top + (CANTO.1 * e) as i32 }
}

struct Um {
    dona: HWND,
    cam: Camada,
    m: Medida,
    e: f32,
    maximizada: bool,
    lugar: RECT,
    /// Cor da barra de título, linha por linha.
    fundo: Vec<u32>,
    /// Quando olhar a cor de novo, e quantas vezes: ela muda aos poucos quando a janela troca
    /// de estado.
    olhar: Option<(Instant, u8)>,
    /// A foto da barra de título já foi pedida e ainda não chegou.
    olhando: bool,
    /// Uma cor bem diferente da que estava, esperando aparecer duas vezes seguidas para valer.
    talvez: Option<Vec<u32>>,
    aparece: Suave,
    realce: Suave,
    mouse: Option<(f32, f32)>,
    apertada: Option<B>,
    zonas: Vec<Zona<B>>,
    /// Outra janela passa por cima dos botões.
    coberta: bool,
    /// Nada passa por cima da faixa onde a cor é olhada.
    faixa_livre: bool,
    por_cima: bool,
    sujo: bool,
}

/// O que se sabe de cada janela, para não medir de novo sem motivo.
struct Ficha {
    /// Tamanho, estado, escala e tipo de borda de quando foi medida.
    quando: (i32, bool, u32, u32),
    medida: Option<Medida>,
    pedida: bool,
    /// Programas que demoram para montar a barra de título ganham mais algumas chances.
    chances: u8,
    de_novo: Option<Instant>,
    /// Quando procurar botões desenhados pelo próprio programa, e quantas vezes ainda.
    procurar: Option<(Instant, u8)>,
    desenhados: bool,
}

impl Ficha {
    fn nova() -> Ficha {
        Ficha { quando: Default::default(), medida: None, pedida: false, chances: 3, de_novo: None, procurar: None, desenhados: false }
    }

    /// É hora de perguntar à janela onde ficam os botões dela? `chegou`: ela acabou de vir para a
    /// frente.
    fn perguntar(&mut self, quando: (i32, bool, u32, u32), chegou: bool, agora: Instant) -> bool {
        let mudou = self.quando != quando;
        let vez = self.de_novo.is_some_and(|t| agora >= t) || (chegou && !self.desenhados);
        if self.pedida || !(mudou || vez) {
            return false;
        }
        if mudou {
            (self.quando, self.desenhados) = (quando, false);
            self.chances = self.chances.max(1);
        }
        (self.pedida, self.de_novo) = (true, None);
        true
    }

    fn resposta(&mut self, a: Achado) {
        self.pedida = false;
        if let Achado::Botoes(m) = a {
            (self.medida, self.chances, self.procurar, self.desenhados) = (Some(m), 0, None, false);
            return;
        }
        // o que já foi achado olhando a tela continua valendo: sem isso as bolinhas piscariam a
        // cada pergunta
        if a == Achado::Nada && !self.desenhados {
            self.medida = None;
            self.procurar = Some((daqui(260), 7));
        }
        if self.chances > 0 {
            self.chances -= 1;
            self.de_novo = Some(daqui(1500));
        }
    }
}

/// O mouse desceu no espaço vazio ao lado das bolinhas: dali a janela é arrastada.
#[derive(Clone, Copy)]
struct Puxada {
    dona: HWND,
    mouse: (i32, i32),
    canto: (i32, i32),
    /// Quando o Windows foi avisado para começar a arrastar.
    pedida: Option<Instant>,
}

#[derive(Default)]
pub struct Botoes {
    lista: Vec<Um>,
    fichas: HashMap<isize, Ficha>,
    /// Janela sendo arrastada agora.
    arrasto: Option<HWND>,
    puxada: Option<Puxada>,
    frente: HWND,
    /// Resumo do último diário detalhado, para não repetir.
    retrato: u64,
}

fn cruza(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

fn daqui(ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(ms)
}

fn sempre_no_topo(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

fn do_tamanho_da_tela(h: HWND, r: &RECT) -> bool {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i);
    }
    let t = i.rcMonitor;
    r.left <= t.left && r.top <= t.top && r.right >= t.right && r.bottom >= t.bottom
}

struct Vista {
    h: HWND,
    r: RECT,
    alvo: bool,
}

/// Janelas à vista, da mais alta para a mais baixa.
fn a_vista() -> Vec<Vista> {
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        let v = unsafe { &mut *(l.0 as *mut Vec<Vista>) };
        unsafe {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || transparente(h) || escondida_pelo_sistema(h) {
                return true.into();
            }
            let mut p = 0;
            GetWindowThreadProcessId(h, Some(&mut p));
            let nossa = p == std::process::id();
            let c = classe(h);
            if nossa && matches!(c.as_str(), "CaisBotoes" | "CaisBorda" | "CaisVidro" | "CaisMiniatura") {
                return true.into();
            }
            let r = moldura(h);
            if r.right <= r.left || r.bottom <= r.top {
                return true.into();
            }
            let (estilo, ex) = (GetWindowLongW(h, GWL_STYLE) as u32, GetWindowLongW(h, GWL_EXSTYLE) as u32);
            let do_sistema = matches!(c.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow" | "CaisArquivos");
            // sem barra de título e do tamanho da tela: jogo ou vídeo em tela cheia
            let cheia = estilo & WS_CAPTION.0 != WS_CAPTION.0 && !IsZoomed(h).as_bool() && do_tamanho_da_tela(h, &r);
            // alguns programas tiram o menu do sistema mas continuam com botões de verdade
            let tem_barra = estilo & WS_SYSMENU.0 != 0 || estilo & WS_CAPTION.0 == WS_CAPTION.0;
            let grande = r.right - r.left >= 100 && r.bottom - r.top >= 40;
            // brilhos, avisos e medidores que cobrem a tela inteira sem esconder nada
            let camada = (WS_EX_LAYERED | WS_EX_TOPMOST).0;
            if !nossa && ex & camada == camada && ex & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW).0 != 0 && do_tamanho_da_tela(h, &r) {
                return true.into();
            }
            v.push(Vista { h, r, alvo: !nossa && !do_sistema && !cheia && grande && tem_barra && ex & WS_EX_TOOLWINDOW.0 == 0 });
        }
        true.into()
    }
    let mut v: Vec<Vista> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

impl Um {
    /// Some até a janela parar no lugar novo e a cor dela ser vista de novo. O Windows anima
    /// essas mudanças, e as bolinhas chegariam antes da janela.
    fn sumir(&mut self, ms: u64) {
        self.aparece.saltar(0.0);
        self.fundo.clear();
        self.olhar = Some((daqui(ms), 2));
        self.sujo = true;
    }

    /// Sem nada por cima, as bolinhas ficam acima de tudo: não piscam quando a janela ganha a
    /// vez. Só a `luz` em volta da tela passa sobre elas, como passa sobre a janela. Com algo por
    /// cima, ficam coladas na janela delas, e quem cobre a janela as cobre.
    fn empilhar(&mut self, luz: Option<HWND>) {
        if !self.cam.visivel() {
            return;
        }
        if !self.coberta {
            if !std::mem::replace(&mut self.por_cima, true) {
                self.cam.para_cima();
                if let Some(l) = luz {
                    self.cam.abaixo_de(l);
                }
            }
            return;
        }
        let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        unsafe {
            let acima = || GetWindow(self.dona, GW_HWNDPREV).unwrap_or_default();
            if acima() == self.cam.h {
                return;
            }
            let alta = sempre_no_topo(self.dona);
            if !alta {
                let _ = SetWindowPos(self.cam.h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, f);
            }
            let a = acima();
            if !a.is_invalid() && a != self.cam.h && (alta || !sempre_no_topo(a)) {
                let _ = SetWindowPos(self.cam.h, Some(a), 0, 0, 0, 0, f);
            }
        }
        self.por_cima = false;
    }
}

impl Botoes {
    pub fn limpar(&mut self) {
        self.lista.clear();
        self.fichas.clear();
        self.arrasto = None;
    }

    /// Os ajustes mudaram.
    pub fn redesenhar(&mut self) {
        self.lista.iter_mut().for_each(|u| u.sujo = true);
    }

    /// As cores do sistema mudaram.
    pub fn cores(&mut self) {
        self.lista.iter_mut().for_each(|u| u.olhar = Some((daqui(300), 3)));
    }

    pub fn dono(&self, h: HWND) -> bool {
        self.lista.iter().any(|u| u.cam.h == h)
    }

    pub fn arrastando(&mut self, h: Option<HWND>) {
        self.arrasto = h;
        if h.is_none() {
            for u in &mut self.lista {
                u.olhar.get_or_insert((daqui(60), 1));
            }
        }
    }

    pub fn medida_chegou(&mut self, h: isize, a: Achado) {
        if let Some(f) = self.fichas.get_mut(&h) {
            f.resposta(a);
        }
    }

    /// Chegou uma foto pedida daqui. Devolve `true` se com ela apareceram botões que faltavam.
    pub fn viu(&mut self, mut f: Foto, luz: &Luz) -> bool {
        let (h, r) = (HWND(f.de.janela as *mut _), f.de.r);
        let larg = (r.right - r.left) as usize;
        let cobertas = luz.descontar(&mut f.bgra, &r, f.quando);
        if f.de.procura == Procura::Botoes {
            let Some(ficha) = self.fichas.get_mut(&f.de.janela).filter(|a| a.medida.is_none() && !f.bgra.is_empty()) else { return false };
            // a janela pode ter saído da frente, ou do lugar, enquanto a foto não vinha
            let e = unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0;
            if unsafe { GetForegroundWindow() } == h && canto(&moldura(h), e) == r {
                ficha.medida = achar_desenhados(&f.bgra, r.right - r.left, r.bottom - r.top, e);
                ficha.desenhados = ficha.medida.is_some();
            }
            crate::registro::detalhar(|| format!("botões desenhados em {:?}: {:?}", classe(h), ficha.medida));
            if ficha.desenhados {
                ficha.procurar = None;
            }
            return ficha.desenhados;
        }
        let Some(u) = self.lista.iter_mut().find(|u| u.dona == h) else { return false };
        u.olhando = false;
        if faixa(u) != r || !u.faixa_livre {
            return false;
        }
        let Some(cobertas) = cobertas else {
            u.olhar.get_or_insert((daqui(120), 1));
            return false;
        };
        let mut c = if f.bgra.is_empty() { None } else { cor_da_barra(&f.bgra, larg) };
        if let Some(c) = c.as_mut().filter(|c| cobertas < c.len()) {
            let boa = c[cobertas];
            c[..cobertas].fill(boa);
        }
        crate::registro::detalhar(|| format!("cor de {:?}: {:06X?}, em {} us, {cobertas} linhas sob a luz", classe(h), c.as_ref().and_then(|c| c.get(8)), f.levou));
        if let Some(c) = c {
            // a tela pode ainda mostrar a janela que estava ali antes: uma cor muito diferente só
            // vale se continuar igual logo depois
            if parecidas(&c, &u.fundo) || u.talvez.as_ref().is_some_and(|t| parecidas(t, &c)) {
                u.talvez = None;
                if c != u.fundo {
                    (u.fundo, u.sujo) = (c, true);
                }
            } else {
                u.talvez = Some(c);
                u.olhar = Some((daqui(50), u.olhar.map_or(1, |o| o.1)));
            }
        }
        false
    }

    /// Confere quais janelas estão na tela, onde estão e o que cobre cada uma.
    pub fn conferir(&mut self, cfg: &Config, serv: &Servicos, luz: Option<HWND>) {
        let mut vistas = a_vista();
        let agora = Instant::now();
        let frente = unsafe { GetForegroundWindow() };
        // a Visão de Tarefas e a troca de área de trabalho cobrem tudo, mas ficam fora da lista
        if !frente.is_invalid() && vistas.iter().all(|v| v.h != frente) && !matches!(classe(frente).as_str(), "Progman" | "WorkerW") {
            let r = moldura(frente);
            if do_tamanho_da_tela(frente, &r) && unsafe { !IsIconic(frente).as_bool() } {
                vistas.insert(0, Vista { h: frente, r, alvo: false });
            }
        }
        let trocou = frente != self.frente;
        let arrasto = self.arrasto.or(self.puxada.map(|p| p.dona));
        self.fichas.retain(|k, _| unsafe { IsWindow(Some(HWND(*k as *mut _))) }.as_bool());
        self.lista.retain(|u| vistas.iter().any(|v| v.h == u.dona && v.alvo));
        for (n, v) in vistas.iter().enumerate().filter(|(_, v)| v.alvo) {
            let maximizada = unsafe { IsZoomed(v.h) }.as_bool();
            let dpi = unsafe { GetDpiForWindow(v.h) }.max(96);
            let borda = unsafe { GetWindowLongW(v.h, GWL_STYLE) } as u32 & (WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0;
            // a largura só importa para janelas estreitas, em que os botões podem se rearrumar
            let quando = ((v.r.right - v.r.left).min(420), maximizada, dpi, borda);
            let f = self.fichas.entry(v.h.0 as isize).or_insert_with(Ficha::nova);
            if arrasto.is_none() && f.perguntar(quando, trocou && v.h == frente, agora) {
                let _ = serv.trabalho.send(Tarefa::Botoes(v.h.0 as isize));
            }
            if trocou && v.h == frente && f.medida.is_none() && f.procurar.is_none() && !f.pedida {
                f.procurar = Some((daqui(300), 3));
            }
            if let Some((_, vezes)) = f.procurar.filter(|p| agora >= p.0 && v.h == frente && f.medida.is_none() && arrasto.is_none()) {
                let c = canto(&v.r, dpi as f32 / 96.0);
                let m = crate::janela::mouse();
                let livre = !vistas[..n].iter().any(|o| cruza(&o.r, &c)) && !cruza(&c, &RECT { left: m.0, top: m.1, right: m.0 + 1, bottom: m.1 + 1 });
                if livre {
                    serv.olhar(Pedido { janela: v.h.0 as isize, r: c, procura: Procura::Botoes });
                    // a janela pode ainda estar aparecendo: as primeiras tentativas vêm logo em seguida
                    let espera = match vezes {
                        7 => 300,
                        6 => 450,
                        _ => 1300,
                    };
                    f.procurar = (vezes > 1).then(|| (daqui(espera), vezes - 1));
                }
            }
            let Some(m) = f.medida else {
                self.lista.retain(|u| u.dona != v.h);
                continue;
            };
            let lugar = lugar(&v.r, &m, dpi as f32 / 96.0, cfg);
            let k = match self.lista.iter().position(|u| u.dona == v.h) {
                Some(k) => k,
                None => {
                    let Ok(cam) = Camada::nova(CLASSE, w!("Cais - botões")) else { continue };
                    self.lista.push(Um {
                        dona: v.h,
                        cam,
                        m,
                        e: dpi as f32 / 96.0,
                        maximizada,
                        lugar,
                        fundo: vec![],
                        olhar: Some((daqui(170), 2)),
                        olhando: false,
                        talvez: None,
                        aparece: Suave::nova(0.0, 16.0),
                        realce: Suave::nova(0.0, 20.0),
                        mouse: None,
                        apertada: None,
                        zonas: vec![],
                        coberta: false,
                        faixa_livre: true,
                        por_cima: true,
                        sujo: true,
                    });
                    self.lista.len() - 1
                }
            };
            let u = &mut self.lista[k];
            if u.maximizada != maximizada || u.m != m {
                (u.maximizada, u.m, u.e) = (maximizada, m, dpi as f32 / 96.0);
                u.sumir(260);
            } else if u.lugar != lugar && arrasto != Some(v.h) {
                u.sumir(240);
            }
            if u.lugar != lugar {
                (u.lugar, u.sujo) = (lugar, true);
            }
            if trocou && (u.dona == frente || u.dona == self.frente) {
                u.olhar = Some((daqui(60), 3));
                u.sujo = true;
            }
            let coberta = vistas[..n].iter().any(|o| cruza(&o.r, &lugar));
            if u.coberta && !coberta {
                u.olhar.get_or_insert((daqui(60), 1));
            }
            u.coberta = coberta;
            u.faixa_livre = !vistas[..n].iter().any(|o| cruza(&o.r, &faixa(u)));
            u.empilhar(luz);
        }
        self.frente = frente;
        let retrato = || {
            let mut s = String::from("janelas, de cima para baixo:");
            for v in &vistas {
                let r = &v.r;
                let (e, ex) = unsafe { (GetWindowLongW(v.h, GWL_STYLE) as u32, GetWindowLongW(v.h, GWL_EXSTYLE) as u32) };
                s += &format!("\n    {} {:?} {},{}-{},{} estilo {e:08X} extra {ex:08X}", if v.alvo { "*" } else { " " }, classe(v.h), r.left, r.top, r.right, r.bottom);
                if let Some(f) = self.fichas.get(&(v.h.0 as isize)) {
                    s += &format!(" medida {:?} chances {}", f.medida, f.chances);
                }
                if let Some(u) = self.lista.iter().find(|u| u.dona == v.h) {
                    s += &format!(" coberta {} faixa livre {} cor {:06X?} visivel {} acima de tudo {}", u.coberta, u.faixa_livre, u.fundo.get(8), u.cam.visivel(), u.por_cima);
                }
            }
            s
        };
        if crate::registro::detalhado() {
            let s = retrato();
            let h = s.bytes().fold(5381u64, |h, b| h.wrapping_mul(33) ^ b as u64);
            if std::mem::replace(&mut self.retrato, h) != h {
                crate::registro::detalhar(|| s);
            }
        }
    }

    /// De tempos em tempos a barra de título da janela da frente pode mudar de cor (abas, sites).
    pub fn pulso(&mut self) {
        if let Some(u) = self.lista.iter_mut().find(|u| u.dona == self.frente) {
            u.olhar.get_or_insert_with(|| (Instant::now(), 1));
        }
    }

    /// Há uma cor para olhar daqui a pouco, ou algo se mexendo.
    pub fn ocupado(&self) -> bool {
        self.arrasto.is_some() || self.puxada.is_some() || self.busca().is_some() || self.lista.iter().any(|u| u.sujo || u.olhar.is_some())
    }

    /// Quando procurar os botões da janela da frente, se for por agora. Passou muito da hora,
    /// algo está na frente deles, e a volta de cada segundo dá conta.
    fn busca(&self) -> Option<Instant> {
        let f = self.fichas.get(&(self.frente.0 as isize)).filter(|f| f.medida.is_none())?;
        let (agora, perto) = (Instant::now(), Duration::from_millis(500));
        f.procurar.map(|p| p.0).filter(|t| *t < agora + perto && agora < *t + perto)
    }

    pub fn hora_de_procurar(&self) -> bool {
        self.busca().is_some_and(|t| Instant::now() >= t)
    }

    // ------------------------------------------------------------ mouse

    fn com(&mut self, h: HWND) -> Option<&mut Um> {
        self.lista.iter_mut().find(|u| u.cam.h == h)
    }

    pub fn moveu(&mut self, h: HWND, x: i32, y: i32) {
        if let Some(u) = self.com(h) {
            u.mouse = Some((x as f32 / u.e, y as f32 / u.e));
            u.sujo = true;
        }
    }

    pub fn saiu(&mut self, h: HWND) {
        if let Some(u) = self.com(h) {
            (u.mouse, u.apertada, u.sujo) = (None, None, true);
        }
    }

    pub fn baixo(&mut self, h: HWND, x: i32, y: i32, dois: bool) {
        let Some(u) = self.com(h) else { return };
        let p = (x as f32 / u.e, y as f32 / u.e);
        u.apertada = u.zonas.iter().find(|z| z.r.tem(p)).map(|z| z.acao);
        u.sujo = true;
        if u.apertada.is_none() {
            // fora das bolinhas é barra de título: arrasta a janela, ou maximiza com dois cliques
            let (dona, zoom) = (u.dona, u.maximizada);
            unsafe {
                let _ = SetForegroundWindow(dona);
                if dois {
                    let _ = PostMessageW(Some(dona), WM_SYSCOMMAND, WPARAM(if zoom { SC_RESTORE } else { SC_MAXIMIZE } as usize), LPARAM(0));
                    self.puxada = None;
                    return;
                }
            }
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(dona, &mut r);
            }
            self.puxada = Some(Puxada { dona, mouse: crate::janela::mouse(), canto: (r.left, r.top), pedida: None });
        }
    }

    /// Leva a janela junto com o mouse. Quem arrasta é o próprio Windows, com as divisões de tela
    /// e tudo; se ele não aceitar, a janela é levada daqui.
    fn puxar(&mut self) {
        let Some(p) = &mut self.puxada else { return };
        let solto = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } >= 0;
        if solto || self.arrasto == Some(p.dona) {
            self.puxada = None;
            return;
        }
        let m = crate::janela::mouse();
        let (dx, dy) = (m.0 - p.mouse.0, m.1 - p.mouse.1);
        match p.pedida {
            None if dx.abs().max(dy.abs()) > 4 => {
                p.pedida = Some(Instant::now());
                let l = LPARAM(((m.1 as u16 as u32) << 16 | m.0 as u16 as u32) as isize);
                unsafe {
                    let _ = ReleaseCapture();
                    let _ = PostMessageW(Some(p.dona), WM_SYSCOMMAND, WPARAM((SC_MOVE | HTCAPTION) as usize), l);
                }
            }
            Some(t) if t.elapsed() > Duration::from_millis(180) => unsafe {
                if !IsZoomed(p.dona).as_bool() {
                    let f = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
                    let _ = SetWindowPos(p.dona, None, p.canto.0 + dx, p.canto.1 + dy, 0, 0, f);
                }
            },
            _ => {}
        }
    }

    pub fn cima(&mut self, h: HWND, x: i32, y: i32) {
        let Some(u) = self.com(h) else { return };
        let p = (x as f32 / u.e, y as f32 / u.e);
        let a = u.apertada.take();
        u.sujo = true;
        let Some(b) = u.zonas.iter().find(|z| z.r.tem(p)).map(|z| z.acao).filter(|b| a == Some(*b)) else { return };
        let c = match b {
            B::Fechar => SC_CLOSE,
            B::Minimizar => SC_MINIMIZE,
            B::Maximizar if u.maximizada => SC_RESTORE,
            B::Maximizar => SC_MAXIMIZE,
        };
        unsafe {
            if b != B::Minimizar {
                let _ = SetForegroundWindow(u.dona);
            }
            if b == B::Fechar {
                // as outras duas mudam a janela, e é ela que faz o barulho
                crate::sons::tocar(crate::sons::Quando::Botao);
            }
            let _ = PostMessageW(Some(u.dona), WM_SYSCOMMAND, WPARAM(c as usize), LPARAM(0));
        }
        if b != B::Fechar {
            u.mouse = None;
        }
    }

    pub fn direito(&mut self, h: HWND) {
        // o menu da janela, no mesmo lugar em que o Windows abriria
        let Some(u) = self.com(h) else { return };
        let m = crate::janela::mouse();
        let l = LPARAM(((m.1 as u16 as u32) << 16 | m.0 as u16 as u32) as isize);
        let verde = u.mouse.is_some_and(|p| u.zonas.iter().any(|z| z.acao == B::Maximizar && z.r.tem(p)));
        unsafe {
            let _ = SetForegroundWindow(u.dona);
            if verde {
                // na verde, as divisões de tela do Windows 11
                return crate::janela::teclas(&[VK_LWIN, VK_Z]);
            }
            // 0x313 abre o menu de sistema; é o que a barra de tarefas manda
            let _ = PostMessageW(Some(u.dona), 0x313, WPARAM(0), l);
        }
    }

    // ------------------------------------------------------------ desenho

    pub fn quadro(&mut self, cfg: &Config, tipos: &Tipos, serv: &Servicos, luz: Option<HWND>, dt: f32) -> bool {
        self.puxar();
        let agora = Instant::now();
        let arrasto = self.arrasto.or(self.puxada.filter(|p| p.pedida.is_some()).map(|p| p.dona));
        let frente = self.frente;
        let mut mexe = self.puxada.is_some();
        for u in &mut self.lista {
            if arrasto == Some(u.dona) {
                let lugar = lugar(&moldura(u.dona), &u.m, u.e, cfg);
                if lugar != u.lugar {
                    u.lugar = lugar;
                    if !u.sujo && !u.fundo.is_empty() {
                        // só mudou de lugar: o desenho pronto serve
                        u.cam.mover(lugar.left, lugar.top);
                    } else {
                        u.sujo = true;
                    }
                }
            } else if let Some((_, vezes)) = u.olhar.filter(|o| agora >= o.0 && !u.olhando) {
                u.olhar = (vezes > 1).then(|| (agora + Duration::from_millis(220), vezes - 1));
                let r = faixa(u);
                // coberta, ou de um tamanho estranho, a faixa não diz nada
                if u.faixa_livre && r.bottom > r.top && r.bottom - r.top <= 400 {
                    u.olhando = true;
                    serv.olhar(Pedido { janela: u.dona.0 as isize, r, procura: Procura::Cor });
                }
            }
            let mostra = !u.fundo.is_empty();
            u.aparece.ir(if mostra { 1.0 } else { 0.0 });
            u.realce.ir(if u.mouse.is_some_and(|p| no_grupo(u, cfg, p)) || u.apertada.is_some() { 1.0 } else { 0.0 });
            let m = u.aparece.passo(dt) | u.realce.passo(dt);
            mexe |= m;
            if u.sujo || m {
                u.sujo = false;
                if mostra {
                    pintar(u, cfg, tipos, u.dona == frente);
                }
                if u.cam.visivel() != mostra {
                    u.cam.mostrar(mostra);
                    u.por_cima = false;
                    u.empilhar(luz);
                }
            }
        }
        mexe || arrasto.is_some()
    }
}

/// Onde a cor da barra de título é olhada: uma faixa logo ao lado dos botões.
fn faixa(u: &Um) -> RECT {
    let (larg, vao) = ((26.0 * u.e) as i32, (2.0 * u.e) as i32);
    RECT { left: u.lugar.left - larg - vao, right: u.lugar.left - vao, ..u.lugar }
}

fn longe(a: u32, b: u32) -> u32 {
    [0, 8, 16].iter().map(|d| (a >> d & 255).abs_diff(b >> d & 255)).max().unwrap_or(0)
}

/// Quase as mesmas cores, linha por linha.
fn parecidas(a: &[u32], b: &[u32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).filter(|(a, b)| longe(**a, **b) > 14).count() <= a.len() / 8
}

/// A cor de cada linha de um pedaço de barra de título, ou nada se aquilo não parece uma: uma
/// barra é quase lisa, e um texto ou uma imagem no lugar dela não. De cada linha fica a cor do
/// meio, da mais escura para a mais clara: um ícone ou uma letra ali não estraga.
fn cor_da_barra(bgra: &[u8], larg: usize) -> Option<Vec<u32>> {
    let mut mexidas = 0;
    let mut v: Vec<u32> = bgra
        .chunks_exact(larg * 4)
        .map(|l| {
            let mut c: Vec<u32> = l.chunks_exact(4).map(|p| (p[2] as u32) << 16 | (p[1] as u32) << 8 | p[0] as u32).collect();
            c.sort_unstable_by_key(|p| (p >> 16) * 3 + (p >> 8 & 255) * 6 + (p & 255));
            let m = c[c.len() / 2];
            mexidas += (c.iter().filter(|p| longe(**p, m) <= 12).count() * 10 < c.len() * 6) as usize;
            m
        })
        .collect();
    // as primeiras linhas são a borda da janela, que não é da barra
    if v.len() > 3 {
        (v[0], v[1]) = (v[2], v[2]);
    }
    let saltos = v.windows(2).filter(|p| longe(p[0], p[1]) > 20).count();
    (mexidas * 5 <= v.len() && saltos <= 3).then_some(v)
}

const PASSO: f32 = 1.72;

/// Pedaço da barra de título que as bolinhas ocupam: o dos botões, ou um pouco mais se elas não
/// couberem nele.
fn lugar(r: &RECT, m: &Medida, e: f32, cfg: &Config) -> RECT {
    let n = if m.minimiza || m.maximiza { 2.0 } else { 0.0 };
    let quer = ((cfg.botoes_tam * (n * PASSO + 1.0) + 20.0) * e) as i32;
    RECT { left: r.right - m.esquerda.max(quer), top: r.top, right: r.right - m.direita, bottom: r.top + m.alto }
}

/// Centros das bolinhas, em pontos, da esquerda para a direita.
fn centros(u: &Um, cfg: &Config) -> (Vec<(B, f32)>, f32, f32) {
    let d = cfg.botoes_tam;
    let mut v = if cfg.botoes_mac { vec![B::Fechar, B::Minimizar, B::Maximizar] } else { vec![B::Minimizar, B::Maximizar, B::Fechar] };
    // diálogos sem minimizar nem maximizar ficam só com a vermelha
    if !u.m.minimiza && !u.m.maximiza {
        v = vec![B::Fechar];
    }
    let w = (u.lugar.right - u.lugar.left) as f32 / u.e;
    let h = (u.lugar.bottom - u.lugar.top) as f32 / u.e;
    let fim = w - (d * 0.5 + 12.0 - u.m.direita as f32 / u.e).max(d * 0.5 + 4.0);
    let ini = fim - d * PASSO * (v.len() - 1) as f32;
    (v.into_iter().enumerate().map(|(n, b)| (b, ini + d * PASSO * n as f32)).collect(), h / 2.0 + 0.5, d)
}

fn no_grupo(u: &Um, cfg: &Config, p: (f32, f32)) -> bool {
    let (v, cy, d) = centros(u, cfg);
    let (Some(a), Some(b)) = (v.first(), v.last()) else { return false };
    p.0 > a.1 - d && p.0 < b.1 + d && (p.1 - cy).abs() < d * 1.1
}

fn pintar(u: &mut Um, cfg: &Config, tipos: &Tipos, frente: bool) {
    let e = u.e;
    let (w, h) = (u.lugar.right - u.lugar.left, u.lugar.bottom - u.lugar.top);
    let (lista, cy, d) = centros(u, cfg);
    let a = u.aparece.v.clamp(0.0, 1.0);
    let canto = if u.maximizada || u.m.direita as f32 > 4.0 * e { 0.0 } else { 7.5 * e };
    let mut zonas = vec![];
    let mouse = u.mouse;
    let mut cam = std::mem::replace(&mut u.cam, Camada::vazia());
    cam.alfa = a;
    let (fundo, lugar) = (&u.fundo, u.lugar);
    let (realce, apertada, m) = (u.realce.v, u.apertada, u.m);
    cam.quadro(lugar.left, lugar.top, w, h, |mut p| {
        // a barra de título, sem os botões; um pixel de borda fica de fora
        let borda = if canto > 0.0 { 1 } else { 0 };
        for y in borda..h {
            let c = fundo.get(y as usize).copied().unwrap_or(0);
            let px = [c as u8, (c >> 8) as u8, (c >> 16) as u8, 255];
            let ini = (y * w * 4) as usize;
            for x in 0..w - borda {
                let i = ini + (x * 4) as usize;
                p.data_mut()[i..i + 4].copy_from_slice(&px);
            }
        }
        if canto > 0.0 {
            // acompanha o canto arredondado da janela
            let r = canto;
            for y in 0..(r as i32 + 1).min(h) {
                for x in (w - r as i32 - 1).max(0)..w {
                    let (dx, dy) = (x as f32 + 0.5 - (w as f32 - r), r - (y as f32 + 0.5));
                    if dx > 0.0 && dy > 0.0 {
                        let k = (r - 1.0 - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
                        let i = ((y * w + x) * 4) as usize;
                        p.data_mut()[i..i + 4].iter_mut().for_each(|b| *b = (*b as f32 * k) as u8);
                    }
                }
            }
        }
        let claro = fundo.get(h as usize / 2).is_some_and(|c| (c & 255) + ((c >> 8) & 255) + ((c >> 16) & 255) > 384);
        let mut ui: Ui<B> = Ui::nova(p, e, 0.0, 0.0, mouse, tipos);
        for (b, cx) in &lista {
            let pode = match b {
                B::Fechar => true,
                B::Minimizar => m.minimiza,
                B::Maximizar => m.maximiza,
            };
            // sem foco, ou no modo cinza, a cor só aparece com o mouse perto
            let forca = if !pode { 0.0 } else if frente && !cfg.botoes_cinza { 1.0 } else { realce };
            if pode {
                ui.zona(Ret::novo(cx - d * PASSO / 2.0, cy - d, d * PASSO, d * 2.0), *b);
            }
            bolinha(&mut ui, *b, *cx, cy, d, forca, if pode { realce } else { 0.0 }, apertada == Some(*b), claro);
        }
        zonas = std::mem::take(&mut ui.zonas);
    });
    u.cam = cam;
    u.zonas = zonas;
}

/// Uma bolinha. `forca` é quanto da cor aparece, e `sinal`, quanto do desenho de dentro.
#[allow(clippy::too_many_arguments)]
pub fn bolinha<T: Copy + PartialEq>(ui: &mut Ui<T>, b: B, cx: f32, cy: f32, d: f32, forca: f32, sinal: f32, apertada: bool, claro: bool) {
    let viva = match b {
        B::Fechar => 0xFF5F57,
        B::Minimizar => 0xFEBC2E,
        B::Maximizar => 0x28C840,
    };
    ui.circulo(cx, cy, d / 2.0, if claro { cor(0x000000, 0.17) } else { branco(0.22) });
    if forca > 0.0 {
        ui.circulo(cx, cy, d / 2.0, cor(viva, forca));
        ui.circulo(cx, cy, d / 2.0, cor(0x000000, if apertada { 0.24 } else { 0.0 }));
    }
    if sinal <= 0.02 {
        return;
    }
    let (l, g, c) = (d * 0.27, (d * 0.105).max(1.0), cor(0x000000, 0.56 * sinal));
    let mut traco = |x0: f32, y0: f32, x1: f32, y1: f32| ui.traco(cx + x0, cy + y0, cx + x1, cy + y1, g, c);
    match b {
        B::Fechar => {
            traco(-l * 0.8, -l * 0.8, l * 0.8, l * 0.8);
            traco(-l * 0.8, l * 0.8, l * 0.8, -l * 0.8);
        }
        B::Minimizar => traco(-l, 0.0, l, 0.0),
        B::Maximizar => {
            traco(-l, 0.0, l, 0.0);
            traco(0.0, -l, 0.0, l);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pedaco(larg: usize, alt: usize, f: impl Fn(usize, usize) -> u32) -> Vec<u8> {
        (0..alt).flat_map(|y| (0..larg).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y).to_le_bytes()).collect()
    }

    /// Um canto de janela com os três sinais desenhados à distância `d`.
    fn canto_falso(d: i32, sobra: i32, meio: i32, fundo: u32, tinta: u32) -> Vec<u8> {
        let (w, h) = (CANTO.0 as i32, CANTO.1 as i32);
        let (xa, xb, xc) = (w - sobra, w - sobra - d, w - sobra - 2 * d);
        pedaco(w as usize, h as usize, |x, y| {
            let (x, y) = (x as i32, y as i32);
            let xis = (x - xa).abs() <= 5 && (y - meio).abs() <= 5 && ((x - xa) - (y - meio)).abs().min(((x - xa) + (y - meio)).abs()) == 0;
            let (bx, by) = ((x - xb).abs(), (y - meio).abs());
            let quadrado = bx <= 5 && by <= 5 && (bx == 5 || by == 5);
            let traco = (x - xc).abs() <= 5 && y == meio;
            // um nome ao lado, e o conteúdo da página embaixo
            let nome = (xc - 90..xc - 40).contains(&x) && (y - meio).abs() <= 4 && x % 4 != 0;
            let pagina = y > 40 && x % 7 < 3;
            if xis || quadrado || traco || nome || pagina { tinta } else { fundo }
        })
    }

    #[test]
    fn acha_botoes_desenhados() {
        for (d, sobra, meio) in [(34, 17, 17), (46, 23, 16), (32, 16, 16), (28, 18, 14)] {
            for (fundo, tinta) in [(0x141014, 0xFFFFFF), (0xF4F4F4, 0x202020), (0x171D25, 0x8B95A0)] {
                let m = achar_desenhados(&canto_falso(d, sobra, meio, fundo, tinta), CANTO.0 as i32, CANTO.1 as i32, 1.0);
                let m = m.unwrap_or_else(|| panic!("distância {d}"));
                assert!((m.esquerda - (sobra + 2 * d + d / 2)).abs() <= 1 && m.alto > meio + 5, "{m:?}");
            }
        }
        // sem os três sinais não há o que cobrir
        let so_texto = pedaco(CANTO.0 as usize, CANTO.1 as usize, |x, y| if y > 10 && y < 22 && x % 5 < 2 { 0xFFFFFF } else { 0 });
        assert_eq!(achar_desenhados(&so_texto, CANTO.0 as i32, CANTO.1 as i32, 1.0), None);
        assert_eq!(achar_desenhados(&vec![30; (CANTO.0 * CANTO.1) as usize * 4], CANTO.0 as i32, CANTO.1 as i32, 1.0), None);
    }

    /// Uma janela que não sabe dizer onde estão os botões dela é perguntada mais vezes, e as
    /// bolinhas achadas pelo desenho não somem no meio.
    #[test]
    fn bolinhas_nao_piscam() {
        let m = Medida { esquerda: 108, direita: 0, alto: 32, minimiza: true, maximiza: true };
        let (jeito, depois) = ((420, false, 96, 1), Instant::now() + Duration::from_secs(5));
        let mut f = Ficha::nova();
        assert!(f.perguntar(jeito, true, Instant::now()) && !f.perguntar(jeito, true, depois));
        f.resposta(Achado::Nada);
        assert!(f.medida.is_none() && f.procurar.is_some());
        // achadas olhando a tela
        (f.medida, f.desenhados, f.procurar) = (Some(m), true, None);
        let mut vezes = 0;
        while f.perguntar(jeito, true, depois) {
            f.resposta(Achado::Nada);
            assert!(f.medida == Some(m) && f.procurar.is_none());
            vezes += 1;
        }
        assert_eq!(vezes, 3);
        // maximizada, a janela é olhada de novo
        assert!(f.perguntar((420, true, 96, 1), false, depois));
        f.resposta(Achado::Nada);
        assert!(f.medida.is_none() && f.procurar.is_some());
        // e se ela souber responder, vale a resposta
        (f.medida, f.desenhados, f.procurar) = (Some(m), true, None);
        assert!(f.perguntar((420, true, 96, 1), false, depois));
        let certa = Medida { esquerda: 139, ..m };
        f.resposta(Achado::Botoes(certa));
        assert!(f.medida == Some(certa) && !f.desenhados && !f.perguntar((420, true, 96, 1), false, depois));
    }

    /// Com `CAIS_CANTOS`, confere fotos de verdade: arquivos com largura, altura e os pixels.
    #[test]
    fn cantos_de_verdade() {
        let Some(p) = std::env::var_os("CAIS_CANTOS") else { return };
        for a in std::fs::read_dir(p).unwrap().flatten() {
            let b = std::fs::read(a.path()).unwrap();
            let n = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().unwrap());
            println!("{:?}: {:?}", a.file_name(), achar_desenhados(&b[8..], n(0), n(4), 1.0));
        }
    }

    #[test]
    fn cor_so_de_barra_de_titulo() {
        // lisa, com um ícone no meio
        let v = cor_da_barra(&pedaco(26, 32, |x, y| if (8..16).contains(&x) && (10..20).contains(&y) { 0xFFFFFF } else { 0x000033 }), 26);
        assert!(v.is_some_and(|v| v.iter().all(|c| *c == 0x000033)));
        // clareando de cima para baixo
        assert!(cor_da_barra(&pedaco(26, 32, |_, y| 0x202020 + 0x010101 * y as u32), 26).is_some());
        // linhas de texto de um terminal que ainda estava ali
        assert!(cor_da_barra(&pedaco(26, 32, |x, y| if y % 8 < 5 && x % 3 != 0 { 0xCCCCCC } else { 0x0C0C0C }), 26).is_none());
        assert!(cor_da_barra(&pedaco(26, 32, |_, y| if y % 4 < 2 { 0x606060 } else { 0x101010 }), 26).is_none());
    }
}
