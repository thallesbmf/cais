//! O painel dos anéis: quanto já foi usado de cada IA, grudado na lateral da tela. Passando o mouse
//! em um anel, abre um cartão com os números; a engrenagem troca, cria e apaga anéis.
//!
//! O que cada número é: o Faro soma o que as próprias respostas dizem que custaram; a OpenAI conta o
//! gasto do mês, com a chave de administrador da pessoa; o Claude Code entrega o limite da assinatura
//! (veja `uso_do_claude`). As outras não têm como ser lidas: a pessoa ajusta o anel com a mão.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::{Color, PathBuilder, Transform};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

use crate::anim::*;
use crate::campo::{self, Campo};
use crate::claude;
use crate::config::Config;
use crate::grafico::*;
use crate::icones::Ico;
use crate::imagens::Icone;
use crate::janela::{self, Camada, Monitor};
use crate::json::J;
use crate::texto::*;
use crate::ui::*;

pub const CLASSE: PCWSTR = w!("CaisMedidores");

/// Largura da coluna dos anéis, e de um anel até o outro.
const COLUNA: f32 = 68.0;
const PASSO: f32 = 76.0;
const FOLGA: f32 = 10.0;
/// Quanto da coluna fica à vista quando ela se recolhe.
const FRESTA: f32 = 4.0;
const CANTO: f32 = 22.0;
/// As curvas que emendam a coluna na beirada da tela e no cartão.
const EMENDA: f32 = 14.0;
const VERMELHO: u32 = 0xFF453A;
/// Quanto o cartão espera, com o mouse fora, até fechar.
const SOLTA: Duration = Duration::from_millis(450);

const CORES: [u32; 8] = [0xFF8A5C, 0xFF5B86, 0xA78BFA, 0x5AA9FF, 0x34E0A1, 0xB7E34B, 0xFFC94D, 0xE6E6EA];

// ------------------------------------------------------------------ o que cada anel mede

/// De onde vem o número.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fonte {
    Mao,
    Faro,
    OpenAi,
    Claude,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unidade {
    Porcento,
    Dolar,
    Real,
    Vezes,
}

/// De quanto em quanto tempo o limite volta.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Renova {
    Horas5,
    Dia,
    Semana,
    Mes,
    Nunca,
}

const FONTES: [(Fonte, &str); 4] = [(Fonte::Mao, "mao"), (Fonte::Faro, "faro"), (Fonte::OpenAi, "openai"), (Fonte::Claude, "claude")];
const UNIDADES: [(Unidade, &str); 4] = [(Unidade::Porcento, "%"), (Unidade::Dolar, "US$"), (Unidade::Real, "R$"), (Unidade::Vezes, "vezes")];
const RENOVAS: [(Renova, &str); 5] = [(Renova::Horas5, "5h"), (Renova::Dia, "dia"), (Renova::Semana, "semana"), (Renova::Mes, "mes"), (Renova::Nunca, "nunca")];

fn nome_de<T: PartialEq + Copy>(v: &[(T, &'static str)], x: T) -> &'static str {
    v.iter().find(|p| p.0 == x).map_or("", |p| p.1)
}

fn por_nome<T: Copy>(v: &[(T, &str)], s: &str) -> T {
    v.iter().find(|p| p.1 == s).unwrap_or(&v[0]).0
}

/// O que se oferece para um anel novo: nome, cor, fonte, medida, quando volta e o limite.
const MODELOS: [(&str, u32, Fonte, Unidade, Renova, f64); 8] = [
    ("Claude", 0xFF8A5C, Fonte::Claude, Unidade::Porcento, Renova::Horas5, 100.0),
    ("ChatGPT", 0xA78BFA, Fonte::Mao, Unidade::Porcento, Renova::Semana, 100.0),
    ("Perplexity", 0x34E0A1, Fonte::Mao, Unidade::Porcento, Renova::Mes, 100.0),
    ("Faro", 0xFFC94D, Fonte::Faro, Unidade::Dolar, Renova::Mes, 5.0),
    ("OpenAI API", 0xE6E6EA, Fonte::OpenAi, Unidade::Dolar, Renova::Mes, 10.0),
    ("Gemini", 0x5AA9FF, Fonte::Mao, Unidade::Porcento, Renova::Dia, 100.0),
    ("Grok", 0xFF5B86, Fonte::Mao, Unidade::Porcento, Renova::Dia, 100.0),
    ("Outra", 0xB7E34B, Fonte::Mao, Unidade::Porcento, Renova::Mes, 100.0),
];

#[derive(Clone, PartialEq, Debug)]
pub struct Medidor {
    id: u32,
    nome: String,
    cor: u32,
    fonte: Fonte,
    unidade: Unidade,
    renova: Renova,
    /// O que a pessoa ajustou com a mão. Nos outros, o último número que chegou.
    usado: f64,
    limite: f64,
    /// Quando `usado` mudou, em segundos na hora daqui: é o que diz se o limite já voltou.
    desde: i64,
}

impl Medidor {
    fn texto(&self) -> String {
        let n = self.nome.replace(['|', '\n', '\r'], " ");
        let (f, u, r) = (nome_de(&FONTES, self.fonte), nome_de(&UNIDADES, self.unidade), nome_de(&RENOVAS, self.renova));
        format!("{}|{:06X}|{f}|{u}|{r}|{:.4}|{:.2}|{}|{n}", self.id, self.cor, self.usado, self.limite, self.desde)
    }

    fn ler(s: &str) -> Option<Medidor> {
        let v: Vec<&str> = s.splitn(9, '|').collect();
        let [id, cor, f, u, r, usado, limite, desde, nome] = v[..] else { return None };
        let n = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
        Some(Medidor {
            id: id.parse().ok()?,
            nome: nome.into(),
            cor: u32::from_str_radix(cor, 16).ok()? & 0xFFFFFF,
            fonte: por_nome(&FONTES, f),
            unidade: por_nome(&UNIDADES, u),
            renova: por_nome(&RENOVAS, r),
            usado: n(usado)?,
            limite: n(limite)?.max(0.01),
            desde: desde.parse().ok()?,
        })
    }
}

const DIA: i64 = 86_400;

/// Dias desde 1970 até esta data.
fn dias(ano: i64, mes: i64, dia: i64) -> i64 {
    let a = if mes <= 2 { ano - 1 } else { ano };
    let (era, m) = (a.div_euclid(400), (mes + 9) % 12);
    let ano_da_era = a - era * 400;
    let d = (153 * m + 2) / 5 + dia - 1;
    era * 146_097 + ano_da_era * 365 + ano_da_era / 4 - ano_da_era / 100 + d - 719_468
}

/// O ano e o mês de um dia contado desde 1970.
fn ano_mes(d: i64) -> (i64, i64) {
    let mut a = 1970 + d.div_euclid(366);
    while dias(a + 1, 1, 1) <= d {
        a += 1;
    }
    let m = (1..=12).rev().find(|m| dias(a, *m, 1) <= d).unwrap_or(1);
    (a, m)
}

/// Agora, em segundos, na hora daqui.
fn agora() -> i64 {
    let t = crate::sistema::agora();
    dias(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * DIA + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64
}

/// Quando o limite volta, para algo que começou a contar em `desde`.
fn volta(r: Renova, desde: i64) -> Option<i64> {
    let d = desde.div_euclid(DIA);
    match r {
        Renova::Nunca => None,
        Renova::Horas5 => Some(desde + 5 * 3600),
        Renova::Dia => Some((d + 1) * DIA),
        // 1970 começou em uma quinta-feira; a semana, em uma segunda
        Renova::Semana => Some((d - (d + 3).rem_euclid(7) + 7) * DIA),
        Renova::Mes => {
            let (a, m) = ano_mes(d);
            Some(if m == 12 { dias(a + 1, 1, 1) } else { dias(a, m + 1, 1) } * DIA)
        }
    }
}

fn daqui_a(s: i64) -> String {
    match s {
        s if s < 60 => "Volta em instantes".into(),
        s if s < 3600 => format!("Volta em {} min", s / 60),
        s if s < 2 * DIA => format!("Volta em {} h", s / 3600),
        s => format!("Volta em {} dias", s / DIA),
    }
}

/// O valor como se escreve aqui: "US$ 2,60".
fn valor(u: Unidade, v: f64) -> String {
    match u {
        Unidade::Porcento => format!("{v:.0}%"),
        Unidade::Dolar => format!("US$ {v:.2}").replace('.', ","),
        Unidade::Real => format!("R$ {v:.2}").replace('.', ","),
        Unidade::Vezes => format!("{v:.0}"),
    }
}

fn numero(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0 && *v < 1e9)
}

// ------------------------------------------------------------------ os números que chegam sozinhos

fn arquivo_do_uso() -> PathBuf {
    crate::registro::pasta().join("claude-uso.txt")
}

/// O Claude Code chama este programa como a linha de estado dele (`statusLine`) e entrega, entre
/// outras coisas, quanto já foi do limite da assinatura. Só isso é guardado.
pub fn uso_do_claude() {
    use std::io::Read;
    let mut s = String::new();
    if std::io::stdin().take(1 << 20).read_to_string(&mut s).is_err() {
        return;
    }
    let j = J::ler(&s).unwrap_or(J::Nulo);
    let l = j.em("rate_limits");
    let mut v = vec![];
    for (chave, nome) in [("five_hour", "5h"), ("seven_day", "semana")] {
        if let (Some(p), Some(ate)) = (l.em(chave).em("used_percentage").n(), l.em(chave).em("resets_at").n()) {
            v.push((nome, p, ate as i64));
        }
    }
    if !v.is_empty() {
        let t: String = v.iter().map(|(n, p, a)| format!("{n} {p:.1} {a}\n")).collect();
        let _ = std::fs::write(arquivo_do_uso(), t);
    }
    println!("{}", v.iter().map(|(n, p, _)| format!("{n} {p:.0}%")).collect::<Vec<_>>().join(" · "));
}

/// Segundos desde 1970, no horário de Greenwich.
fn epoca() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A porcentagem e quantos segundos faltam para ela voltar, se ainda vale.
fn do_claude_code(texto: &str, r: Renova, agora: i64) -> Option<(f64, i64)> {
    let qual = if r == Renova::Horas5 { "5h" } else { "semana" };
    texto.lines().find_map(|l| {
        let v: Vec<&str> = l.split(' ').collect();
        let [n, p, ate] = v[..] else { return None };
        let falta = ate.parse::<i64>().ok()? - agora;
        (n == qual && falta > 0).then_some((p.parse().ok()?, falta))
    })
}

/// O que chegou sobre um anel.
#[derive(Clone, Debug, PartialEq, Default)]
enum Vivo {
    #[default]
    Nada,
    /// O valor e, quando se sabe, quantos segundos faltam para voltar.
    Tem(f64, Option<i64>),
    Falta(&'static str),
    Erro(String),
}

// ------------------------------------------------------------------ o painel

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum M {
    Anel(u32),
    Engrenagem,
    Pino,
    Trilho,
    Conta(i32),
    Novo,
    Modelo(usize),
    Editar(u32),
    Voltar,
    Fechar,
    Cor(u32),
    Unidade(Unidade),
    Renova(Renova),
    Nome,
    Limite,
    Apagar,
    Subir,
    ChaveColar,
    ChaveCriar,
    ChaveApagar,
    Lado(bool),
    Mostra(bool),
    Recolhe,
    /// O fundo do cartão: não faz nada, mas o clique não passa.
    Fundo,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cartao {
    Nada,
    Uso(u32),
    Lista,
    Novo,
    Editar(u32),
}

struct Pego {
    y: i32,
    centro: f32,
    andou: bool,
}

pub struct Medidores {
    pub cam: Camada,
    itens: Vec<Medidor>,
    /// O mês e quanto o Faro gastou nele, em dólares.
    faro: (i64, f64),
    openai: Vivo,
    openai_chave: Option<String>,
    /// Quando o número da OpenAI foi pedido pela última vez, para não ficar perguntando.
    perguntou: Option<Instant>,
    /// O que o Claude Code contou, como está no arquivo.
    uso_claude: String,
    pub icones: Vec<(u32, Arc<Icone>)>,

    cartao: Cartao,
    preso: bool,
    apaga: Option<Instant>,
    /// Enquanto o cartão fecha, ainda mostra o que mostrava.
    mostra: Cartao,
    abre: Mola,
    topo: Mola,
    alt: Mola,
    larg: Mola,
    aneis: Vec<(u32, Suave)>,
    recolhe: Mola,
    engrenagem: Suave,

    nome: Campo,
    limite: Campo,
    /// 0: nenhum; 1: o nome; 2: o limite.
    campo: u8,
    digitou: Instant,

    pub coberto: bool,
    escondido: bool,
    com_mouse: bool,
    saiu: Option<Instant>,
    mouse: Option<(f32, f32)>,
    zonas: Vec<Zona<M>>,
    apertada: Option<M>,
    pego: Option<Pego>,
    trilho: Ret,
    e: f32,
    mudou: bool,
    pub sujo: bool,
}

fn arquivo() -> PathBuf {
    crate::registro::pasta().join("medidores.txt")
}

fn arquivo_do_gasto() -> PathBuf {
    crate::registro::pasta().join("gasto.txt")
}

/// O mês e quanto o Faro gastou nele, em dólares. Conta mesmo com o painel desligado.
fn gasto_do_faro() -> (i64, f64) {
    let s = std::fs::read_to_string(arquivo_do_gasto()).unwrap_or_default();
    s.trim().split_once(' ').and_then(|(m, g)| Some((m.parse().ok()?, g.parse().ok()?))).unwrap_or((0, 0.0))
}

pub fn anotar_gasto(dolares: f64) {
    let (mes, (m, g)) = (mes_de(agora()), gasto_do_faro());
    let _ = std::fs::write(arquivo_do_gasto(), format!("{mes} {:.6}", dolares + if m == mes { g } else { 0.0 }));
}

/// O primeiro instante deste mês, em segundos desde 1970, no horário de Greenwich, que é o da OpenAI.
pub fn comeco_do_mes() -> i64 {
    let (a, m) = ano_mes(epoca().div_euclid(DIA));
    dias(a, m, 1) * DIA
}

fn mes_de(agora: i64) -> i64 {
    let (a, m) = ano_mes(agora.div_euclid(DIA));
    a * 12 + m
}

/// O canto que fica por dentro de um "L", arredondado. O vértice é `x`,`y`, e a mancha cresce para
/// `sx` e `sy`.
fn emenda(ui: &mut Ui<M>, x: f32, y: f32, sx: f32, sy: f32, t: f32, c: Color) {
    if t < 0.5 {
        return;
    }
    let mut b = PathBuilder::new();
    b.move_to(x - sx * 3.0, y - sy);
    b.line_to(x + sx * t, y - sy);
    b.line_to(x + sx * t, y);
    b.quad_to(x, y, x, y + sy * t);
    b.line_to(x - sx * 3.0, y + sy * t);
    b.close();
    if let Some(f) = b.finish() {
        desenhar(ui, &f, c);
    }
}

fn desenhar(ui: &mut Ui<M>, f: &tiny_skia::Path, c: Color) {
    let zero = ui.em_tela(Ret::novo(0.0, 0.0, 1.0, 1.0));
    ui.forma(f, Transform::from_row(ui.e, 0.0, 0.0, ui.e, zero.x, zero.y), c);
}

/// A coluna: reta do lado da tela, redonda do lado de dentro, com um raio em cima e outro embaixo.
fn coluna(ui: &mut Ui<M>, dentro: f32, fora: f32, (y0, y1): (f32, f32), (r0, r1): (f32, f32), c: Color) {
    let s = (fora - dentro).signum();
    let mut b = PathBuilder::new();
    b.move_to(fora, y0);
    b.line_to(dentro + s * r0, y0);
    b.cubic_to(dentro + s * r0 * 0.45, y0, dentro, y0 + r0 * 0.45, dentro, y0 + r0);
    b.line_to(dentro, y1 - r1);
    b.cubic_to(dentro, y1 - r1 * 0.45, dentro + s * r1 * 0.45, y1, dentro + s * r1, y1);
    b.line_to(fora, y1);
    b.close();
    if let Some(f) = b.finish() {
        desenhar(ui, &f, c);
    }
}

fn botao(ui: &mut Ui<M>, r: Ret, t: &str, destaque: Option<u32>, a: M) {
    let s = ui.zona(r, a);
    let (f, c) = match destaque {
        Some(d) => (cor(d, if s { 1.0 } else { 0.92 }), cor(tinta_sobre(d), 1.0)),
        None => (branco(if s { 0.22 } else { 0.13 }), branco(0.95)),
    };
    ui.caixa(r, r.h / 2.0, f);
    ui.texto_meio(t, r.cx(), r.cy(), 12.5, MEDIO, c, r.w - 8.0);
}

/// Opções lado a lado, uma escolhida.
fn escolha(ui: &mut Ui<M>, r: Ret, op: &[(M, &str, bool)]) {
    ui.caixa(r, r.h / 2.0, branco(0.10));
    let l = (r.w - 4.0) / op.len() as f32;
    for (n, (a, nome, sim)) in op.iter().enumerate() {
        let q = Ret::novo(r.x + 2.0 + l * n as f32, r.y + 2.0, l, r.h - 4.0);
        let s = ui.zona(q, *a);
        if *sim || s {
            ui.caixa(q, q.h / 2.0, branco(if *sim { 0.26 } else { 0.08 }));
        }
        ui.texto_meio(nome, q.cx(), q.cy(), 12.0, if *sim { FORTE } else { NORMAL }, branco(0.95), l);
    }
}

impl Medidores {
    pub fn novo() -> windows::core::Result<Medidores> {
        let mut m = Medidores {
            cam: Camada::nova(CLASSE, w!("Cais - medidores"))?,
            itens: vec![],
            faro: gasto_do_faro(),
            openai: Vivo::Nada,
            openai_chave: claude::ler_outra(claude::OPENAI),
            perguntou: None,
            uso_claude: String::new(),
            icones: vec![],
            cartao: Cartao::Nada,
            preso: false,
            apaga: None,
            mostra: Cartao::Nada,
            abre: Mola::nova(0.0, 420.0, 34.0).fina(),
            topo: Mola::nova(0.0, 420.0, 36.0),
            alt: Mola::nova(100.0, 420.0, 36.0),
            larg: Mola::nova(200.0, 420.0, 36.0),
            aneis: vec![],
            recolhe: Mola::nova(0.0, 260.0, 30.0).fina(),
            engrenagem: Suave::nova(0.0, 16.0),
            nome: Campo::default(),
            limite: Campo::default(),
            campo: 0,
            digitou: Instant::now(),
            coberto: false,
            escondido: false,
            com_mouse: false,
            saiu: None,
            mouse: None,
            zonas: vec![],
            apertada: None,
            pego: None,
            trilho: Ret::default(),
            e: 1.0,
            mudou: false,
            sujo: true,
        };
        m.ler();
        m.pulso(true);
        Ok(m)
    }

    fn ler(&mut self) {
        match std::fs::read_to_string(arquivo()) {
            Ok(s) => {
                for l in s.lines() {
                    self.itens.extend(l.strip_prefix("medidor = ").and_then(Medidor::ler));
                }
            }
            Err(_) => {
                (0..5).for_each(|i| _ = self.criar(i));
                self.mudou = true;
            }
        }
    }

    pub fn salvar(&mut self) {
        self.mudou = false;
        let s: String = self.itens.iter().map(|m| format!("medidor = {}\n", m.texto())).collect();
        if let Err(e) = std::fs::write(arquivo(), s) {
            crate::log!("não salvou os medidores: {e}");
        }
    }

    fn criar(&mut self, i: usize) -> u32 {
        let (nome, cor, fonte, unidade, renova, limite) = MODELOS[i];
        let id = self.itens.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        self.itens.push(Medidor { id, nome: nome.into(), cor, fonte, unidade, renova, usado: 0.0, limite, desde: agora() });
        id
    }

    pub fn nomes(&self) -> impl Iterator<Item = (u32, &str)> {
        self.itens.iter().map(|m| (m.id, m.nome.as_str()))
    }

    fn item(&self, id: u32) -> Option<&Medidor> {
        self.itens.iter().find(|m| m.id == id)
    }

    /// O que está sendo editado, ou visto.
    fn atual(&mut self) -> Option<&mut Medidor> {
        let (Cartao::Uso(id) | Cartao::Editar(id)) = self.cartao else { return None };
        self.itens.iter_mut().find(|m| m.id == id)
    }

    // -------------------------------------------------------------- os números

    /// O Faro respondeu, e o que custou já está anotado.
    pub fn reler_gasto(&mut self) {
        (self.faro, self.sujo) = (gasto_do_faro(), true);
    }

    pub fn openai_disse(&mut self, r: Result<f64, String>) {
        self.openai = match r {
            Ok(v) => Vivo::Tem(v, None),
            Err(e) => Vivo::Erro(e),
        };
        self.sujo = true;
    }

    /// A chave da OpenAI, se é hora de perguntar de novo quanto foi gasto.
    pub fn perguntar_a_openai(&mut self) -> Option<String> {
        let chave = self.openai_chave.as_ref().filter(|_| self.itens.iter().any(|m| m.fonte == Fonte::OpenAi))?;
        if self.escondido || self.perguntou.is_some_and(|t| t.elapsed() < Duration::from_secs(15 * 60)) {
            return None;
        }
        self.perguntou = Some(Instant::now());
        Some(chave.clone())
    }

    fn vivo(&self, m: &Medidor) -> Vivo {
        match m.fonte {
            Fonte::Mao => Vivo::Nada,
            Fonte::Faro => Vivo::Tem(if self.faro.0 == mes_de(agora()) { self.faro.1 } else { 0.0 }, None),
            Fonte::OpenAi if self.openai_chave.is_none() => Vivo::Falta("Clique no anel para colar a chave da OpenAI."),
            Fonte::OpenAi => match &self.openai {
                Vivo::Nada => Vivo::Falta("Perguntando para a OpenAI..."),
                v => v.clone(),
            },
            Fonte::Claude => do_claude_code(&self.uso_claude, m.renova, epoca()).map_or(Vivo::Nada, |(p, f)| Vivo::Tem(p, Some(f))),
        }
    }

    /// Quem ajusta este anel é a pessoa?
    fn com_a_mao(&self, m: &Medidor) -> bool {
        self.vivo(m) == Vivo::Nada
    }

    /// Quanto já foi, ou nada se não se sabe.
    fn usado(&self, m: &Medidor) -> Option<f64> {
        match self.vivo(m) {
            Vivo::Nada => Some(m.usado),
            Vivo::Tem(v, _) => Some(v),
            _ => None,
        }
    }

    fn parte(&self, m: &Medidor) -> Option<f32> {
        self.usado(m).map(|v| (v / m.limite) as f32)
    }

    /// Uma vez por segundo. `tudo`: relê também o que muda pouco.
    pub fn pulso(&mut self, tudo: bool) {
        let t = agora();
        for m in self.itens.iter_mut().filter(|m| m.usado > 0.0) {
            // o relógio voltou, ou o limite se renovou
            if t < m.desde - DIA || volta(m.renova, m.desde).is_some_and(|v| t >= v) {
                (m.usado, m.desde) = (0.0, t);
                (self.mudou, self.sujo) = (true, true);
            }
        }
        if tudo && self.itens.iter().any(|m| m.fonte == Fonte::Claude) {
            let s = std::fs::read_to_string(arquivo_do_uso()).unwrap_or_default();
            if s != self.uso_claude {
                (self.uso_claude, self.sujo) = (s, true);
            }
        }
        if tudo && matches!(self.cartao, Cartao::Uso(_)) {
            self.sujo = true;
        }
        if self.mudou && self.apertada.is_none() {
            self.salvar();
        }
    }

    // -------------------------------------------------------------- lugar

    fn altura(&self) -> f32 {
        self.itens.len().max(1) as f32 * PASSO + FOLGA
    }

    /// A altura da área livre, em pontos, e o alto da coluna dentro dela.
    fn onde(&self, cfg: &Config, area: &Monitor) -> (f32, f32, f32) {
        let e = area.escala;
        let total = (area.livre.bottom - area.livre.top) as f32 / e;
        let h = self.altura();
        let sobra = (total - h - EMENDA * 2.0 - 46.0).max(0.0);
        (e, total, EMENDA + sobra * cfg.medidores_y)
    }

    /// Onde a coluna fica, na tela.
    pub fn lugar(&self, cfg: &Config, area: &Monitor) -> RECT {
        let (e, _, y) = self.onde(cfg, area);
        let (t, l) = (area.livre, (COLUNA * e) as i32);
        let (left, right) = if cfg.medidores_direita { (t.right - l, t.right) } else { (t.left, t.left + l) };
        RECT { left, top: t.top + (y * e) as i32, right, bottom: t.top + ((y + self.altura()) * e) as i32 }
    }

    /// Uma tela cheia começou ou terminou.
    pub fn esconder(&mut self, sim: bool) {
        if self.escondido != sim {
            (self.escondido, self.sujo) = (sim, true);
            if sim {
                self.fechar();
                self.abre.saltar(0.0);
                self.cam.mostrar(false);
            }
        }
    }

    // -------------------------------------------------------------- mouse e teclado

    fn fechar(&mut self) {
        self.guardar_campos();
        (self.cartao, self.preso, self.apaga, self.campo, self.sujo) = (Cartao::Nada, false, None, 0, true);
        self.abre.ir(0.0);
    }

    fn abrir(&mut self, c: Cartao) {
        self.guardar_campos();
        (self.cartao, self.mostra, self.apaga, self.campo, self.sujo) = (c, c, None, 0, true);
        if let Cartao::Editar(id) = c {
            if let Some(m) = self.itens.iter().find(|m| m.id == id) {
                let (n, l) = (m.nome.clone(), if m.limite.fract() == 0.0 { format!("{:.0}", m.limite) } else { format!("{:.2}", m.limite).replace('.', ",") });
                for (c, t) in [(&mut self.nome, n), (&mut self.limite, l)] {
                    c.letras = t.chars().collect();
                    (c.cursor, c.ancora) = (c.letras.len(), c.letras.len());
                }
            }
        }
        self.abre.ir(1.0);
    }

    /// O que foi digitado vai para o anel.
    fn guardar_campos(&mut self) {
        if !matches!(self.cartao, Cartao::Editar(_)) {
            return;
        }
        let (nome, limite) = (self.nome.texto().trim().to_string(), numero(&self.limite.texto()));
        if let Some(m) = self.atual() {
            let antes = m.clone();
            if !nome.is_empty() {
                m.nome = nome.chars().take(24).collect();
            }
            if let Some(l) = limite.filter(|_| m.unidade != Unidade::Porcento) {
                m.limite = l;
            }
            self.mudou |= antes != *self.atual().unwrap();
        }
    }

    pub fn moveu(&mut self, x: i32, y: i32, cfg: &mut Config, area: &Monitor) {
        (self.com_mouse, self.saiu) = (true, None);
        let p = (x as f32 / self.e, y as f32 / self.e);
        self.mouse = Some(p);
        self.sujo = true;
        if self.apertada == Some(M::Trilho) {
            return self.ajustar(((p.0 - self.trilho.x) / self.trilho.w).clamp(0.0, 1.0));
        }
        if let Some(g) = &mut self.pego {
            let d = janela::mouse().1 - g.y;
            g.andou |= d.abs() > 6;
            if g.andou {
                let (e, total, _) = self.onde(cfg, area);
                let sobra = (total - self.altura() - EMENDA * 2.0 - 46.0).max(1.0);
                let c = self.pego.as_ref().map_or(0.0, |g| g.centro);
                cfg.medidores_y = (c + d as f32 / e / sobra).clamp(0.0, 1.0);
                if matches!(self.cartao, Cartao::Uso(_)) {
                    self.fechar();
                }
            }
            return;
        }
        if !self.preso && matches!(self.cartao, Cartao::Nada | Cartao::Uso(_)) {
            if let Some(M::Anel(id)) = self.sob_o_mouse() {
                if self.cartao != Cartao::Uso(id) {
                    self.abrir(Cartao::Uso(id));
                }
            }
        }
    }

    fn sob_o_mouse(&self) -> Option<M> {
        self.mouse.and_then(|p| self.zonas.iter().rev().find(|z| z.r.tem(p))).map(|z| z.acao)
    }

    pub fn saiu(&mut self) {
        (self.mouse, self.saiu, self.sujo) = (None, Some(Instant::now()), true);
    }

    fn ajustar(&mut self, parte: f32) {
        if let Some(m) = self.atual() {
            let v = parte as f64 * m.limite;
            let v = if matches!(m.unidade, Unidade::Porcento | Unidade::Vezes) { v.round() } else { (v * 20.0).round() / 20.0 };
            m.usar(v);
            (self.mudou, self.sujo) = (true, true);
        }
    }

    pub fn baixo(&mut self, cfg: &Config) {
        self.apertada = self.sob_o_mouse();
        match self.apertada {
            Some(M::Trilho) => {
                if let Some(p) = self.mouse {
                    self.ajustar(((p.0 - self.trilho.x) / self.trilho.w).clamp(0.0, 1.0));
                }
            }
            None | Some(M::Anel(_)) => self.pego = Some(Pego { y: janela::mouse().1, centro: cfg.medidores_y, andou: false }),
            _ => {}
        }
        self.sujo = true;
    }

    /// Devolve `true` se os ajustes do Cais mudaram.
    pub fn cima(&mut self, cfg: &mut Config) -> bool {
        self.sujo = true;
        let a = self.apertada.take();
        if self.pego.take().is_some_and(|g| g.andou) {
            return true;
        }
        let Some(a) = a.filter(|a| self.sob_o_mouse() == Some(*a)) else { return false };
        if !matches!(a, M::Fundo | M::Trilho | M::Nome | M::Limite) {
            crate::sons::tocar(crate::sons::Quando::Botao);
        }
        self.agir(a, cfg)
    }

    fn agir(&mut self, a: M, cfg: &mut Config) -> bool {
        let apagava = self.apaga.take();
        match a {
            M::Fundo | M::Trilho => {}
            M::Anel(id) | M::Editar(id) => self.abrir(Cartao::Editar(id)),
            M::Engrenagem if self.cartao == Cartao::Lista => self.fechar(),
            M::Engrenagem | M::Voltar => self.abrir(Cartao::Lista),
            M::Pino => self.preso ^= true,
            M::Fechar => self.fechar(),
            M::Conta(d) => {
                if let Some(m) = self.atual() {
                    let passo = if matches!(m.unidade, Unidade::Porcento | Unidade::Vezes) { 1.0 } else { 0.5 };
                    m.usar(m.usado + d as f64 * passo);
                    self.mudou = true;
                }
            }
            M::Novo => self.abrir(Cartao::Novo),
            M::Modelo(i) => {
                let id = self.criar(i);
                self.mudou = true;
                self.abrir(Cartao::Editar(id));
            }
            M::Cor(c) => {
                if let Some(m) = self.atual() {
                    m.cor = c;
                    self.mudou = true;
                }
            }
            M::Unidade(u) => {
                self.guardar_campos();
                if let Some(m) = self.atual().filter(|m| m.unidade != u) {
                    (m.unidade, m.usado) = (u, 0.0);
                    m.limite = match u {
                        Unidade::Porcento => 100.0,
                        Unidade::Vezes => 50.0,
                        _ => 20.0,
                    };
                    self.mudou = true;
                    self.abrir(self.cartao);
                }
            }
            M::Renova(r) => {
                if let Some(m) = self.atual() {
                    (m.renova, m.desde) = (r, agora());
                    self.mudou = true;
                }
            }
            M::Nome | M::Limite => {
                self.campo = if a == M::Nome { 1 } else { 2 };
                let c = if a == M::Nome { &mut self.nome } else { &mut self.limite };
                (c.ancora, c.cursor) = (0, c.letras.len());
                self.digitou = Instant::now();
            }
            M::Apagar => match (apagava, self.cartao) {
                (Some(_), Cartao::Editar(id)) => {
                    self.itens.retain(|m| m.id != id);
                    (self.mudou, self.cartao) = (true, Cartao::Nada);
                    self.abrir(Cartao::Lista);
                }
                _ => self.apaga = Some(Instant::now()),
            },
            M::Subir => {
                if let Cartao::Editar(id) = self.cartao {
                    if let Some(i) = self.itens.iter().position(|m| m.id == id).filter(|i| *i > 0) {
                        self.itens.swap(i, i - 1);
                        self.mudou = true;
                    }
                }
            }
            M::ChaveColar => {
                let s = campo::colar();
                let s = s.trim();
                if !claude::parece_chave_openai(s) {
                    self.openai = Vivo::Erro("O que está copiado não parece uma chave de administrador (sk-admin-...).".into());
                } else if !claude::guardar_outra(claude::OPENAI, s) {
                    self.openai = Vivo::Erro("O Windows não deixou guardar a chave.".into());
                } else {
                    (self.openai_chave, self.openai, self.perguntou) = (Some(s.into()), Vivo::Nada, None);
                }
            }
            M::ChaveCriar => crate::sistema::abrir("https://platform.openai.com/settings/organization/admin-keys", ""),
            M::ChaveApagar => {
                claude::apagar_outra(claude::OPENAI);
                (self.openai_chave, self.openai) = (None, Vivo::Nada);
            }
            M::Lado(d) => {
                let mudou = cfg.medidores_direita != d;
                cfg.medidores_direita = d;
                return mudou;
            }
            M::Mostra(v) => {
                cfg.medidores_valor = v;
                return true;
            }
            M::Recolhe => {
                cfg.medidores_recolhe ^= true;
                return true;
            }
        }
        if self.mudou {
            self.salvar();
        }
        false
    }

    /// A roda em cima de um anel que se ajusta com a mão.
    pub fn roda(&mut self, passos: f32) {
        if let (Some(M::Anel(_) | M::Trilho | M::Fundo | M::Conta(_)), Cartao::Uso(id)) = (self.sob_o_mouse(), self.cartao) {
            if self.item(id).is_some_and(|m| self.com_a_mao(m)) {
                if let Some(m) = self.atual() {
                    let passo = if matches!(m.unidade, Unidade::Porcento | Unidade::Vezes) { 1.0 } else { 0.5 };
                    m.usar(m.usado + passos.signum() as f64 * passo);
                    (self.mudou, self.sujo) = (true, true);
                }
            }
        }
    }

    pub fn quer_teclado(&self) -> bool {
        self.campo != 0 && matches!(self.cartao, Cartao::Editar(_))
    }

    pub fn letra(&mut self, c: char) {
        let q = if self.campo == 1 { &mut self.nome } else { &mut self.limite };
        if self.campo == 1 || c.is_ascii_digit() || c == ',' || c == '.' {
            q.letra(c);
        }
        (self.digitou, self.sujo) = (Instant::now(), true);
        self.guardar_campos();
    }

    pub fn tecla(&mut self, k: VIRTUAL_KEY) {
        let q = if self.campo == 1 { &mut self.nome } else { &mut self.limite };
        let p = q.tecla(k);
        (self.digitou, self.sujo) = (Instant::now(), true);
        self.guardar_campos();
        if matches!(p, campo::Pedido::Enviar | campo::Pedido::Sair) {
            self.campo = 0;
        }
    }

    pub fn perdeu_teclado(&mut self) {
        (self.campo, self.sujo) = (0, true);
    }

    /// Há um cartão que fecha com um clique em outro lugar.
    pub fn ouve_cliques(&self) -> bool {
        matches!(self.cartao, Cartao::Lista | Cartao::Novo | Cartao::Editar(_))
    }

    pub fn clique_global(&mut self) {
        // o clique dentro do painel chega pela janela dele, e o que está vazio nela deixa passar
        if self.ouve_cliques() && janela::apertando() != Some(self.cam.h) {
            self.fechar();
        }
    }

    pub fn precisa_batida(&self) -> bool {
        self.saiu.is_some() || self.quer_teclado() || self.apaga.is_some()
    }

    pub fn batida(&mut self) {
        if self.saiu.is_some_and(|t| t.elapsed() > SOLTA) && self.pego.is_none() {
            (self.saiu, self.com_mouse, self.sujo) = (None, false, true);
            if matches!(self.cartao, Cartao::Uso(_)) && !self.preso {
                self.fechar();
            }
        }
        if self.apaga.is_some_and(|t| t.elapsed() > Duration::from_secs(4)) {
            (self.apaga, self.sujo) = (None, true);
        }
        self.sujo |= self.quer_teclado();
    }

    // -------------------------------------------------------------- desenho

    /// Largura e altura do cartão.
    fn tamanho(&self) -> (f32, f32) {
        match self.mostra {
            Cartao::Nada => (200.0, 100.0),
            Cartao::Uso(id) => match self.item(id) {
                Some(m) if self.com_a_mao(m) => (230.0, 142.0),
                _ => (230.0, 110.0),
            },
            Cartao::Lista => (276.0, 52.0 + 36.0 * self.itens.len() as f32 + 174.0),
            Cartao::Novo => (276.0, 56.0 + 40.0 * MODELOS.len().div_ceil(2) as f32 + 10.0),
            Cartao::Editar(id) => match self.item(id).map(|m| (m.fonte, m.unidade)) {
                Some((Fonte::OpenAi, _)) => (276.0, 296.0),
                Some((Fonte::Faro, _)) => (276.0, 222.0),
                Some((Fonte::Claude, _)) => (276.0, 240.0),
                Some((_, Unidade::Porcento)) => (276.0, 276.0),
                _ => (276.0, 318.0),
            },
        }
    }

    pub fn quer_quadro(&self) -> bool {
        self.sujo && !self.escondido
    }

    pub fn quadro(&mut self, cfg: &Config, acento: u32, claude: Option<&Arc<Icone>>, tipos: &Tipos, area: &Monitor, dt: f32) -> bool {
        if self.escondido {
            return false;
        }
        self.sujo = false;
        let (e, total, y0) = self.onde(cfg, area);
        self.e = e;
        let h = self.altura();
        let (cw, ch) = self.tamanho();
        let meio = match self.mostra {
            Cartao::Uso(id) => y0 + FOLGA / 2.0 + PASSO * (self.itens.iter().position(|m| m.id == id).unwrap_or(0) as f32 + 0.5),
            _ => y0 + h / 2.0,
        };
        // quase no alto ou quase no pé da coluna, o cartão se alinha com ela
        let perto = |a: f32, b: f32| (a - b).abs() < CANTO + EMENDA;
        let topo = match meio - ch / 2.0 {
            t if perto(t, y0) => y0,
            t if perto(t + ch, y0 + h) => y0 + h - ch,
            t => t,
        };
        let topo = topo.clamp(EMENDA, (total - ch - EMENDA).max(EMENDA));
        if self.abre.v < 0.02 {
            self.topo.saltar(topo);
            self.alt.saltar(ch);
            self.larg.saltar(cw);
        }
        self.topo.ir(topo);
        self.alt.ir(ch);
        self.larg.ir(cw);
        let some = self.coberto && cfg.medidores_recolhe && !self.com_mouse && self.cartao == Cartao::Nada && self.pego.is_none();
        self.recolhe.ir(if some { 1.0 } else { 0.0 });
        self.engrenagem.ir(if self.com_mouse || self.cartao != Cartao::Nada { 1.0 } else { 0.0 });
        let mut mexe = self.abre.passo(dt) | self.topo.passo(dt) | self.alt.passo(dt) | self.larg.passo(dt) | self.recolhe.passo(dt) | self.engrenagem.passo(dt);
        let partes: Vec<(u32, f32)> = self.itens.iter().map(|m| (m.id, self.parte(m).unwrap_or(0.0).clamp(0.0, 1.0))).collect();
        self.aneis.retain(|a| partes.iter().any(|p| p.0 == a.0));
        for (id, v) in partes {
            let k = self.aneis.iter().position(|a| a.0 == id).unwrap_or_else(|| {
                self.aneis.push((id, Suave::nova(0.0, 9.0)));
                self.aneis.len() - 1
            });
            self.aneis[k].1.ir(v);
            mexe |= self.aneis[k].1.passo(dt);
        }

        // a janela vai da beirada da tela até o fim do cartão, e só da altura do que aparece
        let abre = self.abre.v.max(0.0);
        let (c0, c1) = (self.topo.v, self.topo.v + self.alt.v);
        let k = abre.min(1.0);
        let (a0, a1) = (mistura(y0, y0.min(c0), k), mistura(y0 + h, (y0 + h).max(c1), k));
        let larg = COLUNA + self.larg.v.max(cw) * 1.04 + 4.0;
        let fora = self.recolhe.v.clamp(0.0, 1.0) * (COLUNA - FRESTA);
        let (de, ate) = ((a0 - EMENDA - 1.0).max(0.0), (a1 + EMENDA + 46.0).min(total));
        let (lp, ap) = ((((larg - fora) * e).ceil() as i32).max(1), ((ate - de) * e).ceil() as i32);
        let (t, dir) = (area.livre, cfg.medidores_direita);
        let py = t.top + (de * e) as i32;
        let px = if dir { t.right - lp } else { t.left };
        // no lado direito, o que passa da beirada é só cortado; no esquerdo, o desenho começa fora
        let ox = if dir { 0.0 } else { -fora * e };
        let borda = if dir { larg } else { 0.0 };
        let lado = if dir { -1.0 } else { 1.0 };

        let mouse = self.mouse;
        let pisca = self.digitou.elapsed().as_millis() % 1060 < 560;
        let mut cam = std::mem::replace(&mut self.cam, Camada::vazia());
        let mut zonas = vec![];
        let mut trilho = self.trilho;
        cam.quadro(px, py, lp, ap, |m| {
            let mut ui: Ui<M> = Ui::nova(m, e, ox, 0.0, mouse, tipos);
            let preto = cor(0x000000, 1.0);
            let y = |v: f32| v - de;
            let dentro = borda + lado * COLUNA;
            // onde o cartão encosta no alto ou no pé da coluna, o canto dela some
            let raio = |vao: f32| mistura(CANTO, CANTO.min(vao.max(0.0)), k);
            let (r0, r1) = (raio(c0 - a0), raio(a1 - c1));
            // passa um pouco da beirada: a janela tem pixels inteiros, e sobraria um risco
            coluna(&mut ui, dentro, borda - lado * 3.0, (y(a0), y(a1)), (r0, r1), preto);
            emenda(&mut ui, borda, y(a0), lado, -1.0, EMENDA, preto);
            emenda(&mut ui, borda, y(a1), lado, 1.0, EMENDA, preto);

            // o cartão sai de dentro da coluna
            let l = self.larg.v * abre;
            if l > 1.0 {
                let r = if dir { Ret::novo(dentro - l, y(c0), l + CANTO, c1 - c0) } else { Ret::novo(dentro - CANTO, y(c0), l + CANTO, c1 - c0) };
                ui.caixa(r, CANTO.min(l / 2.0), preto);
                let t = |vao: f32| EMENDA.min((vao - CANTO).max(0.0)) * k;
                emenda(&mut ui, dentro, y(c0), lado, -1.0, t(c0 - a0).min(l * 0.6), preto);
                emenda(&mut ui, dentro, y(c1), lado, 1.0, t(a1 - c1).min(l * 0.6), preto);
            }

            // os anéis
            let ax = borda + lado * COLUNA / 2.0;
            if self.itens.is_empty() {
                ui.botao(Ico::Mais, ax, y(y0 + h / 2.0), 21.0, 18.0, M::Novo);
            }
            for (n, m) in self.itens.iter().enumerate() {
                let q = Ret::novo(ax - COLUNA / 2.0, y(y0 + FOLGA / 2.0 + PASSO * n as f32), COLUNA, PASSO);
                let sobre = ui.zona(q, M::Anel(m.id)) || self.cartao == Cartao::Uso(m.id) || self.cartao == Cartao::Editar(m.id);
                let icone = self.icones.iter().find(|i| i.0 == m.id).map(|i| &i.1).or(claude.filter(|_| m.nome.eq_ignore_ascii_case("claude")));
                let v = self.aneis.iter().find(|a| a.0 == m.id).map_or(0.0, |a| a.1.v);
                self.anel(&mut ui, m, q.cx(), q.y + 27.0, v, icone, sobre, cfg.medidores_valor);
            }

            // a engrenagem, solta embaixo
            let g = self.engrenagem.v;
            if g > 0.01 {
                ui.alfa = g;
                ui.clicavel = g > 0.5;
                let (gx, gy) = (ax, y(a1) + EMENDA + 21.0);
                ui.circulo(gx, gy, 18.0, preto);
                ui.botao(Ico::Engrenagem, gx, gy, 18.0, 18.0, M::Engrenagem);
                (ui.alfa, ui.clicavel) = (1.0, true);
            }

            let a = degrau(0.55, 1.0, abre);
            if a > 0.01 {
                let r = Ret::novo(if dir { dentro - self.larg.v } else { dentro }, y(c0), self.larg.v, c1 - c0);
                ui.zona(r, M::Fundo);
                (ui.alfa, ui.clicavel) = (a, self.cartao != Cartao::Nada);
                let recorta = (self.alt.v - ch).abs() > 0.5 || (self.larg.v - cw).abs() > 0.5;
                let mut dentro_do_cartao = |ui: &mut Ui<M>| {
                    (ui.dx, ui.dy) = (r.x, r.y);
                    trilho = self.cartao_por_dentro(ui, cfg, acento, cw, pisca).unwrap_or(trilho);
                    (ui.dx, ui.dy) = (0.0, 0.0);
                };
                match recorta {
                    true => ui.janelinha(r, dentro_do_cartao),
                    false => dentro_do_cartao(&mut ui),
                }
            }
            zonas = std::mem::take(&mut ui.zonas);
        });
        self.cam = cam;
        (self.zonas, self.trilho) = (zonas, trilho);
        if !self.cam.visivel() {
            self.cam.mostrar(true);
        }
        mexe
    }

    #[allow(clippy::too_many_arguments)]
    fn anel(&self, ui: &mut Ui<M>, m: &Medidor, cx: f32, cy: f32, v: f32, icone: Option<&Arc<Icone>>, sobre: bool, em_valor: bool) {
        let parte = self.parte(m);
        ui.arco(cx, cy, 19.0, 0.0, 1.0, 4.4, branco(if sobre { 0.24 } else { 0.17 }));
        if v > 0.004 {
            ui.arco(cx, cy, 19.0, 0.0, v, 4.4, cor(m.cor, 1.0));
        }
        match icone {
            Some(i) => ui.imagem(i.para(22.0 * ui.e), Ret::novo(cx - 11.0, cy - 11.0, 22.0, 22.0), 0.0),
            None => {
                let letra = |n: &str| n.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                let mut l = letra(&m.nome);
                // "Claude" e "ChatGPT" não podem ser os dois um "C"
                let igual = self.itens.iter().any(|o| o.id != m.id && letra(&o.nome) == l);
                l.extend(m.nome.chars().nth(1).filter(|c| igual && c.is_alphanumeric()));
                ui.texto_meio(&l, cx, cy, if igual { 13.5 } else { 15.0 }, FORTE, branco(0.96), 30.0);
            }
        }
        let (t, c) = match parte {
            Some(p) => (if em_valor { valor(m.unidade, self.usado(m).unwrap_or(0.0)) } else { format!("{:.0}%", p * 100.0) }, if p >= 0.9 { cor(VERMELHO, 1.0) } else { branco(0.94) }),
            None => ("--".into(), branco(0.45)),
        };
        // "US$ 12,50" precisa de letras menores para caber na coluna
        let tam = (12.5 * (COLUNA - 8.0) / ui.tipos.larg(&t, 12.5, MEDIO)).clamp(9.5, 12.5);
        ui.texto_meio(&t, cx, cy + 32.0, tam, MEDIO, c, COLUNA - 4.0);
    }

    /// Desenha o cartão aberto. Devolve onde ficou o trilho de ajustar, na janela, se há um.
    fn cartao_por_dentro(&self, ui: &mut Ui<M>, cfg: &Config, acento: u32, w: f32, pisca: bool) -> Option<Ret> {
        let titulo = |ui: &mut Ui<M>, t: &str| {
            ui.botao(Ico::SetaEsq, 24.0, 27.0, 13.0, 13.0, M::Voltar);
            ui.texto(t, 44.0, 27.0, 15.0, FORTE, branco(1.0), w - 90.0);
        };
        match self.mostra {
            Cartao::Nada => {}
            Cartao::Uso(id) => {
                let m = self.item(id)?;
                ui.texto(&m.nome, 18.0, 24.0, 14.5, FORTE, branco(1.0), w - 60.0);
                let q = Ret::novo(w - 37.0, 11.0, 26.0, 26.0);
                let s = ui.zona(q, M::Pino);
                ui.icone(Ico::Alfinete, q.cx(), q.cy(), 14.0, if self.preso { cor(m.cor, 1.0) } else { branco(if s { 0.9 } else { 0.35 }) });
                let vivo = self.vivo(m);
                if let Vivo::Falta(_) | Vivo::Erro(_) = vivo {
                    let t = match &vivo {
                        Vivo::Falta(t) => *t,
                        Vivo::Erro(t) => t.as_str(),
                        _ => "",
                    };
                    for (i, l) in ui.tipos.quebrar(t, 12.5, NORMAL, w - 36.0, 3).iter().enumerate() {
                        ui.texto(l, 18.0, 50.0 + 17.0 * i as f32, 12.5, NORMAL, branco(0.66), w - 36.0);
                    }
                    return None;
                }
                let u = self.usado(m).unwrap_or(0.0);
                let meio = 18.0 + (w - 36.0) / 2.0;
                let gasto = matches!(m.unidade, Unidade::Dolar | Unidade::Real);
                for (x, v, t) in [(18.0, u, if gasto { "Gasto" } else { "Usado" }), (meio, (m.limite - u).max(0.0), "Falta")] {
                    let v = valor(m.unidade, v);
                    let tam = if ui.tipos.larg(&v, 21.0, MEDIO) > (w - 44.0) / 2.0 { 16.0 } else { 21.0 };
                    ui.texto(&v, x, 53.0, tam, MEDIO, branco(1.0), (w - 40.0) / 2.0);
                    ui.texto(t, x, 73.0, 12.0, NORMAL, branco(0.55), 90.0);
                }
                let falta = match vivo {
                    Vivo::Tem(_, Some(f)) => Some(f),
                    Vivo::Tem(..) => volta(Renova::Mes, agora()).map(|v| v - agora()),
                    _ if m.usado > 0.0 => volta(m.renova, m.desde).map(|v| v - agora()),
                    _ => None,
                };
                let rodape = falta.map_or(String::new(), daqui_a);
                if !self.com_a_mao(m) {
                    ui.texto(&rodape, 18.0, 93.0, 11.5, NORMAL, branco(0.40), w - 36.0);
                    return None;
                }
                let r = Ret::novo(46.0, 95.0, w - 92.0, 6.0);
                ui.botao(Ico::Menos, 26.0, 98.0, 11.0, 12.0, M::Conta(-1));
                ui.botao(Ico::Mais, w - 26.0, 98.0, 11.0, 12.0, M::Conta(1));
                ui.linha_tempo(r, (u / m.limite) as f32, Some(M::Trilho));
                let t = if rodape.is_empty() { "Arraste para dizer quanto usou".to_string() } else { rodape };
                ui.texto(&t, 18.0, 123.0, 11.5, NORMAL, branco(0.40), w - 36.0);
                // o meio da janela é o que o mouse conta
                return Some(Ret::novo(r.x + ui.dx, r.y + ui.dy, r.w, r.h));
            }
            Cartao::Lista => {
                ui.texto("Medidores", 18.0, 27.0, 15.5, FORTE, branco(1.0), 160.0);
                ui.botao(Ico::Mais, w - 54.0, 27.0, 14.0, 14.0, M::Novo);
                ui.botao(Ico::Fechar, w - 24.0, 27.0, 14.0, 12.0, M::Fechar);
                let mut y = 50.0;
                for m in &self.itens {
                    let r = Ret::novo(8.0, y, w - 16.0, 36.0);
                    if ui.zona(r, M::Editar(m.id)) {
                        ui.caixa(r, 12.0, branco(0.08));
                    }
                    ui.circulo(24.0, r.cy(), 5.0, cor(m.cor, 1.0));
                    ui.texto(&m.nome, 38.0, r.cy(), 13.5, MEDIO, branco(0.96), 120.0);
                    let t = match (self.usado(m), m.unidade) {
                        (None, _) => "--".into(),
                        (Some(u), Unidade::Porcento) => valor(m.unidade, u),
                        (Some(u), q) => format!("{} de {}", valor(q, u), valor(q, m.limite).trim_start_matches("US$ ").trim_start_matches("R$ ")),
                    };
                    ui.texto_dir(&t, w - 34.0, r.cy(), 12.0, NORMAL, branco(0.55), 130.0);
                    ui.icone(Ico::SetaDir, w - 23.0, r.cy(), 10.0, branco(0.4));
                    y += 36.0;
                }
                y += 12.0;
                escolha(ui, Ret::novo(18.0, y, w - 36.0, 30.0), &[(M::Lado(false), "Na esquerda", !cfg.medidores_direita), (M::Lado(true), "Na direita", cfg.medidores_direita)]);
                y += 38.0;
                escolha(ui, Ret::novo(18.0, y, w - 36.0, 30.0), &[(M::Mostra(true), "Valor gasto", cfg.medidores_valor), (M::Mostra(false), "Porcentagem", !cfg.medidores_valor)]);
                let r = Ret::novo(8.0, y + 40.0, w - 16.0, 40.0);
                if ui.zona(r, M::Recolhe) {
                    ui.caixa(r, 12.0, branco(0.07));
                }
                ui.texto("Recolher sob janelas", 18.0, r.cy(), 13.0, MEDIO, branco(0.96), 170.0);
                ui.chave(w - 18.0, r.cy(), if cfg.medidores_recolhe { 1.0 } else { 0.0 }, acento);
                ui.texto("Arraste a coluna para subir ou descer", 18.0, y + 98.0, 11.5, NORMAL, branco(0.40), w - 36.0);
            }
            Cartao::Novo => {
                titulo(ui, "Novo anel");
                let l = (w - 44.0) / 2.0;
                for (i, (nome, c, ..)) in MODELOS.iter().enumerate() {
                    let r = Ret::novo(18.0 + (l + 8.0) * (i % 2) as f32, 52.0 + 40.0 * (i / 2) as f32, l, 34.0);
                    let s = ui.zona(r, M::Modelo(i));
                    ui.caixa(r, 17.0, branco(if s { 0.20 } else { 0.11 }));
                    ui.circulo(r.x + 17.0, r.cy(), 5.0, cor(*c, 1.0));
                    ui.texto(nome, r.x + 30.0, r.cy(), 13.0, MEDIO, branco(0.96), l - 36.0);
                }
            }
            Cartao::Editar(id) => {
                let m = self.item(id)?;
                titulo(ui, &m.nome);
                ui.botao(Ico::Fechar, w - 24.0, 27.0, 14.0, 12.0, M::Fechar);
                let caixa = |ui: &mut Ui<M>, r: Ret, foco: bool| {
                    ui.caixa(r, 11.0, branco(0.10));
                    if foco {
                        ui.contorno(r, 11.0, 1.5, cor(acento, 0.9));
                    }
                };
                let r = Ret::novo(18.0, 50.0, w - 36.0, 34.0);
                caixa(ui, r, self.campo == 1);
                ui.campo(Ret::novo(r.x + 12.0, r.y, r.w - 24.0, r.h), &self.nome, "Nome", 13.5, (self.campo == 1).then_some(pisca), acento, M::Nome);
                let vao = (w - 36.0 - 24.0) / (CORES.len() - 1) as f32;
                for (i, c) in CORES.iter().enumerate() {
                    let (cx, cy) = (30.0 + vao * i as f32, 104.0);
                    let s = ui.zona(Ret::novo(cx - 14.0, cy - 14.0, 28.0, 28.0), M::Cor(*c));
                    ui.circulo(cx, cy, if s { 10.5 } else { 9.0 }, cor(*c, 1.0));
                    if m.cor == *c {
                        ui.arco(cx, cy, 12.5, 0.0, 1.0, 1.8, branco(0.95));
                    }
                }
                let mut y = 126.0;
                let limite = |ui: &mut Ui<M>, y: f32| {
                    let u = if matches!(m.unidade, Unidade::Dolar | Unidade::Real) { nome_de(&UNIDADES, m.unidade) } else { "" };
                    ui.texto("Limite", 18.0, y + 17.0, 13.0, MEDIO, branco(0.96), 90.0);
                    let r = Ret::novo(w - 18.0 - 124.0, y, 124.0, 34.0);
                    caixa(ui, r, self.campo == 2);
                    let x = if u.is_empty() { r.x + 12.0 } else { r.x + 12.0 + ui.texto(u, r.x + 12.0, r.cy(), 13.0, NORMAL, branco(0.5), 40.0) + 6.0 };
                    ui.campo(Ret::novo(x, r.y, r.x + r.w - 10.0 - x, r.h), &self.limite, "0", 13.5, (self.campo == 2).then_some(pisca), acento, M::Limite);
                };
                match m.fonte {
                    Fonte::Faro => limite(ui, y),
                    Fonte::OpenAi => {
                        limite(ui, y);
                        y += 44.0;
                        let (t, tem) = match (&self.openai_chave, &self.openai) {
                            (_, Vivo::Erro(e)) => (e.clone(), self.openai_chave.is_some()),
                            (Some(c), _) => (format!("Chave guardada, criptografada. Termina em {}", &c[c.len() - 4..]), true),
                            _ => ("Usa uma chave de administrador, guardada só neste PC.".into(), false),
                        };
                        for (i, l) in ui.tipos.quebrar(&t, 11.5, NORMAL, w - 36.0, 2).iter().enumerate() {
                            ui.texto(l, 18.0, y + 6.0 + 15.0 * i as f32, 11.5, NORMAL, branco(0.5), w - 36.0);
                        }
                        let l = (w - 44.0) / 2.0;
                        let (a, b) = (Ret::novo(18.0, y + 32.0, l, 28.0), Ret::novo(26.0 + l, y + 32.0, l, 28.0));
                        botao(ui, a, if tem { "Colar outra" } else { "Colar chave" }, (!tem).then_some(acento), M::ChaveColar);
                        match tem {
                            true => botao(ui, b, "Apagar chave", None, M::ChaveApagar),
                            false => botao(ui, b, "Criar chave", None, M::ChaveCriar),
                        }
                    }
                    Fonte::Claude => {
                        ui.texto("Qual limite", 18.0, y + 8.0, 13.0, MEDIO, branco(0.96), 160.0);
                        let o = [(M::Renova(Renova::Horas5), "5 horas", m.renova == Renova::Horas5), (M::Renova(Renova::Semana), "Semana", m.renova != Renova::Horas5)];
                        escolha(ui, Ret::novo(18.0, y + 22.0, w - 36.0, 30.0), &o);
                    }
                    Fonte::Mao => {
                        let o = UNIDADES.map(|(u, n)| (M::Unidade(u), if u == Unidade::Vezes { "Vezes" } else { n }, m.unidade == u));
                        escolha(ui, Ret::novo(18.0, y, w - 36.0, 30.0), &o);
                        y += 40.0;
                        if m.unidade != Unidade::Porcento {
                            limite(ui, y);
                            y += 42.0;
                        }
                        let nome = |r: Renova| match r {
                            Renova::Horas5 => "5 h",
                            Renova::Dia => "Dia",
                            Renova::Semana => "Sem.",
                            Renova::Mes => "Mês",
                            Renova::Nunca => "Nunca",
                        };
                        ui.texto("Volta a zero a cada", 18.0, y + 2.0, 12.0, NORMAL, branco(0.55), 160.0);
                        escolha(ui, Ret::novo(18.0, y + 14.0, w - 36.0, 30.0), &RENOVAS.map(|(r, _)| (M::Renova(r), nome(r), m.renova == r)));
                    }
                }
                let h = self.tamanho().1;
                let l = (w - 44.0) / 2.0;
                let sobe = self.itens.first().is_some_and(|p| p.id != id);
                if sobe {
                    botao(ui, Ret::novo(18.0, h - 42.0, l, 28.0), "Subir", None, M::Subir);
                }
                let r = Ret::novo(w - 18.0 - l, h - 42.0, l, 28.0);
                let s = ui.zona(r, M::Apagar);
                let certeza = self.apaga.is_some();
                ui.caixa(r, 14.0, cor(VERMELHO, if certeza { 0.95 } else if s { 0.34 } else { 0.20 }));
                ui.texto_meio(if certeza { "Apagar mesmo?" } else { "Apagar" }, r.cx(), r.cy(), 12.5, MEDIO, if certeza { branco(1.0) } else { cor(0xFF8A80, 1.0) }, l);
            }
        }
        None
    }

    pub fn dono(&self, h: HWND) -> bool {
        self.cam.h == h
    }

    /// Para os testes de desenho: um cartão aberto, com números.
    #[cfg(feature = "demo")]
    pub fn fingir(&mut self, n: usize) {
        for (m, v) in self.itens.iter_mut().zip([73.0, 21.0, 52.0, 0.0, 0.0]) {
            m.usado = v;
        }
        self.faro = (mes_de(agora()), 2.6);
        self.com_mouse = n > 0;
        match n {
            0 => self.fechar(),
            1 => self.abrir(Cartao::Uso(3)),
            2 => self.abrir(Cartao::Uso(4)),
            3 => self.abrir(Cartao::Uso(5)),
            4 => self.abrir(Cartao::Lista),
            5 => self.abrir(Cartao::Novo),
            6 => self.abrir(Cartao::Editar(2)),
            7 => {
                self.abrir(Cartao::Editar(2));
                if let Some(m) = self.atual() {
                    (m.unidade, m.limite) = (Unidade::Real, 100.0);
                }
                self.abrir(Cartao::Editar(2));
            }
            8 => self.abrir(Cartao::Editar(5)),
            9 => self.abrir(Cartao::Editar(1)),
            10 => self.abrir(Cartao::Editar(4)),
            _ => {
                self.fechar();
                (self.com_mouse, self.coberto) = (false, true);
            }
        }
    }
}

impl Medidor {
    fn usar(&mut self, v: f64) {
        let v = v.clamp(0.0, self.limite);
        // o período começa quando a conta sai do zero
        if self.usado == 0.0 || self.renova != Renova::Horas5 {
            self.desde = agora();
        }
        self.usado = v;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn um_medidor_vai_e_volta() {
        let m = Medidor { id: 7, nome: "Minha IA".into(), cor: 0x34E0A1, fonte: Fonte::Mao, unidade: Unidade::Real, renova: Renova::Semana, usado: 12.5, limite: 100.0, desde: 1_798_000_000 };
        assert_eq!(Medidor::ler(&m.texto()), Some(m.clone()));
        let com_barra = Medidor { nome: "a|b".into(), ..m };
        assert_eq!(Medidor::ler(&com_barra.texto()).unwrap().nome, "a b");
        assert_eq!(Medidor::ler("1|2|3"), None);
    }

    #[test]
    fn os_dias_batem() {
        assert_eq!(dias(1970, 1, 1), 0);
        assert_eq!(dias(2000, 3, 1), 11_017);
        for d in [0, 59, 11_016, 20_817, 20_818, 20_819] {
            let (a, m) = ano_mes(d);
            assert!(dias(a, m, 1) <= d && d < dias(a, m, 1) + 31, "{d}: {a}-{m}");
        }
        assert_eq!(ano_mes(dias(2026, 12, 31)), (2026, 12));
        assert_eq!(ano_mes(dias(2027, 1, 1)), (2027, 1));
        assert_eq!(ano_mes(dias(2028, 2, 29)), (2028, 2));
    }

    #[test]
    fn o_limite_volta_na_hora_certa() {
        // quarta-feira, 30 de dezembro de 2026, ao meio-dia
        let t = dias(2026, 12, 30) * DIA + DIA / 2;
        assert_eq!(volta(Renova::Dia, t), Some(dias(2026, 12, 31) * DIA));
        assert_eq!(volta(Renova::Semana, t), Some(dias(2027, 1, 4) * DIA));
        assert_eq!(volta(Renova::Semana, dias(2027, 1, 4) * DIA), Some(dias(2027, 1, 11) * DIA));
        assert_eq!(volta(Renova::Mes, t), Some(dias(2027, 1, 1) * DIA));
        assert_eq!(volta(Renova::Horas5, t), Some(t + 18_000));
        assert_eq!(volta(Renova::Nunca, t), None);
    }

    #[test]
    fn le_o_que_o_claude_code_contou() {
        let s = "5h 23.5 2000\nsemana 41.2 9000\n";
        assert_eq!(do_claude_code(s, Renova::Horas5, 1000), Some((23.5, 1000)));
        assert_eq!(do_claude_code(s, Renova::Semana, 1000), Some((41.2, 8000)));
        assert_eq!(do_claude_code(s, Renova::Horas5, 2000), None);
        assert_eq!(do_claude_code("", Renova::Horas5, 0), None);
    }

    #[test]
    fn dinheiro_e_numeros() {
        assert_eq!(valor(Unidade::Dolar, 2.6), "US$ 2,60");
        assert_eq!(valor(Unidade::Porcento, 72.6), "73%");
        assert_eq!(numero(" 12,5 "), Some(12.5));
        assert_eq!(numero("0"), None);
        assert_eq!(numero("abc"), None);
    }
}
