//! A barra de música: uma placa de vidro na lateral da tela. Aberta, mostra as pastas de música do
//! PC, a busca e os atalhos da pessoa; recolhida, só os desenhos. Embaixo fica o que está tocando,
//! seja no tocador do Cais ou em qualquer outro programa.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::{Color, Pixmap, Transform};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

use crate::anim::*;
use crate::campo::{self, Campo};
use crate::cristal::{Cristal, Placa};
use crate::grafico::*;
use crate::icones::Ico;
use crate::imagens::Icone;
use crate::janela::{self, Camada, Monitor};
use crate::midia::Cmd;
use crate::texto::*;
use crate::tocador::{self, Acervo, Ordem, Tocando};
use crate::trabalho::{Avisa, Nova};
use crate::ui::*;
use crate::{sistema, vidro, Estado, Servicos};

pub const CLASSE: PCWSTR = w!("CaisMusica");

const ABERTA: f32 = 300.0;
const FECHADA: f32 = 72.0;
const ALTURA: f32 = 720.0;
/// Da beirada da tela até a placa, e o espaço da sombra do outro lado.
const VAO: f32 = 12.0;
const FORA: f32 = 26.0;
const RAIO: f32 = 26.0;
/// Quanto fica à vista quando ela se esconde sob uma janela.
const FRESTA: f32 = 5.0;
/// O meio dos desenhos: o mesmo com a barra aberta ou recolhida, para nada pular.
const MEIO: f32 = 36.0;
const TEXTO: f32 = 66.0;
/// Onde a lista começa, e a altura do que fica fixo embaixo dela.
const LISTA: f32 = 112.0;
const PE: f32 = 150.0;
const NOITE: f32 = 44.0;
const SOLTA: Duration = Duration::from_millis(500);

const PARES: [(u32, u32); 6] = [(0xFFB45A, 0xFF5F6D), (0x8E7BFF, 0x4B3FD6), (0x3DDCA4, 0x12907A), (0x5AB8FF, 0x2F6BE0), (0xFF7EB6, 0xC23A8C), (0xFFD65A, 0xE08A1E)];

// ------------------------------------------------------------------ o que a barra guarda

struct Atalho {
    nome: String,
    alvo: String,
    icone: Option<Icone>,
}

#[derive(Clone, PartialEq, Debug)]
enum Vista {
    Inicio,
    Todas,
    Pasta(String),
    Artista(String),
    Artistas,
    NovoAtalho,
    Opcoes,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum T {
    Fundo,
    Abre,
    Opcoes,
    Busca,
    LimpaBusca,
    Todas,
    Artistas,
    Sorteio,
    Pasta(usize),
    TiraPasta(usize),
    MaisPasta,
    Dobra,
    Atalho(usize),
    TiraAtalho(usize),
    MaisAtalho,
    Voltar,
    TocaLista,
    MisturaLista,
    Faixa(usize),
    Artista(usize),
    Noite,
    Alternar,
    Proxima,
    Anterior,
    Misturar,
    Repetir,
    Tempo,
    Volume,
    Mudo,
    Nome,
    Alvo,
    Colar,
    EscolheApp,
    Adiciona,
    Lado(bool),
    Recolhe,
    Reler,
}

struct Pego {
    y: i32,
    centro: f32,
    andou: bool,
}

/// O que está soando agora, venha de onde vier.
struct Som {
    titulo: String,
    artista: String,
    tocando: bool,
    pos: f64,
    dur: f64,
    capa: Option<Arc<Pixmap>>,
    nosso: bool,
}

pub struct Musica {
    pub cam: Camada,
    pub cristal: Option<Cristal>,
    pub vidro: Option<Arc<Pixmap>>,
    avisa: Avisa,
    tocador: Option<tocador::Fio>,
    tocando: Tocando,
    misturar: bool,
    repetir: bool,

    pastas: Vec<String>,
    atalhos: Vec<Atalho>,
    acervo: Arc<Acervo>,
    leu: Option<Instant>,
    lendo: bool,

    vista: Vista,
    /// As faixas da vista, ou as achadas na busca.
    mostradas: Vec<usize>,
    dobradas: bool,
    abre: Mola,
    recolhe: Mola,
    rola: Suave,
    fundo_da_lista: f32,
    noite: Suave,

    busca: Campo,
    nome: Campo,
    alvo: Campo,
    /// 0: nenhum; 1: a busca; 2: o nome; 3: o endereço.
    campo: u8,
    digitou: Instant,
    recado: Option<(String, Instant)>,

    /// Acabou de pedir uma janela de escolher pasta ou app.
    pub pediu: bool,
    pub coberto: bool,
    escondido: bool,
    com_mouse: bool,
    saiu: Option<Instant>,
    mouse: Option<(f32, f32)>,
    zonas: Vec<Zona<T>>,
    apertada: Option<T>,
    pego: Option<Pego>,
    /// Para onde a pessoa está levando a música, antes de soltar.
    levando: Option<f32>,
    trilho: Ret,
    volume: Ret,
    giro: f32,
    girou: Instant,
    /// Onde fica o disco e a linha do tempo, em pixels da janela: só isto se mexe com a música.
    pedaco: RECT,
    canto: (i32, i32),
    e: f32,
    pub sujo: bool,
}

fn arquivo() -> PathBuf {
    crate::registro::pasta().join("musica.txt")
}

/// A pasta de músicas da pessoa.
fn pasta_padrao() -> Option<String> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Music, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Music, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// O que a pessoa colou, do jeito que o Windows sabe abrir. `None`: não parece nada que abra.
fn arrumar_alvo(s: &str, tem_spotify: bool) -> Option<String> {
    let s = s.trim().trim_matches('"').trim();
    let m = s.to_lowercase();
    if let Some(r) = m.strip_prefix("https://open.spotify.com/").filter(|_| tem_spotify) {
        // "intl-pt/playlist/abc?si=..." vira "spotify:playlist:abc"; o código diferencia maiúsculas
        let r = &s[s.len() - r.len()..];
        let r = r.split(['?', '#']).next().unwrap_or("");
        let v: Vec<&str> = r.split('/').filter(|p| !p.is_empty() && !p.starts_with("intl-")).collect();
        if let [tipo, id] = v[..] {
            return Some(format!("spotify:{tipo}:{id}"));
        }
    }
    let site = m.starts_with("https://") || m.starts_with("http://") || m.starts_with("spotify:");
    if site && !m.contains(char::is_whitespace) {
        return Some(s.into());
    }
    if s.len() > 2 && std::path::Path::new(s).is_absolute() && std::path::Path::new(s).exists() {
        return Some(s.into());
    }
    // "youtube.com/abc", sem o começo
    let dono = m.split('/').next().unwrap_or("");
    let site = dono.contains('.') && !m.contains(char::is_whitespace) && !m.contains('\\') && !m.contains(':');
    site.then(|| format!("https://{s}"))
}

/// Um nome para o atalho, quando a pessoa não escreveu nenhum.
fn nome_do_alvo(s: &str) -> String {
    if s.starts_with("spotify:") {
        return "Spotify".into();
    }
    if let Some((_, r)) = s.split_once("://") {
        let d = r.split('/').next().unwrap_or(r).trim_start_matches("www.");
        return d.into();
    }
    std::path::Path::new(s).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| s.into())
}

fn relogio(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn quantas(n: usize) -> String {
    if n == 1 { "1 música".into() } else { format!("{n} músicas") }
}

/// Sem acento e em minúsculas, para a busca achar "coracao" em "Coração".
fn simples(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// A cor que mais aparece na capa, para a luz do fundo.
fn cor_da_capa(p: &Pixmap) -> u32 {
    let (mut s, mut peso) = ([0.0f32; 3], 0.0f32);
    for q in p.data().chunks_exact(4).step_by(37) {
        let (a, b) = (q[..3].iter().max().unwrap(), q[..3].iter().min().unwrap());
        let k = 1.0 + (*a - *b) as f32;
        (0..3).for_each(|i| s[i] += q[i] as f32 * k);
        peso += k;
    }
    // as imagens daqui guardam azul, verde e vermelho, nesta ordem
    let [b, g, r] = s.map(|v| (v / peso.max(1.0)) as u32);
    r << 16 | g << 8 | b
}

/// Pergunta por uma pasta ou por um arquivo, em um fio próprio: a janela espera pela pessoa.
fn escolher(pasta: bool, avisa: Avisa) {
    std::thread::spawn(move || {
        crate::casca::com_casca(|| unsafe {
            use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
            use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
            let r = || -> windows::core::Result<String> {
                let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
                let o = d.GetOptions()? | FOS_FORCEFILESYSTEM;
                d.SetOptions(if pasta { o | FOS_PICKFOLDERS } else { o | FOS_NODEREFERENCELINKS })?;
                // o começo do título diz ao Cais que esta janela pode ganhar a cara dele
                d.SetTitle(if pasta { w!("Cais: escolher uma pasta de músicas") } else { w!("Cais: escolher um app ou arquivo") })?;
                d.Show(None)?;
                let p = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                Ok(s)
            };
            if let Ok(s) = r() {
                avisa.mandar(Nova::Escolhido(pasta, s));
            }
        })
    });
}

impl Musica {
    pub fn nova(avisa: Avisa, noite: bool, aberta: bool) -> windows::core::Result<Musica> {
        let mut m = Musica {
            cam: Camada::nova(CLASSE, w!("Cais - música"))?,
            cristal: None,
            vidro: None,
            avisa,
            tocador: None,
            tocando: Tocando::default(),
            misturar: false,
            repetir: false,
            pastas: vec![],
            atalhos: vec![],
            acervo: Arc::default(),
            leu: None,
            lendo: false,
            vista: Vista::Inicio,
            mostradas: vec![],
            dobradas: false,
            abre: Mola::nova(if aberta { 1.0 } else { 0.0 }, 300.0, 31.0).fina(),
            recolhe: Mola::nova(0.0, 260.0, 30.0).fina(),
            rola: Suave::nova(0.0, 18.0),
            fundo_da_lista: 0.0,
            noite: Suave::nova(if noite { 1.0 } else { 0.0 }, 10.0),
            busca: Campo::default(),
            nome: Campo::default(),
            alvo: Campo::default(),
            campo: 0,
            digitou: Instant::now(),
            recado: None,
            pediu: false,
            coberto: false,
            escondido: false,
            com_mouse: false,
            saiu: None,
            mouse: None,
            zonas: vec![],
            apertada: None,
            pego: None,
            levando: None,
            trilho: Ret::default(),
            volume: Ret::default(),
            giro: 0.0,
            girou: Instant::now(),
            pedaco: RECT::default(),
            canto: (0, 0),
            e: 1.0,
            sujo: true,
        };
        m.ler();
        m.pedir_icones();
        m.reler();
        Ok(m)
    }

    fn ler(&mut self) {
        let Ok(s) = std::fs::read_to_string(arquivo()) else {
            self.pastas.extend(pasta_padrao());
            let spotify = if crate::ponte::tem_dono("spotify") { "spotify:" } else { "https://open.spotify.com" };
            for (n, a) in [("Spotify", spotify), ("YouTube Music", "https://music.youtube.com")] {
                self.atalhos.push(Atalho { nome: n.into(), alvo: a.into(), icone: None });
            }
            return self.salvar();
        };
        for l in s.lines() {
            match l.split_once(" = ") {
                Some(("pasta", p)) => self.pastas.push(p.into()),
                Some(("atalho", r)) => {
                    if let Some((nome, alvo)) = r.split_once('|') {
                        self.atalhos.push(Atalho { nome: nome.into(), alvo: alvo.into(), icone: None });
                    }
                }
                Some(("misturar", v)) => self.misturar = v == "sim",
                Some(("repetir", v)) => self.repetir = v == "sim",
                _ => {}
            }
        }
    }

    fn salvar(&self) {
        let b = |v| if v { "sim" } else { "nao" };
        let mut s = format!("misturar = {}\nrepetir = {}\n", b(self.misturar), b(self.repetir));
        self.pastas.iter().for_each(|p| s += &format!("pasta = {p}\n"));
        self.atalhos.iter().for_each(|a| s += &format!("atalho = {}|{}\n", a.nome.replace(['|', '\n'], " "), a.alvo));
        if let Err(e) = std::fs::write(arquivo(), s) {
            crate::log!("não salvou a barra de música: {e}");
        }
    }

    /// Procura as músicas de novo, sem travar nada.
    fn reler(&mut self) {
        if !self.lendo {
            (self.lendo, self.leu, self.sujo) = (true, Some(Instant::now()), true);
            tocador::procurar(self.pastas.clone(), self.avisa.clone());
        }
    }

    fn pedir_icones(&self) {
        let v: Vec<String> = self.atalhos.iter().filter(|a| a.icone.is_none() && !a.alvo.contains("://") && !a.alvo.starts_with("spotify:")).map(|a| a.alvo.clone()).collect();
        if v.is_empty() {
            return;
        }
        let avisa = self.avisa.clone();
        std::thread::spawn(move || {
            crate::casca::com_casca(|| {
                for a in v {
                    if let Some(i) = crate::apps::detalhar(&a, &Default::default(), 0, &mut Default::default()).icone {
                        avisa.mandar(Nova::IconeDaMusica(a, i));
                    }
                }
            })
        });
    }

    // -------------------------------------------------------------- o que chega de fora

    pub fn chegou_acervo(&mut self, a: Arc<Acervo>) {
        self.lendo &= !a.pronto;
        self.acervo = a;
        self.montar();
        self.sujo = true;
    }

    pub fn chegou_icone(&mut self, alvo: &str, i: Icone) {
        if let Some(a) = self.atalhos.iter_mut().find(|a| a.alvo == alvo) {
            (a.icone, self.sujo) = (Some(i), true);
        }
    }

    pub fn tocador_disse(&mut self, t: Tocando) {
        (self.tocando, self.sujo) = (t, true);
    }

    pub fn escolhido(&mut self, pasta: bool, s: String) {
        if pasta {
            if !self.pastas.iter().any(|p| p.eq_ignore_ascii_case(&s)) {
                self.pastas.push(s);
                self.salvar();
                self.lendo = false;
                self.reler();
            }
        } else {
            por(&mut self.alvo, &s);
            if self.nome.letras.is_empty() {
                por(&mut self.nome, &nome_do_alvo(&s));
            }
        }
        self.sujo = true;
    }

    fn ordem(&mut self, o: Ordem) {
        let (misturar, repetir) = (self.misturar, self.repetir);
        if self.tocador.is_none() {
            self.tocador = tocador::iniciar(self.avisa.clone());
            if let Some(t) = &self.tocador {
                t.mandar(Ordem::Misturar(misturar));
                t.mandar(Ordem::Repetir(repetir));
            }
        }
        if let Some(t) = &self.tocador {
            t.mandar(o);
        }
    }

    fn som(&self, est: &Estado) -> Option<Som> {
        let (t, m) = (&self.tocando, &est.midia);
        let tem = !t.faixa.caminho.is_empty();
        if tem && (t.tocando || !m.tocando) {
            let f = &t.faixa;
            let artista = t.erro.clone().unwrap_or_else(|| f.artista.clone());
            return Some(Som { titulo: f.titulo.clone(), artista, tocando: t.tocando, pos: t.agora(), dur: f.dur, capa: t.capa.clone(), nosso: true });
        }
        m.ativa.then(|| Som { titulo: m.titulo.clone(), artista: m.artista.clone(), tocando: m.tocando, pos: m.agora(), dur: m.dur, capa: m.capa.clone(), nosso: false })
    }

    // -------------------------------------------------------------- listas

    fn montar(&mut self) {
        let a = &self.acervo;
        let q = simples(self.busca.texto().trim());
        let da = |v: &[tocador::Lista], f: &dyn Fn(&tocador::Lista) -> bool| v.iter().find(|l| f(l)).map(|l| l.faixas.clone()).unwrap_or_default();
        self.mostradas = if !q.is_empty() {
            let palavras: Vec<&str> = q.split_whitespace().collect();
            let serve = |f: &tocador::Faixa| {
                let t = simples(&format!("{} {} {}", f.titulo, f.artista, f.album));
                palavras.iter().all(|p| t.contains(p))
            };
            (0..a.faixas.len()).filter(|i| serve(&a.faixas[*i])).collect()
        } else {
            match &self.vista {
                Vista::Todas => {
                    let mut v: Vec<usize> = (0..a.faixas.len()).collect();
                    v.sort_by_cached_key(|i| simples(&a.faixas[*i].titulo));
                    v
                }
                Vista::Pasta(p) => da(&a.listas, &|l| l.pasta == *p),
                Vista::Artista(n) => da(&a.artistas, &|l| l.nome == *n),
                _ => vec![],
            }
        };
    }

    fn ver(&mut self, v: Vista) {
        (self.vista, self.campo, self.recado, self.sujo) = (v, 0, None, true);
        self.busca.limpar();
        self.rola.saltar(0.0);
        self.montar();
    }

    fn tocar_mostradas(&mut self, n: usize, est: &Estado, serv: &Servicos) {
        let v: Vec<tocador::Faixa> = self.mostradas.iter().map(|i| self.acervo.faixas[*i].clone()).collect();
        self.tocar(v, n, est, serv);
    }

    fn tocar(&mut self, v: Vec<tocador::Faixa>, n: usize, est: &Estado, serv: &Servicos) {
        if v.is_empty() {
            return;
        }
        // duas músicas ao mesmo tempo, não: a do outro programa para
        if est.midia.tocando && !self.tocando.tocando {
            let _ = serv.midia.send(Cmd::Alternar);
        }
        self.ordem(Ordem::Tocar(v, n));
    }

    // -------------------------------------------------------------- lugar

    fn onde(&self, y: f32, area: &Monitor) -> (f32, f32, f32) {
        let e = area.escala;
        let total = (area.livre.bottom - area.livre.top) as f32 / e;
        let h = ALTURA.min(total - 2.0 * VAO);
        (e, h, VAO + (total - 2.0 * VAO - h).max(0.0) * y)
    }

    fn largura(&self) -> f32 {
        mistura(FECHADA, ABERTA, self.abre.v)
    }

    pub fn lugar(&self, cfg: &crate::config::Config, area: &Monitor) -> RECT {
        let (e, h, y) = self.onde(cfg.musica_y, area);
        let t = area.livre;
        let l = ((VAO + if self.abre.alvo > 0.5 { ABERTA } else { FECHADA }) * e) as i32;
        let (left, right) = if cfg.musica_direita { (t.right - l, t.right) } else { (t.left, t.left + l) };
        RECT { left, top: t.top + (y * e) as i32, right, bottom: t.top + ((y + h) * e) as i32 }
    }

    pub fn esconder(&mut self, sim: bool) {
        if self.escondido != sim {
            (self.escondido, self.sujo) = (sim, true);
            if sim {
                self.campo = 0;
                self.cam.mostrar(false);
                if let Some(c) = &mut self.cristal {
                    c.mostrar(false, self.cam.h);
                }
            }
        }
    }

    pub fn dono(&self, h: HWND) -> bool {
        self.cam.h == h
    }

    // -------------------------------------------------------------- mouse e teclado

    fn sob_o_mouse(&self) -> Option<T> {
        self.mouse.and_then(|p| self.zonas.iter().rev().find(|z| z.r.tem(p))).map(|z| z.acao)
    }

    pub fn moveu(&mut self, x: i32, y: i32, est: &mut Estado, serv: &Servicos, area: &Monitor) {
        (self.com_mouse, self.saiu) = (true, None);
        let p = (x as f32 / self.e, y as f32 / self.e);
        (self.mouse, self.sujo) = (Some(p), true);
        match self.apertada {
            Some(T::Tempo) => self.levando = Some(((p.0 - self.trilho.x) / self.trilho.w).clamp(0.0, 1.0)),
            Some(T::Volume) => self.por_volume(((p.0 - self.volume.x) / self.volume.w).clamp(0.0, 1.0), est, serv),
            _ => {}
        }
        if let Some(g) = &mut self.pego {
            let (mx, my) = janela::mouse();
            let d = my - g.y;
            // só vira arrasto depois de andar; na horizontal, só se passar do meio da tela
            g.andou |= d.abs() > 8;
            let outro = (mx > area.cx()) != est.cfg.musica_direita;
            if outro {
                g.andou = true;
                est.cfg.musica_direita ^= true;
            }
            if g.andou {
                let c = g.centro;
                let (e, h, _) = self.onde(0.0, area);
                let sobra = ((area.livre.bottom - area.livre.top) as f32 / e - 2.0 * VAO - h).max(1.0);
                est.cfg.musica_y = (c + d as f32 / e / sobra).clamp(0.0, 1.0);
            }
        }
    }

    pub fn saiu(&mut self) {
        (self.mouse, self.saiu, self.sujo) = (None, Some(Instant::now()), true);
    }

    fn por_volume(&mut self, v: f32, est: &mut Estado, serv: &Servicos) {
        serv.audio.definir(v);
        est.som = serv.audio.nivel();
        self.sujo = true;
    }

    pub fn baixo(&mut self, est: &mut Estado, serv: &Servicos) {
        self.apertada = self.sob_o_mouse();
        let Some(p) = self.mouse else { return };
        match self.apertada {
            Some(T::Tempo) => self.levando = Some(((p.0 - self.trilho.x) / self.trilho.w).clamp(0.0, 1.0)),
            Some(T::Volume) => self.por_volume(((p.0 - self.volume.x) / self.volume.w).clamp(0.0, 1.0), est, serv),
            Some(T::Fundo) => self.pego = Some(Pego { y: janela::mouse().1, centro: est.cfg.musica_y, andou: false }),
            _ => {}
        }
        if !matches!(self.apertada, Some(T::Busca | T::Nome | T::Alvo)) {
            self.campo = 0;
        }
        self.sujo = true;
    }

    /// Devolve `true` se os ajustes do Cais mudaram.
    pub fn cima(&mut self, est: &mut Estado, serv: &Servicos) -> bool {
        self.sujo = true;
        let a = self.apertada.take();
        if self.pego.take().is_some_and(|g| g.andou) {
            return true;
        }
        if let (Some(T::Tempo), Some(v)) = (a, self.levando.take()) {
            if let Some(s) = self.som(est) {
                let t = v as f64 * s.dur;
                match s.nosso {
                    true => self.ordem(Ordem::Ir(t)),
                    false => _ = serv.midia.send(Cmd::Ir(t)),
                }
            }
            return false;
        }
        let Some(a) = a.filter(|a| self.sob_o_mouse() == Some(*a)) else { return false };
        if !matches!(a, T::Fundo | T::Tempo | T::Volume | T::Busca | T::Nome | T::Alvo) {
            crate::sons::tocar(crate::sons::Quando::Botao);
        }
        self.agir(a, est, serv)
    }

    fn agir(&mut self, a: T, est: &mut Estado, serv: &Servicos) -> bool {
        let aberta = self.abre.alvo > 0.5;
        match a {
            T::Fundo | T::Tempo | T::Volume => {}
            T::Abre => return self.abrir(!aberta, est),
            T::Opcoes => self.ver(if self.vista == Vista::Opcoes { Vista::Inicio } else { Vista::Opcoes }),
            T::Voltar => self.ver(if matches!(self.vista, Vista::Artista(_)) { Vista::Artistas } else { Vista::Inicio }),
            T::Busca | T::Nome | T::Alvo => {
                let mudou = !aberta && self.abrir(true, est);
                self.campo = match a {
                    T::Busca => 1,
                    T::Nome => 2,
                    _ => 3,
                };
                self.digitou = Instant::now();
                if let Some(c) = self.o_campo() {
                    (c.ancora, c.cursor) = (0, c.letras.len());
                }
                return mudou;
            }
            T::LimpaBusca => {
                self.busca.limpar();
                self.rola.saltar(0.0);
                self.montar();
            }
            // recolhida, a barra abre já na lista
            T::Todas => return self.ver_aberta(Vista::Todas, est),
            T::Artistas => return self.ver_aberta(Vista::Artistas, est),
            T::Pasta(i) => {
                if let Some(p) = self.acervo.listas.get(i).map(|l| l.pasta.clone()) {
                    return self.ver_aberta(Vista::Pasta(p), est);
                }
            }
            T::Artista(i) => {
                if let Some(n) = self.acervo.artistas.get(i).map(|l| l.nome.clone()) {
                    self.ver(Vista::Artista(n));
                }
            }
            T::Sorteio => {
                self.misturar = true;
                self.salvar();
                self.ordem(Ordem::Misturar(true));
                let v = self.acervo.faixas.clone();
                let n = v.len().max(1);
                self.tocar(v, self.girou.elapsed().subsec_nanos() as usize % n, est, serv);
            }
            T::TocaLista => self.tocar_mostradas(0, est, serv),
            T::MisturaLista => {
                self.misturar = true;
                self.salvar();
                self.ordem(Ordem::Misturar(true));
                let n = self.mostradas.len().max(1);
                self.tocar_mostradas(self.digitou.elapsed().subsec_nanos() as usize % n, est, serv);
            }
            T::Faixa(n) => self.tocar_mostradas(n, est, serv),
            T::MaisPasta => {
                escolher(true, self.avisa.clone());
                self.pediu = true;
                return !aberta && self.abrir(true, est);
            }
            T::Dobra => self.dobradas ^= true,
            T::TiraPasta(i) => {
                // some da barra; no computador ela continua onde está
                let Some(l) = self.acervo.listas.get(i) else { return false };
                let p = l.pasta.clone();
                self.pastas.retain(|r| *r != p);
                self.salvar();
                self.lendo = false;
                self.reler();
            }
            T::Atalho(i) => {
                if let Some(a) = self.atalhos.get(i) {
                    sistema::abrir(&a.alvo, "");
                }
            }
            T::TiraAtalho(i) if i < self.atalhos.len() => {
                self.atalhos.remove(i);
                self.salvar();
            }
            T::TiraAtalho(_) => {}
            T::MaisAtalho => {
                self.nome.limpar();
                self.alvo.limpar();
                return self.ver_aberta(Vista::NovoAtalho, est);
            }
            T::Colar => por(&mut self.alvo, campo::colar().lines().next().unwrap_or("").trim()),
            T::EscolheApp => {
                escolher(false, self.avisa.clone());
                self.pediu = true;
            }
            T::Adiciona => self.adicionar(),
            T::Noite => {
                est.cfg.musica_noite ^= true;
                return true;
            }
            T::Alternar | T::Proxima | T::Anterior => {
                let nosso = self.som(est).is_some_and(|s| s.nosso);
                match (a, nosso) {
                    (T::Alternar, true) => self.ordem(Ordem::Alternar),
                    (T::Proxima, true) => self.ordem(Ordem::Proxima),
                    (_, true) => self.ordem(Ordem::Anterior),
                    (T::Alternar, _) if !est.midia.ativa => {
                        let v = self.acervo.faixas.clone();
                        self.tocar(v, 0, est, serv);
                    }
                    (T::Alternar, _) => _ = serv.midia.send(Cmd::Alternar),
                    (T::Proxima, _) => _ = serv.midia.send(Cmd::Proxima),
                    _ => _ = serv.midia.send(Cmd::Anterior),
                }
            }
            T::Misturar => {
                self.misturar ^= true;
                self.salvar();
                self.ordem(Ordem::Misturar(self.misturar));
            }
            T::Repetir => {
                self.repetir ^= true;
                self.salvar();
                self.ordem(Ordem::Repetir(self.repetir));
            }
            T::Mudo => {
                serv.audio.calar(!est.som.is_some_and(|s| s.1));
                est.som = serv.audio.nivel();
            }
            T::Lado(d) => {
                est.cfg.musica_direita = d;
                return true;
            }
            T::Recolhe => {
                est.cfg.musica_recolhe ^= true;
                return true;
            }
            T::Reler => {
                self.lendo = false;
                self.reler();
            }
        }
        false
    }

    fn abrir(&mut self, sim: bool, est: &mut Estado) -> bool {
        if !sim {
            self.ver(Vista::Inicio);
        } else if self.leu.is_none_or(|t| t.elapsed() > tocador::VALE) {
            self.reler();
        }
        self.abre.ir(if sim { 1.0 } else { 0.0 });
        self.sujo = true;
        std::mem::replace(&mut est.cfg.musica_aberta, sim) != sim
    }

    fn ver_aberta(&mut self, v: Vista, est: &mut Estado) -> bool {
        self.ver(v);
        self.abre.alvo < 0.5 && self.abrir(true, est)
    }

    fn adicionar(&mut self) {
        let texto = self.alvo.texto();
        let Some(alvo) = arrumar_alvo(&texto, crate::ponte::tem_dono("spotify")) else {
            let t = if texto.trim().is_empty() { "Falta o link ou o caminho" } else { "Não achei esse caminho, nem parece um link" };
            self.recado = Some((t.into(), Instant::now()));
            return;
        };
        let nome = self.nome.texto().trim().chars().take(40).collect::<String>();
        let nome = if nome.is_empty() { nome_do_alvo(&alvo) } else { nome };
        self.atalhos.push(Atalho { nome, alvo, icone: None });
        self.salvar();
        self.pedir_icones();
        self.ver(Vista::Inicio);
    }

    pub fn roda(&mut self, d: f32, est: &mut Estado, serv: &Servicos) {
        match self.sob_o_mouse() {
            Some(T::Volume | T::Mudo) => {
                let v = est.som.map_or(0.0, |s| s.0);
                self.por_volume((v + d * 0.04).clamp(0.0, 1.0), est, serv);
            }
            _ => {
                self.rola.ir((self.rola.alvo - d * 70.0).clamp(0.0, self.fundo_da_lista));
                self.sujo = true;
            }
        }
    }

    pub fn quer_teclado(&self) -> bool {
        self.campo != 0 && !self.escondido
    }

    fn o_campo(&mut self) -> Option<&mut Campo> {
        match self.campo {
            1 => Some(&mut self.busca),
            2 => Some(&mut self.nome),
            3 => Some(&mut self.alvo),
            _ => None,
        }
    }

    fn digitado(&mut self) {
        (self.digitou, self.sujo) = (Instant::now(), true);
        if self.campo == 1 {
            self.rola.saltar(0.0);
            self.montar();
        }
    }

    pub fn letra(&mut self, c: char) {
        if let Some(q) = self.o_campo() {
            q.letra(c);
        }
        self.digitado();
    }

    pub fn tecla(&mut self, k: VIRTUAL_KEY, est: &Estado, serv: &Servicos) {
        let Some(q) = self.o_campo() else { return };
        let p = q.tecla(k);
        self.digitado();
        match (p, self.campo) {
            (campo::Pedido::Enviar, 1) => self.tocar_mostradas(0, est, serv),
            (campo::Pedido::Enviar, _) => self.adicionar(),
            (campo::Pedido::Sair, 1) => {
                self.busca.limpar();
                self.montar();
                self.campo = 0;
            }
            (campo::Pedido::Sair, _) => self.campo = 0,
            _ => {}
        }
    }

    pub fn perdeu_teclado(&mut self) {
        (self.campo, self.sujo) = (0, true);
    }

    // -------------------------------------------------------------- o tempo passando

    /// O disco está à vista e girando?
    fn gira(&self, est: &Estado) -> bool {
        !self.escondido && self.recolhe.v < 0.5 && (self.tocando.tocando || est.midia.tocando)
    }

    pub fn precisa_batida(&self, est: &Estado) -> bool {
        self.saiu.is_some() || self.quer_teclado() || self.recado.is_some() || self.gira(est)
    }

    pub fn batida(&mut self, est: &Estado, tipos: &Tipos) {
        if self.saiu.is_some_and(|t| t.elapsed() > SOLTA) && self.pego.is_none() {
            (self.saiu, self.com_mouse, self.sujo) = (None, false, true);
        }
        if self.recado.as_ref().is_some_and(|r| r.1.elapsed() > Duration::from_secs(4)) {
            (self.recado, self.sujo) = (None, true);
        }
        self.sujo |= self.quer_teclado();
        let dt = self.girou.elapsed().as_secs_f32().min(0.2);
        self.girou = Instant::now();
        if self.gira(est) {
            self.giro = (self.giro + dt * 110.0) % 360.0;
            // com o resto parado, só o disco e a linha do tempo são desenhados de novo
            if !self.sujo && self.abre.parada() && self.recolhe.parada() {
                self.retocar(est, tipos);
            }
        }
    }

    // -------------------------------------------------------------- desenho

    pub fn quer_quadro(&self) -> bool {
        self.sujo && !self.escondido
    }

    pub fn quadro(&mut self, est: &Estado, tipos: &Tipos, mon: &Monitor, area: &Monitor, dt: f32) -> bool {
        if self.escondido {
            return false;
        }
        self.sujo = false;
        let cfg = &est.cfg;
        let (e, h, y0) = self.onde(cfg.musica_y, area);
        self.e = e;
        let some = self.coberto && cfg.musica_recolhe && !self.com_mouse && self.campo == 0 && self.pego.is_none();
        self.recolhe.ir(if some { 1.0 } else { 0.0 });
        self.noite.ir(if cfg.musica_noite { 1.0 } else { 0.0 });
        self.rola.ir(self.rola.alvo.clamp(0.0, self.fundo_da_lista));
        let mexe = self.abre.passo(dt) | self.recolhe.passo(dt) | self.noite.passo(dt) | self.rola.passo(dt);

        let w = self.largura();
        let cw = VAO + ABERTA * 1.04 + FORA;
        let (lp, ap) = ((cw * e).ceil() as i32, ((h + 2.0 * FORA) * e).ceil() as i32);
        let t = area.livre;
        let px = if cfg.musica_direita { t.right - lp } else { t.left };
        let py = t.top + ((y0 - FORA) * e).round() as i32;
        self.canto = (px, py);
        let fora = self.recolhe.v.clamp(0.0, 1.0) * (w + VAO - FRESTA);
        let x0 = if cfg.musica_direita { cw - VAO - w + fora } else { VAO - fora };
        let placa = Ret::novo(x0, FORA, w, h);

        if let Some(c) = &mut self.cristal {
            let p = Placa { x: px as f32 + x0 * e + 0.5, y: py as f32 + FORA * e + 0.5, w: w * e - 1.0, h: h * e - 1.0, raio: RAIO * e, alfa: 1.0 };
            c.por(RECT { left: px, top: py, right: px + lp, bottom: py + ap }, p, self.cam.h);
        }
        let mouse = self.mouse;
        let mut cam = std::mem::replace(&mut self.cam, Camada::vazia());
        let mut fim = Fim::default();
        cam.quadro(px, py, lp, ap, |mut p| {
            let na_tela = Ret::novo(placa.x * e, placa.y * e, placa.w * e, placa.h * e);
            sombra_oca(&mut p, na_tela, RAIO * e, 24.0 * e, 6.0 * e, 0.32);
            let mut ui: Ui<T> = Ui::nova(p, e, 0.0, 0.0, mouse, tipos);
            fim = self.pintar(&mut ui, placa, est, mon);
            fim.zonas = std::mem::take(&mut ui.zonas);
        });
        self.cam = cam;
        (self.zonas, self.trilho, self.volume, self.fundo_da_lista) = (fim.zonas, fim.trilho, fim.volume, fim.fundo);
        // o que gira fica entre a linha do pé e os botões, longe dos cantos redondos
        let (a, b) = (((placa.x + 1.5) * e).ceil(), ((placa.x + placa.w - 1.5) * e).floor());
        let (c, d) = (((FORA + h - PE + 2.0) * e).ceil(), ((FORA + h - PE + 92.0) * e).floor());
        self.pedaco = RECT { left: a as i32, top: c as i32, right: b as i32, bottom: d as i32 };
        if self.rola.alvo > self.fundo_da_lista {
            self.sujo = true;
        }
        if !self.cam.visivel() {
            self.cam.mostrar(true);
        }
        mexe
    }

    /// Desenha de novo só o disco e a linha do tempo.
    fn retocar(&mut self, est: &Estado, tipos: &Tipos) {
        let (q, e, mouse) = (self.pedaco, self.e, self.mouse);
        let r = Ret::novo(q.left as f32 / e, q.top as f32 / e, (q.right - q.left) as f32 / e, (q.bottom - q.top) as f32 / e);
        if r.w < 2.0 {
            return;
        }
        let placa = Ret::novo(r.x - (q.left as f32 / e - self.placa_x(est)), FORA, self.largura(), (q.top as f32 / e - FORA).ceil().max(0.0));
        let h = self.altura_da_placa();
        let placa = Ret { h, ..placa };
        let mon = Monitor::principal();
        let mut cam = std::mem::replace(&mut self.cam, Camada::vazia());
        cam.retocar(q, |p| {
            let mut ui: Ui<T> = Ui::nova(p, e, 0.0, 0.0, mouse, tipos);
            ui.apagar(r, Color::TRANSPARENT);
            ui.janelinha(r, |ui| {
                self.fundo(ui, placa, Some(r), est, &mon);
                self.pe(ui, placa, est);
            });
        });
        self.cam = cam;
    }

    fn placa_x(&self, est: &Estado) -> f32 {
        let (w, cw) = (self.largura(), VAO + ABERTA * 1.04 + FORA);
        let fora = self.recolhe.v.clamp(0.0, 1.0) * (w + VAO - FRESTA);
        if est.cfg.musica_direita { cw - VAO - w + fora } else { VAO - fora }
    }

    fn altura_da_placa(&self) -> f32 {
        let area = janela::tamanho(self.cam.h);
        area.1 as f32 / self.e - 2.0 * FORA
    }

    /// O vidro, a tinta e a luz por trás de tudo.
    /// `so`: pinta apenas este pedaço do meio, sem os cantos.
    fn fundo(&self, ui: &mut Ui<T>, placa: Ret, so: Option<Ret>, est: &Estado, mon: &Monitor) {
        let n = self.noite.v;
        let (r, raio) = so.map_or((placa, RAIO), |r| (r, 0.0));
        match (&self.cristal, &self.vidro) {
            (Some(_), _) => ui.caixa(r, raio, cor(entre(0x34343C, 0x060609, n), mistura(0.44, 0.74, n))),
            (None, Some(v)) => {
                let k = vidro::PASSO as f32;
                let t = Transform::from_row(k, 0.0, 0.0, k, (mon.tudo.left - self.canto.0) as f32, (mon.tudo.top - self.canto.1) as f32);
                ui.preencher(r, raio, v, t);
                ui.caixa(r, raio, cor(entre(0x34343C, 0x060609, n), mistura(0.46, 0.76, n)));
            }
            _ => ui.caixa(r, raio, cor(entre(0x34343C, 0x0E0E12, n), 0.96)),
        }
        let som = self.som(est);
        let luz = som.as_ref().and_then(|s| s.capa.as_ref()).map_or(est.acento, |c| cor_da_capa(c));
        let toca = som.is_some_and(|s| s.tocando);
        ui.brilho(r, raio, placa.x + placa.w * 0.5, placa.y + placa.h * 0.58, 190.0, luz, if toca { 0.42 } else { 0.22 });
        if so.is_none() {
            ui.contorno(r, RAIO, 1.0, branco(0.16));
        }
    }

    fn pintar(&self, ui: &mut Ui<T>, placa: Ret, est: &Estado, mon: &Monitor) -> Fim {
        let (w, h) = (placa.w, placa.h);
        let mut fim = Fim::default();
        self.fundo(ui, placa, None, est, mon);
        ui.zona(placa, T::Fundo);
        let a = self.abre.v.clamp(0.0, 1.0);
        // as letras chegam quando já há lugar para elas
        let letras = degrau(0.45, 1.0, a);
        let mut etiqueta: Option<(String, f32)> = None;
        ui.janelinha(placa, |ui| {
            (ui.dx, ui.dy) = (placa.x, placa.y);
            let mudo = ui.alfa;
            // o alto: a marca, o nome e as opções
            let s = ui.zona(Ret::novo(MEIO - 21.0, 15.0, 42.0, 42.0), T::Abre);
            ui.circulo(MEIO, 36.0, if s { 21.0 } else { 20.0 }, cor(est.acento, 1.0));
            ui.icone(Ico::Notas, MEIO, 36.0, 21.0, cor(tinta_sobre(est.acento), 1.0));
            if letras > 0.01 {
                (ui.alfa, ui.clicavel) = (letras, a > 0.6);
                ui.texto("Música", TEXTO, 28.0, 17.0, FORTE, branco(1.0), 140.0);
                let n = self.acervo.faixas.len();
                let t = if self.lendo { "Procurando...".into() } else if n == 0 { "Nenhuma no PC ainda".into() } else { format!("{} no PC", quantas(n)) };
                ui.texto(&t, TEXTO, 47.0, 12.0, NORMAL, branco(0.62), 160.0);
                ui.botao(Ico::Pontos, w - 40.0, 36.0, 15.0, 18.0, T::Opcoes);
                (ui.alfa, ui.clicavel) = (mudo, true);
            }

            // a busca
            let r = Ret::novo(14.0, 66.0, w - 28.0, 38.0);
            let s = ui.zona(r, T::Busca);
            ui.caixa(r, 13.0, branco(if self.campo == 1 { 0.17 } else if s { 0.15 } else { 0.10 }));
            ui.contorno(r, 13.0, 1.0, if self.campo == 1 { cor(est.acento, 0.9) } else { branco(0.08) });
            ui.icone(Ico::Lupa, MEIO, r.cy(), 17.0, branco(0.75));
            if s && a < 0.5 {
                etiqueta = Some(("Buscar".into(), r.cy()));
            }
            if letras > 0.01 {
                (ui.alfa, ui.clicavel) = (letras, a > 0.6);
                let cheia = !self.busca.letras.is_empty();
                ui.campo(Ret::novo(TEXTO - 8.0, r.y, r.w - 52.0 - if cheia { 26.0 } else { 0.0 }, r.h), &self.busca, "Buscar música ou artista", 13.5, (self.campo == 1).then_some(self.pisca()), est.acento, T::Busca);
                if cheia {
                    ui.botao(Ico::Fechar, r.x + r.w - 19.0, r.cy(), 11.0, 10.0, T::LimpaBusca);
                }
                (ui.alfa, ui.clicavel) = (mudo, true);
            }
        });

        // a lista rola entre a busca e o pé
        let corpo = Ret::novo(placa.x, placa.y + LISTA, w, h - LISTA - PE - NOITE);
        (ui.dx, ui.dy) = (0.0, 0.0);
        let mut alto = 0.0;
        ui.janelinha(corpo, |ui| {
            (ui.dx, ui.dy) = (placa.x, corpo.y - self.rola.v);
            // quem confere se o clique está à vista conta a partir daqui
            ui.prender(Ret::novo(0.0, self.rola.v, w, corpo.h));
            alto = self.corpo(ui, w, corpo.h, a, letras, est, &mut etiqueta);
        });
        fim.fundo = (alto - corpo.h).max(0.0);
        (ui.dx, ui.dy) = (0.0, 0.0);
        if fim.fundo > 1.0 && letras > 0.9 {
            let (t, v) = (corpo.h * corpo.h / alto, self.rola.v / fim.fundo);
            ui.caixa(Ret::novo(placa.x + w - 6.0, corpo.y + (corpo.h - t) * v, 3.0, t), 1.5, branco(0.22));
        }

        let mut e2 = None;
        ui.janelinha(placa, |ui| {
            (ui.dx, ui.dy) = (placa.x, placa.y);
            let cy = h - PE - NOITE / 2.0;
            let r = Ret::novo(8.0, cy - 19.0, w - 16.0, 38.0);
            let s = ui.zona(r, T::Noite);
            if s {
                ui.caixa(r, 13.0, branco(0.09));
                if a < 0.5 {
                    e2 = Some(("Modo noite".to_string(), cy - LISTA + self.rola.v));
                }
            }
            ui.icone(if est.cfg.musica_noite { Ico::Lua } else { Ico::Sol }, MEIO, cy, 19.0, branco(0.85));
            if letras > 0.01 {
                let antes = std::mem::replace(&mut ui.alfa, letras);
                ui.texto("Modo noite", TEXTO, cy, 14.0, MEDIO, branco(0.92), 120.0);
                ui.chave(w - 20.0, cy, self.noite.v, est.acento);
                ui.alfa = antes;
            }
            (ui.dx, ui.dy) = (0.0, 0.0);
        });
        (fim.trilho, fim.volume) = self.pe(ui, placa, est);
        (ui.dx, ui.dy) = (0.0, 0.0);

        // o botão de abrir e recolher, na beirada de dentro
        let dir = est.cfg.musica_direita;
        let bx = if dir { placa.x } else { placa.x + w };
        let by = placa.y + 36.0;
        let some = self.recolhe.v.clamp(0.0, 1.0);
        ui.alfa = 1.0 - some;
        let s = some < 0.5 && ui.zona(Ret::novo(bx - 14.0, by - 14.0, 28.0, 28.0), T::Abre);
        ui.circulo(bx, by + 1.0, 14.5, cor(0x000000, 0.22));
        ui.circulo(bx, by, if s { 14.0 } else { 12.5 }, branco(1.0));
        ui.icone(if (a > 0.5) != dir { Ico::SetaEsq } else { Ico::SetaDir }, bx, by, 12.0, cor(0x1C1C1E, 1.0));

        // recolhida, o nome aparece ao lado do desenho
        if let Some((t, y)) = e2.or(etiqueta).filter(|_| a < 0.5 && some < 0.5) {
            let l = ui.tipos.larg(&t, 12.5, MEDIO).min(170.0) + 24.0;
            let x = if dir { placa.x - 10.0 - l } else { placa.x + w + 10.0 };
            // a busca conta do alto da placa; o resto, do alto da lista
            let y = if t == "Buscar" { placa.y + y } else { corpo.y + y - self.rola.v };
            let r = Ret::novo(x, y - 15.0, l, 30.0);
            ui.caixa(r, 11.0, cor(0x1E1E23, 0.94));
            ui.contorno(r, 11.0, 1.0, branco(0.14));
            ui.texto_meio(&t, r.cx(), r.cy(), 12.5, MEDIO, branco(0.96), 170.0);
        }
        ui.alfa = 1.0;
        fim
    }

    fn pisca(&self) -> bool {
        self.digitou.elapsed().as_millis() % 1060 < 560
    }

    /// A lista do meio. Devolve a altura de tudo o que há nela.
    #[allow(clippy::too_many_arguments)]
    fn corpo(&self, ui: &mut Ui<T>, w: f32, h: f32, a: f32, letras: f32, est: &Estado, etiqueta: &mut Option<(String, f32)>) -> f32 {
        let buscando = !self.busca.texto().trim().is_empty();
        if buscando || self.vista != Vista::Inicio {
            ui.alfa = letras;
            ui.clicavel = a > 0.6;
            let y = match &self.vista {
                _ if buscando => self.faixas(ui, w, h, "Resultados", est),
                Vista::Todas => self.faixas(ui, w, h, "Todas as músicas", est),
                Vista::Pasta(p) => {
                    let n = self.acervo.listas.iter().find(|l| l.pasta == *p).map_or("Pasta", |l| l.nome.as_str());
                    self.faixas(ui, w, h, n, est)
                }
                Vista::Artista(n) => self.faixas(ui, w, h, n, est),
                Vista::Artistas => self.artistas(ui, w, h),
                Vista::NovoAtalho => self.novo_atalho(ui, w, est),
                _ => self.opcoes(ui, w, est),
            };
            (ui.alfa, ui.clicavel) = (1.0, true);
            return y;
        }

        let mut y = 0.0;
        // uma linha com desenho, nome e, às vezes, um número
        let mut linha = |ui: &mut Ui<T>, y: f32, i: Ico, t: &str, selo: &str, acao: T| {
            let r = Ret::novo(8.0, y, w - 16.0, 38.0);
            if ui.zona(r, acao) {
                ui.caixa(r, 13.0, branco(0.11));
                if a < 0.5 {
                    *etiqueta = Some((t.into(), r.cy()));
                }
            }
            ui.icone(i, MEIO, r.cy(), 19.0, branco(0.88));
            if letras > 0.01 {
                ui.alfa = letras;
                ui.texto(t, TEXTO, r.cy(), 14.0, MEDIO, branco(0.95), w - 130.0);
                if !selo.is_empty() {
                    let l = ui.tipos.larg(selo, 11.5, MEDIO) + 16.0;
                    let q = Ret::novo(w - 20.0 - l, r.cy() - 10.0, l, 20.0);
                    ui.caixa(q, 7.0, branco(0.14));
                    ui.texto_meio(selo, q.cx(), q.cy(), 11.5, MEDIO, branco(0.85), l);
                }
                ui.alfa = 1.0;
            }
        };
        let n = self.acervo.faixas.len();
        linha(ui, y, Ico::Lista, "Todas as músicas", &if n > 0 { n.to_string() } else { String::new() }, T::Todas);
        let q = self.acervo.artistas.len();
        linha(ui, y + 40.0, Ico::Pessoa, "Artistas", &if q > 0 { q.to_string() } else { String::new() }, T::Artistas);
        linha(ui, y + 80.0, Ico::Misturar, "Tocar misturado", "", T::Sorteio);
        y += 128.0;

        let titulo = |ui: &mut Ui<T>, y: f32, t: &str, mais: T, dobra: Option<bool>| {
            if a < 0.99 {
                ui.alfa = 1.0 - letras;
                ui.caixa(Ret::novo(MEIO - 11.0, y + 13.0, 22.0, 1.5), 0.7, branco(0.25));
            }
            ui.alfa = letras;
            ui.clicavel = a > 0.6;
            if letras > 0.01 {
                ui.texto(t, 22.0, y + 14.0, 12.5, MEDIO, branco(0.60), 140.0);
                let x = w - 26.0 - if dobra.is_some() { 30.0 } else { 0.0 };
                ui.circulo(x, y + 14.0, 12.0, branco(0.10));
                ui.botao(Ico::Mais, x, y + 14.0, 12.0, 12.0, mais);
                if let Some(d) = dobra {
                    ui.circulo(w - 26.0, y + 14.0, 12.0, branco(0.10));
                    ui.botao(if d { Ico::SetaEsq } else { Ico::SetaBaixo }, w - 26.0, y + 14.0, 12.0, 11.0, T::Dobra);
                }
            }
            (ui.alfa, ui.clicavel) = (1.0, true);
        };
        // um azulejo colorido com o nome e o que há dentro; o x tira da barra
        let mut azulejo = |ui: &mut Ui<T>, y: f32, k: usize, d: Desenho, nome: &str, sub: &str, toca: bool, acao: T, tira: Option<T>| {
            let r = Ret::novo(8.0, y, w - 16.0, 46.0);
            let s = ui.zona(r, acao);
            if s {
                ui.caixa(r, 14.0, branco(0.11));
                if a < 0.5 {
                    *etiqueta = Some((nome.into(), r.cy()));
                }
            }
            let q = Ret::novo(MEIO - 16.0, r.cy() - 16.0, 32.0, 32.0);
            match d {
                Desenho::Imagem(i) => ui.imagem(i.para(32.0 * ui.e), q, 0.0),
                Desenho::Feito(i) => {
                    let (de, ate) = PARES[k % PARES.len()];
                    ui.gradiente(q, 10.0, de, ate);
                    ui.icone(i, q.cx(), q.cy(), 17.0, branco(1.0));
                }
            }
            if letras > 0.01 {
                (ui.alfa, ui.clicavel) = (letras, a > 0.6);
                let max = w - TEXTO - 46.0;
                if sub.is_empty() {
                    ui.texto(nome, TEXTO, r.cy(), 14.0, MEDIO, branco(0.96), max);
                } else {
                    ui.texto(nome, TEXTO, r.cy() - 8.5, 14.0, MEDIO, branco(0.96), max);
                    ui.texto(sub, TEXTO, r.cy() + 9.5, 11.5, NORMAL, if toca { cor(claro(est.acento), 1.0) } else { branco(0.55) }, max);
                }
                match tira.filter(|_| s) {
                    Some(t) => ui.botao(Ico::Fechar, w - 27.0, r.cy(), 11.0, 10.0, t),
                    None if toca => barrinhas(ui, w - 27.0, r.cy(), cor(claro(est.acento), 1.0)),
                    None => {}
                }
                (ui.alfa, ui.clicavel) = (1.0, true);
            }
        };

        titulo(ui, y, "Pastas", T::MaisPasta, Some(self.dobradas));
        y += 32.0;
        let tocando = std::path::Path::new(&self.tocando.faixa.caminho).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        if !self.dobradas {
            for (k, l) in self.acervo.listas.iter().enumerate() {
                let toca = self.tocando.tocando && l.pasta == tocando;
                let sub = if toca { format!("Tocando agora, {}", quantas(l.faixas.len())) } else { quantas(l.faixas.len()) };
                let tira = self.pastas.contains(&l.pasta).then_some(T::TiraPasta(k));
                azulejo(ui, y, k, Desenho::Feito(if k == 0 { Ico::Notas } else { Ico::Pasta }), &l.nome, &sub, toca, T::Pasta(k), tira);
                y += 48.0;
            }
            if self.acervo.listas.is_empty() && !self.lendo && letras > 0.01 {
                ui.alfa = letras;
                for (i, l) in ui.tipos.quebrar("Nenhuma música aqui. Clique no + e escolha a pasta onde elas estão.", 12.5, NORMAL, w - 44.0, 3).iter().enumerate() {
                    ui.texto(l, 22.0, y + 10.0 + 17.0 * i as f32, 12.5, NORMAL, branco(0.62), w - 40.0);
                }
                ui.alfa = 1.0;
                y += 46.0;
            }
        }
        y += 6.0;
        titulo(ui, y, "Atalhos", T::MaisAtalho, None);
        y += 32.0;
        for (k, a) in self.atalhos.iter().enumerate() {
            let d = match &a.icone {
                Some(i) => Desenho::Imagem(i),
                None if a.alvo.contains("spotify") || a.alvo.contains("music") => Desenho::Feito(Ico::Fone),
                None if a.alvo.contains("://") => Desenho::Feito(Ico::Globo),
                None => Desenho::Feito(Ico::Elo),
            };
            azulejo(ui, y, k + 2, d, &a.nome, "", false, T::Atalho(k), Some(T::TiraAtalho(k)));
            y += 48.0;
        }
        y + 6.0
    }

    fn cabeca(&self, ui: &mut Ui<T>, w: f32, t: &str, tocar: bool) {
        ui.botao(Ico::SetaEsq, 26.0, 18.0, 14.0, 13.0, if self.busca.texto().trim().is_empty() { T::Voltar } else { T::LimpaBusca });
        ui.texto(t, 46.0, 18.0, 15.0, FORTE, branco(1.0), w - if tocar { 122.0 } else { 66.0 });
        if tocar {
            ui.botao(Ico::Misturar, w - 58.0, 18.0, 14.0, 16.0, T::MisturaLista);
            ui.botao(Ico::Tocar, w - 27.0, 18.0, 14.0, 15.0, T::TocaLista);
        }
    }

    fn faixas(&self, ui: &mut Ui<T>, w: f32, h: f32, t: &str, est: &Estado) -> f32 {
        const L: f32 = 46.0;
        self.cabeca(ui, w, t, !self.mostradas.is_empty());
        if self.mostradas.is_empty() {
            ui.texto(if self.lendo { "Procurando..." } else { "Nada por aqui" }, 22.0, 58.0, 13.0, NORMAL, branco(0.6), w - 40.0);
        }
        // de uma lista de milhares, só o que está à vista é desenhado
        let de = ((self.rola.v - 40.0) / L).max(0.0) as usize;
        for (n, i) in self.mostradas.iter().enumerate().skip(de).take((h / L) as usize + 2) {
            let Some(f) = self.acervo.faixas.get(*i) else { continue };
            let r = Ret::novo(8.0, 40.0 + L * n as f32, w - 16.0, L - 2.0);
            if ui.zona(r, T::Faixa(n)) {
                ui.caixa(r, 12.0, branco(0.11));
            }
            let esta = self.tocando.faixa.caminho == f.caminho;
            let c = if esta { cor(claro(est.acento), 1.0) } else { branco(0.96) };
            let max = w - 22.0 - 66.0;
            if f.artista.is_empty() {
                ui.texto(&f.titulo, 22.0, r.cy(), 13.5, MEDIO, c, max);
            } else {
                ui.texto(&f.titulo, 22.0, r.cy() - 8.5, 13.5, MEDIO, c, max);
                ui.texto(&f.artista, 22.0, r.cy() + 9.0, 11.5, NORMAL, branco(0.55), max);
            }
            match esta && self.tocando.tocando {
                true => barrinhas(ui, w - 28.0, r.cy(), c),
                false if f.dur > 0.5 => ui.texto_dir(&relogio(f.dur), w - 20.0, r.cy(), 11.5, NORMAL, branco(0.5), 50.0),
                _ => {}
            }
        }
        40.0 + L * self.mostradas.len() as f32 + 6.0
    }

    fn artistas(&self, ui: &mut Ui<T>, w: f32, h: f32) -> f32 {
        const L: f32 = 44.0;
        self.cabeca(ui, w, "Artistas", false);
        let v = &self.acervo.artistas;
        if v.is_empty() {
            for (i, l) in ui.tipos.quebrar("As suas músicas ainda não dizem quem canta.", 13.0, NORMAL, w - 44.0, 2).iter().enumerate() {
                ui.texto(l, 22.0, 58.0 + 18.0 * i as f32, 13.0, NORMAL, branco(0.6), w - 40.0);
            }
        }
        let de = ((self.rola.v - 40.0) / L).max(0.0) as usize;
        for (n, a) in v.iter().enumerate().skip(de).take((h / L) as usize + 2) {
            let r = Ret::novo(8.0, 40.0 + L * n as f32, w - 16.0, L - 2.0);
            if ui.zona(r, T::Artista(n)) {
                ui.caixa(r, 12.0, branco(0.11));
            }
            let (de, ate) = PARES[n % PARES.len()];
            ui.gradiente(Ret::novo(20.0, r.cy() - 14.0, 28.0, 28.0), 14.0, de, ate);
            let l: String = a.nome.chars().next().into_iter().flat_map(|c| c.to_uppercase()).collect();
            ui.texto_meio(&l, 34.0, r.cy(), 13.5, FORTE, branco(1.0), 28.0);
            ui.texto(&a.nome, 60.0, r.cy(), 13.5, MEDIO, branco(0.96), w - 110.0);
            ui.texto_dir(&a.faixas.len().to_string(), w - 22.0, r.cy(), 11.5, NORMAL, branco(0.5), 40.0);
        }
        40.0 + L * v.len() as f32 + 6.0
    }

    fn novo_atalho(&self, ui: &mut Ui<T>, w: f32, est: &Estado) -> f32 {
        self.cabeca(ui, w, "Novo atalho", false);
        for (y, t, c, dica, n, a) in [
            (44.0, "O que abrir", &self.alvo, "Link do Spotify, site ou caminho", 3, T::Alvo),
            (146.0, "Nome", &self.nome, "Como ele aparece aqui", 2, T::Nome),
        ] {
            ui.texto(t, 22.0, y + 8.0, 12.5, MEDIO, branco(0.7), 160.0);
            let r = Ret::novo(18.0, y + 20.0, w - 36.0, 34.0);
            ui.caixa(r, 11.0, branco(0.12));
            if self.campo == n {
                ui.contorno(r, 11.0, 1.5, cor(est.acento, 0.95));
            }
            ui.campo(Ret::novo(r.x + 12.0, r.y, r.w - 24.0, r.h), c, dica, 13.0, (self.campo == n).then_some(self.pisca()), est.acento, a);
        }
        let l = (w - 44.0) / 2.0;
        pilula(ui, Ret::novo(18.0, 106.0, l, 28.0), "Colar", None, T::Colar);
        pilula(ui, Ret::novo(26.0 + l, 106.0, l, 28.0), "Escolher app", None, T::EscolheApp);
        pilula(ui, Ret::novo(18.0, 214.0, w - 36.0, 32.0), "Adicionar", Some(est.acento), T::Adiciona);
        let (t, c) = match &self.recado {
            Some((t, _)) => (t.as_str(), cor(0xFF9A8F, 1.0)),
            None => ("No Spotify, clique em Compartilhar em uma playlist, copie o link e cole aqui.", branco(0.55)),
        };
        for (i, l) in ui.tipos.quebrar(t, 12.0, NORMAL, w - 40.0, 3).iter().enumerate() {
            ui.texto(l, 20.0, 264.0 + 16.0 * i as f32, 12.0, NORMAL, c, w - 40.0);
        }
        306.0
    }

    fn opcoes(&self, ui: &mut Ui<T>, w: f32, est: &Estado) -> f32 {
        self.cabeca(ui, w, "Opções", false);
        ui.texto("Lado da tela", 22.0, 54.0, 12.5, MEDIO, branco(0.7), 160.0);
        let l = (w - 44.0) / 2.0;
        for (x, t, d) in [(18.0, "Esquerda", false), (26.0 + l, "Direita", true)] {
            pilula(ui, Ret::novo(x, 68.0, l, 30.0), t, (est.cfg.musica_direita == d).then_some(est.acento), T::Lado(d));
        }
        let r = Ret::novo(8.0, 108.0, w - 16.0, 42.0);
        if ui.zona(r, T::Recolhe) {
            ui.caixa(r, 13.0, branco(0.09));
        }
        ui.texto("Esconder sob janelas", 22.0, r.cy(), 13.5, MEDIO, branco(0.95), 170.0);
        ui.chave(w - 20.0, r.cy(), if est.cfg.musica_recolhe { 1.0 } else { 0.0 }, est.acento);
        pilula(ui, Ret::novo(18.0, 160.0, w - 36.0, 30.0), if self.lendo { "Procurando..." } else { "Procurar músicas de novo" }, None, T::Reler);
        for (i, l) in ui.tipos.quebrar("Para mudar de lugar, arraste a barra por um pedaço vazio.", 12.0, NORMAL, w - 44.0, 2).iter().enumerate() {
            ui.texto(l, 22.0, 210.0 + 16.0 * i as f32, 12.0, NORMAL, branco(0.55), w - 40.0);
        }
        240.0
    }

    /// O que está tocando. Devolve onde ficaram a linha do tempo e a do volume, na janela.
    fn pe(&self, ui: &mut Ui<T>, placa: Ret, est: &Estado) -> (Ret, Ret) {
        let (w, y) = (placa.w, placa.h - PE);
        let a = self.abre.v.clamp(0.0, 1.0);
        let letras = degrau(0.45, 1.0, a);
        let som = self.som(est);
        let (toca, pos, dur) = som.as_ref().map_or((false, 0.0, 0.0), |s| (s.tocando, s.pos, s.dur));
        (ui.dx, ui.dy) = (placa.x, placa.y);
        ui.caixa(Ret::novo(18.0, y, w - 36.0, 1.0), 0.0, branco(0.14));
        self.disco(ui, MEIO, y + 36.0, som.as_ref().and_then(|s| s.capa.as_ref()), est.acento);

        // recolhida: o disco e dois botões
        if letras < 0.99 {
            (ui.alfa, ui.clicavel) = (1.0 - letras, a < 0.4);
            ui.botao(if toca { Ico::Pausar } else { Ico::Tocar }, MEIO, y + 84.0, 17.0, 18.0, T::Alternar);
            ui.botao(Ico::Proxima, MEIO, y + 120.0, 16.0, 16.0, T::Proxima);
        }
        let mut devolve = (Ret::default(), Ret::default());
        if letras > 0.01 {
            (ui.alfa, ui.clicavel) = (letras, a > 0.6);
            let (t, s) = som.as_ref().map_or(("Nada tocando", "Escolha uma música"), |s| (s.titulo.as_str(), s.artista.as_str()));
            let max = w - TEXTO - 58.0;
            if s.is_empty() {
                ui.texto(t, TEXTO + 2.0, y + 36.0, 14.5, FORTE, branco(1.0), max);
            } else {
                ui.texto(t, TEXTO + 2.0, y + 27.0, 14.5, FORTE, branco(1.0), max);
                ui.texto(s, TEXTO + 2.0, y + 46.0, 12.0, NORMAL, branco(0.62), max);
            }
            let q = Ret::novo(w - 54.0, y + 18.0, 36.0, 36.0);
            let s = ui.zona(q, T::Alternar);
            ui.circulo(q.cx(), q.cy(), if s { 19.0 } else { 18.0 }, branco(1.0));
            ui.icone(if toca { Ico::Pausar } else { Ico::Tocar }, q.cx() + if toca { 0.0 } else { 1.0 }, q.cy(), 16.0, cor(0x1C1C1E, 1.0));

            let parte = self.levando.unwrap_or(if dur > 0.0 { (pos / dur) as f32 } else { 0.0 });
            let r = Ret::novo(56.0, y + 74.0, w - 112.0, 6.0);
            let onde = if self.levando.is_some() { parte as f64 * dur } else { pos };
            ui.texto(&if dur > 0.0 { relogio(onde) } else { "-:--".into() }, 18.0, r.cy(), 11.0, NORMAL, branco(0.6), 40.0);
            ui.texto_dir(&if dur > 0.0 { relogio(dur) } else { "-:--".into() }, w - 18.0, r.cy(), 11.0, NORMAL, branco(0.6), 40.0);
            ui.linha_tempo(r, parte, (dur > 0.0).then_some(T::Tempo));
            devolve.0 = Ret { x: r.x + ui.dx, y: r.y + ui.dy, ..r };

            // misturar e repetir são do tocador do Cais: os outros programas têm os deles
            let by = y + 104.0;
            let aceso = |sim: bool| if sim { cor(claro(est.acento), 1.0) } else { branco(0.55) };
            for (x, i, t, sim) in [(44.0, Ico::Misturar, T::Misturar, self.misturar), (w - 44.0, Ico::Repetir, T::Repetir, self.repetir)] {
                if ui.zona(Ret::novo(x - 14.0, by - 14.0, 28.0, 28.0), t) {
                    ui.circulo(x, by, 14.0, branco(0.12));
                }
                ui.icone(i, x, by, 16.0, aceso(sim));
            }
            ui.botao(Ico::Anterior, w / 2.0 - 24.0, by, 15.0, 17.0, T::Anterior);
            ui.botao(Ico::Proxima, w / 2.0 + 24.0, by, 15.0, 17.0, T::Proxima);

            let (v, mudo) = est.som.unwrap_or((0.0, false));
            let vy = y + 130.0;
            let i = if mudo { Ico::SomMudo } else if v < 0.01 { Ico::SomMinimo } else if v < 0.5 { Ico::SomBaixo } else { Ico::SomAlto };
            ui.botao(i, 44.0, vy, 12.0, 16.0, T::Mudo);
            let r = Ret::novo(66.0, vy - 3.0, w - 66.0 - 36.0, 6.0);
            ui.linha_tempo(r, if mudo { 0.0 } else { v }, Some(T::Volume));
            devolve.1 = Ret { x: r.x + ui.dx, y: r.y + ui.dy, ..r };
        }
        (ui.alfa, ui.clicavel) = (1.0, true);
        (ui.dx, ui.dy) = (0.0, 0.0);
        devolve
    }

    /// Um disco de vinil com a capa no meio.
    fn disco(&self, ui: &mut Ui<T>, cx: f32, cy: f32, capa: Option<&Arc<Pixmap>>, acento: u32) {
        ui.circulo(cx, cy, 23.0, cor(0x0B0B0E, 1.0));
        for r in [20.5, 18.0, 15.5] {
            ui.arco(cx, cy, r, 0.0, 1.0, 0.7, branco(0.09));
        }
        // o reflexo da luz não gira: quem gira é o disco
        for de in [0.07, 0.57] {
            ui.arco(cx, cy, 17.5, de, de + 0.10, 8.0, branco(0.10));
        }
        match capa {
            Some(c) => ui.redonda(c, cx, cy, 12.0, self.giro),
            None => {
                ui.circulo(cx, cy, 12.0, cor(acento, 1.0));
                let (s, k) = self.giro.to_radians().sin_cos();
                ui.circulo(cx + 7.5 * k, cy + 7.5 * s, 1.6, cor(tinta_sobre(acento), 0.75));
            }
        }
        ui.circulo(cx, cy, 2.6, cor(0x0B0B0E, 1.0));
    }

    /// Para os testes de desenho.
    #[cfg(feature = "demo")]
    pub fn fingir(&mut self, n: usize, est: &mut Estado) {
        let f = |t: &str, a: &str, p: &str, d: f64| tocador::Faixa { caminho: format!("C:\\Music\\{p}\\{t}.mp3"), titulo: t.into(), artista: a.into(), album: String::new(), dur: d };
        let v = vec![f("Maré alta", "Ana do Porto", "Culto", 214.0), f("Farol", "Ana do Porto", "Culto", 187.0), f("Estrada de terra", "Os Vizinhos", "Viagem", 251.0), f("Café das seis", "Os Vizinhos", "Viagem", 199.0), f("Chuva na janela", "Lia Rocha", "Para dormir", 305.0), f("Teclado novo", "", "Ensaio", 92.0)];
        let mut listas: Vec<tocador::Lista> = vec![];
        for (i, f) in v.iter().enumerate() {
            let p = std::path::Path::new(&f.caminho).parent().unwrap().to_string_lossy().to_string();
            match listas.iter_mut().find(|l| l.pasta == p) {
                Some(l) => l.faixas.push(i),
                None => listas.push(tocador::Lista { nome: p.rsplit('\\').next().unwrap().into(), pasta: p, faixas: vec![i] }),
            }
        }
        let artistas = ["Ana do Porto", "Lia Rocha", "Os Vizinhos"].map(|n| tocador::Lista { nome: n.into(), pasta: String::new(), faixas: (0..v.len()).filter(|i| v[*i].artista == n).collect() }).to_vec();
        self.tocando = Tocando { faixa: v[1].clone(), tocando: true, pos: 62.0, medido: None, capa: None, erro: None };
        self.lendo = false;
        self.acervo = Arc::new(Acervo { faixas: v, listas, artistas, pronto: true });
        (est.som, self.mouse, self.com_mouse) = (Some((0.62, false)), None, true);
        self.abre.ir(1.0);
        self.recado = None;
        match n {
            0 => self.ver(Vista::Inicio),
            1 => self.ver(Vista::Todas),
            2 => self.ver(Vista::Artistas),
            3 => {
                self.ver(Vista::Inicio);
                por(&mut self.busca, "viz");
                self.campo = 1;
                self.montar();
            }
            4 => self.ver(Vista::NovoAtalho),
            5 => self.ver(Vista::Opcoes),
            6 => {
                self.ver(Vista::Inicio);
                est.cfg.musica_noite = true;
            }
            _ => {
                self.ver(Vista::Inicio);
                self.abre.ir(0.0);
                self.mouse = Some((if est.cfg.musica_direita { VAO + ABERTA * 1.04 + FORA - VAO - MEIO } else { VAO + MEIO }, FORA + LISTA + 60.0));
            }
        }
        self.sujo = true;
    }
}

impl Drop for Musica {
    fn drop(&mut self) {
        if let Some(t) = &self.tocador {
            t.mandar(Ordem::Sair);
        }
    }
}

enum Desenho<'a> {
    Imagem(&'a Icone),
    Feito(Ico),
}

#[derive(Default)]
struct Fim {
    zonas: Vec<Zona<T>>,
    trilho: Ret,
    volume: Ret,
    fundo: f32,
}

fn por(c: &mut Campo, s: &str) {
    c.letras = s.chars().filter(|c| !c.is_control()).take(1000).collect();
    (c.cursor, c.ancora) = (c.letras.len(), c.letras.len());
}

/// A cor de destaque, clara o bastante para se ler sobre o vidro escuro.
fn claro(c: u32) -> u32 {
    entre(c, 0xFFFFFF, 0.62)
}

/// O sinal de que esta é a que está tocando.
fn barrinhas(ui: &mut Ui<T>, cx: f32, cy: f32, c: Color) {
    for (i, h) in [7.0, 13.0, 9.5, 14.0].into_iter().enumerate() {
        ui.caixa(Ret::novo(cx - 7.5 + 4.2 * i as f32, cy + 7.0 - h, 2.6, h), 1.3, c);
    }
}

fn pilula(ui: &mut Ui<T>, r: Ret, t: &str, destaque: Option<u32>, a: T) {
    let s = ui.zona(r, a);
    let (f, c) = match destaque {
        Some(d) => (cor(d, if s { 1.0 } else { 0.92 }), cor(tinta_sobre(d), 1.0)),
        None => (branco(if s { 0.22 } else { 0.13 }), branco(0.95)),
    };
    ui.caixa(r, r.h / 2.0, f);
    ui.texto_meio(t, r.cx(), r.cy(), 12.5, MEDIO, c, r.w - 8.0);
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_que_a_pessoa_cola_vira_algo_que_abre() {
        let a = |s: &str| arrumar_alvo(s, true);
        assert_eq!(a("https://open.spotify.com/playlist/37i9dQZF1?si=abc").as_deref(), Some("spotify:playlist:37i9dQZF1"));
        assert_eq!(a("https://open.spotify.com/intl-pt/album/AbC").as_deref(), Some("spotify:album:AbC"));
        assert_eq!(arrumar_alvo("https://open.spotify.com/playlist/X", false).as_deref(), Some("https://open.spotify.com/playlist/X"));
        assert_eq!(a("youtube.com/abc").as_deref(), Some("https://youtube.com/abc"));
        assert_eq!(a("spotify:track:1").as_deref(), Some("spotify:track:1"));
        assert_eq!(a("qualquer coisa"), None);
        assert_eq!(a("javascript:alert(1)"), None);
        assert_eq!(a(""), None);
    }

    #[test]
    fn nomes_e_tempos() {
        assert_eq!(nome_do_alvo("https://www.youtube.com/abc"), "youtube.com");
        assert_eq!(relogio(62.9), "1:02");
        assert_eq!(relogio(3725.0), "1:02:05");
        assert_eq!(simples("Coração"), "coracao");
        assert_eq!((quantas(1), quantas(3)), ("1 música".into(), "3 músicas".into()));
    }
}
