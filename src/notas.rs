//! As notificações do Windows, para a ilha mostrar.
//!
//! O próprio Windows guarda cada notificação em um banco de dados na pasta da pessoa; aqui ele só
//! é lido. Um aviso do sistema diz quando chegou algo, então nada fica rodando à espera. O que as
//! notificações dizem não é gravado nem vai para o diário.
use core::ffi::{c_char, c_int, c_void};
use std::collections::HashMap;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Notifications::INotificationActivationCallback;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
use windows::UI::Notifications::ToastNotificationManager;

use crate::apps::{self, Catalogo, Quem};
use crate::imagens::{self, Icone};
use crate::trabalho::{Avisa, Nova};

/// Quantas das antigas aparecem na lista quando o Cais abre.
const GUARDADAS: i64 = 30;

/// Uma notificação pronta para mostrar.
#[derive(Clone, Default)]
pub struct Nota {
    pub id: i64,
    /// Como o Windows chama o app.
    pub app: String,
    pub nome: String,
    pub icone: Option<Arc<Icone>>,
    /// A foto de quem mandou, quando o app manda uma.
    pub foto: Option<Arc<Pixmap>>,
    pub redonda: bool,
    pub titulo: String,
    pub texto: String,
    /// De onde veio, nas que chegam por um site.
    pub origem: String,
    /// Quando chegou, no relógio do Windows (centenas de nanossegundos).
    pub quando: i64,
    /// Ligação, alarme ou lembrete: a janela do Windows tem os botões, e é ela que fica.
    pub urgente: bool,
    /// A pessoa pediu ao Windows para este app não mostrar avisos na tela.
    pub calado: bool,
    /// Já foi vista na lista, ou o app dela já veio para a frente.
    pub lida: bool,
    /// O texto já repartido para a lista. Vazio até alguém medir.
    pub linhas: Option<Vec<String>>,
    abrir: String,
    por_link: bool,
    etiqueta: String,
    grupo: String,
}

impl Nota {
    pub fn e_nossa(&self) -> bool {
        self.id == -1
    }

    /// Uma nota do próprio Cais.
    pub fn nossa(titulo: &str, texto: &str) -> Nota {
        Nota {
            id: -1,
            app: String::new(),
            nome: "Cais".into(),
            icone: None,
            foto: None,
            redonda: false,
            titulo: titulo.into(),
            texto: texto.into(),
            origem: String::new(),
            quando: agora(),
            urgente: false,
            calado: false,
            lida: false,
            linhas: None,
            abrir: String::new(),
            por_link: false,
            etiqueta: String::new(),
            grupo: String::new(),
        }
    }

    /// O código de uso único que a mensagem traz, se traz um.
    pub fn codigo(&self) -> Option<String> {
        achar_codigo(&format!("{} {}", self.titulo, self.texto))
    }

    #[cfg(feature = "demo")]
    pub fn fingir(titulo: &str, texto: &str, icone: Option<Arc<Icone>>, foto: Option<Arc<Pixmap>>, minutos: i64) -> Nota {
        Nota { id: minutos, nome: "Conversas".into(), titulo: titulo.into(), texto: texto.into(), icone, foto, redonda: true, quando: agora() - minutos * 600_000_000, ..Default::default() }
    }
}

pub enum Pedido {
    /// O Windows contou que chegou ou saiu alguma.
    Mudou,
    /// Abre o app no lugar certo, como um clique na notificação.
    Abrir(Box<Nota>),
    /// Tira também da central do Windows.
    Tirar(Box<Nota>),
    /// Limpa tudo o que estes apps mandaram, também na central.
    Limpar(Vec<String>),
    /// Liga ou desliga o "Não incomodar" do Windows.
    Quieto(bool),
}

// ------------------------------------------------------------------ o que diz uma notificação

#[derive(Debug, Default, PartialEq)]
struct Dizeres {
    linhas: Vec<String>,
    origem: String,
    foto: String,
    redonda: bool,
    abrir: String,
    por_link: bool,
    urgente: bool,
}

/// `&amp;` e companhia viram as letras que representam.
fn sem_codigos(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut resto = s;
    while let Some(i) = resto.find('&') {
        o.push_str(&resto[..i]);
        resto = &resto[i..];
        let fim = resto.find(';').filter(|f| *f <= 10);
        let letra = fim.and_then(|f| match &resto[1..f] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => {
                let n = n.strip_prefix('#')?;
                let n = match n.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok()?,
                    None => n.parse().ok()?,
                };
                char::from_u32(n)
            }
        });
        match (letra, fim) {
            (Some(c), Some(f)) => {
                o.push(c);
                resto = &resto[f + 1..];
            }
            _ => {
                o.push('&');
                resto = &resto[1..];
            }
        }
    }
    o + resto
}

/// O valor de um atributo dentro de uma etiqueta (`nome="valor"`).
fn atributo(etiqueta: &str, nome: &str) -> String {
    let mut resto = etiqueta;
    while let Some(i) = resto.find('=') {
        let chave = resto[..i].trim_end().rsplit(char::is_whitespace).next().unwrap_or("");
        let valor = resto[i + 1..].trim_start();
        let Some(aspas) = valor.chars().next().filter(|c| matches!(c, '"' | '\'')) else { return String::new() };
        let Some(fim) = valor[1..].find(aspas) else { return String::new() };
        if chave == nome {
            return sem_codigos(&valor[1..1 + fim]);
        }
        resto = &valor[fim + 2..];
    }
    String::new()
}

/// Lê o texto em que o app descreveu a notificação.
fn ler_dizeres(xml: &str) -> Dizeres {
    let mut d = Dizeres::default();
    let mut aberto: Option<(bool, String)> = None;
    // os botões e campos também têm textos, que não são da mensagem
    let mut nos_botoes = false;
    let mut resto = xml;
    while let Some(i) = resto.find('<') {
        if let Some((_, t)) = &mut aberto {
            t.push_str(&sem_codigos(&resto[..i]));
        }
        resto = &resto[i..];
        if let Some(r) = resto.strip_prefix("<![CDATA[") {
            let f = r.find("]]>").unwrap_or(r.len());
            if let Some((_, t)) = &mut aberto {
                t.push_str(&r[..f]);
            }
            resto = r.get(f + 3..).unwrap_or("");
            continue;
        }
        if let Some(r) = resto.strip_prefix("<!--") {
            resto = r.find("-->").and_then(|f| r.get(f + 3..)).unwrap_or("");
            continue;
        }
        // o fim da etiqueta, sem se enganar com um > dentro de aspas
        let mut aspas = None;
        let Some(f) = resto.char_indices().find(|(_, c)| {
            match (aspas, *c) {
                (None, '"' | '\'') => aspas = Some(*c),
                (Some(a), c) if a == c => aspas = None,
                (None, '>') => return true,
                _ => {}
            }
            false
        }) else {
            break;
        };
        let e = &resto[1..f.0];
        resto = &resto[f.0 + 1..];
        let nome = e.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        let (fecha, sozinha) = (e.starts_with('/'), e.ends_with('/'));
        match nome {
            "toast" if !fecha => {
                d.abrir = atributo(e, "launch");
                d.por_link = atributo(e, "activationType") == "protocol";
                d.urgente = matches!(atributo(e, "scenario").as_str(), "incomingCall" | "alarm" | "reminder");
            }
            "actions" => nos_botoes = !fecha && !sozinha,
            _ if nos_botoes => {}
            "text" if fecha || sozinha => {
                if let Some((da_origem, t)) = aberto.take() {
                    let t = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
                    match da_origem {
                        true => d.origem = t,
                        false if !t.is_empty() => d.linhas.push(t),
                        _ => {}
                    }
                }
            }
            "text" => aberto = Some((atributo(e, "placement") == "attribution", String::new())),
            "image" if !fecha => {
                let lugar = atributo(e, "placement");
                // nos modelos antigos a imagem não diz o lugar, e é sempre a foto
                if lugar == "appLogoOverride" || (lugar.is_empty() && d.foto.is_empty() && !atributo(e, "id").is_empty()) {
                    d.foto = atributo(e, "src");
                    d.redonda = atributo(e, "hint-crop") == "circle";
                }
            }
            _ => {}
        }
    }
    d
}

/// Procura um código de confirmação: de 4 a 8 algarismos, perto de uma palavra que diga isso.
fn achar_codigo(texto: &str) -> Option<String> {
    let t = texto.to_lowercase();
    if !["código", "codigo", "code", "verifica", "token", "otp", "pin ", "pin:", "senha"].iter().any(|p| t.contains(p)) {
        return None;
    }
    let v: Vec<char> = texto.chars().collect();
    let mut i = 0;
    while i < v.len() {
        if !v[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let ini = i;
        let mut n = String::new();
        while i < v.len() {
            match v[i] {
                c if c.is_ascii_digit() => n.push(c),
                // "123-456" e "123 456" são um código só
                '-' | ' ' if n.len() == 3 && v.get(i + 1..i + 4).is_some_and(|s| s.iter().all(char::is_ascii_digit)) && !v.get(i + 4).is_some_and(char::is_ascii_digit) => {}
                _ => break,
            }
            i += 1;
        }
        let antes = ini.checked_sub(1).map(|a| v[a]);
        let depois = v.get(i).copied();
        let colado = |c: Option<char>| c.is_some_and(|c| c.is_alphabetic() || matches!(c, '$' | '/' | ',' | ':' | '%') || c == '+');
        // hora, preço, data e telefone não servem; "código: 1234" e "1234." servem
        let ok = !matches!(antes, Some('$' | '/' | ',' | '+')) && !antes.is_some_and(char::is_alphabetic) && !(colado(depois) && !matches!(depois, Some(',')));
        let dinheiro = antes == Some(' ') && ini >= 2 && v[ini - 2] == '$';
        if (4..=8).contains(&n.len()) && ok && !dinheiro {
            return Some(n);
        }
    }
    None
}

// ------------------------------------------------------------------ o banco de dados do Windows

/// As funções do SQLite que vem com o Windows.
struct Sqlite {
    abrir: unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int,
    fechar: unsafe extern "C" fn(*mut c_void) -> c_int,
    paciencia: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    preparar: unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int,
    numero: unsafe extern "C" fn(*mut c_void, c_int, i64) -> c_int,
    passo: unsafe extern "C" fn(*mut c_void) -> c_int,
    inteiro: unsafe extern "C" fn(*mut c_void, c_int) -> i64,
    bloco: unsafe extern "C" fn(*mut c_void, c_int) -> *const c_void,
    bytes: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    fim: unsafe extern "C" fn(*mut c_void) -> c_int,
}

/// Uma linha do banco, como está lá.
struct Crua {
    id: i64,
    app: String,
    xml: String,
    quando: i64,
    etiqueta: String,
    grupo: String,
}

impl Sqlite {
    fn carregar() -> Result<Sqlite> {
        unsafe {
            let d = LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            macro_rules! f {
                ($n:literal) => {
                    std::mem::transmute(GetProcAddress(d, s!($n)).ok_or_else(Error::from_win32)?)
                };
            }
            Ok(Sqlite {
                abrir: f!("sqlite3_open_v2"),
                fechar: f!("sqlite3_close"),
                paciencia: f!("sqlite3_busy_timeout"),
                preparar: f!("sqlite3_prepare_v2"),
                numero: f!("sqlite3_bind_int64"),
                passo: f!("sqlite3_step"),
                inteiro: f!("sqlite3_column_int64"),
                bloco: f!("sqlite3_column_blob"),
                bytes: f!("sqlite3_column_bytes"),
                fim: f!("sqlite3_finalize"),
            })
        }
    }

    /// Roda uma pergunta com dois números e entrega cada linha da resposta.
    fn perguntar(&self, arquivo: &str, sql: &str, a: i64, b: i64, mut cada: impl FnMut(&Self, *mut c_void)) -> std::result::Result<(), c_int> {
        let nome = std::ffi::CString::new(arquivo).map_err(|_| -1)?;
        let (mut db, mut q) = (std::ptr::null_mut(), std::ptr::null_mut());
        unsafe {
            // 1 = só leitura
            let mut r = (self.abrir)(nome.as_ptr(), &mut db, 1, std::ptr::null());
            if r == 0 {
                (self.paciencia)(db, 500);
                r = (self.preparar)(db, sql.as_ptr() as *const _, sql.len() as c_int, &mut q, std::ptr::null_mut());
            }
            if r == 0 {
                (self.numero)(q, 1, a);
                (self.numero)(q, 2, b);
                loop {
                    r = (self.passo)(q);
                    // 100 = há uma linha; 101 = acabaram
                    if r != 100 {
                        break;
                    }
                    cada(self, q);
                }
                r = if r == 101 { 0 } else { r };
            }
            if !q.is_null() {
                (self.fim)(q);
            }
            if !db.is_null() {
                (self.fechar)(db);
            }
            if r == 0 { Ok(()) } else { Err(r) }
        }
    }

    fn texto(&self, q: *mut c_void, n: c_int) -> String {
        unsafe {
            let (p, t) = ((self.bloco)(q, n) as *const u8, (self.bytes)(q, n));
            if p.is_null() || t <= 0 {
                return String::new();
            }
            String::from_utf8_lossy(std::slice::from_raw_parts(p, t as usize)).trim_end_matches('\0').to_string()
        }
    }

    /// As que chegaram depois de `depois`, da mais nova para a mais antiga.
    fn novas(&self, arquivo: &str, depois: i64, quantas: i64) -> std::result::Result<Vec<Crua>, c_int> {
        let mut v = vec![];
        let sql = "SELECT n.Id, h.PrimaryId, n.Payload, n.ArrivalTime, n.Tag, n.\"Group\" FROM Notification n \
                   JOIN NotificationHandler h ON h.RecordId = n.HandlerId \
                   WHERE n.Id > ?1 AND n.Type = 'toast' ORDER BY n.Id DESC LIMIT ?2";
        self.perguntar(arquivo, sql, depois, quantas, |s, q| {
            let (id, quando) = unsafe { ((s.inteiro)(q, 0), (s.inteiro)(q, 3)) };
            v.push(Crua { id, app: s.texto(q, 1), xml: s.texto(q, 2), quando, etiqueta: s.texto(q, 4), grupo: s.texto(q, 5) });
        })?;
        Ok(v)
    }

    /// Todas as que ainda estão na central do Windows.
    fn presentes(&self, arquivo: &str) -> std::result::Result<Vec<i64>, c_int> {
        let mut v = vec![];
        self.perguntar(arquivo, "SELECT Id FROM Notification WHERE Type = 'toast' AND Id > ?1 AND ?2 = 0", 0, 0, |s, q| v.push(unsafe { (s.inteiro)(q, 0) }))?;
        Ok(v)
    }
}

fn banco() -> Option<String> {
    let p = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft\\Windows\\Notifications\\wpndatabase.db");
    Some(p.to_string_lossy().to_string())
}

/// Agora, no relógio do Windows.
pub fn agora() -> i64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((t.dwHighDateTime as i64) << 32) | t.dwLowDateTime as i64
}

// ------------------------------------------------------------------ nome, ícone e foto

pub fn do_registro(raiz: HKEY, chave: &str, nome: &str) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut n = size_of_val(&b) as u32;
    unsafe {
        RegGetValueW(raiz, &HSTRING::from(chave), &HSTRING::from(nome), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)).ok().ok()?;
    }
    let s = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]);
    (!s.is_empty()).then_some(s)
}

/// Os apps que não estão no menu Iniciar se apresentam no registro.
fn do_cadastro(app: &str) -> (Option<String>, Option<Icone>) {
    let chave = format!("AppUserModelId\\{app}");
    let nome = do_registro(HKEY_CLASSES_ROOT, &chave, "DisplayName").and_then(|n| {
        if !n.starts_with('@') {
            return Some(n);
        }
        // "@biblioteca,-número": o nome está guardado dentro de uma biblioteca, em cada idioma
        let mut b = [0u16; 256];
        unsafe { SHLoadIndirectString(&HSTRING::from(&n), &mut b, None).ok()? };
        Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]))
    });
    let icone = do_registro(HKEY_CLASSES_ROOT, &chave, "IconUri").and_then(|i| Icone::novo(imagens::do_arquivo(&i, 256).ok()?));
    (nome, icone)
}

/// A pessoa desligou, nas configurações do Windows, os avisos deste app na tela?
fn calado(app: &str) -> bool {
    let chave = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings\\{app}");
    let (mut v, mut n) = (1u32, 4u32);
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(chave), w!("ShowBanner"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut n)).is_ok() && v == 0
    }
}

/// Onde a foto está no disco. As que ficam na internet não são baixadas.
fn caminho_da_foto(src: &str, app: &str) -> Option<String> {
    let livre = |s: &str| {
        // %20 e companhia
        let mut o = vec![];
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
            o.push(hex.unwrap_or(b[i]));
            i += if hex.is_some() { 3 } else { 1 };
        }
        String::from_utf8_lossy(&o).replace('/', "\\")
    };
    if let Some(p) = src.strip_prefix("file:///") {
        return Some(livre(p));
    }
    if let Some(p) = src.strip_prefix("ms-appdata:///") {
        let (pacote, _) = app.split_once('!')?;
        let (lugar, resto) = p.split_once('/')?;
        let lugar = match lugar {
            "local" => "LocalState",
            "roaming" => "RoamingState",
            "temp" => "TempState",
            _ => return None,
        };
        let base = std::env::var("LOCALAPPDATA").ok()?;
        return Some(format!("{base}\\Packages\\{pacote}\\{lugar}\\{}", livre(resto)));
    }
    let b = src.as_bytes();
    (b.len() > 3 && b[1] == b':' && matches!(b[2], b'\\' | b'/')).then(|| src.replace('/', "\\"))
}

type Cara = (String, Option<Arc<Icone>>);

struct Leitor {
    sql: Sqlite,
    arquivo: String,
    ultima: i64,
    caras: HashMap<String, Cara>,
    catalogo: Catalogo,
}

impl Leitor {
    /// Nome e ícone de um app.
    fn cara(&mut self, app: &str) -> Cara {
        if let Some(c) = self.caras.get(app) {
            return c.clone();
        }
        let f = apps::detalhar("", &Quem { id: app.into(), exe: String::new() }, 0, &mut self.catalogo);
        let (mut nome, mut icone) = (f.nome, f.icone);
        if nome.is_none() || icone.is_none() {
            let (n, i) = do_cadastro(app);
            (nome, icone) = (nome.or(n), icone.or(i));
        }
        let c = (nome.unwrap_or_else(|| "Windows".into()), icone.map(Arc::new));
        self.caras.insert(app.into(), c.clone());
        c
    }

    fn preparar(&mut self, c: Crua) -> Option<Nota> {
        let d = ler_dizeres(&c.xml);
        let (nome, icone) = self.cara(&c.app);
        let mut linhas = d.linhas.into_iter();
        let (mut titulo, texto) = (linhas.next()?, linhas.collect::<Vec<_>>().join("\n"));
        let mut texto = texto;
        // uma linha só é a mensagem; o título fica sendo o nome do app
        if texto.is_empty() && titulo != nome {
            (titulo, texto) = (nome.clone(), titulo);
        }
        let foto = caminho_da_foto(&d.foto, &c.app).and_then(|p| imagens::do_arquivo(&p, 128).ok()).map(Arc::new);
        Some(Nota {
            id: c.id,
            calado: calado(&c.app),
            app: c.app,
            nome,
            icone,
            foto,
            redonda: d.redonda,
            titulo,
            texto,
            origem: d.origem,
            quando: c.quando,
            urgente: d.urgente,
            lida: false,
            linhas: None,
            abrir: d.abrir,
            por_link: d.por_link,
            etiqueta: c.etiqueta,
            grupo: c.grupo,
        })
    }

    /// As que chegaram desde a última vez, da mais antiga para a mais nova.
    fn ler(&mut self, quantas: i64) -> Vec<Nota> {
        match self.sql.novas(&self.arquivo, self.ultima, quantas) {
            Ok(v) => {
                self.ultima = v.first().map_or(self.ultima, |c| c.id.max(self.ultima));
                v.into_iter().rev().filter_map(|c| self.preparar(c)).collect()
            }
            Err(e) => {
                crate::log!("notificações: erro {e} ao ler");
                vec![]
            }
        }
    }
}

// ------------------------------------------------------------------ abrir e tirar

/// Quem o app deixou encarregado de receber os cliques nas notificações dele.
fn encarregado(app: &str) -> Option<GUID> {
    let chave = format!("AppUserModelId\\{app}");
    let s = do_registro(HKEY_CLASSES_ROOT, &chave, "CustomActivator").or_else(|| apps::ativador(app))?;
    unsafe { CLSIDFromString(&HSTRING::from(s)).ok() }
}

/// O mesmo que clicar na notificação do Windows. `false` se é melhor só abrir o app.
fn abrir(a: &Nota) -> bool {
    unsafe {
        // quem recebe o clique precisa de licença para vir para a frente
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    if a.por_link {
        // só links de verdade: um endereço de site ou um "app:" registrado
        let ok = a.abrir.split_once(':').is_some_and(|(p, _)| p.len() > 1 && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.')) && !p.eq_ignore_ascii_case("file"));
        if ok {
            crate::sistema::abrir(&a.abrir, "");
        }
        return ok;
    }
    let Some(quem) = encarregado(&a.app) else { return false };
    let r = unsafe {
        CoCreateInstance::<_, INotificationActivationCallback>(&quem, None, CLSCTX_LOCAL_SERVER)
            .and_then(|c| c.Activate(&HSTRING::from(&a.app), &HSTRING::from(&a.abrir), &[]))
    };
    if let Err(e) = &r {
        crate::log!("notificação: o app não respondeu ao clique ({e})");
    }
    r.is_ok()
}

fn tirar(a: &Nota) -> Result<()> {
    // sem etiqueta não há como dizer ao Windows qual é; ela sai só da lista do Cais
    if a.etiqueta.is_empty() {
        return Ok(());
    }
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(&HSTRING::from(&a.etiqueta), &HSTRING::from(&a.grupo), &HSTRING::from(&a.app))
}

fn limpar(apps: &[String]) -> Result<()> {
    let h = ToastNotificationManager::History()?;
    for a in apps {
        if let Err(e) = h.ClearWithId(&HSTRING::from(a)) {
            crate::log!("notificações: a central não limpou um app ({e})");
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ os recados do sistema

/// Mudam quando chega ou sai uma notificação, e quando o "Não incomodar" liga ou desliga. Os dois
/// números não estão na documentação, mas são os mesmos desde o Windows 10.
const MUDOU: u64 = 0x0D83_063E_A3BC_1035;
const QUIETO: u64 = 0x0D83_063E_A3BF_1C75;

type Ouvinte = unsafe extern "system" fn(u64, u32, *mut c_void, *mut c_void, *const c_void, u32) -> i32;

fn da_ntdll<F: Copy>(nome: PCSTR) -> Option<F> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("ntdll.dll")).ok()?, nome)?;
        Some(std::mem::transmute_copy(&f))
    }
}

/// O valor de um estado do sistema e quantas vezes ele já mudou.
fn estado(qual: u64) -> Option<(u32, u32)> {
    type Ler = unsafe extern "system" fn(*const u64, *const c_void, *const c_void, *mut u32, *mut c_void, *mut u32) -> i32;
    let ler: Ler = da_ntdll(s!("NtQueryWnfStateData"))?;
    let (mut vezes, mut b, mut n) = (0u32, [0u8; 64], 64u32);
    let r = unsafe { ler(&qual, std::ptr::null(), std::ptr::null(), &mut vezes, b.as_mut_ptr() as *mut _, &mut n) };
    (r >= 0).then(|| (u32::from_le_bytes([b[0], b[1], b[2], b[3]]), vezes))
}

/// O "Não incomodar" do Windows está ligado, pela pessoa ou por um jogo em tela cheia.
pub fn quieto() -> bool {
    estado(QUIETO).is_some_and(|e| e.0 != 0)
}

/// Liga ou desliga o "Não incomodar", pelo mesmo caminho que a central do Windows usa.
fn definir_quieto(sim: bool) -> Result<()> {
    #[repr(C)]
    struct Tabela {
        base: IUnknown_Vtbl,
        ler: usize,
        por: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    }
    let (quem, qual) = (GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf), GUID::from_u128(0x6bff4732_81ec_4ffb_ae67_b6c1bc29631f));
    unsafe {
        let u: IUnknown = CoCreateInstance(&quem, None, CLSCTX_LOCAL_SERVER)?;
        let mut p = std::ptr::null_mut();
        u.query(&qual, &mut p).ok()?;
        let dono = IUnknown::from_raw(p);
        let t = &**(dono.as_raw() as *const *const Tabela);
        let perfil = if sim { w!("Microsoft.QuietHoursProfile.PriorityOnly") } else { w!("Microsoft.QuietHoursProfile.Unrestricted") };
        (t.por)(dono.as_raw(), perfil).ok()
    }
}

static PORTA: Mutex<Option<Sender<Pedido>>> = Mutex::new(None);

unsafe extern "system" fn ouvinte(_: u64, _: u32, _: *mut c_void, _: *mut c_void, _: *const c_void, _: u32) -> i32 {
    if let Some(tx) = PORTA.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(Pedido::Mudou);
    }
    0
}

/// Pede ao sistema para avisar quando algo mudar.
fn ouvir() -> bool {
    type Assinar = unsafe extern "system" fn(*mut *mut c_void, u64, u32, Ouvinte, *mut c_void, *const c_void, u32, u32) -> i32;
    let Some(assinar) = da_ntdll::<Assinar>(s!("RtlSubscribeWnfStateChangeNotification")) else { return false };
    let mut quem = std::ptr::null_mut();
    let vezes = estado(MUDOU).map_or(0, |e| e.1);
    unsafe { assinar(&mut quem, MUDOU, vezes, ouvinte, std::ptr::null_mut(), std::ptr::null(), 0, 0) >= 0 }
}

/// A notificação às vezes só é gravada um pouco depois do recado: procura mais de uma vez.
const TENTATIVAS: [u64; 6] = [30, 120, 300, 600, 1200, 2500];

/// Começa a acompanhar as notificações, em um fio próprio. Fica até o Cais fechar: quando a pessoa
/// desliga o ajuste, quem recebe as novidades só deixa de mostrar.
pub fn iniciar(avisa: Avisa) -> Option<Sender<Pedido>> {
    let arquivo = banco()?;
    let sql = Sqlite::carregar().inspect_err(|e| crate::log!("notificações: sem leitor ({e})")).ok()?;
    let (tx, rx) = channel::<Pedido>();
    *PORTA.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
    std::thread::Builder::new()
        .name("notas".into())
        .stack_size(1024 * 1024)
        .spawn(move || {
            crate::casca::com_casca(|| {
                let mut l = Leitor { sql, arquivo, ultima: 0, caras: HashMap::new(), catalogo: Catalogo::default() };
                let antigas = l.ler(GUARDADAS);
                let avisado = ouvir();
                crate::log!("notificações: {} na lista, recados do sistema: {}", antigas.len(), if avisado { "sim" } else { "não" });
                avisa.mandar(Nova::Notas { novas: antigas, presentes: None, antigas: true });
                let mut vez = TENTATIVAS.len();
                loop {
                    let espera = match TENTATIVAS.get(vez) {
                        Some(e) => Duration::from_millis(*e),
                        // sem os recados do sistema, olha de vez em quando
                        None if !avisado => Duration::from_secs(3),
                        None => Duration::from_secs(3600),
                    };
                    match rx.recv_timeout(espera) {
                        Ok(Pedido::Mudou) => vez = 0,
                        Ok(Pedido::Abrir(a)) => {
                            if !abrir(&a) {
                                avisa.mandar(Nova::AbrirApp(a.app));
                            }
                        }
                        Ok(Pedido::Tirar(a)) => {
                            if let Err(e) = tirar(&a) {
                                crate::log!("notificação: não saiu da central ({e})");
                            }
                        }
                        Ok(Pedido::Limpar(v)) => _ = limpar(&v),
                        Ok(Pedido::Quieto(s)) => {
                            if let Err(e) = definir_quieto(s) {
                                crate::log!("não incomodar: {e}");
                            }
                            avisa.mandar(Nova::Quieto);
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            let novas = l.ler(20);
                            let achou = !novas.is_empty();
                            let presentes = l.sql.presentes(&l.arquivo).ok();
                            if achou || vez <= 1 || vez + 1 == TENTATIVAS.len() {
                                avisa.mandar(Nova::Notas { novas, presentes, antigas: false });
                            }
                            vez = if achou { TENTATIVAS.len() } else { vez + 1 };
                        }
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            })
        })
        .ok()?;
    Some(tx)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_o_que_a_notificacao_diz() {
        let d = ler_dizeres(
            r#"<?xml version="1.0"?><toast launch="chat=42&amp;m=7" scenario="reminder"><visual><binding template="ToastGeneric">
            <text>Mãe &lt;3</text><text>Vem jantar? &#x1F37D;
              Fiz "lasanha"</text><!-- nada <text>não</text> -->
            <text placement="attribution">via web.whatsapp.com</text>
            <image placement="hero" src="file:///C:/capa.png"/>
            <image src='C:\foto > 1.png' placement="appLogoOverride" hint-crop="circle" /></binding></visual>
            <actions><input id="r" type="text"/><action content="Responder" arguments="r"><text>botão</text></action></actions></toast>"#,
        );
        assert_eq!(d.linhas, ["Mãe <3", "Vem jantar? 🍽\nFiz \"lasanha\""]);
        assert_eq!((d.origem.as_str(), d.foto.as_str(), d.redonda), ("via web.whatsapp.com", "C:\\foto > 1.png", true));
        assert_eq!((d.abrir.as_str(), d.por_link, d.urgente), ("chat=42&m=7", false, true));
    }

    #[test]
    fn le_os_modelos_antigos() {
        let d = ler_dizeres(
            r#"<toast activationType="protocol" launch="discord://x"><visual><binding template="ToastImageAndText02"><image id="1" src="file:///C:/Users/Jo%C3%A3o/a.png"/><text id="1"><![CDATA[a & b]]></text><text id="2"></text></binding></visual></toast>"#,
        );
        assert_eq!((d.linhas.len(), d.linhas[0].as_str(), d.por_link), (1, "a & b", true));
        assert_eq!(caminho_da_foto(&d.foto, "x").as_deref(), Some("C:\\Users\\João\\a.png"));
        // um texto cortado no meio não derruba nada
        for s in ["<toast", "<toast><visual><text>oi", "<text>a &amp", "", "&", "<text a='"] {
            ler_dizeres(s);
        }
        assert_eq!(ler_dizeres("<text>R&D &foo; ok</text>").linhas, ["R&D &foo; ok"]);
    }

    #[test]
    fn acha_a_foto_no_disco() {
        std::env::set_var("LOCALAPPDATA", "C:\\L");
        assert_eq!(caminho_da_foto("ms-appdata:///local/t/1.jpg", "Zap_x!App").as_deref(), Some("C:\\L\\Packages\\Zap_x\\LocalState\\t\\1.jpg"));
        assert_eq!(caminho_da_foto("https://x.com/a.png", "a"), None);
        assert_eq!(caminho_da_foto("ms-appdata:///local/a", "sem pacote"), None);
        assert_eq!(caminho_da_foto("D:/a/b.png", "a").as_deref(), Some("D:\\a\\b.png"));
    }

    #[test]
    fn acha_o_codigo() {
        let c = |s: &str| achar_codigo(s);
        assert_eq!(c("Seu código do Google é 482913.").as_deref(), Some("482913"));
        assert_eq!(c("Instagram: 123 456 é o seu código").as_deref(), Some("123456"));
        assert_eq!(c("Your code: 12-34-56 or 123-456").as_deref(), Some("123456"));
        assert_eq!(c("Use a senha 8841 para entrar, válida até 10:30").as_deref(), Some("8841"));
        // sem palavra que indique, ou só com hora, preço e telefone
        assert_eq!(c("Reunião às 1430 na sala"), None);
        assert_eq!(c("código promocional: R$ 1500 de desconto"), None);
        assert_eq!(c("código de área +5561999887766"), None);
        assert_eq!(c("o código expira às 10:30"), None);
    }
}
