//! O bichinho da ilha: aparece em um quadradinho ao lado da música enquanto o Claude ou o
//! ChatGPT está em uso, e mostra o que dá para saber só olhando as janelas.
use std::time::{Duration, Instant};
use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};

use crate::apps::{arquivo_de, programa_da, titulo};
use crate::grafico::{branco, cor};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quem {
    Claude,
    ChatGpt,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Especie {
    Capivara,
    Gato,
    Pato,
    Pinguim,
    Sapo,
    Axolote,
}

impl Especie {
    pub const TODAS: [(Especie, &'static str); 6] = [
        (Especie::Capivara, "Capivara"),
        (Especie::Gato, "Gato"),
        (Especie::Pato, "Pato"),
        (Especie::Pinguim, "Pinguim"),
        (Especie::Sapo, "Sapo"),
        (Especie::Axolote, "Axolote"),
    ];

    pub fn nome(self) -> &'static str {
        Self::TODAS.iter().find(|t| t.0 == self).map_or("", |t| t.1)
    }
    pub fn ler(s: &str) -> Option<Especie> {
        Self::TODAS.iter().find(|t| t.1.eq_ignore_ascii_case(s)).map(|t| t.0)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Humor {
    Acordado,
    /// Outra janela está na frente há um tempo.
    Dormindo,
    /// Está preparando uma resposta (dá para saber no terminal, pelo título).
    Trabalhando,
    /// Terminou e quer atenção.
    Chamando,
}

/// Tempo que ele ainda fica depois que a página muda de nome: o ChatGPT troca o título pelo
/// da conversa assim que ela começa.
const DEMORA: Duration = Duration::from_secs(600);
const SONO: Duration = Duration::from_secs(25);
const PULO: f32 = 0.46;

pub struct Bicho {
    pub quem: Option<Quem>,
    pub janela: HWND,
    /// Janela do programa próprio, e não uma aba de navegador.
    app: bool,
    visto: Instant,
    na_frente: Instant,
    trabalhando: bool,
    chamando: bool,
    /// Última janela olhada, com o título que tinha.
    olhada: (isize, String),
    nasceu: Instant,
    pulou: Option<Instant>,
    batidas: u32,
}

impl Default for Bicho {
    fn default() -> Self {
        let t = Instant::now();
        Bicho {
            quem: None,
            janela: HWND::default(),
            app: false,
            visto: t,
            na_frente: t,
            trabalhando: false,
            chamando: false,
            olhada: (0, String::new()),
            nasceu: t,
            pulou: None,
            batidas: 0,
        }
    }
}

/// De quem é a página, pelo título da janela do navegador.
fn da_pagina(t: &str) -> Option<Quem> {
    let mut s = t.replace(['—', '–', '|', '\\', '·'], "-").replace('\u{200B}', "");
    for m in [" e mais ", " and "] {
        // "Claude e mais 3 páginas - Pessoal — Microsoft Edge"
        if let Some(i) = s.find(m).filter(|i| s[i + m.len()..].starts_with(|c: char| c.is_ascii_digit())) {
            s.truncate(i);
        }
    }
    s.split(" - ").find_map(|p| match p.trim() {
        "Claude" | "Claude Code" => Some(Quem::Claude),
        "ChatGPT" | "Codex" => Some(Quem::ChatGpt),
        _ => None,
    })
}

/// No terminal, o Claude Code escreve o assunto no título, com um sinal na frente: parado é um
/// asterisco, trabalhando são pontinhos em braile girando.
fn do_terminal(t: &str) -> Option<(Quem, bool)> {
    let c = t.chars().next()?;
    let gira = ('\u{2801}'..='\u{28FF}').contains(&c);
    let m = t.to_lowercase();
    if c == '✳' || m.contains("claude") {
        return Some((Quem::Claude, gira));
    }
    if m.contains("codex") {
        return Some((Quem::ChatGpt, gira));
    }
    gira.then_some((Quem::Claude, true))
}

/// Quem está nesta janela, se é o programa próprio e se está trabalhando.
fn identificar(h: HWND, t: &str) -> Option<(Quem, bool, bool)> {
    let exe = arquivo_de(&programa_da(h)).to_lowercase();
    match exe.trim_end_matches(".exe") {
        "claude" => Some((Quem::Claude, true, false)),
        "chatgpt" | "codex" => Some((Quem::ChatGpt, true, false)),
        "chrome" | "msedge" | "firefox" | "brave" | "opera" | "vivaldi" | "arc" | "zen" | "thorium" | "chromium" => {
            da_pagina(t).map(|q| (q, false, false))
        }
        "windowsterminal" | "conhost" | "cmd" | "powershell" | "pwsh" | "wezterm-gui" | "alacritty" => {
            do_terminal(t).map(|(q, g)| (q, false, g))
        }
        _ => None,
    }
}

impl Bicho {
    /// Olha a janela da frente. Devolve `true` se algo mudou na aparência.
    pub fn conferir(&mut self, frente: HWND) -> bool {
        let antes = (self.quem, self.humor());
        let agora = Instant::now();
        let t = titulo(frente);
        let mudou = self.olhada.0 != frente.0 as isize || self.olhada.1 != t;
        if mudou {
            self.olhada = (frente.0 as isize, t);
            if let Some((q, app, trabalha)) = identificar(frente, &self.olhada.1) {
                if self.quem != Some(q) {
                    self.nasceu = agora;
                    self.pulou = Some(agora);
                }
                (self.quem, self.janela, self.app, self.trabalhando, self.visto) = (Some(q), frente, app, trabalha, agora);
            } else if frente == self.janela {
                self.trabalhando = false;
            }
        }
        if frente == self.janela {
            self.na_frente = agora;
            self.chamando = false;
            if self.app || identificada(&self.olhada.1, mudou, self.visto) {
                self.visto = agora;
            }
        }
        let vive = unsafe { IsWindow(Some(self.janela)).as_bool() && IsWindowVisible(self.janela).as_bool() };
        if self.quem.is_some() && (!vive || (!self.app && self.visto.elapsed() > DEMORA)) {
            self.quem = None;
            self.janela = HWND::default();
        }
        antes != (self.quem, self.humor())
    }

    /// O título de uma janela que está atrás mudou: o terminal avisa assim que terminou.
    pub fn titulo_mudou(&mut self, h: HWND) {
        if h == self.janela && !self.app {
            if let Some((_, gira)) = do_terminal(&titulo(h)) {
                if self.trabalhando && !gira && self.na_frente.elapsed() > Duration::from_secs(1) {
                    self.chamando = true;
                }
                self.trabalhando = gira;
            }
        }
    }

    /// A janela piscou na barra de tarefas pedindo atenção.
    pub fn chamou(&mut self, h: HWND) -> bool {
        let sim = self.quem.is_some() && h == self.janela;
        self.chamando |= sim;
        sim
    }

    pub fn pular(&mut self) {
        self.pulou = Some(Instant::now());
    }

    pub fn humor(&self) -> Humor {
        match () {
            _ if self.chamando => Humor::Chamando,
            _ if self.trabalhando => Humor::Trabalhando,
            _ if self.na_frente.elapsed() > SONO => Humor::Dormindo,
            _ => Humor::Acordado,
        }
    }

    pub fn pulando(&self) -> bool {
        self.pulou.is_some_and(|t| t.elapsed().as_secs_f32() < PULO)
    }

    /// Chamada 20 vezes por segundo. Devolve `true` quando está na hora de um desenho novo:
    /// dormindo, quase nunca.
    pub fn batida(&mut self) -> bool {
        self.batidas = self.batidas.wrapping_add(1);
        self.quem.is_some()
            && match self.humor() {
                Humor::Dormindo => self.batidas % 6 == 0,
                Humor::Acordado => self.batidas % 2 == 0,
                _ => true,
            }
    }

    /// O desenho de agora. `olhar` diz de que lado está o mouse, de -1 a 1.
    pub fn desenho(&self, lado: u32, e: Especie, olhar: f32, som: f32) -> Option<Pixmap> {
        let p = self.pulou.map(|t| t.elapsed().as_secs_f32() / PULO).filter(|k| *k < 1.0).unwrap_or(0.0);
        desenhar(lado, e, &Cena { t: self.nasceu.elapsed().as_secs_f32(), humor: self.humor(), pulo: p, olhar, som })
    }

    #[cfg(feature = "demo")]
    pub fn fingir(&mut self, q: Quem, chamando: bool) {
        (self.quem, self.chamando, self.app) = (Some(q), chamando, true);
        self.na_frente = Instant::now();
    }
}

fn identificada(t: &str, mudou: bool, visto: Instant) -> bool {
    // sem mudança de título, vale a última resposta
    if mudou { da_pagina(t).is_some() || do_terminal(t).is_some_and(|r| r.1) } else { visto.elapsed() < Duration::from_secs(3) }
}

// ------------------------------------------------------------------ desenho

/// Tudo que muda no desenho.
pub struct Cena {
    pub t: f32,
    pub humor: Humor,
    /// De 0 a 1 durante um pulo.
    pub pulo: f32,
    pub olhar: f32,
    /// Força da música, de 0 a 1.
    pub som: f32,
}

/// Quadradinhos de cada lado do desenho.
pub const GRADE: usize = 13;

/// Um bicho em quadradinhos: cada letra é uma cor da paleta, e o ponto é vazio.
struct Bloco {
    linhas: [&'static str; 11],
    cores: &'static [(char, u32)],
    /// Cor da pálpebra, no lugar dos olhos (`E`) quando ele pisca.
    fechado: u32,
    /// Linha do corpo que some quando ele solta o ar.
    barriga: usize,
}

fn bloco(e: Especie) -> Bloco {
    match e {
        Especie::Capivara => Bloco {
            linhas: [
                ".........V...",
                "........LL...",
                ".......SMMM..",
                ".......MMEMMN",
                ".MMMMMMMMMMMN",
                "MCCCCCMMMMMM.",
                "MMMMMMMMM....",
                "MMMMMMMMM....",
                "SMMMMMMMS....",
                ".SS...SS.....",
                ".SS...SS.....",
            ],
            cores: &[('M', 0xA8754E), ('C', 0xC08D63), ('S', 0x7A5035), ('N', 0x4B3125), ('E', 0x17110D), ('L', 0xFFA22E), ('V', 0x66C24F)],
            fechado: 0x7A5035,
            barriga: 7,
        },
        Especie::Gato => Bloco {
            linhas: [
                ".G.....G.....",
                ".GR...RG.....",
                ".GGGSGGG.....",
                ".GEGGGEG...G.",
                ".GGGRGGG...GG",
                ".GBBBBBG....G",
                "..GGGGG.....G",
                ".GGGGGGG...GG",
                ".GBBBGGSGSGG.",
                ".GBBBGGSGSG..",
                ".BB.BB.GG....",
            ],
            cores: &[('G', 0x8C97B0), ('S', 0x646E88), ('B', 0xF1F3F8), ('R', 0xF39AB0), ('E', 0xB8F26B)],
            fechado: 0x4B546B,
            barriga: 7,
        },
        Especie::Pato => Bloco {
            linhas: [
                "......AAAA...",
                ".....AAAAAA..",
                ".....AAAEAA..",
                ".....AAAAABBB",
                "A....AAAAABB.",
                "AA..AAAAAA...",
                "AAAAAAAAAAA..",
                "AAACCCCAAAA..",
                ".AAACCCAAA...",
                "..AAAAAAA....",
                "....B..B.....",
            ],
            cores: &[('A', 0xFFD541), ('C', 0xE9AF22), ('B', 0xFF8420), ('E', 0x1A1712)],
            fechado: 0xB98512,
            barriga: 6,
        },
        Especie::Pinguim => Bloco {
            linhas: [
                "....AAAAA....",
                "...AAAAAAA...",
                "...ABBABBA...",
                "...ABEBEBA...",
                "...ABBLBBA...",
                "..AABBBBBAA..",
                ".AABBBBBBBAA.",
                ".A.BBBBBBB.A.",
                "...BBBBBBB...",
                "...ABBBBBA...",
                "...LL...LL...",
            ],
            cores: &[('A', 0x4F6AA8), ('B', 0xF4F7FC), ('L', 0xFFA22E), ('E', 0x16192B)],
            fechado: 0x9FB0D3,
            barriga: 8,
        },
        Especie::Sapo => Bloco {
            linhas: [
                ".............",
                "..VV.....VV..",
                ".VBBV...VBBV.",
                ".VBEVVVVVEBV.",
                ".VVVVVVVVVVV.",
                "VVVVVVVVVVVVV",
                "VEVVVVVVVVVEV",
                "VVDDDDDDDDDVV",
                ".VCCCCCCCCCV.",
                "VVVCCCCCCCVVV",
                "VVV.......VVV",
            ],
            cores: &[('V', 0x55C268), ('D', 0x2A7A40), ('C', 0xC9F0A8), ('B', 0xFFFFFF), ('E', 0x12331C)],
            fechado: 0x2A7A40,
            barriga: 8,
        },
        Especie::Axolote => Bloco {
            linhas: [
                ".............",
                "R..R.....R..R",
                ".R.APPPPPA.R.",
                "RRPPPPPPPPPRR",
                "..PPEPPPEPP..",
                "RRPCPPPPPCPRR",
                "..PPPDDDPPP..",
                "...PPPPPPP...",
                "..P.PPPPP.P..",
                "....PPPPP....",
                "....P...P....",
            ],
            cores: &[('P', 0xF9B4CF), ('A', 0xFDD3E3), ('R', 0xE5527F), ('C', 0xFF8DB0), ('D', 0xC2476F), ('E', 0x3B1626)],
            fechado: 0xC2476F,
            barriga: 7,
        },
    }
}

struct Papel {
    p: Pixmap,
    /// Tamanho de um quadradinho, em pixels inteiros: é o que deixa o desenho nítido.
    q: i32,
    folga: i32,
}

impl Papel {
    fn ponto(&mut self, x: i32, y: i32, c: Color) {
        let (x, y) = ((x * self.q + self.folga) as f32, (y * self.q + self.folga) as f32);
        if let Some(r) = Rect::from_xywh(x, y, self.q as f32, self.q as f32) {
            let mut t = Paint { anti_alias: false, ..Default::default() };
            t.set_color(c);
            self.p.fill_rect(r, &t, Transform::identity(), None);
        }
    }
    /// Um sinal pequeno, com um dígito por quadradinho aceso.
    fn sinal(&mut self, x: i32, y: i32, linhas: &[&str], c: Color) {
        for (j, l) in linhas.iter().enumerate() {
            for (i, _) in l.chars().enumerate().filter(|(_, k)| *k == '1') {
                self.ponto(x + i as i32, y + j as i32, c);
            }
        }
    }
}

pub fn desenhar(lado: u32, especie: Especie, c: &Cena) -> Option<Pixmap> {
    let lado = lado.max(GRADE as u32);
    let q = lado as i32 / GRADE as i32;
    let mut d = Papel { p: Pixmap::new(lado, lado)?, q, folga: (lado as i32 - q * GRADE as i32) / 2 };
    let b = bloco(especie);
    let dorme = c.humor == Humor::Dormindo;
    let trabalha = c.humor == Humor::Trabalhando;

    // respira: na metade do tempo uma linha da barriga some, e o que está acima desce um
    let ritmo = if dorme { 0.42 } else if trabalha { 2.6 } else { 0.9 };
    let baixo = (c.t * ritmo) % 1.0 > 0.5;
    let passo = trabalha && (c.t * 7.0) as i32 % 2 == 0;
    let salto = match c.humor {
        Humor::Chamando => 2.4 * (c.t * 5.2).sin().abs(),
        _ => 0.0,
    } + 3.2 * (c.pulo * std::f32::consts::PI).sin();
    // a música marca o compasso
    let sobe = salto.round() as i32 + (c.som > 0.22) as i32;
    let pisca = dorme || c.t % 3.7 < 0.14;
    // olhando para a esquerda, o desenho vira
    let vira = c.olhar < -0.12;

    for (y, l) in b.linhas.iter().enumerate() {
        if baixo && y == b.barriga {
            continue;
        }
        let desce = (baixo && y < b.barriga) as i32;
        let anda = (passo && y == b.linhas.len() - 1) as i32;
        for (x, k) in l.chars().enumerate() {
            let h = match k {
                '.' => continue,
                'E' if pisca => b.fechado,
                k => b.cores.iter().find(|c| c.0 == k).map_or(0xFF00FF, |c| c.1),
            };
            let x = x as i32 + anda;
            let x = if vira { GRADE as i32 - 1 - x } else { x };
            d.ponto(x, y as i32 + 2 + desce - sobe, cor(h, 1.0));
        }
    }
    // os sinais ficam do lado livre
    let canto = |larg: i32| if vira { 0 } else { GRADE as i32 - larg };
    match c.humor {
        Humor::Dormindo => {
            let k = (c.t * 0.4) % 1.0;
            let a = (k * 4.0).min(1.0) * (1.0 - k * 0.8);
            d.sinal(canto(4), 2 - (k * 3.0) as i32, &["1111", "0010", "0100", "1111"], branco(a));
        }
        Humor::Chamando if (c.t * 2.6) % 1.0 < 0.72 => d.sinal(canto(1), 0, &["1", "1", "1", "0", "1"], cor(0xFF453A, 1.0)),
        _ => {}
    }
    Some(d.p)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn reconhece_pelo_titulo() {
        let c = Some(Quem::Claude);
        assert_eq!(da_pagina("Claude - Google Chrome"), c);
        assert_eq!(da_pagina("Personalizar o Windows - Claude - Google Chrome"), c);
        assert_eq!(da_pagina("Claude e mais 3 páginas - Pessoal — Microsoft\u{200B} Edge"), c);
        assert_eq!(da_pagina("Claude and 1 more page - Personal - Microsoft Edge"), c);
        assert_eq!(da_pagina("ChatGPT — Mozilla Firefox"), Some(Quem::ChatGpt));
        // um compositor não é um assistente
        assert_eq!(da_pagina("Clair de Lune - Claude Debussy - YouTube - Google Chrome"), None);
        assert_eq!(da_pagina("Receita de bolo - Google Chrome"), None);
        assert_eq!(do_terminal("✳ Consertar a dock"), Some((Quem::Claude, false)));
        assert_eq!(do_terminal("⠐ Consertar a dock"), Some((Quem::Claude, true)));
        assert_eq!(do_terminal("Windows PowerShell"), None);
    }

    #[test]
    fn desenha_todos() {
        for (e, n) in Especie::TODAS {
            assert!(bloco(e).linhas.iter().all(|l| l.chars().count() == GRADE), "{n}");
        }
        for (e, _) in Especie::TODAS {
            for h in [Humor::Acordado, Humor::Dormindo, Humor::Trabalhando, Humor::Chamando] {
                for t in [0.0, 0.7, 1.3] {
                    let p = desenhar(26, e, &Cena { t, humor: h, pulo: 0.0, olhar: 0.4, som: 0.0 }).unwrap();
                    // rosa-choque é a cor de letra sem par na paleta
                    assert!(p.pixels().iter().all(|p| (p.red(), p.green(), p.blue()) != (255, 0, 255)));
                    assert!(p.pixels().iter().filter(|p| p.alpha() == 255).count() > 26 * 26 / 4);
                }
            }
        }
    }
}
