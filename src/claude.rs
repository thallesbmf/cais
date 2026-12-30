//! Conversa com o Claude pela API da Anthropic, usando a chave da própria pessoa. É a única parte do
//! Cais que fala com a internet, e só quando alguém pergunta alguma coisa. Com uma chave da OpenAI
//! nos medidores, ela também pergunta quanto foi gasto lá neste mês.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::*;

use crate::json::{obj, J};
use crate::trabalho::{Avisa, Nova};

pub const MODELO: &str = "claude-haiku-5-5";
pub const ONDE_CRIAR: &str = "https://platform.claude.com/settings/keys";
const VERSAO: &str = "2026-10-21";
/// Quantas vezes ele pode usar ferramentas em uma mesma resposta.
const VOLTAS: usize = 8;
/// Depois de tanto tempo parado, a próxima pergunta começa uma conversa nova.
const ESQUECE: Duration = Duration::from_secs(30 * 60);
/// Mensagens guardadas; as mais antigas saem para a conversa não ficar cara.
const LEMBRA: usize = 24;

// ------------------------------------------------------------------ a chave

fn arquivo_da_chave() -> PathBuf {
    crate::registro::pasta().join("chave.bin")
}

/// A chave que lê os gastos da OpenAI.
pub const OPENAI: &str = "chave-openai.bin";

pub fn parece_chave_openai(s: &str) -> bool {
    s.starts_with("sk-") && !s.starts_with("sk-ant-") && (30..400).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_graphic())
}

pub fn guardar_outra(arquivo: &str, s: &str) -> bool {
    cofre(s.as_bytes(), true).is_some_and(|v| std::fs::write(crate::registro::pasta().join(arquivo), v).is_ok())
}

pub fn ler_outra(arquivo: &str) -> Option<String> {
    let v = cofre(&std::fs::read(crate::registro::pasta().join(arquivo)).ok()?, false)?;
    String::from_utf8(v).ok().filter(|s| parece_chave_openai(s))
}

pub fn apagar_outra(arquivo: &str) {
    let _ = std::fs::remove_file(crate::registro::pasta().join(arquivo));
}

/// Cifra ou decifra com a conta do Windows: em outro computador ou em outra conta, não abre.
fn cofre(dados: &[u8], guardar: bool) -> Option<Vec<u8>> {
    unsafe {
        let d = CRYPT_INTEGER_BLOB { cbData: dados.len() as u32, pbData: dados.as_ptr() as *mut _ };
        let mut r = CRYPT_INTEGER_BLOB::default();
        match guardar {
            true => CryptProtectData(&d, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut r),
            false => CryptUnprotectData(&d, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut r),
        }
        .ok()?;
        let v = std::slice::from_raw_parts(r.pbData, r.cbData as usize).to_vec();
        std::ptr::write_bytes(r.pbData, 0, r.cbData as usize);
        LocalFree(Some(HLOCAL(r.pbData as *mut _)));
        Some(v)
    }
}

/// Uma chave da Anthropic tem esta cara.
pub fn parece_chave(s: &str) -> bool {
    s.starts_with("sk-ant-") && (30..300).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_graphic())
}

pub fn guardar_chave(s: &str) -> bool {
    cofre(s.as_bytes(), true).is_some_and(|v| std::fs::write(arquivo_da_chave(), v).is_ok())
}

pub fn ler_chave() -> Option<String> {
    #[cfg(feature = "demo")]
    if let Ok(c) = std::env::var("CAIS_CHAVE") {
        return Some(c);
    }
    let v = cofre(&std::fs::read(arquivo_da_chave()).ok()?, false)?;
    String::from_utf8(v).ok().filter(|s| parece_chave(s))
}

pub fn apagar_chave() {
    let _ = std::fs::remove_file(arquivo_da_chave());
}

/// O fim da chave, para a pessoa saber qual está guardada.
pub fn fim_da_chave() -> Option<String> {
    ler_chave().map(|s| s[s.len() - 4..].to_string())
}

// ------------------------------------------------------------------ a internet

struct Alca(*mut core::ffi::c_void);

impl Alca {
    fn nova(p: *mut core::ffi::c_void) -> Result<Alca> {
        if p.is_null() {
            return Err(Error::from_win32());
        }
        Ok(Alca(p))
    }
}

impl Drop for Alca {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// Para onde vão os pedidos. Os testes usam um servidor de mentira nesta máquina.
#[derive(Clone)]
struct Lugar {
    host: String,
    porta: u16,
    seguro: bool,
}

fn anthropic() -> Lugar {
    // só na versão de teste, que nunca é publicada
    #[cfg(feature = "demo")]
    if let Some((h, p)) = std::env::var("CAIS_SERVIDOR").ok().as_deref().and_then(|s| s.split_once(':')) {
        return Lugar { host: h.into(), porta: p.parse().unwrap_or(0), seguro: false };
    }
    Lugar { host: "api.anthropic.com".into(), porta: 443, seguro: true }
}

/// Uma pergunta ao Claude.
fn mandar(l: &Lugar, chave: &str, corpo: &str, chegou: impl FnMut(u32, &[u8]) -> bool) -> Result<u32> {
    let cab = format!("content-type: application/json\r\nanthropic-version: {VERSAO}\r\nx-api-key: {chave}\r\n");
    pedir(l, w!("POST"), "/v1/messages", &cab, corpo, chegou)
}

/// Manda o pedido e entrega a resposta aos pedaços, conforme ela chega. `chegou` devolve `false` para
/// parar. O resultado é o código da resposta.
fn pedir(l: &Lugar, modo_http: PCWSTR, caminho: &str, cab: &str, corpo: &str, mut chegou: impl FnMut(u32, &[u8]) -> bool) -> Result<u32> {
    unsafe {
        let s = Alca::nova(WinHttpOpen(w!("Cais"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(s.0, 10_000, 10_000, 30_000, 60_000)?;
        let c = Alca::nova(WinHttpConnect(s.0, &HSTRING::from(&l.host), l.porta, 0))?;
        let modo = if l.seguro { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let r = Alca::nova(WinHttpOpenRequest(c.0, modo_http, &HSTRING::from(caminho), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), modo))?;
        // a chave não acompanha um desvio para outro endereço
        let nunca = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&nunca))?;
        let cab: Vec<u16> = cab.encode_utf16().collect();
        let dados = (!corpo.is_empty()).then_some(corpo.as_ptr() as *const _);
        WinHttpSendRequest(r.0, Some(&cab), dados, corpo.len() as u32, corpo.len() as u32, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut codigo, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut codigo as *mut u32 as *mut _),
            &mut n,
            std::ptr::null_mut(),
        )?;
        let mut b = vec![0u8; 16 * 1024];
        loop {
            let (mut ha, mut lidos) = (0, 0);
            WinHttpQueryDataAvailable(r.0, &mut ha)?;
            if ha == 0 {
                return Ok(codigo);
            }
            WinHttpReadData(r.0, b.as_mut_ptr() as *mut _, ha.min(b.len() as u32), &mut lidos)?;
            if lidos == 0 || !chegou(codigo, &b[..lidos as usize]) {
                return Ok(codigo);
            }
        }
    }
}

// ------------------------------------------------------------------ quanto custou

/// Dólares por milhão de tokens do Haiku: entrada, guardar no cache, ler do cache e saída. Uma
/// pergunta com mais de 100 mil tokens paga a segunda tabela.
const PRECOS: [[f64; 4]; 2] = [[0.10, 0.125, 0.01, 0.50], [0.50, 0.625, 0.05, 2.50]];

/// Os tokens de uma resposta, na ordem de `PRECOS`.
fn custo(u: &[f64; 4]) -> f64 {
    let p = PRECOS[(u[0] + u[1] + u[2] > 100_000.0) as usize];
    u.iter().zip(p).map(|(u, p)| u * p).sum::<f64>() / 1e6
}

/// Soma uma página de gastos da OpenAI. Devolve também a próxima, se há.
fn somar_gastos(j: &J) -> (f64, Option<String>) {
    let lista = |j: &J| if let J::Lista(v) = j { v.clone() } else { vec![] };
    let mut total = 0.0;
    for dia in lista(j.em("data")) {
        for r in lista(dia.em("results")) {
            let v = r.em("amount").em("value").clone();
            total += v.n().or_else(|| v.t().parse().ok()).unwrap_or(0.0);
        }
    }
    let proxima = Some(j.em("next_page").t().to_string()).filter(|p| !p.is_empty() && j.em("has_more").b() == Some(true));
    (total, proxima)
}

/// Quanto a conta da OpenAI gastou neste mês, em dólares. Pode demorar: roda em um fio à parte.
pub fn gasto_da_openai(chave: &str, desde: i64) -> std::result::Result<f64, String> {
    let l = Lugar { host: "api.openai.com".into(), porta: 443, seguro: true };
    let (mut total, mut pagina) = (0.0, None::<String>);
    for _ in 0..12 {
        let mut c = format!("/v1/organization/costs?start_time={desde}&bucket_width=1d&limit=31");
        if let Some(p) = &pagina {
            c += &format!("&page={p}");
        }
        let mut b = vec![];
        let r = pedir(&l, w!("GET"), &c, &format!("authorization: Bearer {chave}\r\n"), "", |_, p| {
            b.extend_from_slice(p);
            b.len() < 4 << 20
        });
        let codigo = r.map_err(|_| "Sem resposta da internet.".to_string())?;
        match codigo {
            200 => {}
            401 | 403 => return Err("A OpenAI não aceitou a chave. Precisa ser uma de administrador, com leitura de uso.".into()),
            429 => return Err("A OpenAI pediu para esperar. O Cais tenta de novo sozinho.".into()),
            _ => return Err(format!("A OpenAI não respondeu direito ({codigo}).")),
        }
        let j = J::ler(&String::from_utf8_lossy(&b)).ok_or("Não entendi a resposta da OpenAI.")?;
        let (t, p) = somar_gastos(&j);
        total += t;
        pagina = p;
        if pagina.is_none() {
            break;
        }
    }
    Ok(total)
}

// ------------------------------------------------------------------ a resposta, pedaço por pedaço

/// Junta os pedaços de uma resposta.
#[derive(Default)]
struct Junta {
    /// O que chegou e ainda não fechou uma linha.
    sobra: Vec<u8>,
    blocos: Vec<J>,
    /// O texto que o bloco de agora está recebendo.
    texto: String,
    selo: String,
    motivo: String,
    erro: Option<J>,
    /// Tokens, na ordem de `PRECOS`.
    uso: [f64; 4],
}

impl Junta {
    /// Devolve o texto novo que apareceu para a pessoa.
    fn chegou(&mut self, b: &[u8]) -> String {
        self.sobra.extend_from_slice(b);
        let mut novo = String::new();
        while let Some(i) = self.sobra.iter().position(|c| *c == b'\n') {
            let linha: Vec<u8> = self.sobra.drain(..=i).collect();
            let linha = String::from_utf8_lossy(&linha);
            if let Some(j) = linha.strip_prefix("data:").and_then(|l| J::ler(l.trim())) {
                self.evento(&j, &mut novo);
            }
        }
        novo
    }

    fn evento(&mut self, j: &J, novo: &mut String) {
        // a conta da entrada vem no começo, e a da saída cresce até o fim
        let u = if j.em("type").t() == "message_start" { j.em("message").em("usage") } else { j.em("usage") };
        for (v, k) in self.uso.iter_mut().zip(["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"]) {
            *v = u.em(k).n().unwrap_or(*v);
        }
        match j.em("type").t() {
            "content_block_start" => {
                self.blocos.push(j.em("content_block").clone());
                self.texto.clear();
                self.selo.clear();
            }
            "content_block_delta" => {
                let d = j.em("delta");
                match d.em("type").t() {
                    "text_delta" => {
                        self.texto += d.em("text").t();
                        *novo += d.em("text").t();
                    }
                    "input_json_delta" => self.texto += d.em("partial_json").t(),
                    "thinking_delta" => self.texto += d.em("thinking").t(),
                    "signature_delta" => self.selo += d.em("signature").t(),
                    _ => {}
                }
            }
            "content_block_stop" => {
                let (texto, selo) = (std::mem::take(&mut self.texto), std::mem::take(&mut self.selo));
                let Some(b) = self.blocos.last_mut() else { return };
                match b.em("type").t() {
                    "text" => b.por("text", texto.into()),
                    "tool_use" => b.por("input", J::ler(&texto).unwrap_or(J::Obj(vec![]))),
                    "thinking" => {
                        b.por("thinking", texto.into());
                        b.por("signature", selo.into());
                    }
                    _ => {}
                }
            }
            "message_delta" => self.motivo = j.em("delta").em("stop_reason").t().into(),
            "error" => self.erro = Some(j.clone()),
            _ => {}
        }
    }
}

/// O que deu errado, em palavras de gente.
fn explicar(codigo: u32, j: &J) -> String {
    let (tipo, m) = (j.em("error").em("type").t(), j.em("error").em("message").t());
    crate::registro::detalhar(|| format!("claude: {codigo} {tipo}"));
    let sem_credito = m.contains("credit") || m.contains("billing");
    match (codigo, tipo) {
        (401, _) | (_, "authentication_error") => "A chave não foi aceita. Confira em Ajustes › IA.".into(),
        (402, _) | (_, "billing_error") => "Sem crédito na conta da Anthropic. Dá para colocar no site, em Billing.".into(),
        (400, _) if sem_credito => "Sem crédito na conta da Anthropic. Dá para colocar no site, em Billing.".into(),
        (403, _) => "Esta chave não tem permissão para usar o Haiku.".into(),
        (429, _) => "Muitos pedidos seguidos, ou o limite da conta acabou. Tente daqui a pouco.".into(),
        (500.., _) | (_, "overloaded_error" | "api_error") => "O Claude está ocupado agora. Tente de novo em um instante.".into(),
        _ => {
            crate::log!("claude: {codigo} {tipo} {m}");
            format!("Não deu certo ({codigo}).")
        }
    }
}

// ------------------------------------------------------------------ a conversa

/// O que a ilha pede.
pub enum Pedido {
    /// `vez` numera as perguntas: o que chegar de uma que já foi interrompida não vale mais.
    Perguntar { vez: u32, texto: String, sistema: String },
    /// O que uma ferramenta devolveu. A imagem é um JPEG, quando ela mostra algo.
    Resultado { id: String, texto: String, erro: bool, imagem: Option<Vec<u8>> },
    /// A pessoa mandou parar: tira o fio da espera por uma ferramenta.
    Acordar,
    Esquecer,
}

/// O que a ilha recebe.
#[derive(Debug)]
pub enum Passo {
    Texto(String),
    Usar { id: String, nome: String, args: J },
    Fim,
    Erro(String),
    /// Uma ida e volta custou isto, em dólares.
    Gasto(f64),
}

pub struct Linha {
    tx: Sender<Pedido>,
    parar: Arc<AtomicBool>,
    vez: std::cell::Cell<u32>,
}

impl Linha {
    pub fn mandar(&self, p: Pedido) {
        let _ = self.tx.send(p);
    }
    /// Para quem responde de outro fio.
    pub fn recado(&self) -> Sender<Pedido> {
        self.tx.clone()
    }
    pub fn perguntar(&self, texto: String, sistema: String) {
        self.vez.set(self.vez.get() + 1);
        self.mandar(Pedido::Perguntar { vez: self.vez.get(), texto, sistema });
    }
    pub fn vez(&self) -> u32 {
        self.vez.get()
    }
    pub fn parar(&self) {
        self.vez.set(self.vez.get() + 1);
        self.parar.store(true, Ordering::SeqCst);
        self.mandar(Pedido::Acordar);
    }
}

fn mensagem(quem: &str, conteudo: Vec<J>) -> J {
    obj([("role", quem.into()), ("content", conteudo.into())])
}

/// Depois de respondida, a pergunta deixa só o que foi dito: os pensamentos valem apenas dentro da
/// resposta em que nasceram, e a foto da tela não precisa ir de novo.
fn arrumar(v: &mut [J]) {
    for m in v {
        let J::Obj(m) = m else { continue };
        for (_, c) in m.iter_mut().filter(|c| c.0 == "content") {
            let J::Lista(c) = c else { continue };
            c.retain(|b| !matches!(b.em("type").t(), "thinking" | "redacted_thinking"));
            for b in c.iter_mut().filter(|b| b.em("type").t() == "tool_result") {
                if let J::Lista(mut partes) = b.em("content").clone() {
                    partes.retain(|p| p.em("type").t() != "image");
                    b.por("content", J::Lista(partes));
                }
            }
        }
    }
}

/// Tira as mensagens mais antigas, sempre até o começo de uma pergunta: uma ferramenta não pode
/// ficar sem a resposta dela.
fn podar(v: &mut Vec<J>) {
    while v.len() > LEMBRA {
        let e_pergunta = |m: &J| m.em("role").t() == "user" && matches!(m.em("content"), J::Lista(c) if c.first().is_some_and(|b| b.em("type").t() == "text"));
        match v.iter().skip(1).position(e_pergunta) {
            Some(i) => _ = v.drain(..=i),
            None => return,
        }
    }
}

fn base64(b: &[u8]) -> String {
    const L: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { L[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

struct Fio {
    lugar: Lugar,
    ferramentas: J,
    conversa: Vec<J>,
    rx: Receiver<Pedido>,
    parar: Arc<AtomicBool>,
    vez: u32,
    avisa: Box<dyn Fn(u32, Passo) + Send>,
}

enum Fim {
    Parado,
    Erro(String),
}

impl Fio {
    fn parado(&self) -> bool {
        self.parar.load(Ordering::SeqCst)
    }

    /// Uma ida e volta. Devolve os blocos da resposta e por que ela terminou.
    fn uma_volta(&self, chave: &str, sistema: &str) -> std::result::Result<(Vec<J>, String), Fim> {
        let corpo = obj([
            ("model", MODELO.into()),
            // os pensamentos também contam neste limite
            ("max_tokens", 8000.into()),
            ("stream", true.into()),
            ("output_config", obj([("effort", "low".into())])),
            ("system", sistema.into()),
            ("tools", self.ferramentas.clone()),
            ("messages", self.conversa.clone().into()),
        ])
        .to_string();
        for tentativa in 0..2 {
            let (mut j, mut ruim, mut mostrou) = (Junta::default(), vec![], false);
            let r = mandar(&self.lugar, chave, &corpo, |codigo, b| {
                if codigo != 200 {
                    ruim.extend_from_slice(b);
                    return ruim.len() < 64 * 1024;
                }
                let t = j.chegou(b);
                if !t.is_empty() {
                    mostrou = true;
                    (self.avisa)(self.vez, Passo::Texto(t));
                }
                !self.parado()
            });
            let c = custo(&j.uso);
            if c > 0.0 {
                (self.avisa)(self.vez, Passo::Gasto(c));
            }
            if self.parado() {
                return Err(Fim::Parado);
            }
            let codigo = match r {
                Ok(c) => c,
                Err(e) => {
                    crate::log!("claude: {e}");
                    return Err(Fim::Erro("Sem resposta da internet. Confira a conexão.".into()));
                }
            };
            let erro = if codigo != 200 { J::ler(&String::from_utf8_lossy(&ruim)).or(Some(J::Nulo)) } else { j.erro.take() };
            let Some(e) = erro else {
                // um texto vazio não é aceito de volta
                j.blocos.retain(|b| b.em("type").t() != "text" || !b.em("text").t().trim().is_empty());
                return Ok((j.blocos, j.motivo));
            };
            // cheio ou fora do ar: vale tentar mais uma vez, se nada apareceu ainda
            let passageiro = codigo >= 500 || e.em("error").em("type").t() == "overloaded_error";
            if tentativa == 0 && passageiro && !mostrou {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            return Err(Fim::Erro(explicar(codigo, &e)));
        }
        unreachable!()
    }

    fn responder(&mut self, chave: &str, sistema: &str) -> std::result::Result<(), Fim> {
        for _ in 0..VOLTAS {
            let (blocos, motivo) = self.uma_volta(chave, sistema)?;
            let usos: Vec<J> = blocos.iter().filter(|b| b.em("type").t() == "tool_use").cloned().collect();
            if motivo == "refusal" {
                return Err(Fim::Erro("Com isso eu não posso ajudar.".into()));
            }
            if !blocos.iter().any(|b| matches!(b.em("type").t(), "text" | "tool_use")) {
                return Err(Fim::Erro("Fiquei sem resposta. Pode perguntar de outro jeito?".into()));
            }
            self.conversa.push(mensagem("assistant", blocos));
            if usos.is_empty() {
                return Ok(());
            }
            for u in &usos {
                (self.avisa)(self.vez, Passo::Usar { id: u.em("id").t().into(), nome: u.em("name").t().into(), args: u.em("input").clone() });
            }
            let mut v: Vec<J> = vec![];
            while v.len() < usos.len() {
                match self.rx.recv() {
                    Ok(Pedido::Resultado { id, texto, erro, imagem }) if usos.iter().any(|u| u.em("id").t() == id) => {
                        let mut c = vec![obj([("type", "text".into()), ("text", texto.into())])];
                        if let Some(b) = imagem {
                            let fonte = obj([("type", "base64".into()), ("media_type", "image/jpeg".into()), ("data", base64(&b).into())]);
                            c.push(obj([("type", "image".into()), ("source", fonte)]));
                        }
                        v.push(obj([("type", "tool_result".into()), ("tool_use_id", id.into()), ("is_error", erro.into()), ("content", c.into())]));
                    }
                    Ok(Pedido::Resultado { .. }) => {}
                    _ => return Err(Fim::Parado),
                }
            }
            self.conversa.push(mensagem("user", v));
        }
        Err(Fim::Erro("Dei muitas voltas e parei. Pode pedir uma parte de cada vez?".into()))
    }

    fn rodar(mut self, chave: impl Fn() -> Option<String>) {
        let mut ultima = Instant::now();
        while let Ok(p) = self.rx.recv() {
            match p {
                // mandaram parar quando a resposta já tinha terminado
                Pedido::Acordar => self.parar.store(false, Ordering::SeqCst),
                Pedido::Esquecer => self.conversa.clear(),
                Pedido::Resultado { .. } => {}
                Pedido::Perguntar { vez, texto, sistema } => {
                    self.vez = vez;
                    if ultima.elapsed() > ESQUECE {
                        self.conversa.clear();
                    }
                    let antes = self.conversa.len();
                    self.conversa.push(mensagem("user", vec![obj([("type", "text".into()), ("text", texto.into())])]));
                    let r = match chave() {
                        Some(c) => self.responder(&c, &sistema),
                        None => Err(Fim::Erro("Falta a chave da API. Ela entra em Ajustes › IA.".into())),
                    };
                    if r.is_err() {
                        // a conversa volta ao último ponto inteiro
                        self.conversa.truncate(antes);
                    }
                    self.parar.store(false, Ordering::SeqCst);
                    match r {
                        Ok(()) => (self.avisa)(vez, Passo::Fim),
                        Err(Fim::Erro(e)) => (self.avisa)(vez, Passo::Erro(e)),
                        // quem mandou parar já sabe
                        Err(Fim::Parado) => {}
                    }
                    arrumar(&mut self.conversa);
                    podar(&mut self.conversa);
                    ultima = Instant::now();
                }
            }
        }
    }
}

pub fn iniciar(avisa: Avisa, ferramentas: J) -> Linha {
    let (tx, rx) = channel();
    let parar = Arc::new(AtomicBool::new(false));
    let f = Fio { lugar: anthropic(), ferramentas, conversa: vec![], rx, parar: parar.clone(), vez: 0, avisa: Box::new(move |v, p| avisa.mandar(Nova::Claude(v, p))) };
    std::thread::Builder::new().name("claude".into()).stack_size(512 * 1024).spawn(move || f.rodar(ler_chave)).ok();
    Linha { tx, parar, vez: Default::default() }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    #[test]
    fn chave_guardada_e_lida() {
        let c = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";
        assert!(parece_chave(c) && !parece_chave("abc") && !parece_chave("sk-ant-com espaço no meio dela toda"));
        let v = cofre(c.as_bytes(), true).unwrap();
        assert!(!v.windows(7).any(|w| w == b"sk-ant-"));
        assert_eq!(cofre(&v, false).unwrap(), c.as_bytes());
    }

    #[test]
    fn base_64() {
        assert_eq!(["", "f", "fo", "foo", "foob"].map(|s| base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
    }

    #[test]
    fn guarda_so_o_que_foi_dito() {
        let mut v = vec![
            J::ler(r#"{"role":"assistant","content":[{"type":"thinking","thinking":"","signature":"x"},{"type":"tool_use","id":"a","name":"ver_tela","input":{}}]}"#).unwrap(),
            J::ler(r#"{"role":"user","content":[{"type":"tool_result","tool_use_id":"a","content":[{"type":"text","text":"foto"},{"type":"image","source":{}}]}]}"#).unwrap(),
        ];
        arrumar(&mut v);
        assert_eq!(v[0].em("content").to_string(), r#"[{"type":"tool_use","id":"a","name":"ver_tela","input":{}}]"#);
        assert!(v[1].to_string().contains("foto") && !v[1].to_string().contains("image"));
    }

    #[test]
    fn poda_no_comeco_de_uma_pergunta() {
        let p = || mensagem("user", vec![obj([("type", "text".into()), ("text", "oi".into())])]);
        let a = || mensagem("assistant", vec![]);
        let r = || mensagem("user", vec![obj([("type", "tool_result".into())])]);
        let mut v = vec![];
        for _ in 0..9 {
            v.extend([p(), a(), r(), a()]);
        }
        podar(&mut v);
        assert_eq!((v.len(), v[0].clone()), (24, p()));
    }

    /// Um servidor de mentira: usa uma ferramenta na primeira volta e responde na segunda.
    #[test]
    fn conversa_inteira_com_ferramenta() {
        let s = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let porta = s.local_addr().unwrap().port();
        let servidor = std::thread::spawn(move || {
            let mut corpos = vec![];
            for volta in 0..3 {
                let (mut c, _) = s.accept().unwrap();
                let mut l = BufReader::new(c.try_clone().unwrap());
                let (mut n, mut cab) = (0, String::new());
                loop {
                    let mut x = String::new();
                    l.read_line(&mut x).unwrap();
                    if let Some(t) = x.to_lowercase().strip_prefix("content-length:") {
                        n = t.trim().parse().unwrap();
                    }
                    if x.trim().is_empty() {
                        break;
                    }
                    cab += &x;
                }
                let mut b = vec![0; n];
                l.read_exact(&mut b).unwrap();
                corpos.push((cab, String::from_utf8(b).unwrap()));
                let (codigo, tipo, r) = match volta {
                    0 => ("200 OK", "text/event-stream", concat!(
                        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{}}\n\n",
                        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hum\"}}\n\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"abc\"}}\n\n",
                        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"volume\",\"input\":{}}}\n\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"niv\"}}\n\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"el\\\": 30}\"}}\n\n",
                        "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
                        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"}}\n\n",
                    )),
                    1 => ("200 OK", "text/event-stream", concat!(
                        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Pronto, \"}}\n\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"30%.\"}}\n\n",
                        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
                    )),
                    _ => ("401 Unauthorized", "application/json", "{\"type\":\"error\",\"error\":{\"type\":\"authentication_error\",\"message\":\"invalid x-api-key\"}}"),
                };
                write!(c, "HTTP/1.1 {codigo}\r\ncontent-type: {tipo}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{r}", r.len()).unwrap();
            }
            corpos
        });
        let (tx, rx) = channel();
        let (volta, passos) = channel();
        let parar = Arc::new(AtomicBool::new(false));
        let f = Fio { lugar: Lugar { host: "127.0.0.1".into(), porta, seguro: false }, ferramentas: J::Lista(vec![]), conversa: vec![], rx, parar: parar.clone(), vez: 0, avisa: Box::new(move |_, p| _ = volta.send(p)) };
        std::thread::spawn(move || f.rodar(|| Some("sk-ant-teste".into())));
        let pergunta = |t: &str| tx.send(Pedido::Perguntar { vez: 1, texto: t.into(), sistema: "s".into() }).unwrap();
        pergunta("abaixa o som");
        let Passo::Usar { id, nome, args } = passos.recv().unwrap() else { panic!() };
        assert_eq!((id.as_str(), nome.as_str(), args.em("nivel").n()), ("t1", "volume", Some(30.0)));
        tx.send(Pedido::Resultado { id, texto: "ok".into(), erro: false, imagem: Some(b"foo".to_vec()) }).unwrap();
        let mut t = String::new();
        loop {
            match passos.recv().unwrap() {
                Passo::Texto(x) => t += &x,
                Passo::Fim => break,
                p => panic!("{p:?}"),
            }
        }
        assert_eq!(t, "Pronto, 30%.");
        // um "parar" que chega tarde não apaga a conversa
        parar.store(true, Ordering::SeqCst);
        tx.send(Pedido::Acordar).unwrap();
        pergunta("e agora?");
        let Passo::Erro(e) = passos.recv().unwrap() else { panic!() };
        assert!(e.contains("chave não foi aceita"));
        let c = servidor.join().unwrap();
        assert!(c[0].0.to_lowercase().contains("x-api-key: sk-ant-teste") && c[0].0.contains(VERSAO));
        let m = J::ler(&c[1].1).unwrap();
        let J::Lista(m) = m.em("messages") else { panic!() };
        assert_eq!(m.len(), 3);
        // a terceira pergunta leva a conversa anterior, já sem o pensamento e sem a foto
        let t = J::ler(&c[2].1).unwrap().em("messages").to_string();
        assert!(t.contains("abaixa o som") && t.contains("Pronto, 30%.") && !t.contains("signature") && !t.contains("Zm9v"));
        // o pensamento volta inteiro, com o selo dele
        assert!(m[1].to_string().contains(r#""thinking":"hum","signature":"abc""#));
        assert!(m[2].to_string().contains(r#""tool_use_id":"t1""#) && m[2].to_string().contains("Zm9v"));
    }
}
