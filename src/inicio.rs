//! O menu Iniciar do Cais: um painel de vidro em cima da dock, com busca, apps e recentes.
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Instant;
use tiny_skia::Pixmap;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::anim::*;
use crate::busca::{self, TELAS};
use crate::campo::{Campo, Pedido as Tecla};
use crate::cristal::{Cristal, Placa};
use crate::grafico::*;
use crate::icones::Ico;
use crate::janela::{Camada, Monitor};
use crate::texto::*;
use crate::trabalho::Avisa;
use crate::ui::*;
use crate::vitrine::{self, App, Arquivo, Novidade, Pedido, LADO};

const L: f32 = 724.0;
const A: f32 = 610.0;
const RAIO: f32 = 28.0;
/// Espaço em volta, para a sombra.
const MARGEM: f32 = 42.0;
const X: f32 = 28.0;
const CORPO: f32 = 84.0;
const PE: f32 = 62.0;
const COLUNAS: usize = 7;
const CELA: f32 = 106.0;
const MINI: f32 = 34.0;

/// O que dá para clicar ou escolher com as setas.
/// Em que o painel se encosta: a beirada da dock, em pixels da tela.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Apoio {
    Chao(i32),
    /// Nascendo da esquerda, com a dock deste lado.
    Esquerda(i32),
    Direita(i32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum I {
    App(usize),
    /// O mesmo app, na fileira dos mais usados.
    Usado(usize),
    Recente(usize),
    Achado(usize),
    Campo,
    Limpar,
    Pasta(usize),
    Energia,
    Pessoa,
}

#[derive(Clone, PartialEq, Debug)]
enum Achado {
    App(usize),
    Tela(usize),
    Arquivo(usize),
    Conta(String),
    Web,
}

/// O que o menu pede para quem cuida dele.
#[derive(Clone, PartialEq, Debug)]
pub enum Saida {
    Nada,
    Abrir(String),
    /// Menu do app, na posição do mouse.
    MenuApp(usize),
    MenuEnergia,
    Fechar,
}

const PASTAS: [(&str, Ico, &str); 5] = [
    ("Pasta pessoal", Ico::Casa, "shell:UsersFilesFolder"),
    ("Documentos", Ico::Documento, "shell:Personal"),
    ("Downloads", Ico::Baixar, "shell:Downloads"),
    ("Imagens", Ico::Imagem, "shell:My Pictures"),
    ("Configurações", Ico::Engrenagem, "ms-settings:"),
];

pub struct Inicio {
    pub cam: Camada,
    pub cristal: Option<Cristal>,
    pub aberto: bool,
    aparece: Mola,
    campo: Campo,
    pub apps: Vec<App>,
    usados: Vec<usize>,
    recentes: Vec<Arquivo>,
    arquivos: Vec<Arquivo>,
    vez: u32,
    icones: HashMap<String, Arc<Pixmap>>,
    pessoa: (String, Option<Arc<Pixmap>>),
    achados: Vec<Achado>,
    escolhido: Option<I>,
    /// Onde cada coisa ficou no último desenho, para andar com as setas.
    alvos: Vec<(Ret, I)>,
    rola: f32,
    alvo_rola: f32,
    altura_corpo: f32,
    zonas: Vec<Zona<I>>,
    mouse: Option<(f32, f32)>,
    /// As setas mandam até o mouse se mexer de novo.
    mouse_vale: bool,
    apertada: Option<I>,
    digitou: Instant,
    pisca: bool,
    e: f32,
    alt: f32,
    pedidos: Sender<Pedido>,
    pedido_em: Option<Instant>,
    avisa: Avisa,
    pub sujo: bool,
    refazer: bool,
}

impl Inicio {
    pub fn novo(cam: Camada, avisa: Avisa) -> Inicio {
        Inicio {
            cam,
            cristal: None,
            aberto: false,
            aparece: Mola::nova(0.0, 420.0, 36.0).fina(),
            campo: Campo::default(),
            apps: vec![],
            usados: vec![],
            recentes: vec![],
            arquivos: vec![],
            vez: 0,
            icones: HashMap::new(),
            pessoa: Default::default(),
            achados: vec![],
            escolhido: None,
            alvos: vec![],
            rola: 0.0,
            alvo_rola: 0.0,
            altura_corpo: 0.0,
            zonas: vec![],
            mouse: None,
            mouse_vale: true,
            apertada: None,
            digitou: Instant::now(),
            pisca: true,
            e: 1.0,
            alt: A,
            pedidos: vitrine::iniciar(avisa.clone()),
            pedido_em: None,
            avisa,
            sujo: false,
            refazer: true,
        }
    }

    /// Deixa tudo pronto antes da primeira abertura.
    pub fn preparar(&mut self, mon: &Monitor) {
        self.pedido_em = Some(Instant::now());
        let _ = self.pedidos.send(Pedido { lado: (LADO * mon.escala).round() as u32 });
    }

    pub fn abrir(&mut self, mon: &Monitor) {
        self.aberto = true;
        self.aparece.ir(1.0);
        self.campo.limpar();
        self.achados.clear();
        self.arquivos.clear();
        self.escolhido = None;
        (self.rola, self.alvo_rola) = (0.0, 0.0);
        self.mouse = None;
        self.digitou = Instant::now();
        // abrir e fechar várias vezes seguidas não precisa perguntar tudo de novo
        if self.pedido_em.is_none_or(|t| t.elapsed().as_secs() > 20) || self.apps.is_empty() {
            self.preparar(mon);
        }
        self.mudou();
    }

    pub fn fechar(&mut self) {
        self.aberto = false;
        self.aparece.ir(0.0);
        self.sujo = true;
    }

    pub fn a_vista(&self) -> bool {
        self.aberto || self.aparece.v > 0.01
    }

    fn mudou(&mut self) {
        (self.sujo, self.refazer) = (true, true);
    }

    pub fn chegou(&mut self, n: Novidade) {
        match n {
            Novidade::Apps(v) => {
                self.apps = v;
                let mut u: Vec<usize> = (0..self.apps.len()).filter(|i| self.apps[*i].uso > 0.0 && !self.apps[*i].oculto).collect();
                u.sort_by(|a, b| self.apps[*b].uso.total_cmp(&self.apps[*a].uso));
                u.truncate(COLUNAS);
                self.usados = if u.len() >= 3 { u } else { vec![] };
                self.buscar();
            }
            Novidade::Recentes(v) => self.recentes = v,
            Novidade::Icone(k, p) => _ = self.icones.insert(k, p),
            Novidade::Achados { vez, arquivos } => {
                if vez != self.vez {
                    return;
                }
                self.arquivos = arquivos;
                self.montar_achados();
            }
            Novidade::Pessoa { nome, foto } => self.pessoa = (nome, foto),
        }
        if self.a_vista() {
            self.mudou();
        }
    }

    // ------------------------------------------------------------ busca

    fn buscando(&self) -> bool {
        !self.campo.letras.is_empty()
    }

    /// O texto mudou: refaz a lista e pede os arquivos.
    fn buscar(&mut self) {
        if !self.buscando() {
            self.achados.clear();
            self.escolhido = None;
            return;
        }
        self.arquivos.clear();
        self.vez = vitrine::procurar(self.avisa.clone(), self.campo.texto().trim().to_string(), (MINI * self.e).round() as u32);
        self.montar_achados();
        self.escolhido = Some(I::Achado(0));
        self.alvo_rola = 0.0;
    }

    fn montar_achados(&mut self) {
        let b = busca::simples(&self.campo.texto());
        let mut v: Vec<(f32, Achado)> = vec![];
        for (i, a) in self.apps.iter().enumerate() {
            let n = busca::nota(&a.chave, &b);
            if n > 0.0 {
                v.push((n + (a.uso + 1.0).ln().min(6.0) * 3.0 - if a.oculto { 45.0 } else { 0.0 }, Achado::App(i)));
            }
        }
        for (i, t) in TELAS.iter().enumerate() {
            let n = busca::nota(&busca::simples(t.nome), &b);
            // achada só pelos apelidos vale menos que pelo nome
            let m = if b.len() > 2 { busca::nota(t.outras, &b) * 0.55 } else { 0.0 };
            if n.max(m) > 0.0 {
                v.push((n.max(m) - 8.0, Achado::Tela(i)));
            }
        }
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        // letras soltas no meio do nome só ajudam quando não há nada melhor
        let melhor = v.first().map_or(0.0, |x| x.0);
        v.retain(|x| x.0 > melhor * 0.4 || x.0 > 45.0);
        v.truncate(8);
        let mut r: Vec<Achado> = v.into_iter().map(|x| x.1).collect();
        if let Some(c) = busca::conta(&self.campo.texto()) {
            r.insert(0, Achado::Conta(busca::numero(c)));
        }
        r.extend((0..self.arquivos.len()).map(Achado::Arquivo));
        r.push(Achado::Web);
        self.achados = r;
    }

    // ------------------------------------------------------------ teclado e mouse

    pub fn letra(&mut self, c: char) {
        if self.campo.letra(c) == Tecla::Mudou {
            self.digitou = Instant::now();
            self.buscar();
            self.mudou();
        }
    }

    pub fn tecla(&mut self, k: VIRTUAL_KEY) -> Saida {
        self.digitou = Instant::now();
        self.mudou();
        // sem texto para percorrer, as setas andam pelos apps
        let na_lista = self.escolhido.is_some() && (!self.buscando() || self.campo.cursor == self.campo.letras.len());
        match k {
            VK_UP | VK_DOWN => {
                self.andar(k);
                return Saida::Nada;
            }
            VK_LEFT | VK_RIGHT if !self.buscando() && na_lista => {
                self.andar(k);
                return Saida::Nada;
            }
            VK_TAB => {
                self.andar(VK_RIGHT);
                return Saida::Nada;
            }
            VK_RETURN => return self.escolhido.map_or(Saida::Nada, |i| self.agir(i)),
            VK_ESCAPE if self.buscando() => {
                self.campo.limpar();
                self.buscar();
                return Saida::Nada;
            }
            _ => {}
        }
        let antes = self.campo.letras.len();
        match self.campo.tecla(k) {
            Tecla::Sair => return Saida::Fechar,
            Tecla::Mudou if antes != self.campo.letras.len() || matches!(k, VK_V | VK_X) => self.buscar(),
            _ => {}
        }
        Saida::Nada
    }

    /// Passa a escolha para o vizinho mais próximo na direção da seta.
    fn andar(&mut self, k: VIRTUAL_KEY) {
        self.mouse_vale = false;
        let Some((r, _)) = self.escolhido.and_then(|i| self.alvos.iter().find(|a| a.1 == i)).copied() else {
            self.escolhido = self.alvos.first().map(|a| a.1);
            return self.mostrar_escolhido();
        };
        let (cx, cy) = (r.cx(), r.cy());
        let melhor = self
            .alvos
            .iter()
            .filter_map(|(q, i)| {
                let (dx, dy) = (q.cx() - cx, q.cy() - cy);
                let (frente, lado) = match k {
                    VK_UP => (-dy, dx.abs()),
                    VK_DOWN => (dy, dx.abs()),
                    VK_LEFT => (-dx, dy.abs() * 6.0),
                    _ => (dx, dy.abs() * 6.0),
                };
                (frente > 4.0).then_some((frente + lado * 1.6, *i))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = melhor {
            self.escolhido = Some(i);
        } else if matches!(k, VK_RIGHT | VK_LEFT) {
            // no fim da linha, segue para a próxima
            let n = self.alvos.iter().position(|a| Some(a.1) == self.escolhido).unwrap_or(0);
            let j = if k == VK_RIGHT { (n + 1).min(self.alvos.len() - 1) } else { n.saturating_sub(1) };
            self.escolhido = Some(self.alvos[j].1);
        }
        self.mostrar_escolhido();
    }

    fn mostrar_escolhido(&mut self) {
        let Some((r, _)) = self.escolhido.and_then(|i| self.alvos.iter().find(|a| a.1 == i)).copied() else { return };
        let vista = self.alt - PE - CORPO;
        // sobra um pouco em cima, para o título da seção aparecer junto
        if r.y - 34.0 < self.alvo_rola {
            self.alvo_rola = (r.y - 34.0).max(0.0);
        } else if r.y + r.h + 8.0 > self.alvo_rola + vista {
            self.alvo_rola = r.y + r.h + 8.0 - vista;
        }
    }

    fn em_pontos(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.e - MARGEM, y as f32 / self.e - MARGEM)
    }

    fn zona_em(&self, p: (f32, f32)) -> Option<I> {
        self.zonas.iter().rev().find(|z| z.r.tem(p)).map(|z| z.acao)
    }

    pub fn moveu(&mut self, x: i32, y: i32) {
        let p = self.em_pontos(x, y);
        // rolar com o mouse parado também manda este aviso
        if self.mouse != Some(p) {
            self.mouse_vale = true;
            self.mouse = Some(p);
            if let Some(i @ I::Achado(_)) = self.zona_em(p) {
                self.escolhido = Some(i);
            }
            self.mudou();
        }
    }

    pub fn saiu(&mut self) {
        self.mouse = None;
        self.mudou();
    }

    pub fn baixo(&mut self, x: i32, y: i32) {
        self.apertada = self.zona_em(self.em_pontos(x, y));
        self.mudou();
    }

    pub fn cima(&mut self, x: i32, y: i32) -> Saida {
        let a = self.apertada.take();
        self.mudou();
        match self.zona_em(self.em_pontos(x, y)) {
            Some(i) if a == Some(i) => self.agir(i),
            _ => Saida::Nada,
        }
    }

    pub fn direito(&mut self, x: i32, y: i32) -> Saida {
        let app = match self.zona_em(self.em_pontos(x, y)) {
            Some(I::App(i) | I::Usado(i)) => Some(i),
            Some(I::Achado(n)) => match self.achados.get(n) {
                Some(Achado::App(i)) => Some(*i),
                _ => None,
            },
            _ => None,
        };
        app.map_or(Saida::Nada, Saida::MenuApp)
    }

    pub fn roda(&mut self, delta: i32) {
        let max = (self.altura_corpo - (self.alt - PE - CORPO)).max(0.0);
        self.alvo_rola = (self.alvo_rola - delta as f32 / 120.0 * 96.0).clamp(0.0, max);
        self.mudou();
    }

    fn agir(&mut self, i: I) -> Saida {
        match i {
            I::App(i) | I::Usado(i) => self.abrir_app(i),
            I::Recente(i) => self.recentes.get(i).map_or(Saida::Nada, |a| Saida::Abrir(a.caminho.clone())),
            I::Achado(n) => match self.achados.get(n).cloned() {
                Some(Achado::App(i)) => self.abrir_app(i),
                Some(Achado::Tela(i)) => Saida::Abrir(TELAS[i].abrir.into()),
                Some(Achado::Arquivo(i)) => self.arquivos.get(i).map_or(Saida::Nada, |a| Saida::Abrir(a.caminho.clone())),
                Some(Achado::Conta(c)) => {
                    self.campo.copiar(&c);
                    Saida::Fechar
                }
                Some(Achado::Web) => Saida::Abrir(format!("https://www.google.com/search?q={}", endereco(self.campo.texto().trim()))),
                None => Saida::Nada,
            },
            I::Limpar => {
                self.campo.limpar();
                self.buscar();
                Saida::Nada
            }
            I::Pasta(i) => Saida::Abrir(PASTAS[i].2.into()),
            I::Pessoa => Saida::Abrir("ms-settings:yourinfo".into()),
            I::Energia => Saida::MenuEnergia,
            I::Campo => Saida::Nada,
        }
    }

    fn abrir_app(&self, i: usize) -> Saida {
        self.apps.get(i).map_or(Saida::Nada, |a| Saida::Abrir(format!("shell:AppsFolder\\{}", a.id)))
    }

    /// Faz o cursor piscar. Chamado 20 vezes por segundo enquanto o menu está aberto.
    pub fn batida(&mut self) {
        let p = self.digitou.elapsed().as_millis() % 1060 < 560;
        if p != self.pisca {
            self.pisca = p;
            self.mudou();
        }
    }

    // ------------------------------------------------------------ desenho

    pub fn quadro(&mut self, acento: u32, tipos: &Tipos, mon: &Monitor, apoio: Apoio, dt: f32) -> bool {
        self.e = mon.escala;
        let e = self.e;
        let mut mexe = self.aparece.passo(dt);
        let r0 = self.rola;
        self.rola += (self.alvo_rola - self.rola) * (1.0 - (-dt * 20.0).exp());
        if (self.alvo_rola - self.rola).abs() < 0.4 {
            self.rola = self.alvo_rola;
        }
        if self.rola != r0 {
            self.refazer = true;
        }
        mexe |= self.rola != self.alvo_rola;

        // cabe entre a ilha e a dock
        let t = mon.tudo;
        let cabe = match apoio {
            Apoio::Chao(y) => (y - t.top) as f32 / e - 62.0,
            _ => (t.bottom - t.top) as f32 / e - 124.0,
        };
        self.alt = A.min(cabe).max(320.0);
        let t = self.aparece.v.clamp(0.0, 1.0);
        let (lp, ap) = (((L + 2.0 * MARGEM) * e) as i32, ((self.alt + 2.0 * MARGEM) * e) as i32);
        let (anda, m) = (((1.0 - self.aparece.v) * 22.0 * e) as i32, (MARGEM * e) as i32);
        let (px, py) = match apoio {
            Apoio::Chao(y) => (mon.cx() - lp / 2, y - ap + m + anda),
            Apoio::Esquerda(x) => (x - m - anda, mon.cy() - ap / 2),
            Apoio::Direita(x) => (x - lp + m + anda, mon.cy() - ap / 2),
        };

        if let Some(c) = &mut self.cristal {
            let p = Placa {
                x: px as f32 + MARGEM * e + 0.5,
                y: py as f32 + MARGEM * e + 0.5,
                w: L * e - 1.0,
                h: self.alt * e - 1.0,
                raio: RAIO * e,
                alfa: t,
            };
            c.por(RECT { left: px, top: py, right: px + lp, bottom: py + ap }, p, self.cam.h);
        }
        if std::mem::take(&mut self.refazer) || !self.cam.pronta(lp, ap) {
            let mut cam = std::mem::replace(&mut self.cam, Camada::vazia());
            cam.alfa = t;
            cam.quadro(px, py, lp, ap, |p| self.pintar(p, acento, tipos));
            self.cam = cam;
        } else {
            self.cam.alfa = t;
            self.cam.mover(px, py);
        }
        self.sujo = false;
        mexe
    }

    fn pintar(&mut self, mut p: tiny_skia::PixmapMut, acento: u32, tipos: &Tipos) {
        let e = self.e;
        let vidro = self.cristal.is_some();
        let placa = Ret::novo(MARGEM * e, MARGEM * e, L * e, self.alt * e);
        if vidro {
            sombra_oca(&mut p, placa, RAIO * e, 40.0 * e, 12.0 * e, 0.42);
        } else {
            sombra(&mut p, placa, RAIO * e, 40.0 * e, 12.0 * e, 0.42);
        }
        let mouse = self.mouse.filter(|_| self.mouse_vale);
        let mut ui: Ui<I> = Ui::nova(p, e, MARGEM * e, MARGEM * e, mouse, tipos);
        ui.clicavel = self.aberto;
        let tudo = Ret::novo(0.0, 0.0, L, self.alt);
        ui.caixa(tudo, RAIO, cor(0x111116, if vidro { 0.62 } else { 0.975 }));
        ui.contorno(tudo, RAIO, 1.0, branco(0.16));

        // busca
        let q = Ret::novo(22.0, 20.0, L - 44.0, 46.0);
        ui.caixa(q, 16.0, branco(0.095));
        ui.icone(Ico::Lupa, q.x + 24.0, q.cy(), 17.0, branco(0.62));
        let dentro = Ret::novo(q.x + 46.0, q.y, q.w - 92.0, q.h);
        ui.campo(dentro, &self.campo, "Buscar apps, arquivos e ajustes", 15.5, self.aberto.then_some(self.pisca), acento, I::Campo);
        if self.buscando() {
            ui.botao(Ico::Fechar, q.x + q.w - 24.0, q.cy(), 13.0, 12.0, I::Limpar);
        }

        let vista = Ret::novo(0.0, CORPO, L, self.alt - PE - CORPO);
        let mut alvos = vec![];
        let mut fim = 0.0;
        ui.janelinha(vista, |ui| {
            let y0 = CORPO - self.rola;
            fim = if self.buscando() { self.lista(ui, acento, y0, &mut alvos) } else { self.casa(ui, y0, vista, &mut alvos) };
        });
        self.altura_corpo = fim + 10.0;
        let max = (self.altura_corpo - vista.h).max(0.0);
        self.alvo_rola = self.alvo_rola.min(max);
        self.alvos = alvos;
        if max > 0.0 {
            // onde a rolagem está
            let h = (vista.h * vista.h / self.altura_corpo).max(30.0);
            let y = vista.y + 4.0 + (vista.h - 8.0 - h) * (self.rola / max).clamp(0.0, 1.0);
            ui.caixa(Ret::novo(L - 9.0, y, 3.5, h), 1.7, branco(0.20));
        }

        self.pe(&mut ui);
        self.zonas = std::mem::take(&mut ui.zonas);
    }

    fn figura(&self, ui: &mut Ui<I>, chave: &str, nome: &str, r: Ret) {
        match self.icones.get(chave) {
            Some(i) => ui.imagem(i, r, 0.0),
            // enquanto o ícone não chega, a inicial
            None => {
                let q = r.folga(-r.w * 0.06);
                ui.caixa(q, q.w * 0.24, branco(0.12));
                let l: String = nome.chars().take(1).flat_map(|c| c.to_uppercase()).collect();
                ui.texto_meio(&l, q.cx(), q.cy(), q.w * 0.42, FORTE, branco(0.55), q.w);
            }
        }
    }

    fn titulo(ui: &mut Ui<I>, t: &str, y: f32) {
        ui.texto(t, X + 6.0, y, 13.5, FORTE, branco(0.94), 300.0);
    }

    fn realce(&self, ui: &mut Ui<I>, r: Ret, i: I, sobre: bool, raio: f32) {
        if self.apertada == Some(i) && sobre {
            ui.caixa(r, raio, branco(0.20));
        } else if self.escolhido == Some(i) || sobre {
            ui.caixa(r, raio, branco(0.12));
        }
    }

    fn cela(&self, ui: &mut Ui<I>, i: I, a: &App, x: f32, y: f32, w: f32) {
        let r = Ret::novo(x + 3.0, y, w - 6.0, CELA - 4.0);
        let s = ui.zona(r, i);
        self.realce(ui, r, i, s, 16.0);
        self.figura(ui, &a.id, &a.nome, Ret::novo(x + (w - LADO) / 2.0, y + 9.0, LADO, LADO));
        let (l1, l2) = em_duas_linhas(ui.tipos, &a.nome, 11.5, w - 12.0);
        ui.texto_meio(&l1, x + w / 2.0, y + 75.0, 11.5, NORMAL, branco(0.92), w - 12.0);
        ui.texto_meio(&l2, x + w / 2.0, y + 90.0, 11.5, NORMAL, branco(0.92), w - 12.0);
    }

    /// A tela sem busca. Devolve a altura do conteúdo.
    fn casa(&self, ui: &mut Ui<I>, y0: f32, vista: Ret, alvos: &mut Vec<(Ret, I)>) -> f32 {
        let w = (L - 2.0 * X) / COLUNAS as f32;
        let mut y = 2.0;
        // as posições guardadas contam a partir do alto do conteúdo, sem a rolagem
        let mut grade = |ui: &mut Ui<I>, y: f32, itens: &mut dyn Iterator<Item = (usize, I)>| -> f32 {
            let mut n = 0;
            for (a, i) in itens {
                let (cx, cy) = (X + w * (n % COLUNAS) as f32, y + CELA * (n / COLUNAS) as f32);
                alvos.push((Ret::novo(cx, cy, w, CELA), i));
                if y0 + cy + CELA > vista.y && y0 + cy < vista.y + vista.h {
                    self.cela(ui, i, &self.apps[a], cx, y0 + cy, w);
                }
                n += 1;
            }
            y + CELA * n.div_ceil(COLUNAS) as f32
        };
        if !self.usados.is_empty() {
            Self::titulo(ui, "Mais usados", y0 + y + 12.0);
            y = grade(ui, y + 30.0, &mut self.usados.iter().map(|a| (*a, I::Usado(*a)))) + 10.0;
        }
        let depois = if self.recentes.is_empty() { y } else { y + 30.0 + 52.0 * self.recentes.len().div_ceil(3) as f32 + 12.0 };
        let y_recentes = y;
        Self::titulo(ui, "Todos os apps", y0 + depois + 12.0);
        let visiveis = (0..self.apps.len()).filter(|i| !self.apps[*i].oculto);
        let fim = grade(ui, depois + 30.0, &mut visiveis.map(|a| (a, I::App(a))));
        if !self.recentes.is_empty() {
            Self::titulo(ui, "Recentes", y0 + y_recentes + 12.0);
            let lw = (L - 2.0 * X) / 3.0;
            for (n, a) in self.recentes.iter().enumerate() {
                let r = Ret::novo(X + lw * (n % 3) as f32, y_recentes + 30.0 + 52.0 * (n / 3) as f32, lw, 52.0);
                alvos.push((r, I::Recente(n)));
                let q = Ret { y: r.y + y0, ..r }.folga(-2.0);
                let s = ui.zona(q, I::Recente(n));
                self.realce(ui, q, I::Recente(n), s, 13.0);
                self.figura(ui, &a.caminho, &a.nome, Ret::novo(q.x + 8.0, q.cy() - MINI / 2.0, MINI, MINI));
                ui.texto(&a.nome, q.x + 52.0, q.cy() - 8.0, 12.5, NORMAL, branco(0.94), q.w - 62.0);
                ui.texto(&a.pasta, q.x + 52.0, q.cy() + 9.0, 11.0, NORMAL, branco(0.48), q.w - 62.0);
            }
        }
        fim
    }

    /// Os resultados da busca, em linhas.
    fn lista(&self, ui: &mut Ui<I>, acento: u32, y0: f32, alvos: &mut Vec<(Ret, I)>) -> f32 {
        let mut y = 0.0;
        for (n, a) in self.achados.iter().enumerate() {
            let h = 50.0;
            let r = Ret::novo(22.0, y, L - 44.0, h);
            alvos.push((r, I::Achado(n)));
            let q = Ret { y: y + y0 + 1.0, h: h - 2.0, ..r };
            ui.zona(q, I::Achado(n));
            let sim = self.escolhido == Some(I::Achado(n));
            if sim {
                ui.caixa(q, 14.0, cor(acento, if self.apertada == Some(I::Achado(n)) { 0.75 } else { 0.95 }));
            }
            let tinta = if sim { tinta_sobre(acento) } else { 0xFFFFFF };
            let fig = Ret::novo(q.x + 12.0, q.cy() - MINI / 2.0, MINI, MINI);
            let icone = |ui: &mut Ui<I>, i: Ico| {
                ui.caixa(fig, 10.0, if sim { cor(tinta, 0.18) } else { branco(0.12) });
                ui.icone(i, fig.cx(), fig.cy(), 18.0, cor(tinta, 0.95));
            };
            let (nome, tipo) = match a {
                Achado::App(i) => {
                    let a = &self.apps[*i];
                    self.figura(ui, &a.id, &a.nome, fig);
                    (a.nome.clone(), "App".to_string())
                }
                Achado::Tela(i) => {
                    icone(ui, TELAS[*i].icone);
                    (TELAS[*i].nome.to_string(), "Configurações".into())
                }
                Achado::Arquivo(i) => {
                    let a = &self.arquivos[*i];
                    self.figura(ui, &a.caminho, &a.nome, fig);
                    (a.nome.clone(), a.pasta.clone())
                }
                Achado::Conta(c) => {
                    icone(ui, Ico::Certo);
                    (format!("= {c}"), "Enter copia".into())
                }
                Achado::Web => {
                    icone(ui, Ico::Globo);
                    (format!("Buscar “{}” na internet", self.campo.texto().trim()), "Google".into())
                }
            };
            let peso = if n == 0 { FORTE } else { NORMAL };
            ui.texto(&nome, q.x + 58.0, q.cy(), 14.0, peso, cor(tinta, 0.98), q.w - 58.0 - 170.0);
            ui.texto_dir(&tipo, q.x + q.w - 16.0, q.cy(), 11.5, NORMAL, cor(tinta, if sim { 0.75 } else { 0.46 }), 150.0);
            y += h;
        }
        y
    }

    fn pe(&self, ui: &mut Ui<I>) {
        let y = self.alt - PE;
        ui.caixa(Ret::novo(22.0, y, L - 44.0, 1.0), 0.0, branco(0.10));
        let cy = y + PE / 2.0 + 1.0;
        let l = ui.tipos.larg(&self.pessoa.0, 13.0, MEDIO).min(220.0);
        let r = Ret::novo(20.0, cy - 20.0, l + 58.0, 40.0);
        if ui.zona(r, I::Pessoa) {
            ui.caixa(r, 20.0, branco(0.09));
        }
        let foto = Ret::novo(r.x + 5.0, cy - 15.0, 30.0, 30.0);
        match &self.pessoa.1 {
            Some(p) => ui.imagem(p, foto, 15.0),
            None => {
                ui.caixa(foto, 15.0, branco(0.16));
                ui.icone(Ico::Pessoa, foto.cx(), foto.cy(), 16.0, branco(0.9));
            }
        }
        ui.texto(&self.pessoa.0, r.x + 44.0, cy, 13.0, MEDIO, branco(0.94), 220.0);
        let mut x = L - 44.0;
        ui.botao(Ico::Energia, x, cy, 18.0, 17.0, I::Energia);
        let mut dica = ui.sobre(Ret::novo(x - 18.0, cy - 18.0, 36.0, 36.0)).then_some("Desligar e outras opções");
        for (i, (nome, ico, _)) in PASTAS.iter().enumerate().rev() {
            x -= 40.0;
            ui.botao(*ico, x, cy, 18.0, 17.0, I::Pasta(i));
            if ui.sobre(Ret::novo(x - 18.0, cy - 18.0, 36.0, 36.0)) {
                dica = Some(nome);
            }
        }
        if let Some(d) = dica {
            ui.texto_dir(d, x - 30.0, cy, 12.0, NORMAL, branco(0.62), 220.0);
        }
    }
}

/// Quebra um nome comprido em duas linhas, no espaço. A segunda ainda pode ganhar reticências.
fn em_duas_linhas(tipos: &Tipos, s: &str, tam: f32, max: f32) -> (String, String) {
    if tipos.larg(s, tam, NORMAL) <= max {
        return (s.into(), String::new());
    }
    let cabe = s.char_indices().filter(|(i, c)| *c == ' ' && *i > 0).map(|(i, _)| i).take_while(|i| tipos.larg(&s[..*i], tam, NORMAL) <= max).last();
    match cabe {
        Some(i) => (s[..i].into(), s[i + 1..].into()),
        None => (s.into(), String::new()),
    }
}

/// Texto pronto para entrar em um endereço da internet.
fn endereco(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".into(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(feature = "demo")]
impl Inicio {
    pub fn fingir(&mut self, mon: &Monitor, busca: &str) {
        let nomes = [
            "Agenda", "Bloco de notas", "Calculadora", "Câmera", "Captura", "Correio", "Editor de vídeo", "Estúdio de som", "Fotos",
            "Gravador", "Jogos", "Loja", "Mapas", "Mensagens", "Mesa de luz", "Mixer Potente", "Música", "Navegador", "Notas adesivas",
            "Paint", "Planilhas", "Podcasts", "Rádio", "Relógio", "Tarefas", "Terminal", "Textos", "Transmissão ao vivo", "Vídeos",
        ];
        let cores = [0x4C8DFF, 0xFF7A59, 0x34C77B, 0xF7B731, 0x9B6BFF, 0xFF5C8A, 0x22B8CF, 0x6C7A89];
        self.apps = nomes
            .iter()
            .enumerate()
            .map(|(i, n)| App {
                id: format!("app{i}"),
                nome: n.to_string(),
                chave: busca::simples(n),
                uso: if i % 4 == 1 { 30.0 - i as f32 } else { 0.0 },
                ..Default::default()
            })
            .collect();
        for i in 0..nomes.len() {
            let mut p = Pixmap::new(52, 52).unwrap();
            let c = cores[i % cores.len()];
            for (k, q) in p.data_mut().chunks_exact_mut(4).enumerate() {
                let (x, y) = ((k % 52) as f32 - 25.5, (k / 52) as f32 - 25.5);
                let a = ((25.0 - (x.abs().powi(5) + y.abs().powi(5)).powf(0.2)) + 0.5).clamp(0.0, 1.0);
                let luz = 1.0 - (y + 26.0) / 52.0 * 0.35;
                let m = |v: u32| ((v & 255) as f32 * luz * a) as u8;
                q.copy_from_slice(&[m(c), m(c >> 8), m(c >> 16), (a * 255.0) as u8]);
            }
            self.icones.insert(format!("app{i}"), Arc::new(p));
        }
        let v = self.apps.clone();
        self.chegou(Novidade::Apps(v));
        let r = |n: &str, p: &str| Arquivo { caminho: format!("C:\\{n}"), nome: n.into(), pasta: p.into() };
        self.chegou(Novidade::Recentes(vec![
            r("Orçamento do evento.xlsx", "Documentos"),
            r("Cartaz do culto.png", "Imagens"),
            r("Roteiro do vídeo.docx", "Downloads"),
            r("contrato assinado.pdf", "Downloads"),
            r("trilha final.wav", "Músicas"),
        ]));
        self.pessoa = ("Maria Souza".into(), None);
        self.aberto = true;
        self.aparece.saltar(1.0);
        self.campo.limpar();
        busca.chars().for_each(|c| _ = self.campo.letra(c));
        self.buscar();
        self.e = mon.escala;
        self.mudou();
    }
}
