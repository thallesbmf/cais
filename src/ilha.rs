//! A ilha: uma pílula preta no alto da tela que cresce e vira painel.
pub mod assistente;
mod notas;
mod redes;
mod som;
pub use som::DA_ILHA;

use std::time::{Duration, Instant};
use tiny_skia::Color;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

use self::redes::Redes;
use crate::anim::*;
use crate::audio::Saida;
use crate::config::{CorCursor, Esconder, Jeito, Lado, Titulo};
use crate::expediente::Obra;
use crate::grafico::*;
use crate::icones::Ico;
use crate::janela::{self, Camada, Monitor};
use crate::midia;
use crate::sistema;
use crate::sons::{self, Quando};
use crate::texto::*;
use crate::trabalho::{Tarefa, TipoRede};
use crate::ui::*;
use crate::widget::Qual;
use crate::{Estado, Servicos};

const ALT: f32 = 34.0;
const LETRA: f32 = 13.0;
/// O vão entre a ilha e o alto da tela, quando ela não está grudada nele.
const VAO: f32 = 6.0;
const CINZA: f32 = 0.56;
const VERMELHO: u32 = 0xFF453A;
const MARGEM: f32 = 44.0;
/// O que o Claude está fazendo cabe até aqui, e o meio do ícone dele fica neste ponto.
const LARG_OBRA: f32 = 230.0;
const MEIO_CLAUDE: f32 = 18.0;
/// Chaves de ligar e desligar nos ajustes.
const CHAVES: usize = 49;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Painel {
    Calendario,
    Musica,
    Controle,
    Som,
    Bandeja,
    Notas,
    Assistente,
    Wifi,
    Bluetooth,
    Ajustes,
}

/// Páginas dos ajustes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Aba {
    Ilha,
    Dock,
    Janelas,
    Mouse,
    Notas,
    Widgets,
    Sons,
    Bloqueio,
    Ia,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ajuste {
    Aba(Aba),
    Recolher,
    Grudada,
    Ia,
    Faro,
    FaroGracas,
    FaroAbaixa,
    FaroTam,
    Data,
    Segundos,
    Barrinhas,
    Inicio,
    Bandeja,
    TeclasSom,
    Titulo(Titulo),
    Tamanho,
    Dock,
    SemBarra,
    Vidro,
    Lixeira,
    DockVolume,
    DockAvisos,
    MenuInicio,
    DockLado(Lado),
    DockModo(Esconder),
    DockTam,
    DockZoom,
    Botoes,
    BotoesOrdem(bool),
    BotoesCinza(bool),
    BotoesTam,
    Cursor,
    CursorCor(CorCursor),
    CursorTam,
    CursorBalanco,
    CursorClique,
    CursorBeirada,
    CursorSacudir,
    CursorBrincar,
    CursorEspera,
    Arquivos,
    ArquivosMenu,
    Escolher,
    Troca,
    TrocaJeito(Jeito),
    Visao,
    Medidores,
    BarraDeMusica,
    Zap,
    ZapFundo(bool),
    ZapAbrir,
    ZapApagar,
    Gesto,
    GestoSensivel,
    GestoTestar,
    GestoCamera,
    ClaudeLuz,
    ClaudeIlha,
    /// Instala no app do Claude o complemento com que ele avisa sozinho.
    ClaudeConectar,
    Notas,
    NotasTexto,
    NotasTempo,
    NotasQuieto,
    Widget(Qual),
    WidgetsTam,
    BateriaMedio(bool),
    Mare,
    MarePin,
    MareMusica,
    MareFoto,
    MareEspera(u32),
    MareTam,
    MareTraco,
    MareVao,
    MareOndas,
    MareVer,
    Sons,
    SonsVolume,
    /// Troca o som pelo vizinho na lista; com 0, só toca.
    Som(Quando, i32),
}

impl Ajuste {
    /// Uma opção entre outras, ou um botão. O resto liga e desliga.
    fn opcao(self) -> bool {
        use Ajuste::*;
        matches!(self, Aba(_) | Titulo(_) | DockLado(_) | DockModo(_) | BotoesOrdem(_) | BotoesCinza(_) | CursorCor(_) | TrocaJeito(_) | BateriaMedio(_) | MareEspera(_) | MareVer | ClaudeConectar)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum A {
    Abrir(Painel),
    Rede,
    Volume,
    Mudo,
    Brilho,
    Tocar,
    Proxima,
    Anterior,
    Tempo,
    Mes(i32),
    Hoje,
    Wifi,
    MaisRede,
    Localizacao,
    RedeWifi(usize),
    ConectarWifi,
    SoltarWifi,
    Campo,
    VerSenha,
    Bluetooth,
    MaisBluetooth,
    Aparelho(usize),
    Escuro,
    Captura,
    Bloquear,
    Suspender,
    Reiniciar,
    Desligar,
    Saida(usize),
    MaisSom,
    /// A linha inteira de um programa: só a roda do mouse vale nela.
    Programa(usize),
    VolumeDe(usize),
    MudoDe(usize),
    Icone(usize),
    NotaAbrir,
    NotaFechar,
    NotaCodigo,
    NotaDaLista(usize),
    NotaTirar(usize),
    NotasLimpar,
    NotasQuieto,
    IaEnviar,
    IaParar,
    IaNova,
    IaSim,
    IaNao,
    IaCopiar(usize),
    IaSugestao(usize),
    IaChaveColar,
    IaChaveCriar,
    IaChaveApagar,
    Ajuste(Ajuste),
    /// Abre o app do Claude.
    Claude,
    Zap,
    Sair,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    Claude,
    Zap,
    Controle,
    Rede,
    Volume,
    Relogio,
    Ia,
    Sino,
    Bateria,
    Musica,
    Bandeja,
}

const ITENS: usize = 11;
const ORDEM: [Item; ITENS] =
    [Item::Claude, Item::Controle, Item::Rede, Item::Volume, Item::Relogio, Item::Ia, Item::Zap, Item::Sino, Item::Bateria, Item::Musica, Item::Bandeja];
/// Cabem as nove abas, uma ao lado da outra.
const LARG_AJUSTES: f32 = 580.0;
/// Altura de cada linha na lista de sons.
const LINHA_SOM: f32 = 36.0;
/// Ícones por linha no painel da bandeja.
const COLUNAS: usize = 6;
/// Segundos que o ponteiro pode esperar antes de começar a brincar.
const ESPERAS: [f32; 11] = [2.0, 3.0, 4.0, 6.0, 8.0, 10.0, 15.0, 20.0, 30.0, 60.0, 120.0];

pub struct Ilha {
    pub cam: Camada,
    larguras: [Mola; ITENS],
    aberto: Mola,
    pw: Mola,
    ph: Mola,
    pub painel: Option<Painel>,
    /// O painel desenhado: continua o mesmo enquanto a ilha fecha.
    mostrado: Painel,
    troca: Suave,
    aviso: Suave,
    aviso_ate: Option<Instant>,
    linha: Mola,
    /// Há uma janela ocupando o lugar da ilha.
    pub coberta: bool,
    /// Desde quando a música toca sem nenhum som medido.
    sem_som: Option<Instant>,
    zonas: Vec<Zona<A>>,
    mouse: Option<(f32, f32)>,
    apertada: Option<Zona<A>>,
    realce_x: Mola,
    realce_w: Mola,
    realce: Suave,
    mes: (i32, u32),
    confirma: Option<(A, Instant)>,
    titulo_ate: Option<Instant>,
    /// O complemento do app do Claude foi aberto agora há pouco.
    conectou: bool,
    /// O Windows não sabe que o complemento é do app do Claude: a pessoa instala por dentro dele.
    sem_dono: bool,
    /// O Claude começou ou terminou: até quando a ilha aparece mesmo com uma janela em cima.
    espia_ate: Option<Instant>,
    /// 1 = encostada no alto da tela.
    grude: Suave,
    topo: f32,
    barras: [f32; 4],
    saidas: Vec<Saida>,
    mesa: som::Mesa,
    mural: notas::Mural,
    pub redes: Redes,
    pub ia: assistente::Conversa,
    chaves: [Suave; CHAVES],
    /// Aba aberta nos ajustes.
    pub aba: Aba,
    tempo_arrasto: Option<f32>,
    aberta_em: Instant,
    /// Há uma chave da API guardada.
    tem_chave: bool,
    primeira: bool,
    pub sujo: bool,
    /// Só as barrinhas da música mudaram: basta redesenhar o cantinho delas.
    pub retoque: bool,
    /// Nada se mexe, e a pílula está inteira na tela.
    parada: bool,
    forma: Ret,
    e: f32,
    larg_px: i32,
}

fn mola_forma(v: f32) -> Mola {
    Mola::nova(v, 420.0, 30.0)
}

/// O que o Claude está fazendo, ou que ele terminou.
fn texto_da_obra(o: &Obra) -> &str {
    if o.fim.is_some() { "Pronto" } else { &o.texto }
}

fn porcento(v: f32) -> String {
    format!("{}%", (v * 100.0).round() as i32)
}

fn minutos(s: f64) -> String {
    let s = s.max(0.0) as i64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn icone_volume(v: f32, mudo: bool) -> Ico {
    match v {
        _ if mudo || v <= 0.004 => Ico::SomMudo,
        v if v < 0.12 => Ico::SomMinimo,
        v if v < 0.5 => Ico::SomBaixo,
        _ => Ico::SomAlto,
    }
}

impl Ilha {
    pub fn nova(cam: Camada) -> Ilha {
        let t = sistema::agora();
        Ilha {
            cam,
            larguras: [mola_forma(0.0); ITENS],
            aberto: Mola::nova(0.0, 340.0, 27.0).fina(),
            pw: mola_forma(320.0),
            ph: mola_forma(200.0),
            painel: None,
            mostrado: Painel::Calendario,
            troca: Suave::nova(1.0, 16.0),
            aviso: Suave::nova(0.0, 18.0),
            aviso_ate: None,
            linha: Mola::nova(0.0, 380.0, 32.0).fina(),
            coberta: false,
            sem_som: None,
            zonas: vec![],
            mouse: None,
            apertada: None,
            realce_x: mola_forma(0.0),
            realce_w: mola_forma(30.0),
            realce: Suave::nova(0.0, 18.0),
            mes: (t.wYear as i32, t.wMonth as u32),
            confirma: None,
            titulo_ate: None,
            espia_ate: None,
            conectou: false,
            sem_dono: false,
            grude: Suave::nova(0.0, 14.0),
            topo: VAO,
            barras: [0.16; 4],
            saidas: vec![],
            mesa: Default::default(),
            mural: Default::default(),
            redes: Redes::default(),
            ia: Default::default(),
            chaves: [Suave::nova(0.0, 18.0); CHAVES],
            aba: Aba::Ilha,
            tempo_arrasto: None,
            aberta_em: Instant::now(),
            tem_chave: false,
            primeira: true,
            sujo: true,
            retoque: false,
            parada: false,
            forma: Ret::default(),
            e: 1.0,
            larg_px: 1,
        }
    }

    // ------------------------------------------------------------ tamanhos

    fn larg_item(&self, i: Item, est: &Estado, tipos: &Tipos) -> f32 {
        match i {
            Item::Claude => match &est.claude {
                Some(o) if est.cfg.claude_ilha => 34.0 + tipos.linha(texto_da_obra(o), LETRA, MEDIO, LARG_OBRA).larg + 10.0,
                _ => 0.0,
            },
            Item::Zap if est.cfg.zap => 30.0 + if est.zap.numero > 9 { 5.0 } else { 0.0 },
            Item::Zap => 0.0,
            Item::Controle | Item::Rede | Item::Volume => 30.0,
            Item::Relogio => {
                let h = tipos.larg(&est.hora, LETRA, FORTE);
                let d = if est.cfg.data { tipos.larg(&est.data, LETRA, MEDIO) + 8.0 } else { 0.0 };
                h + d + 22.0
            }
            Item::Bateria => match est.bateria {
                Some(b) => 32.0 + tipos.larg(&porcento(b.carga), 12.0, MEDIO),
                None => 0.0,
            },
            Item::Musica if est.midia.ativa => {
                let t = match self.titulo_a_vista(est) {
                    true => tipos.linha(&est.midia.titulo, LETRA, MEDIO, 190.0).larg + 8.0,
                    false => 0.0,
                };
                30.0 + t + if est.cfg.barrinhas { 22.0 } else { 0.0 }
            }
            Item::Musica => 0.0,
            Item::Ia => {
                if est.cfg.ia {
                    28.0
                } else {
                    0.0
                }
            }
            Item::Sino if est.cfg.notas && !est.notas.is_empty() => 28.0,
            Item::Sino => 0.0,
            Item::Bandeja if est.cfg.bandeja && est.bandeja.iter().any(|i| !i.oculto) => 26.0,
            Item::Bandeja => 0.0,
        }
    }

    fn titulo_a_vista(&self, est: &Estado) -> bool {
        match est.cfg.titulo {
            Titulo::Sempre => true,
            Titulo::Nunca => false,
            Titulo::AoTrocar => self.titulo_ate.is_some_and(|t| t > Instant::now()),
        }
    }

    fn tamanho_painel(&self, est: &Estado) -> (f32, f32) {
        match self.mostrado {
            Painel::Calendario => (308.0, 148.0 + 33.0 * self.semanas() as f32),
            Painel::Musica if !est.midia.ativa => (320.0, 96.0),
            Painel::Musica => (372.0, if est.midia.dur > 0.0 { 180.0 } else { 152.0 }),
            Painel::Controle => (340.0, if est.brilho.is_some() { 292.0 } else { 244.0 }),
            Painel::Bandeja => {
                let n = est.bandeja.iter().filter(|i| !i.oculto).count().max(1);
                (28.0 + 46.0 * COLUNAS as f32, 62.0 + 46.0 * n.div_ceil(COLUNAS) as f32)
            }
            Painel::Wifi => (340.0, self.redes.altura_wifi(est)),
            Painel::Bluetooth => (340.0, self.redes.altura_bluetooth(est)),
            Painel::Som => (340.0, self.altura_som()),
            Painel::Notas => (380.0, self.altura_notas(est)),
            Painel::Assistente => (assistente::LARG, self.ia.altura(est)),
            Painel::Ajustes => (
                LARG_AJUSTES,
                match self.aba {
                    Aba::Ilha => 658.0,
                    Aba::Dock => 722.0,
                    Aba::Janelas => 756.0,
                    Aba::Mouse => 588.0,
                    Aba::Notas => if est.cfg.gesto { 550.0 } else { 438.0 },
                    Aba::Widgets if est.cfg.zap => 818.0,
                    Aba::Widgets => 664.0,
                    Aba::Sons if est.cfg.sons => 264.0 + LINHA_SOM * sons::QUANTOS as f32,
                    Aba::Sons => 210.0,
                    Aba::Bloqueio => 622.0,
                    Aba::Ia if est.cfg.faro => 723.0,
                    Aba::Ia => 599.0,
                },
            ),
        }
    }

    /// O Claude começou, mudou de assunto ou terminou: a ilha sai de baixo das janelas para contar.
    pub fn contar_do_claude(&mut self, est: &Estado) {
        if est.cfg.claude_ilha {
            self.espia_ate = Some(Instant::now() + Duration::from_millis(4500));
        }
        self.sujo = true;
    }

    /// Quantos pixels tem um ponto da ilha.
    pub fn escala(&self) -> f32 {
        self.e
    }

    /// O ponto da tela em que está o ícone do Claude, com a pílula inteira à vista.
    pub fn meio_do_claude(&self, mon: &Monitor) -> Option<(i32, i32)> {
        let livre = self.painel.is_none() && [self.linha.v, self.aberto.v, self.aviso.v, self.mural.aberta.v].iter().all(|v| *v < 0.02);
        if !livre || !self.cam.visivel() || self.larguras[0].v < 30.0 {
            return None;
        }
        let x = -self.larguras.iter().map(|m| m.v.max(0.0)).sum::<f32>() / 2.0 + MEIO_CLAUDE;
        Some((mon.cx() + (x * self.e).round() as i32, mon.livre.top + ((self.topo + ALT / 2.0) * self.e).round() as i32))
    }

    /// O pedaço da tela que a pílula ocupa quando está aberta.
    pub fn lugar(&self, mon: &Monitor) -> windows::Win32::Foundation::RECT {
        let l = ((self.larguras.iter().map(|m| m.alvo).sum::<f32>() + 14.0) * self.e / 2.0) as i32;
        let t = mon.livre.top + (self.topo * self.e) as i32;
        windows::Win32::Foundation::RECT { left: mon.cx() - l, right: mon.cx() + l, top: t, bottom: t + (ALT * self.e) as i32 }
    }

    fn semanas(&self) -> u32 {
        let (a, m) = self.mes;
        let vazios = (sistema::dia_semana(a, m, 1) + 7 - sistema::primeiro_dia_semana()) % 7;
        (vazios + sistema::dias_no_mes(a, m)).div_ceil(7)
    }

    // ------------------------------------------------------------ abrir, fechar, avisar

    pub fn abrir(&mut self, p: Painel, est: &mut Estado, serv: &Servicos) {
        if self.painel == Some(p) {
            return self.fechar();
        }
        if self.painel.is_some() {
            self.troca.saltar(0.0);
        }
        self.troca.ir(1.0);
        self.confirma = None;
        self.painel = Some(p);
        self.mostrado = p;
        self.aberta_em = Instant::now();
        match p {
            Painel::Calendario => {
                let t = sistema::agora();
                self.mes = (t.wYear as i32, t.wMonth as u32);
            }
            Painel::Controle => {
                let _ = serv.trabalho.send(Tarefa::Radios);
                let _ = serv.trabalho.send(Tarefa::LerBrilho(est.monitor));
            }
            Painel::Som => {
                self.saidas = serv.audio.saidas();
                self.mesa.abrir();
                serv.mesa(crate::mesa::Pedido::Listar);
            }
            Painel::Wifi => {
                self.redes.abrir();
                let _ = serv.trabalho.send(Tarefa::Redes(true));
            }
            Painel::Bluetooth => {
                self.redes.abrir();
                let _ = serv.trabalho.send(Tarefa::Aparelhos);
            }
            Painel::Notas => self.abrir_notas(est),
            Painel::Ajustes => est.quieto = crate::notas::quieto(),
            _ => {}
        }
        if self.aberto.v < 0.02 {
            let (w, h) = self.tamanho_painel(est);
            self.pw.saltar(w);
            self.ph.saltar(h);
        }
        for (i, v) in self.valores_chaves(est).iter().enumerate() {
            self.chaves[i].saltar(if *v { 1.0 } else { 0.0 });
        }
        self.aberto.ir(1.0);
        self.aviso_ate = None;
        self.recolher_nota();
        self.sujo = true;
    }

    pub fn fechar(&mut self) {
        self.painel = None;
        self.aberto.ir(0.0);
        self.confirma = None;
        self.tempo_arrasto = None;
        self.sujo = true;
    }

    /// Mostra a barra de volume dentro da pílula por um instante.
    pub fn avisar_volume(&mut self) {
        if self.painel.is_none() && !self.mural.na_tela() {
            self.aviso_ate = Some(Instant::now() + Duration::from_millis(1400));
        }
        self.sujo = true;
    }

    pub fn trocou_musica(&mut self) {
        self.titulo_ate = Some(Instant::now() + Duration::from_millis(4200));
        self.sujo = true;
    }

    pub fn saida_mudou(&mut self, serv: &Servicos) {
        if self.painel == Some(Painel::Som) {
            self.saidas = serv.audio.saidas();
        }
        self.sujo = true;
    }

    #[cfg(feature = "demo")]
    pub fn fingir_som(&mut self, v: f32) {
        self.barras = [v * 0.5, v, v * 0.7, v * 0.3];
    }

    #[cfg(feature = "demo")]
    pub fn fingir_saidas(&mut self, v: Vec<Saida>) {
        self.saidas = v;
    }

    fn valores_chaves(&self, est: &Estado) -> [bool; CHAVES] {
        let c = &est.cfg;
        [
            c.recolher,
            c.data,
            c.segundos,
            c.barrinhas,
            est.inicio,
            c.dock,
            c.sem_barra,
            c.dock_vidro,
            c.lixeira,
            c.bandeja,
            c.teclas_som,
            c.inicio,
            c.botoes,
            c.cursor,
            c.cursor_clique,
            c.cursor_beirada,
            c.cursor_sacudir,
            c.arquivos,
            c.dock_volume,
            c.dock_avisos,
            c.troca,
            c.cursor_brincar,
            c.notas,
            c.notas_texto,
            est.quieto,
            c.widgets[0].ligado,
            c.widgets[1].ligado,
            c.widgets[2].ligado,
            c.widgets[3].ligado,
            c.grudada,
            c.ia,
            c.faro,
            c.faro_gracas,
            c.faro_abaixa,
            c.mare,
            c.mare_pin,
            c.mare_musica,
            c.mare_foto,
            c.sons,
            c.visao,
            c.claude_luz,
            c.claude_ilha,
            c.medidores,
            c.arquivos_menu,
            c.escolher,
            c.musica,
            c.gesto,
            c.zap,
            c.zap_fundo,
        ]
    }

    // ------------------------------------------------------------ o que muda sozinho

    pub fn precisa_batida(&self, est: &Estado) -> bool {
        self.cam.visivel()
            && (self.aviso_ate.is_some()
                || self.mural.na_tela()
                || self.confirma.is_some()
                || (self.painel == Some(Painel::Musica) && est.midia.tocando)
                || self.titulo_ate.is_some()
                || self.espia_ate.is_some()
                || self.redes.esperando()
                || self.quer_teclado()
                || (self.painel == Some(Painel::Assistente) && self.ia.viva())
                || (est.cfg.barrinhas && self.linha.alvo < 0.5 && (est.midia.tocando || self.barras[0] > 0.17)))
    }

    /// Chamada umas 20 vezes por segundo, só enquanto há motivo (música, painel aberto).
    pub fn batida(&mut self, est: &Estado, serv: &Servicos) {
        let agora = Instant::now();
        for t in [&mut self.aviso_ate, &mut self.titulo_ate, &mut self.espia_ate] {
            if t.is_some_and(|t| t <= agora) {
                *t = None;
                self.sujo = true;
            }
        }
        self.batida_da_nota(agora);
        self.ia.batida();
        if self.confirma.is_some_and(|(_, t)| t <= agora) {
            self.confirma = None;
            self.sujo = true;
        }
        if est.cfg.barrinhas && est.midia.ativa {
            let mut p = if est.midia.tocando { serv.audio.pico().powf(0.7) } else { 0.0 };
            if p > 0.0 || !est.midia.tocando {
                self.sem_som = None;
            } else if self.sem_som.get_or_insert(agora).elapsed().as_secs_f32() > 2.5 {
                // toca por um caminho que o Windows não mede: ondula de leve para não parecer parada
                p = 0.40;
            }
            let fase = agora.duration_since(self.aberta_em).as_secs_f32();
            for (i, b) in self.barras.iter_mut().enumerate() {
                // cada barrinha reage de um jeito um pouco diferente à mesma força de som
                let onda = 0.62 + 0.38 * (fase * (7.0 + i as f32 * 2.3) + i as f32 * 1.9).sin();
                let alvo = (0.16 + p * onda).clamp(0.16, 1.0);
                let novo = *b + (alvo - *b) * if alvo > *b { 0.65 } else { 0.35 };
                if (novo - *b).abs() > 0.004 {
                    self.retoque = true;
                    *b = novo;
                } else {
                    *b = alvo;
                }
            }
        }
        if self.painel == Some(Painel::Musica) && est.midia.tocando {
            self.sujo = true;
        }
        // cursor piscando e pontinhos de espera
        self.sujo |= self.redes.esperando() || self.quer_teclado();
    }

    /// Há um campo de texto na tela esperando digitação.
    pub fn quer_teclado(&self) -> bool {
        self.painel == Some(Painel::Wifi) && self.redes.quer_teclado() || self.escreve_ao_faro()
    }

    fn escreve_ao_faro(&self) -> bool {
        self.painel == Some(Painel::Assistente) && self.tem_chave
    }

    pub fn letra(&mut self, c: char) {
        if self.quer_teclado() {
            match self.escreve_ao_faro() {
                true => self.letra_ia(c),
                false => self.redes.letra(c),
            }
            self.aberta_em = Instant::now();
            self.sujo = true;
        }
    }

    pub fn tecla(&mut self, k: VIRTUAL_KEY, est: &mut Estado, serv: &Servicos) {
        if self.escreve_ao_faro() {
            self.aberta_em = Instant::now();
            if self.tecla_ia(k, est, serv) {
                self.fechar();
            }
        } else if self.quer_teclado() && self.redes.tecla(k, serv) {
            self.fechar();
        }
        self.sujo = true;
    }

    /// Clicar fora fecha o painel.
    pub fn clique_global(&mut self) {
        let (x, y) = janela::mouse();
        let dentro = self.forma.tem(((x - self.cam.x) as f32, (y - self.cam.y) as f32));
        if !dentro && self.painel.is_some() {
            self.fechar();
        }
    }

    // ------------------------------------------------------------ mouse

    fn em_pontos(&self, x: i32, y: i32) -> (f32, f32) {
        ((x as f32 - self.larg_px as f32 / 2.0) / self.e, y as f32 / self.e)
    }

    fn zona_em(&self, p: (f32, f32)) -> Option<Zona<A>> {
        self.zonas.iter().rev().find(|z| z.r.tem(p)).copied()
    }

    pub fn moveu(&mut self, x: i32, y: i32, est: &mut Estado, serv: &Servicos) {
        let p = self.em_pontos(x, y);
        self.mouse = Some(p);
        if let Some(z) = self.apertada.filter(|z| z.arrasta) {
            self.arrastar(z, p, est, serv);
        }
        self.sujo = true;
    }

    pub fn saiu(&mut self) {
        if self.apertada.is_none() {
            self.mouse = None;
        }
        self.sujo = true;
    }

    pub fn baixo(&mut self, x: i32, y: i32, est: &mut Estado, serv: &Servicos) {
        let p = self.em_pontos(x, y);
        self.apertada = self.zona_em(p);
        if let Some(z) = self.apertada.filter(|z| z.arrasta) {
            self.arrastar(z, p, est, serv);
        }
        self.sujo = true;
    }

    /// Devolve `true` se o app deve fechar.
    pub fn cima(&mut self, x: i32, y: i32, est: &mut Estado, serv: &Servicos) -> bool {
        let p = self.em_pontos(x, y);
        let Some(z) = self.apertada.take() else { return false };
        self.sujo = true;
        if z.arrasta {
            if let (A::Tempo, Some(v)) = (z.acao, self.tempo_arrasto.take()) {
                let t = v as f64 * est.midia.dur;
                est.midia.pos = t;
                est.midia.medido = Some(Instant::now());
                let _ = serv.midia.send(midia::Cmd::Ir(t));
            }
            if matches!(z.acao, A::Ajuste(_)) {
                est.cfg.salvar();
            }
            if z.acao == A::Ajuste(Ajuste::SonsVolume) {
                sons::ouvir(Quando::Botao);
            }
            return false;
        }
        match self.zona_em(p) {
            Some(q) if q.acao == z.acao => {
                som_da(z.acao).into_iter().for_each(sons::tocar);
                self.agir(z.acao, est, serv)
            }
            _ => false,
        }
    }

    /// Botão direito: o menu do ícone da bandeja, ou os ajustes.
    pub fn direito(&mut self, x: i32, y: i32, est: &mut Estado, serv: &Servicos) {
        match self.zona_em(self.em_pontos(x, y)) {
            Some(Zona { acao: A::Icone(i), .. }) => {
                if let Some(x) = est.bandeja.get(i) {
                    x.clicar(true);
                }
            }
            Some(Zona { acao: A::NotaAbrir | A::NotaFechar | A::NotaDaLista(_) | A::NotaTirar(_), .. }) => {
                self.aba = Aba::Notas;
                self.abrir(Painel::Ajustes, est, serv);
            }
            _ => self.abrir(Painel::Ajustes, est, serv),
        }
    }

    pub fn meio(&mut self, est: &mut Estado, serv: &Servicos) {
        if self.mural.na_tela() {
            return self.agir_nota(A::NotaFechar, est, serv);
        }
        if let Some((_, m)) = est.som {
            serv.audio.calar(!m);
            self.avisar_volume();
        }
    }

    pub fn roda(&mut self, delta: i32, est: &mut Estado, serv: &Servicos) {
        let passos = delta as f32 / 120.0;
        if self.painel == Some(Painel::Calendario) {
            self.mudar_mes(if passos > 0.0 { -1 } else { 1 });
        } else if let Some(p @ (Painel::Wifi | Painel::Bluetooth)) = self.painel {
            self.redes.rolar(passos, p == Painel::Wifi);
            self.sujo = true;
        } else if self.painel == Some(Painel::Notas) {
            self.rolar_notas(passos, est);
        } else if self.painel == Some(Painel::Assistente) {
            self.rolar_ia(passos);
        } else if self.painel != Some(Painel::Som) || !self.roda_som(passos, serv) {
            self.mudar_volume(passos, est, serv);
        }
    }

    /// Sobe ou desce de 2 em 2, como o Windows faz.
    pub fn mudar_volume(&mut self, passos: f32, est: &mut Estado, serv: &Servicos) {
        if let Some((v, mudo)) = est.som {
            let novo = (((v + passos * 0.02) * 100.0).round() / 100.0).clamp(0.0, 1.0);
            serv.audio.definir(novo);
            // guarda já: várias teclas seguidas chegam antes do aviso do Windows
            est.som = Some((novo, mudo && novo == 0.0));
            self.avisar_volume();
        }
    }

    /// Mostrando um aviso rápido agora.
    pub fn avisando(&self) -> bool {
        self.aviso_ate.is_some() || self.mural.na_tela()
    }

    fn mudar_mes(&mut self, n: i32) {
        let t = self.mes.0 * 12 + self.mes.1 as i32 - 1 + n;
        self.mes = (t.div_euclid(12), t.rem_euclid(12) as u32 + 1);
        self.sujo = true;
    }

    fn arrastar(&mut self, z: Zona<A>, p: (f32, f32), est: &mut Estado, serv: &Servicos) {
        let folga = match z.acao {
            A::Volume | A::Brilho => z.r.h / 2.0,
            _ => 7.0,
        };
        let v = ((p.0 - z.r.x - folga) / (z.r.w - 2.0 * folga)).clamp(0.0, 1.0);
        match z.acao {
            A::Volume => {
                serv.audio.definir(v);
                est.som = Some((v, false));
            }
            A::Brilho => {
                est.brilho = Some(v);
                let _ = serv.trabalho.send(Tarefa::Brilho(est.monitor, v));
            }
            A::Tempo => self.tempo_arrasto = Some(v),
            A::VolumeDe(i) => self.volume_do_programa(i, (v * 100.0).round() / 100.0, serv),
            A::Ajuste(Ajuste::Tamanho) => est.cfg.tamanho = ((0.8 + v * 0.8) * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::DockTam) => est.cfg.dock_tam = (34.0 + v * 42.0).round(),
            A::Ajuste(Ajuste::BotoesTam) => est.cfg.botoes_tam = (9.0 + v * 11.0).round(),
            A::Ajuste(Ajuste::CursorTam) => est.cfg.cursor_tam = ((0.8 + v * 1.6) * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::CursorBalanco) => est.cfg.cursor_balanco = (v * 1.6 * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::CursorEspera) => est.cfg.cursor_espera = ESPERAS[(v * (ESPERAS.len() - 1) as f32).round() as usize],
            A::Ajuste(Ajuste::FaroTam) => est.cfg.faro_tam = ((0.7 + v) * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::WidgetsTam) => est.cfg.widgets_tam = ((0.8 + v * 0.8) * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::GestoSensivel) => est.cfg.gesto_sensivel = (v * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::NotasTempo) => est.cfg.notas_tempo = (3.0 + v * 12.0).round(),
            A::Ajuste(Ajuste::DockZoom) => est.cfg.dock_zoom = ((1.0 + v) * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::MareTam) => est.cfg.mare_tam = ((0.6 + v * 0.75) * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::MareTraco) => est.cfg.mare_traco = ((0.6 + v * 0.9) * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::MareVao) => est.cfg.mare_vao = (10.0 + v * 110.0).round(),
            A::Ajuste(Ajuste::MareOndas) => est.cfg.mare_ondas = (v * 1.8 * 20.0).round() / 20.0,
            A::Ajuste(Ajuste::SonsVolume) => est.cfg.sons_volume = (v * 20.0).round() / 20.0,
            _ => {}
        }
        est.dock_mudou |= matches!(z.acao, A::Ajuste(Ajuste::DockTam | Ajuste::DockZoom | Ajuste::BotoesTam | Ajuste::CursorTam | Ajuste::CursorBalanco | Ajuste::CursorEspera | Ajuste::WidgetsTam | Ajuste::FaroTam));
    }

    /// Ações sem volta pedem um segundo clique.
    fn confirmar(&mut self, a: A) -> bool {
        if matches!(self.confirma, Some((b, _)) if b == a) {
            self.confirma = None;
            return true;
        }
        self.confirma = Some((a, Instant::now() + Duration::from_secs(4)));
        false
    }

    fn agir(&mut self, a: A, est: &mut Estado, serv: &Servicos) -> bool {
        match a {
            A::Abrir(p) => self.abrir(p, est, serv),
            A::MaisSom => self.abrir(Painel::Som, est, serv),
            A::Rede => match est.wifi {
                Some(_) => self.abrir(Painel::Wifi, est, serv),
                None => sistema::abrir("ms-settings:network", ""),
            },
            A::MaisRede => {
                self.fechar();
                sistema::abrir("ms-settings:network-wifi", "");
            }
            A::Localizacao => {
                self.fechar();
                sistema::abrir("ms-settings:privacy-location", "");
            }
            A::MaisBluetooth => {
                self.fechar();
                sistema::abrir("ms-settings:bluetooth", "");
            }
            A::RedeWifi(i) => self.redes.clicou_rede(i),
            A::ConectarWifi => self.redes.conectar(serv),
            A::SoltarWifi => self.redes.desconectar(serv),
            A::VerSenha => self.redes.senha.oculto ^= true,
            A::Campo => {}
            A::Aparelho(i) => self.redes.clicou_aparelho(i, serv),
            A::Mudo => {
                if let Some((_, m)) = est.som {
                    serv.audio.calar(!m);
                }
            }
            A::Tocar => {
                est.midia.pos = est.midia.agora();
                est.midia.medido = Some(Instant::now());
                est.midia.tocando = !est.midia.tocando;
                let _ = serv.midia.send(midia::Cmd::Alternar);
            }
            A::Proxima => {
                let _ = serv.midia.send(midia::Cmd::Proxima);
            }
            A::Anterior => {
                let _ = serv.midia.send(midia::Cmd::Anterior);
            }
            A::Mes(n) => self.mudar_mes(n),
            A::Hoje => {
                let t = sistema::agora();
                self.mes = (t.wYear as i32, t.wMonth as u32);
            }
            A::Wifi => match est.wifi {
                Some(l) => {
                    est.wifi = Some(!l);
                    let _ = serv.trabalho.send(Tarefa::Wifi(!l));
                }
                None => return self.agir(A::MaisRede, est, serv),
            },
            A::Bluetooth => match est.bluetooth {
                Some(l) => {
                    est.bluetooth = Some(!l);
                    let _ = serv.trabalho.send(Tarefa::Bluetooth(!l));
                }
                None => return self.agir(A::MaisBluetooth, est, serv),
            },
            A::Escuro => {
                est.escuro = !est.escuro;
                let e = est.escuro;
                std::thread::spawn(move || sistema::definir_modo_escuro(e));
            }
            A::Captura => {
                self.fechar();
                sistema::abrir("ms-screenclip:", "");
            }
            A::Bloquear => {
                self.fechar();
                est.pede_mare = Some(true);
            }
            A::Suspender => {
                self.fechar();
                sistema::suspender();
            }
            A::Reiniciar | A::Desligar => {
                if self.confirmar(a) {
                    sistema::desligar(a == A::Reiniciar);
                }
            }
            A::Icone(i) => {
                if let Some(x) = est.bandeja.get(i) {
                    x.clicar(false);
                }
                self.fechar();
            }
            A::MudoDe(i) => self.calar_programa(i, serv),
            A::NotaAbrir | A::NotaFechar | A::NotaCodigo | A::NotaDaLista(_) | A::NotaTirar(_) | A::NotasLimpar | A::NotasQuieto => self.agir_nota(a, est, serv),
            A::IaEnviar
            | A::IaParar
            | A::IaNova
            | A::IaSim
            | A::IaNao
            | A::IaCopiar(_)
            | A::IaSugestao(_)
            | A::IaChaveColar
            | A::IaChaveCriar
            | A::IaChaveApagar => self.agir_ia(a, est, serv),
            A::Saida(i) => {
                if let Some(s) = self.saidas.get(i) {
                    serv.audio.usar(&s.id);
                    for (j, s) in self.saidas.iter_mut().enumerate() {
                        s.atual = i == j;
                    }
                }
            }
            A::Ajuste(j) => {
                match j {
                    Ajuste::Aba(d) => {
                        self.aba = d;
                        self.sujo = true;
                        return false;
                    }
                    Ajuste::Botoes => est.cfg.botoes ^= true,
                    Ajuste::BotoesOrdem(mac) => est.cfg.botoes_mac = mac,
                    Ajuste::BotoesCinza(c) => est.cfg.botoes_cinza = c,
                    Ajuste::Arquivos => est.cfg.arquivos ^= true,
                    Ajuste::Cursor => est.cfg.cursor ^= true,
                    Ajuste::CursorCor(c) => est.cfg.cursor_cor = c,
                    Ajuste::CursorClique => est.cfg.cursor_clique ^= true,
                    Ajuste::CursorBeirada => est.cfg.cursor_beirada ^= true,
                    Ajuste::CursorSacudir => est.cfg.cursor_sacudir ^= true,
                    Ajuste::CursorBrincar => est.cfg.cursor_brincar ^= true,
                    Ajuste::BotoesTam | Ajuste::CursorTam | Ajuste::CursorBalanco | Ajuste::CursorEspera => {}
                    Ajuste::Dock => est.cfg.dock ^= true,
                    Ajuste::SemBarra => est.cfg.sem_barra ^= true,
                    Ajuste::Vidro => est.cfg.dock_vidro ^= true,
                    Ajuste::Bandeja => est.cfg.bandeja ^= true,
                    Ajuste::TeclasSom => est.cfg.teclas_som ^= true,
                    Ajuste::Lixeira => est.cfg.lixeira ^= true,
                    Ajuste::DockVolume => est.cfg.dock_volume ^= true,
                    Ajuste::DockAvisos => est.cfg.dock_avisos ^= true,
                    Ajuste::Troca => est.cfg.troca ^= true,
                    Ajuste::Visao => est.cfg.visao ^= true,
                    Ajuste::Escolher => est.cfg.escolher ^= true,
                    Ajuste::ArquivosMenu => est.cfg.arquivos_menu ^= true,
                    Ajuste::BarraDeMusica => est.cfg.musica ^= true,
                    Ajuste::Medidores => est.cfg.medidores ^= true,
                    Ajuste::ClaudeLuz => {
                        est.cfg.claude_luz ^= true;
                        est.ver_claude |= est.cfg.claude_luz;
                    }
                    Ajuste::ClaudeConectar => {
                        match crate::ponte::conectar() {
                            Ok(()) => (self.conectou, self.sem_dono) = (true, !crate::ponte::tem_dono(".mcpb")),
                            Err(e) => crate::log!("complemento do Claude: {e}"),
                        }
                        self.sujo = true;
                        return false;
                    }
                    Ajuste::ClaudeIlha => {
                        est.cfg.claude_ilha ^= true;
                        est.ver_claude |= est.cfg.claude_ilha;
                    }
                    Ajuste::TrocaJeito(j) => est.cfg.troca_jeito = j,
                    Ajuste::Notas => {
                        est.cfg.notas ^= true;
                        est.zap.mudou = true;
                    }
                    Ajuste::NotasTexto => est.cfg.notas_texto ^= true,
                    Ajuste::NotasTempo | Ajuste::WidgetsTam | Ajuste::FaroTam | Ajuste::GestoSensivel => {}
                    Ajuste::Zap => {
                        est.cfg.zap ^= true;
                        est.zap.recado.clear();
                        // da primeira vez, a janela já abre no QR code
                        (est.zap.mudou, est.zap.abrir) = (true, est.cfg.zap && !crate::zap::usado());
                    }
                    Ajuste::ZapFundo(v) => {
                        est.cfg.zap_fundo = v;
                        est.zap.mudou = true;
                    }
                    Ajuste::ZapAbrir => est.zap.abrir = true,
                    Ajuste::ZapApagar => {
                        if self.confirmar(a) {
                            est.zap.apagar = true;
                        }
                    }
                    Ajuste::Gesto => {
                        est.cfg.gesto ^= true;
                        (est.gesto.teste, est.gesto.descansa) = (None, None);
                        est.gesto.recado.clear();
                    }
                    Ajuste::GestoTestar => {
                        (est.gesto.teste, est.gesto.descansa) = (Some(Instant::now() + Duration::from_secs(15)), None);
                        est.gesto.recado = "Ligando a câmera...".into();
                    }
                    Ajuste::GestoCamera => {
                        let v = &est.gesto.cameras;
                        if !v.is_empty() {
                            let i = v.iter().position(|n| *n == est.cfg.gesto_camera).unwrap_or(0);
                            est.cfg.gesto_camera = v[(i + 1) % v.len()].clone();
                            (est.gesto.teste, est.gesto.recado) = (None, est.cfg.gesto_camera.clone());
                        }
                    }
                    Ajuste::Widget(q) => est.cfg.widgets[q as usize].ligado ^= true,
                    Ajuste::BateriaMedio(m) => est.cfg.bateria_medio = m,
                    Ajuste::NotasQuieto => self.agir_nota(A::NotasQuieto, est, serv),
                    Ajuste::MenuInicio => est.cfg.inicio ^= true,
                    Ajuste::DockLado(l) => est.cfg.dock_lado = l,
                    Ajuste::DockModo(m) => est.cfg.dock_modo = m,
                    Ajuste::DockTam | Ajuste::DockZoom => {}
                    Ajuste::Recolher => est.cfg.recolher ^= true,
                    Ajuste::Grudada => est.cfg.grudada ^= true,
                    Ajuste::Ia => est.cfg.ia ^= true,
                    Ajuste::Faro => est.cfg.faro ^= true,
                    Ajuste::FaroGracas => est.cfg.faro_gracas ^= true,
                    Ajuste::FaroAbaixa => est.cfg.faro_abaixa ^= true,
                    Ajuste::Mare => est.cfg.mare ^= true,
                    Ajuste::MarePin => est.cfg.mare_pin ^= true,
                    Ajuste::MareMusica => est.cfg.mare_musica ^= true,
                    Ajuste::MareFoto => est.cfg.mare_foto ^= true,
                    Ajuste::MareEspera(m) => est.cfg.mare_espera = m,
                    Ajuste::MareTam | Ajuste::MareTraco | Ajuste::MareVao | Ajuste::MareOndas => {}
                    Ajuste::MareVer => {
                        est.pede_mare = Some(false);
                        return false;
                    }
                    Ajuste::Sons => est.cfg.sons ^= true,
                    Ajuste::SonsVolume => {}
                    Ajuste::Som(q, passo) => {
                        let s = &mut est.cfg.som[q as usize];
                        *s = sons::vizinho(*s, passo);
                        sons::ouvir(q);
                    }
                    Ajuste::Data => est.cfg.data ^= true,
                    Ajuste::Segundos => est.cfg.segundos ^= true,
                    Ajuste::Barrinhas => est.cfg.barrinhas ^= true,
                    Ajuste::Titulo(t) => est.cfg.titulo = t,
                    Ajuste::Tamanho => {}
                    Ajuste::Inicio => {
                        est.inicio = !est.inicio;
                        sistema::definir_inicio(est.inicio);
                    }
                }
                est.hora.clear();
                est.atualizar_relogio();
                est.dock_mudou = true;
                est.cfg.salvar();
            }
            A::Claude => est.abre_claude = true,
            A::Zap => est.zap.abrir = true,
            A::Sair => return true,
            A::Volume | A::Brilho | A::Tempo | A::Programa(_) | A::VolumeDe(_) => {}
        }
        self.sujo = true;
        false
    }

    // ------------------------------------------------------------ desenho

    /// Avança as animações e desenha. Devolve `true` se ainda há movimento.
    pub fn quadro(&mut self, est: &Estado, tipos: &Tipos, mon: &Monitor, dt: f32) -> bool {
        if std::mem::take(&mut self.retoque) && self.parada && !self.sujo {
            self.retocar(est, tipos);
            return false;
        }
        self.tem_chave = est.ia_chave.is_some();
        self.e = mon.escala * est.cfg.tamanho;
        let e = self.e;
        let mut mexe = false;

        for (i, it) in ORDEM.iter().enumerate() {
            let w = self.larg_item(*it, est, tipos);
            match self.primeira {
                true => self.larguras[i].saltar(w),
                false => self.larguras[i].ir(w),
            }
            mexe |= self.larguras[i].passo(dt);
        }
        let g = if est.cfg.grudada { 1.0 } else { 0.0 };
        match self.primeira {
            true => self.grude.saltar(g),
            false => self.grude.ir(g),
        }
        mexe |= self.grude.passo(dt);
        let g = self.grude.v;
        self.topo = VAO * (1.0 - g);
        let topo = self.topo;
        self.primeira = false;
        let quer_linha =
            self.coberta && est.cfg.recolher && self.mouse.is_none() && self.painel.is_none() && self.aviso_ate.is_none() && self.espia_ate.is_none() && !self.mural.na_tela();
        self.linha.ir(if quer_linha { 1.0 } else { 0.0 });
        self.aviso.ir(if self.aviso_ate.is_some() { 1.0 } else { 0.0 });
        self.ia.medir(tipos);
        let (pw, ph) = self.tamanho_painel(est);
        self.pw.ir(pw);
        self.ph.ir(ph);
        for (i, v) in self.valores_chaves(est).iter().enumerate() {
            self.chaves[i].ir(if *v { 1.0 } else { 0.0 });
            mexe |= self.chaves[i].passo(dt);
        }
        mexe |= self.linha.passo(dt) | self.aberto.passo(dt) | self.pw.passo(dt) | self.ph.passo(dt);
        mexe |= self.aviso.passo(dt) | self.troca.passo(dt) | self.redes.passo(dt) | self.mesa.passo(dt) | self.ia.passo(dt) | self.mural.passo(dt);
        let pisca = self.aberta_em.elapsed().as_millis() % 1060 < 560;
        let recortar = mexe;

        // a forma, entre linha, pílula, aviso e painel
        let natural = self.larguras.iter().map(|m| m.v.max(0.0)).sum::<f32>() + 14.0;
        let (l, t, n) = (self.linha.v, self.aberto.v, self.mural.aberta.v);
        let w0 = mistura(natural, 240.0, self.aviso.v);
        let w1 = mistura(mistura(w0, 120.0, l), notas::LARG_NOTA, n);
        let w = mistura(w1, self.pw.v, t).max(20.0);
        let h0 = mistura(ALT, 5.0, l);
        let h1 = mistura(h0, self.mural.alt.v, n);
        let h = mistura(h1, self.ph.v, t).max(3.0);
        // o quanto a forma já é a de um painel
        let tn = t.max(n).clamp(0.0, 1.0);
        let y = mistura(mistura(topo, 2.0 * (1.0 - g), l), topo, tn).max(0.0);
        let r1 = mistura(h0 / 2.0, 27.0, n.clamp(0.0, 1.0));
        let raio = mistura(r1, 30.0, t.clamp(0.0, 1.0)).min(h / mistura(2.0, 1.0, g)).min(w / 2.0);
        // grudada, os cantos de cima sobem para fora da tela, e a beirada se abre em curva dos dois lados
        let sobe = g * (2.0 * raio + 10.0);
        let orelha = g * mistura(mistura(9.0, 13.0, tn), 3.0, l.clamp(0.0, 1.0)).min(h);

        let larg_px = (((w + 2.0 * MARGEM) * e / 2.0).ceil() as i32) * 2;
        let alt_px = ((y + h + MARGEM) * e).ceil() as i32;
        self.larg_px = larg_px;
        let forma = Ret::novo(-w / 2.0, y, w, h);
        let na_tela = Ret::novo(forma.x * e + larg_px as f32 / 2.0, forma.y * e, w * e, h * e);
        self.forma = na_tela.folga(2.0);
        let forma = Ret { y: y - sobe, h: h + sobe, ..forma };
        let na_tela = Ret { y: forma.y * e, h: forma.h * e, ..na_tela };

        // o realce acompanha o item sob o mouse
        let mut x = -natural / 2.0 + 7.0;
        let mut alvo = None;
        if t.max(n) < 0.3 && l < 0.5 && self.aviso.v < 0.5 {
            for m in &self.larguras {
                let r = Ret::novo(x, 0.0, m.v, topo + ALT);
                if m.v > 8.0 && self.mouse.is_some_and(|p| r.tem(p)) {
                    alvo = Some(r);
                }
                x += m.v.max(0.0);
            }
        }
        if let Some(r) = alvo {
            if self.realce.v < 0.02 {
                self.realce_x.saltar(r.x);
                self.realce_w.saltar(r.w);
            }
            self.realce_x.ir(r.x);
            self.realce_w.ir(r.w);
        }
        self.realce.ir(if alvo.is_some() { 1.0 } else { 0.0 });
        mexe |= self.realce.passo(dt) | self.realce_x.passo(dt) | self.realce_w.passo(dt);

        let mouse = self.mouse;
        let mut zonas = std::mem::take(&mut self.zonas);
        zonas.clear();
        let topo_px = mon.livre.top;
        let mut cam = std::mem::replace(&mut self.cam, Camada::vazia());
        cam.quadro(mon.cx() - larg_px / 2, topo_px, larg_px, alt_px, |mut p| {
            let tt = tn;
            let claro = 1.0 - l.clamp(0.0, 1.0);
            sombra(&mut p, na_tela, raio * e, mistura(10.0, 34.0, tt) * e, mistura(1.0, 8.0, tt) * e, mistura(0.22, 0.42, tt) * claro);
            let mut ui = Ui::nova(p, e, larg_px as f32 / 2.0, 0.0, mouse, tipos);
            // faixa quase invisível até a borda da tela: encostar o mouse no alto já acerta a ilha
            ui.caixa(Ret::novo(-w / 2.0 - 10.0 * l, 0.0, w + 20.0 * l, y + 3.0 + 4.0 * l), 0.0, cor(0, 0.005));
            ui.caixa(forma, raio, cor(0x000000, mistura(1.0, 0.82, l.clamp(0.0, 1.0))));
            let risco = branco(mistura(0.09, 0.30, l.clamp(0.0, 1.0)));
            ui.contorno(forma, raio, 1.0, risco);
            for lado in [-1.0, 1.0] {
                ui.orelha(lado * w / 2.0, lado, orelha, cor(0x000000, mistura(1.0, 0.82, l.clamp(0.0, 1.0))), risco);
            }
            if recortar {
                if let Some(f) = arredondado(na_tela, raio * e) {
                    ui.recorte = mascara(larg_px as u32, alt_px as u32, &f);
                }
            }
            let av = self.aviso.v;
            let vista = (1.0 - degrau(0.0, 0.35, t.max(n))) * (1.0 - degrau(0.0, 0.5, l));
            ui.alfa = vista * (1.0 - degrau(0.0, 0.5, av));
            ui.clicavel = ui.alfa > 0.5;
            if ui.alfa > 0.01 {
                self.pilula(&mut ui, est, natural);
            }
            ui.alfa = vista * degrau(0.5, 1.0, av);
            ui.clicavel = false;
            if ui.alfa > 0.01 {
                self.faixa_volume(&mut ui, est, w);
            }
            ui.alfa = degrau(0.5, 0.95, n) * (1.0 - degrau(0.0, 0.3, t)) * self.mural.troca.v;
            ui.clicavel = self.mural.na_tela() && n > 0.6;
            if ui.alfa > 0.01 {
                ui.dx = -notas::LARG_NOTA / 2.0;
                ui.dy = topo;
                self.nota(&mut ui, est);
            }
            ui.alfa = degrau(0.55, 0.96, t) * self.troca.v;
            ui.clicavel = self.painel.is_some() && t > 0.6;
            if ui.alfa > 0.01 {
                ui.dx = -self.pw.alvo / 2.0;
                ui.dy = topo;
                match self.mostrado {
                    Painel::Calendario => self.calendario(&mut ui, est),
                    Painel::Musica => self.musica(&mut ui, est),
                    Painel::Controle => self.controle(&mut ui, est),
                    Painel::Som => self.som(&mut ui, est),
                    Painel::Wifi => self.wifi(&mut ui, est, pisca),
                    Painel::Bluetooth => self.bluetooth(&mut ui, est),
                    Painel::Bandeja => self.bandeja(&mut ui, est),
                    Painel::Notas => self.lista_de_notas(&mut ui, est),
                    Painel::Assistente => self.ia.desenhar(&mut ui, est, (self.pw.alvo, self.ph.alvo), Some(pisca), self.aberta_em.elapsed().as_secs_f32()),
                    Painel::Ajustes => self.ajustes(&mut ui, est),
                }
            }
            zonas = std::mem::take(&mut ui.zonas);
        });
        self.cam = cam;
        self.zonas = zonas;
        self.sujo = false;
        self.parada = !mexe && self.painel.is_none() && [l, t, n, self.aviso.v, self.realce.v].iter().all(|v| *v == 0.0);
        mexe
    }

    /// Redesenha só as barrinhas da música, por cima do quadro que já está na tela.
    fn retocar(&mut self, est: &Estado, tipos: &Tipos) {
        let n = ORDEM.iter().position(|i| *i == Item::Musica).unwrap_or(0);
        let w: Vec<f32> = self.larguras.iter().map(|m| m.v.max(0.0)).collect();
        if !est.cfg.barrinhas || !est.midia.ativa || w[n] < 24.0 {
            return;
        }
        let fim = -w.iter().sum::<f32>() / 2.0 + w[..=n].iter().sum::<f32>();
        let (e, meio) = (self.e, self.larg_px as f32 / 2.0);
        let r = Ret::novo(fim - 23.0, self.topo + ALT / 2.0 - 9.0, 18.0, 18.0);
        let pedaco = windows::Win32::Foundation::RECT {
            left: (r.x * e + meio).floor() as i32,
            top: (r.y * e).floor() as i32,
            right: ((r.x + r.w) * e + meio).ceil() as i32,
            bottom: ((r.y + r.h) * e).ceil() as i32,
        };
        let mut cam = std::mem::replace(&mut self.cam, Camada::vazia());
        cam.retocar(pedaco, |p| {
            let mut ui: Ui<A> = Ui::nova(p, e, meio, 0.0, None, tipos);
            ui.apagar(r, cor(0x000000, 1.0));
            self.barrinhas(&mut ui, est, r.cx(), r.cy(), 14.0);
        });
        self.cam = cam;
    }

    fn pilula(&self, ui: &mut Ui<A>, est: &Estado, natural: f32) {
        let cy = self.topo + ALT / 2.0;
        if self.realce.v > 0.01 {
            let a = ui.alfa;
            ui.alfa *= self.realce.v;
            ui.caixa(Ret::novo(self.realce_x.v, self.topo + 4.0, self.realce_w.v, ALT - 8.0), 13.0, branco(0.15));
            ui.alfa = a;
        }
        let a = ui.alfa;
        let mut x = -natural / 2.0 + 7.0;
        for (i, it) in ORDEM.iter().enumerate() {
            let (w, cheia) = (self.larguras[i].v.max(0.0), self.larguras[i].alvo.max(1.0));
            if w < 2.0 {
                x += w;
                continue;
            }
            ui.alfa = a * degrau(0.3, 1.0, w / cheia.max(w.min(30.0)));
            let r = Ret::novo(x, 0.0, w, self.topo + ALT);
            let cx = x + w / 2.0;
            match it {
                Item::Claude => {
                    ui.zona(r, A::Claude);
                    let (ix, l) = (x + MEIO_CLAUDE, 18.0);
                    match &est.claude_icone {
                        Some(i) => ui.imagem(i.para(l * ui.e), Ret::novo(ix - l / 2.0, cy - l / 2.0, l, l), 0.0),
                        None => ui.icone(Ico::Janela, ix, cy, 15.0, branco(0.92)),
                    }
                    if let Some(o) = &est.claude {
                        if o.fim.is_some() {
                            ui.circulo(ix + 7.5, cy + 6.5, 6.6, cor(0x000000, 1.0));
                            ui.circulo(ix + 7.5, cy + 6.5, 5.4, cor(0x30D158, 1.0));
                            ui.icone(Ico::Certo, ix + 7.5, cy + 6.5, 8.5, cor(0x06260F, 1.0));
                        }
                        ui.texto(texto_da_obra(o), x + 36.0, cy, LETRA, MEDIO, branco(0.95), LARG_OBRA);
                    }
                }
                Item::Zap => {
                    ui.zona(r, A::Zap);
                    let n = est.zap.numero;
                    let cx = if n > 9 { cx - 3.0 } else { cx };
                    ui.icone(Ico::Balao, cx, cy, 17.0, branco(if n > 0 { 0.95 } else { 0.72 }));
                    if n > 0 {
                        let t = if n > 99 { "99+".into() } else { n.to_string() };
                        let l = (ui.tipos.larg(&t, 9.5, FORTE) + 7.0).max(13.0);
                        let q = Ret::novo(cx + 2.0, cy - 12.0, l, 13.0);
                        ui.caixa(Ret::novo(q.x - 1.5, q.y - 1.5, q.w + 3.0, q.h + 3.0), 8.0, cor(0x000000, 1.0));
                        ui.caixa(q, 6.5, cor(0x2FC86A, 1.0));
                        ui.texto_meio(&t, q.cx(), q.cy(), 9.5, FORTE, cor(0x04240F, 1.0), l);
                    }
                }
                Item::Controle => {
                    ui.zona(r, A::Abrir(Painel::Controle));
                    ui.icone(Ico::Controle, cx, cy, 17.0, branco(0.92));
                }
                Item::Rede => {
                    ui.zona(r, A::Rede);
                    self.icone_rede(ui, est, cx, cy, 17.0);
                }
                Item::Volume => {
                    ui.zona(r, A::Abrir(Painel::Som));
                    let (v, m) = est.som.unwrap_or((0.0, true));
                    ui.icone(icone_volume(v, m), cx, cy, 17.0, branco(if m { 0.5 } else { 0.92 }));
                }
                Item::Relogio => {
                    ui.zona(r, A::Abrir(Painel::Calendario));
                    let mut q = x + 11.0;
                    if est.cfg.data {
                        q += ui.texto(&est.data, q, cy, LETRA, MEDIO, branco(0.72), f32::MAX) + 8.0;
                    }
                    ui.texto(&est.hora, q, cy, LETRA, FORTE, branco(1.0), f32::MAX);
                }
                Item::Bateria => {
                    if let Some(b) = est.bateria {
                        let c = match b.carga {
                            _ if b.tomada => cor(0x30D158, 1.0),
                            c if c <= 0.2 => cor(VERMELHO, 1.0),
                            _ => branco(0.92),
                        };
                        ui.icone(icone_bateria(b), x + 14.0, cy, 20.0, c);
                        ui.texto(&porcento(b.carga), x + 27.0, cy, 12.0, MEDIO, branco(0.85), f32::MAX);
                    }
                }
                Item::Sino => {
                    ui.zona(r, A::Abrir(Painel::Notas));
                    let novas = est.notas.iter().any(|n| !n.lida);
                    ui.icone(Ico::Sino, cx, cy, 16.0, branco(if novas { 0.95 } else { 0.5 }));
                    if novas {
                        ui.circulo(cx + 5.5, cy - 5.5, 4.6, cor(0x000000, 1.0));
                        ui.circulo(cx + 5.5, cy - 5.5, 3.2, cor(VERMELHO, 1.0));
                    }
                }
                Item::Ia => {
                    ui.zona(r, A::Abrir(Painel::Assistente));
                    let viva = self.ia.ocupado;
                    ui.icone(Ico::Faisca, cx, cy, 16.0, if viva { cor(est.acento, 1.0) } else { branco(0.92) });
                }
                Item::Bandeja => {
                    ui.zona(r, A::Abrir(Painel::Bandeja));
                    ui.icone(Ico::SetaBaixo, cx, cy, 13.0, branco(0.80));
                }
                Item::Musica => {
                    ui.zona(r, A::Abrir(Painel::Musica));
                    self.capa(ui, est, Ret::novo(x + 4.0, cy - 11.0, 22.0, 22.0), 6.0);
                    let livre = w - 30.0 - if est.cfg.barrinhas { 22.0 } else { 0.0 } - 8.0;
                    if livre > 14.0 && self.titulo_a_vista(est) {
                        ui.texto(&est.midia.titulo, x + 33.0, cy, LETRA, MEDIO, branco(0.95), 190.0);
                    }
                    if est.cfg.barrinhas {
                        self.barrinhas(ui, est, x + w - 14.0, cy, 14.0);
                    }
                }
            }
            x += w;
        }
        ui.alfa = a;
    }

    fn bandeja(&self, ui: &mut Ui<A>, est: &Estado) {
        let w = self.pw.alvo;
        let mut nome = "Ícones da bandeja".to_string();
        let mut n = 0;
        for (k, i) in est.bandeja.iter().enumerate().filter(|(_, i)| !i.oculto) {
            let r = Ret::novo(14.0 + 46.0 * (n % COLUNAS) as f32, 48.0 + 46.0 * (n / COLUNAS) as f32, 46.0, 46.0);
            n += 1;
            if ui.zona(r, A::Icone(k)) {
                ui.caixa(r.folga(-2.0), 12.0, branco(0.16));
                if let Some(l) = i.dica.lines().find(|l| !l.trim().is_empty()) {
                    nome = l.trim().to_string();
                }
            }
            match &i.icone {
                Some(p) => ui.imagem(p, Ret::novo(r.cx() - 11.0, r.cy() - 11.0, 22.0, 22.0), 0.0),
                None => ui.icone(Ico::Janela, r.cx(), r.cy(), 20.0, branco(0.7)),
            }
        }
        ui.texto_meio(&nome, w / 2.0, 28.0, 13.0, MEDIO, branco(0.85), w - 40.0);
    }

    fn icone_rede(&self, ui: &mut Ui<A>, est: &Estado, cx: f32, cy: f32, tam: f32) {
        let (i, a) = match (est.rede.tipo, est.rede.barras) {
            (TipoRede::Sem, _) => (Ico::WifiSem, 0.45),
            (TipoRede::Cabo, _) => (Ico::Cabo, 0.92),
            (_, 0..=2) => (Ico::WifiFraco, 0.92),
            (_, 3) => (Ico::WifiMedio, 0.92),
            _ => (Ico::WifiCheio, 0.92),
        };
        ui.icone(i, cx, cy, tam, branco(a));
    }

    fn capa(&self, ui: &mut Ui<A>, est: &Estado, r: Ret, raio: f32) {
        match &est.midia.capa {
            Some(c) => ui.imagem(c, r, raio),
            None => {
                ui.caixa(r, raio, branco(0.14));
                ui.icone(Ico::Notas, r.cx(), r.cy(), r.h * 0.55, branco(0.85));
            }
        }
    }

    fn barrinhas(&self, ui: &mut Ui<A>, est: &Estado, cx: f32, cy: f32, alt: f32) {
        let (l, passo) = (alt * 0.19, alt * 0.30);
        for (i, v) in self.barras.iter().enumerate() {
            let h = (alt * v).max(l);
            let x = cx + (i as f32 - 1.5) * passo - l / 2.0;
            ui.caixa(Ret::novo(x, cy - h / 2.0, l, h), l / 2.0, cor(est.acento, if est.midia.tocando { 1.0 } else { 0.5 }));
        }
    }

    fn faixa_volume(&self, ui: &mut Ui<A>, est: &Estado, w: f32) {
        let cy = self.topo + ALT / 2.0;
        let (v, m) = est.som.unwrap_or((0.0, true));
        let v = if m { 0.0 } else { v };
        ui.icone(icone_volume(v, m), -w / 2.0 + 20.0, cy, 17.0, branco(0.95));
        ui.linha_tempo(Ret::novo(-w / 2.0 + 38.0, cy - 3.0, w - 38.0 - 52.0, 6.0), v, None);
        ui.texto_dir(&porcento(v), w / 2.0 - 14.0, cy, 12.0, MEDIO, branco(0.8), f32::MAX);
    }

    fn calendario(&self, ui: &mut Ui<A>, est: &Estado) {
        let w = self.pw.alvo;
        ui.texto(&est.hora, 20.0, 34.0, 30.0, FORTE, branco(1.0), w - 40.0);
        ui.texto(&est.data_longa, 21.0, 63.0, 13.0, NORMAL, branco(CINZA), w - 40.0);

        let hoje = sistema::agora();
        let este = self.mes == (hoje.wYear as i32, hoje.wMonth as u32);
        let mut t = hoje;
        (t.wYear, t.wMonth, t.wDay) = (self.mes.0 as u16, self.mes.1 as u16, 1);
        ui.texto(&sistema::data(Some(t), "MMMM 'de' yyyy"), 21.0, 96.0, 14.0, FORTE, branco(0.95), 170.0);
        ui.botao(Ico::SetaDir, w - 28.0, 96.0, 13.0, 13.0, A::Mes(1));
        ui.botao(Ico::SetaEsq, w - 56.0, 96.0, 13.0, 13.0, A::Mes(-1));
        if !este {
            let r = Ret::novo(w - 122.0, 84.0, 48.0, 24.0);
            let s = ui.zona(r, A::Hoje);
            ui.caixa(r, 12.0, branco(if s { 0.22 } else { 0.13 }));
            ui.texto_meio("Hoje", r.cx(), r.cy(), 12.0, MEDIO, branco(0.95), 48.0);
        }

        let cel = (w - 28.0) / 7.0;
        let ini = sistema::primeiro_dia_semana();
        for d in 0..7 {
            let letra = ["D", "S", "T", "Q", "Q", "S", "S"][((ini + d) % 7) as usize];
            ui.texto_meio(letra, 14.0 + cel * (d as f32 + 0.5), 122.0, 11.0, MEDIO, branco(0.38), cel);
        }
        let (ano, mes) = self.mes;
        let vazios = (sistema::dia_semana(ano, mes, 1) + 7 - ini) % 7;
        let total = sistema::dias_no_mes(ano, mes);
        let antes = if mes == 1 { 31 } else { sistema::dias_no_mes(ano, mes - 1) };
        for n in 0..self.semanas() * 7 {
            let cx = 14.0 + cel * ((n % 7) as f32 + 0.5);
            let cy = 134.0 + 33.0 * ((n / 7) as f32 + 0.5);
            let (dia, dentro) = match n {
                n if n < vazios => (antes - vazios + n + 1, false),
                n if n - vazios < total => (n - vazios + 1, true),
                n => (n - vazios - total + 1, false),
            };
            let e_hoje = dentro && este && dia == hoje.wDay as u32;
            if e_hoje {
                ui.circulo(cx, cy, 14.5, cor(est.acento, 1.0));
            }
            let c = match (e_hoje, dentro) {
                (true, _) => cor(tinta_sobre(est.acento), 1.0),
                (_, true) => branco(0.92),
                _ => branco(0.22),
            };
            ui.texto_meio(&dia.to_string(), cx, cy, 13.5, if e_hoje { FORTE } else { NORMAL }, c, cel);
        }
    }

    fn musica(&self, ui: &mut Ui<A>, est: &Estado) {
        let (w, m) = (self.pw.alvo, &est.midia);
        if !m.ativa {
            ui.icone(Ico::Notas, 38.0, 48.0, 26.0, branco(0.5));
            ui.texto("Nada tocando", 68.0, 39.0, 14.0, FORTE, branco(0.95), 230.0);
            ui.texto("Dê play em um app e ele aparece aqui.", 68.0, 59.0, 12.0, NORMAL, branco(CINZA), 236.0);
            return;
        }
        self.capa(ui, est, Ret::novo(18.0, 18.0, 64.0, 64.0), 13.0);
        ui.texto(&m.titulo, 96.0, 39.0, 15.0, FORTE, branco(1.0), w - 96.0 - 56.0);
        ui.texto(&m.artista, 96.0, 61.0, 13.0, NORMAL, branco(CINZA), w - 96.0 - 56.0);
        self.barrinhas(ui, est, w - 32.0, 49.0, 20.0);
        let mut y = 116.0;
        if m.dur > 0.0 {
            let pos = self.tempo_arrasto.map(|v| v as f64 * m.dur).unwrap_or_else(|| m.agora());
            ui.texto(&minutos(pos), 18.0, 104.0, 11.0, MEDIO, branco(CINZA), 60.0);
            ui.texto_dir(&format!("-{}", minutos(m.dur - pos)), w - 18.0, 104.0, 11.0, MEDIO, branco(CINZA), 60.0);
            ui.linha_tempo(Ret::novo(64.0, 101.0, w - 128.0, 6.0), (pos / m.dur) as f32, Some(A::Tempo));
            y = 144.0;
        }
        ui.botao(Ico::Anterior, w / 2.0 - 62.0, y, 20.0, 23.0, A::Anterior);
        ui.botao(if m.tocando { Ico::Pausar } else { Ico::Tocar }, w / 2.0, y, 23.0, 32.0, A::Tocar);
        ui.botao(Ico::Proxima, w / 2.0 + 62.0, y, 20.0, 23.0, A::Proxima);
    }

    /// Um quadro da central de controle: o ícone liga e desliga, o resto abre a lista.
    #[allow(clippy::too_many_arguments)]
    fn quadradinho(&self, ui: &mut Ui<A>, r: Ret, i: Ico, nome: &str, estado: &str, ligado: bool, liga: A, abre: A, ac: u32) {
        let s = ui.zona(r, abre);
        ui.caixa(r, 20.0, branco(if s { 0.16 } else { 0.11 }));
        let (cx, cy) = (r.x + 28.0, r.cy());
        let alvo = Ret::novo(r.x, r.y, 52.0, r.h);
        let si = ui.zona(alvo, liga);
        let fundo = if ligado { cor(ac, 1.0) } else { branco(if si { 0.26 } else { 0.18 }) };
        ui.circulo(cx, cy, 17.0, fundo);
        let tinta = if ligado { cor(tinta_sobre(ac), 1.0) } else { branco(0.95) };
        ui.icone(i, cx, cy, 18.0, tinta);
        let max = r.w - 64.0;
        ui.texto(nome, r.x + 54.0, cy - 8.0, 13.0, FORTE, branco(1.0), max);
        ui.texto(estado, r.x + 54.0, cy + 9.0, 11.5, NORMAL, branco(CINZA), max);
    }

    fn controle(&self, ui: &mut Ui<A>, est: &Estado) {
        let w = self.pw.alvo;
        let (lt, ac) = ((w - 38.0) / 2.0, est.acento);
        let (x1, x2) = (14.0, 24.0 + lt);
        let sim_nao = |v: Option<bool>| match v {
            Some(true) => "Ligado",
            Some(false) => "Desligado",
            None => "Indisponível",
        };
        let r1 = Ret::novo(x1, 14.0, lt, 60.0);
        match est.rede.tipo {
            TipoRede::Cabo => {
                self.quadradinho(ui, r1, Ico::Cabo, "Rede", "Por cabo", true, A::MaisRede, A::MaisRede, ac)
            }
            _ => {
                let nome = if est.rede.tipo == TipoRede::Wifi { est.rede.nome.as_str() } else { sim_nao(est.wifi) };
                let l = est.wifi.unwrap_or(est.rede.tipo == TipoRede::Wifi);
                self.quadradinho(ui, r1, if l { Ico::WifiCheio } else { Ico::WifiSem }, "Wi-Fi", nome, l, A::Wifi, A::Abrir(Painel::Wifi), ac)
            }
        }
        let bt = est.bluetooth;
        let r2 = Ret::novo(x2, 14.0, lt, 60.0);
        self.quadradinho(ui, r2, Ico::Bluetooth, "Bluetooth", sim_nao(bt), bt == Some(true), A::Bluetooth, A::Abrir(Painel::Bluetooth), ac);
        let r3 = Ret::novo(x1, 84.0, lt, 60.0);
        let (i, t) = if est.escuro { (Ico::Lua, "Ligado") } else { (Ico::Sol, "Desligado") };
        self.quadradinho(ui, r3, i, "Modo escuro", t, est.escuro, A::Escuro, A::Escuro, ac);
        let r4 = Ret::novo(x2, 84.0, lt, 60.0);
        self.quadradinho(ui, r4, Ico::Camera, "Capturar", "Parte da tela", false, A::Captura, A::Captura, ac);

        let mut y = 156.0;
        if let Some(b) = est.brilho {
            ui.barra(Ret::novo(14.0, y, w - 28.0, 36.0), b, Ico::Sol, A::Brilho);
            y += 48.0;
        }
        let (v, m) = est.som.unwrap_or((0.0, true));
        ui.barra(Ret::novo(14.0, y, w - 74.0, 36.0), if m { 0.0 } else { v }, icone_volume(v, m), A::Volume);
        ui.circulo(w - 32.0, y + 18.0, 18.0, branco(0.13));
        ui.botao(Ico::Caixa, w - 32.0, y + 18.0, 18.0, 17.0, A::MaisSom);

        let y = y + 64.0;
        ui.botao(Ico::Engrenagem, 32.0, y, 17.0, 18.0, A::Abrir(Painel::Ajustes));
        let pede = self.confirma.map(|c| c.0);
        for (n, (i, a)) in
            [(Ico::Energia, A::Desligar), (Ico::Reiniciar, A::Reiniciar), (Ico::Lua, A::Suspender), (Ico::Cadeado, A::Bloquear)]
                .into_iter()
                .enumerate()
        {
            let cx = w - 32.0 - 40.0 * n as f32;
            if pede == Some(a) {
                ui.circulo(cx, y, 17.0, cor(VERMELHO, 1.0));
            }
            ui.botao(i, cx, y, 17.0, 17.0, a);
        }
        if let Some(a) = pede {
            let t = if a == A::Desligar { "Clique de novo\npara desligar" } else { "Clique de novo\npara reiniciar" };
            for (n, l) in t.lines().enumerate() {
                ui.texto(l, 58.0, y - 7.0 + 14.0 * n as f32, 11.0, MEDIO, cor(0xFF8A80, 1.0), 120.0);
            }
        }
    }

    /// Opções lado a lado, uma escolhida.
    fn escolha(&self, ui: &mut Ui<A>, y: f32, op: &[(Ajuste, &str, bool)]) {
        let w = self.pw.alvo;
        let lt = (w - 44.0 - 4.0) / op.len() as f32;
        ui.caixa(Ret::novo(22.0, y, w - 44.0, 32.0), 16.0, branco(0.10));
        for (n, (a, nome, sim)) in op.iter().enumerate() {
            let r = Ret::novo(24.0 + lt * n as f32, y + 2.0, lt, 28.0);
            let s = ui.zona(r, A::Ajuste(*a));
            if *sim || s {
                ui.caixa(r, 14.0, branco(if *sim { 0.26 } else { 0.08 }));
            }
            ui.texto_meio(nome, r.cx(), r.cy(), 12.5, if *sim { FORTE } else { NORMAL }, branco(0.95), lt);
        }
    }

    fn deslizante(&self, ui: &mut Ui<A>, y: f32, nome: &str, v: f32, valor: &str, a: Ajuste) {
        let w = self.pw.alvo;
        ui.texto(nome, 22.0, y, 13.5, MEDIO, branco(0.96), 90.0);
        ui.linha_tempo(Ret::novo(110.0, y - 3.0, w - 110.0 - 70.0, 6.0), v, Some(A::Ajuste(a)));
        ui.texto_dir(valor, w - 22.0, y, 12.0, MEDIO, branco(0.7), 60.0);
    }

    fn ajustes(&self, ui: &mut Ui<A>, est: &Estado) {
        let (w, c) = (self.pw.alvo, &est.cfg);
        ui.texto("Ajustes", 22.0, 32.0, 18.0, FORTE, branco(1.0), 200.0);
        ui.texto_dir(concat!("Cais ", env!("CARGO_PKG_VERSION")), w - 22.0, 33.0, 12.0, NORMAL, branco(0.38), 160.0);
        self.escolha(ui, 54.0, &[(Aba::Ilha, "Ilha"), (Aba::Dock, "Dock"), (Aba::Janelas, "Janelas"), (Aba::Mouse, "Mouse"), (Aba::Notas, "Avisos"), (Aba::Widgets, "Widgets"), (Aba::Sons, "Sons"), (Aba::Bloqueio, "Bloqueio"), (Aba::Ia, "IA")].map(|(a, n)| (Ajuste::Aba(a), n, self.aba == a)));
        let linhas: &[(usize, Ajuste, &str, &str)] = match self.aba {
            Aba::Ia if c.faro => &[
                (40, Ajuste::ClaudeLuz, "Luz quando o Claude trabalha", "Corre pela beirada da tela enquanto ele mexe neste PC"),
                (41, Ajuste::ClaudeIlha, "Claude na ilha", "O ícone do app, e o que ele está fazendo"),
                (0, Ajuste::ClaudeConectar, "Ligar ao app do Claude", if self.conectou && self.sem_dono { "No Claude: Configurações, Aplicativo para desktop, Extensões, Instalar" } else if self.conectou { "Agora clique em Instalar, na janela que o Claude abriu" } else { "Para ele avisar sozinho quando mexer neste PC" }),
                (30, Ajuste::Ia, "Assistente", "Ctrl+Shift+Espaço abre de qualquer lugar"),
                (31, Ajuste::Faro, "Faro na tela", "Clique nele para conversar; arraste para onde quiser"),
                (32, Ajuste::FaroGracas, "Fazer graça de vez em quando", ""),
                (33, Ajuste::FaroAbaixa, "Só espiar quando uma janela cobre ele", ""),
            ],
            Aba::Ia => &[
                (40, Ajuste::ClaudeLuz, "Luz quando o Claude trabalha", "Corre pela beirada da tela enquanto ele mexe neste PC"),
                (41, Ajuste::ClaudeIlha, "Claude na ilha", "O ícone do app, e o que ele está fazendo"),
                (0, Ajuste::ClaudeConectar, "Ligar ao app do Claude", if self.conectou && self.sem_dono { "No Claude: Configurações, Aplicativo para desktop, Extensões, Instalar" } else if self.conectou { "Agora clique em Instalar, na janela que o Claude abriu" } else { "Para ele avisar sozinho quando mexer neste PC" }),
                (30, Ajuste::Ia, "Assistente", "Ctrl+Shift+Espaço abre de qualquer lugar"),
                (31, Ajuste::Faro, "Faro na tela", "Um farolzinho que conversa e ajuda"),
            ],
            Aba::Bloqueio => &[
                (34, Ajuste::Mare, "Tela de bloqueio do Cais", "Em Bloquear e em Ctrl+Alt+L. O Windows+L continua do Windows"),
                (35, Ajuste::MarePin, "Pedir o PIN para voltar", "Quem pede e confere é o Windows. Desligado, qualquer tecla entra"),
                (36, Ajuste::MareMusica, "Mostrar a música", ""),
                (
                    37,
                    Ajuste::MareFoto,
                    "Foto dela na tela do Windows",
                    if est.foto_recusada { "O Windows não deixou trocar a imagem dele" } else { "O seu papel de parede com a água, no Windows+L e ao ligar o PC" },
                ),
            ],
            Aba::Sons => &[(38, Ajuste::Sons, "Sons do Cais", "Em jogo ou vídeo de tela cheia eles ficam quietos")],
            Aba::Widgets => &[
                (25, Ajuste::Widget(Qual::Bateria), "Bateria", "Notebook, fones, mouse, controle, iPhone..."),
                (26, Ajuste::Widget(Qual::Relogio), "Relógio", ""),
                (27, Ajuste::Widget(Qual::Calendario), "Calendário", ""),
                (28, Ajuste::Widget(Qual::Musica), "Música", ""),
                (45, Ajuste::BarraDeMusica, "Barra de música", "Toca as músicas do PC e controla os outros tocadores"),
                (47, Ajuste::Zap, "WhatsApp", "O WhatsApp Web em uma janela, com o número de mensagens na ilha"),
                (42, Ajuste::Medidores, "Medidores de IA", "Anéis na lateral da tela com quanto você já usou"),
            ],
            Aba::Notas => &[
                (22, Ajuste::Notas, "Notificações na ilha", "No lugar do aviso do Windows no canto da tela"),
                (23, Ajuste::NotasTexto, "Mostrar o que elas dizem", "Desligado, aparece só de qual app é"),
                (24, Ajuste::NotasQuieto, "Não incomodar", "O mesmo do Windows: elas vão direto para a lista"),
                (46, Ajuste::Gesto, "Jogar a mão para cima recolhe", "A câmera liga só com um aviso na tela, e nada é gravado"),
            ],
            Aba::Mouse => &[
                (13, Ajuste::Cursor, "Cursor do Cais", "Balança com o movimento, sem atrasar"),
                (21, Ajuste::CursorBrincar, "Brincar quando fica parado", "Dança, pesca, dorme... até você mexer nele"),
                (14, Ajuste::CursorClique, "Encolher no clique", ""),
                (15, Ajuste::CursorBeirada, "Amassar na beirada da tela", ""),
                (16, Ajuste::CursorSacudir, "Crescer ao sacudir", "Para achar o cursor na tela"),
            ],
            Aba::Janelas => &[
                (17, Ajuste::Arquivos, "Janela de Arquivos do Cais", "Na dock e em Windows+E, no lugar do Explorador"),
                (43, Ajuste::ArquivosMenu, "Menu do botão direito do Cais", "Na janela de Arquivos, com as mesmas opções do Windows"),
                (44, Ajuste::Escolher, "Abrir e Salvar do Cais", "No lugar da janela que os programas abrem para escolher um arquivo"),
                (39, Ajuste::Visao, "Windows+Tab do Cais", "Todas as janelas espalhadas na tela, como no Mac"),
                (20, Ajuste::Troca, "Alt+Tab do Cais", "Em jogo de tela cheia continua o do Windows"),
                (12, Ajuste::Botoes, "Bolinhas nas janelas", "No lugar de minimizar, maximizar e fechar"),
            ],
            Aba::Dock => &[
                (5, Ajuste::Dock, "Mostrar a dock", ""),
                (6, Ajuste::SemBarra, "Esconder a barra do Windows", "Ela volta sozinha quando o Cais fecha"),
                (7, Ajuste::Vidro, "Vidro", "Mostra o que está atrás, desfocado"),
                (18, Ajuste::DockVolume, "Volume de cada app na dock", "Gire a roda do mouse em cima do ícone"),
                (19, Ajuste::DockAvisos, "Número de mensagens", "Discord, WhatsApp, Telegram e outros"),
                (8, Ajuste::Lixeira, "Lixeira na dock", ""),
                (11, Ajuste::MenuInicio, "Menu Iniciar do Cais", "Abre no botão da dock e na tecla Windows"),
            ],
            Aba::Ilha => &[
                (0, Ajuste::Recolher, "Recolher sob janelas", "Vira uma linha; o mouse no alto da tela traz de volta"),
                (29, Ajuste::Grudada, "Grudada no alto da tela", "Sem vão em cima, como no MacBook"),
                (1, Ajuste::Data, "Mostrar a data", ""),
                (2, Ajuste::Segundos, "Mostrar os segundos", ""),
                (3, Ajuste::Barrinhas, "Barrinhas da música", "Seguem o som que está saindo agora"),
                (9, Ajuste::Bandeja, "Ícones da bandeja", ""),
                (10, Ajuste::TeclasSom, "Aviso de volume na ilha", "No lugar do aviso do Windows, nas teclas de volume"),
                (4, Ajuste::Inicio, "Abrir junto com o Windows", ""),
            ],
        };
        let mut y = 96.0;
        for (n, a, nome, det) in linhas {
            let h = if det.is_empty() { 42.0 } else { 54.0 };
            let r = Ret::novo(8.0, y, w - 16.0, h);
            if ui.zona(r, A::Ajuste(*a)) {
                ui.caixa(r, 13.0, branco(0.07));
            }
            let cy = if det.is_empty() { r.cy() } else { r.cy() - 8.0 };
            ui.texto(nome, 22.0, cy, 13.5, MEDIO, branco(0.96), w - 100.0);
            if !det.is_empty() {
                ui.texto(det, 22.0, cy + 17.0, 11.5, NORMAL, branco(0.48), w - 90.0);
            }
            if *a == Ajuste::ClaudeConectar {
                let b = Ret::novo(w - 20.0 - 92.0, r.cy() - 15.0, 92.0, 30.0);
                ui.caixa(b, 15.0, branco(0.16));
                ui.texto_meio("Conectar", b.cx(), b.cy(), 12.5, MEDIO, branco(0.96), b.w);
            } else {
                ui.chave(w - 20.0, r.cy(), self.chaves[*n].v, est.acento);
            }
            y += h;
        }
        y += 24.0;
        if self.aba == Aba::Janelas {
            ui.texto("Alt+Tab mostra", 22.0, y, 13.5, MEDIO, branco(0.96), 200.0);
            let o = [(Jeito::Miniaturas, "Miniaturas"), (Jeito::Palco, "Em 3D"), (Jeito::Icones, "Só ícones")];
            self.escolha(ui, y + 18.0, &o.map(|(j, n)| (Ajuste::TrocaJeito(j), n, c.troca_jeito == j)));
            y += 78.0;
            ui.texto("Ordem das bolinhas", 22.0, y, 13.5, MEDIO, branco(0.96), 200.0);
            let o = [(Ajuste::BotoesOrdem(true), "Como no Mac", c.botoes_mac), (Ajuste::BotoesOrdem(false), "Como no Windows", !c.botoes_mac)];
            self.escolha(ui, y + 18.0, &o);
            self.amostra_botoes(ui, c, w - 22.0, y);
            ui.texto("Cor das bolinhas", 22.0, y + 78.0, 13.5, MEDIO, branco(0.96), 200.0);
            let o = [(Ajuste::BotoesCinza(false), "Sempre coloridas", !c.botoes_cinza), (Ajuste::BotoesCinza(true), "Só com o mouse", c.botoes_cinza)];
            self.escolha(ui, y + 96.0, &o);
            self.deslizante(ui, y + 154.0, "Tamanho", (c.botoes_tam - 9.0) / 11.0, &format!("{:.0}", c.botoes_tam), Ajuste::BotoesTam);
        } else if self.aba == Aba::Mouse {
            ui.texto("Cor", 22.0, y, 13.5, MEDIO, branco(0.96), 200.0);
            let m = |k: CorCursor| (Ajuste::CursorCor(k), c.cursor_cor == k);
            let (a, b, d) = (m(CorCursor::Preto), m(CorCursor::Branco), m(CorCursor::Destaque));
            self.escolha(ui, y + 18.0, &[(a.0, "Preto", a.1), (b.0, "Branco", b.1), (d.0, "Destaque", d.1)]);
            self.deslizante(ui, y + 76.0, "Tamanho", (c.cursor_tam - 0.8) / 1.6, &porcento(c.cursor_tam), Ajuste::CursorTam);
            self.deslizante(ui, y + 110.0, "Balanço", c.cursor_balanco / 1.6, &porcento(c.cursor_balanco), Ajuste::CursorBalanco);
            let k = ESPERAS.iter().position(|e| *e >= c.cursor_espera).unwrap_or(ESPERAS.len() - 1);
            self.deslizante(ui, y + 144.0, "Brinca após", k as f32 / (ESPERAS.len() - 1) as f32, &format!("{:.0} s", c.cursor_espera), Ajuste::CursorEspera);
        } else if self.aba == Aba::Notas {
            self.deslizante(ui, y + 2.0, "Na tela por", (c.notas_tempo - 3.0) / 12.0, &format!("{:.0} s", c.notas_tempo), Ajuste::NotasTempo);
            if c.gesto {
                self.deslizante(ui, y + 36.0, "Sensibilidade", c.gesto_sensivel, &porcento(c.gesto_sensivel), Ajuste::GestoSensivel);
                let duas = est.gesto.cameras.len() > 1;
                let l = if duas { (w - 52.0) / 2.0 } else { w - 44.0 };
                let mut botoes = vec![(22.0, "Testar a câmera", Ajuste::GestoTestar)];
                if duas {
                    botoes.push((30.0 + l, "Trocar de câmera", Ajuste::GestoCamera));
                }
                for (x, t, a) in botoes {
                    let r = Ret::novo(x, y + 60.0, l, 34.0);
                    let s = ui.zona(r, A::Ajuste(a));
                    ui.caixa(r, 17.0, branco(if s { 0.24 } else { 0.15 }));
                    ui.texto_meio(t, r.cx(), r.cy(), 13.0, FORTE, branco(0.96), l - 10.0);
                }
                let t = if est.gesto.recado.is_empty() { "Faça o teste uma vez, sentado onde você costuma ficar" } else { &est.gesto.recado };
                for (i, l) in ui.tipos.quebrar(t, 12.0, NORMAL, w - 44.0, 2).iter().enumerate() {
                    ui.texto(l, 22.0, y + 110.0 + 16.0 * i as f32, 12.0, NORMAL, branco(0.60), w - 44.0);
                }
            }
        } else if self.aba == Aba::Widgets {
            ui.texto("Formato da bateria", 22.0, y, 13.5, MEDIO, branco(0.96), 200.0);
            let o = [(Ajuste::BateriaMedio(false), "Quadrado", !c.bateria_medio), (Ajuste::BateriaMedio(true), "Em fila", c.bateria_medio)];
            self.escolha(ui, y + 18.0, &o);
            self.deslizante(ui, y + 76.0, "Tamanho", (c.widgets_tam - 0.8) / 0.8, &porcento(c.widgets_tam), Ajuste::WidgetsTam);
            let t = match est.baterias {
                0 => "Nenhum aparelho contou a bateria ainda".to_string(),
                1 => "1 aparelho contando a bateria agora".to_string(),
                n => format!("{n} aparelhos contando a bateria agora"),
            };
            ui.texto(&t, 22.0, y + 110.0, 12.0, NORMAL, branco(0.48), w - 44.0);
            ui.texto("Arraste cada um para onde quiser; um encaixa no outro", 22.0, y + 128.0, 12.0, NORMAL, branco(0.48), w - 44.0);
            if c.zap {
                let y = y + 164.0;
                ui.texto("WhatsApp", 22.0, y, 13.5, MEDIO, branco(0.96), 200.0);
                let o = [(Ajuste::ZapFundo(true), "Avisar com a janela fechada", c.zap_fundo), (Ajuste::ZapFundo(false), "Só com ela aberta", !c.zap_fundo)];
                self.escolha(ui, y + 18.0, &o);
                let l = (w - 52.0) / 2.0;
                let certeza = matches!(self.confirma, Some((A::Ajuste(Ajuste::ZapApagar), _)));
                let b = [(22.0, "Abrir", Ajuste::ZapAbrir, branco(0.15)), (30.0 + l, if certeza { "Apagar mesmo?" } else { "Sair e apagar deste PC" }, Ajuste::ZapApagar, if certeza { cor(VERMELHO, 0.75) } else { branco(0.15) })];
                for (x, t, a, c) in b {
                    let r = Ret::novo(x, y + 56.0, l, 34.0);
                    let s = ui.zona(r, A::Ajuste(a));
                    ui.caixa(r, 17.0, c);
                    if s {
                        ui.caixa(r, 17.0, branco(0.09));
                    }
                    ui.texto_meio(t, r.cx(), r.cy(), 13.0, FORTE, branco(0.96), l - 10.0);
                }
                let t = if est.zap.recado.is_empty() { "Entre com o QR code: no celular, Aparelhos conectados, Conectar aparelho" } else { &est.zap.recado };
                ui.texto(t, 22.0, y + 106.0, 12.0, NORMAL, branco(0.55), w - 44.0);
            }
        } else if self.aba == Aba::Sons {
            if c.sons {
                self.deslizante(ui, y, "Volume", c.sons_volume, &porcento(c.sons_volume), Ajuste::SonsVolume);
                for (i, (q, _, nome, _)) in sons::QUANDO.iter().enumerate() {
                    self.linha_som(ui, y + 30.0 + LINHA_SOM * (i as f32 + 0.5), *q, nome, c.som[i]);
                }
            }
        } else if self.aba == Aba::Bloqueio {
            ui.texto("Bloquear sozinha, com o PC parado", 22.0, y, 13.5, MEDIO, branco(0.96), 300.0);
            let o = [(0, "Nunca"), (5, "5 min"), (10, "10 min"), (20, "20 min"), (60, "1 hora")];
            self.escolha(ui, y + 18.0, &o.map(|(m, n)| (Ajuste::MareEspera(m), n, c.mare_espera == m)));
            self.deslizante(ui, y + 76.0, "Relógio", (c.mare_tam - 0.6) / 0.75, &porcento(c.mare_tam), Ajuste::MareTam);
            self.deslizante(ui, y + 110.0, "Grossura", (c.mare_traco - 0.6) / 0.9, &porcento(c.mare_traco), Ajuste::MareTraco);
            self.deslizante(ui, y + 144.0, "Até a água", (c.mare_vao - 10.0) / 110.0, &format!("{:.0}", c.mare_vao), Ajuste::MareVao);
            self.deslizante(ui, y + 178.0, "Ondas", c.mare_ondas / 1.8, &porcento(c.mare_ondas), Ajuste::MareOndas);
            let r = Ret::novo(22.0, y + 202.0, w - 44.0, 34.0);
            let s = ui.zona(r, A::Ajuste(Ajuste::MareVer));
            ui.caixa(r, 17.0, branco(if s { 0.24 } else { 0.15 }));
            ui.texto_meio("Ver agora", r.cx(), r.cy(), 13.0, FORTE, branco(0.96), 200.0);
        } else if self.aba == Aba::Ia {
            let y = if c.faro {
                self.deslizante(ui, y - 6.0, "Tamanho", c.faro_tam - 0.7, &porcento(c.faro_tam), Ajuste::FaroTam);
                y + 38.0
            } else {
                y
            };
            ui.texto("Chave da API da Anthropic", 22.0, y, 13.5, MEDIO, branco(0.96), 240.0);
            let t = match &est.ia_chave {
                Some(f) => format!("Guardada neste PC, criptografada. Termina em {f}"),
                None => "Ainda não há uma chave guardada".into(),
            };
            ui.texto(&t, 22.0, y + 20.0, 12.0, NORMAL, branco(0.48), w - 44.0);
            self.ia.chave(ui, est, y + 38.0, w);
            let t = "Vão para a Anthropic as perguntas, a hora, a música, as baterias e o que o Faro olhar no PC. Cada pergunta gasta um pouco do crédito da sua conta. Fora isso, o Cais só usa a internet nos Medidores, se você colocar uma chave da OpenAI.";
            for (i, t) in ui.tipos.quebrar(t, 12.0, NORMAL, w - 44.0, 4).iter().enumerate() {
                ui.texto(t, 22.0, y + 106.0 + 17.0 * i as f32, 12.0, NORMAL, branco(0.48), w - 44.0);
            }
        } else if self.aba == Aba::Dock {
            ui.texto("Lugar na tela", 22.0, y, 13.5, MEDIO, branco(0.96), 200.0);
            let o = [(Lado::Esquerda, "Esquerda"), (Lado::Baixo, "Embaixo"), (Lado::Direita, "Direita")];
            self.escolha(ui, y + 16.0, &o.map(|(l, n)| (Ajuste::DockLado(l), n, c.dock_lado == l)));
            y += 68.0;
            ui.texto("Esconder a dock", 22.0, y, 13.5, MEDIO, branco(0.96), 200.0);
            let m = |e: Esconder| (Ajuste::DockModo(e), c.dock_modo == e);
            let (a, b, d) = (m(Esconder::Nunca), m(Esconder::SobJanelas), m(Esconder::Sempre));
            self.escolha(ui, y + 16.0, &[(a.0, "Nunca", a.1), (b.0, "Sob janelas", b.1), (d.0, "Sempre", d.1)]);
            self.deslizante(ui, y + 76.0, "Tamanho", (c.dock_tam - 34.0) / 42.0, &format!("{:.0}", c.dock_tam), Ajuste::DockTam);
            self.deslizante(ui, y + 110.0, "Zoom", c.dock_zoom - 1.0, &porcento(c.dock_zoom), Ajuste::DockZoom);
        } else {
            ui.texto("Nome da música na ilha", 22.0, y, 13.5, MEDIO, branco(0.96), 200.0);
            let m = |t: Titulo| (Ajuste::Titulo(t), c.titulo == t);
            let (a, b, d) = (m(Titulo::AoTrocar), m(Titulo::Sempre), m(Titulo::Nunca));
            self.escolha(ui, y + 18.0, &[(a.0, "Ao trocar", a.1), (b.0, "Sempre", b.1), (d.0, "Nunca", d.1)]);
            self.deslizante(ui, y + 76.0, "Tamanho", (c.tamanho - 0.8) / 0.8, &porcento(c.tamanho), Ajuste::Tamanho);
        }

        let y = self.ph.alvo - 30.0;
        let r = Ret::novo(14.0, y - 15.0, 104.0, 30.0);
        let s = ui.zona(r, A::Sair);
        ui.caixa(r, 15.0, cor(VERMELHO, if s { 0.34 } else { 0.20 }));
        ui.texto_meio("Sair do Cais", r.cx(), r.cy(), 12.5, MEDIO, cor(0xFF8A80, 1.0), 104.0);
        ui.texto_dir("Inspirado no Mac Island & Dock, de caliberda", w - 20.0, y, 10.5, NORMAL, branco(0.34), w - 140.0);
    }
}

impl Ilha {
    /// O que faz barulho e qual é o som: as setas trocam, e o nome no meio toca de novo.
    fn linha_som(&self, ui: &mut Ui<A>, cy: f32, q: Quando, nome: &str, s: Option<sons::Som>) {
        let w = self.pw.alvo;
        ui.texto(nome, 22.0, cy, 13.5, MEDIO, branco(0.96), w - 240.0);
        let r = Ret::novo(w - 22.0 - 176.0, cy - 14.0, 176.0, 28.0);
        ui.caixa(r, 14.0, branco(0.10));
        let meio = Ret::novo(r.x + 30.0, r.y, r.w - 60.0, r.h);
        if ui.zona(meio, A::Ajuste(Ajuste::Som(q, 0))) && s.is_some() {
            ui.caixa(meio, 14.0, branco(0.12));
        }
        ui.texto_meio(s.map_or("Nenhum", sons::Som::rotulo), r.cx(), cy, 12.5, if s.is_some() { MEDIO } else { NORMAL }, branco(if s.is_some() { 0.96 } else { 0.5 }), meio.w);
        ui.botao(Ico::SetaEsq, r.x + 15.0, cy, 13.0, 12.0, A::Ajuste(Ajuste::Som(q, -1)));
        ui.botao(Ico::SetaDir, r.x + r.w - 15.0, cy, 13.0, 12.0, A::Ajuste(Ajuste::Som(q, 1)));
    }

    /// Como as bolinhas vão ficar, com os ajustes de agora.
    fn amostra_botoes(&self, ui: &mut Ui<A>, c: &crate::config::Config, dir: f32, y: f32) {
        let mut cores = [0xFF5F57, 0xFEBC2E, 0x28C840];
        if !c.botoes_mac {
            cores.rotate_left(1);
        }
        for (n, h) in cores.iter().rev().enumerate() {
            let x = dir - c.botoes_tam / 2.0 - c.botoes_tam * 1.72 * n as f32;
            ui.circulo(x, y, c.botoes_tam / 2.0, if c.botoes_cinza || !c.botoes { branco(0.24) } else { cor(*h, 1.0) });
        }
    }
}

/// O som de um clique na ilha. Abrir e fechar os painéis tem o próprio.
fn som_da(a: A) -> Option<Quando> {
    Some(match a {
        A::Campo | A::Sair | A::Volume | A::Brilho | A::Tempo | A::Programa(_) | A::VolumeDe(_) => return None,
        A::Ajuste(Ajuste::Som(..)) => return None,
        A::Ajuste(j) if !j.opcao() => Quando::Chave,
        A::Wifi | A::Bluetooth | A::Escuro | A::Mudo | A::MudoDe(_) | A::NotasQuieto | A::Bloquear => Quando::Chave,
        A::Icone(_) | A::NotaAbrir | A::NotaDaLista(_) => Quando::App,
        _ => Quando::Botao,
    })
}

fn icone_bateria(b: sistema::Bateria) -> Ico {
    match b.carga {
        _ if b.tomada => Ico::Raio,
        c if c > 0.85 => Ico::BateriaCheia,
        c if c > 0.55 => Ico::BateriaAlta,
        c if c > 0.3 => Ico::BateriaMedia,
        c if c > 0.1 => Ico::BateriaBaixa,
        _ => Ico::BateriaVazia,
    }
}
