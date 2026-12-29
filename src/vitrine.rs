//! O que o menu Iniciar mostra: apps instalados, os mais usados, arquivos recentes e a busca de
//! arquivos. Tudo sai do próprio Windows.
//!
//! Perguntar essas coisas ao Windows traz dezenas de bibliotecas dele para a memória. Por isso
//! quem pergunta é um segundo processo do Cais, que manda as respostas por um cano e some.
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, BufWriter, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Security::Authentication::Identity::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Search::Common::*;
use windows::Win32::System::Search::*;
use windows::Win32::UI::Shell::*;

use crate::busca::simples;
use crate::imagens;
use crate::trabalho::{Avisa, Nova};

/// Lado dos ícones de apps, em pontos.
pub const LADO: f32 = 52.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// Como o Windows chama o app; serve para abrir.
    pub id: String,
    pub nome: String,
    /// O nome sem acentos nem maiúsculas, para a busca.
    pub chave: String,
    /// O programa, quando é um app comum.
    pub exe: String,
    pub uso: f32,
    /// Desinstaladores, manuais e afins: só aparecem na busca.
    pub oculto: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arquivo {
    pub caminho: String,
    pub nome: String,
    pub pasta: String,
}

/// Pede a lista de apps e os recentes. Os ícones vêm em seguida, no tamanho dado em pixels.
pub struct Pedido {
    pub lado: u32,
}

pub enum Novidade {
    Apps(Vec<App>),
    Recentes(Vec<Arquivo>),
    Icone(String, Arc<Pixmap>),
    Achados { vez: u32, arquivos: Vec<Arquivo> },
    Pessoa { nome: String, foto: Option<Arc<Pixmap>> },
}

fn texto(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn percorrer(pasta: &IShellItem, mut f: impl FnMut(IShellItem) -> bool) -> Result<()> {
    unsafe {
        let e: IEnumShellItems = pasta.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let (mut v, mut n) = ([None], 0u32);
            if e.Next(&mut v, Some(&mut n)).is_err() || n == 0 {
                return Ok(());
            }
            if let Some(i) = v[0].take() {
                if !f(i) {
                    return Ok(());
                }
            }
        }
    }
}

/// Coisas que os instaladores espalham pelo menu e ninguém abre de lá.
fn dispensavel(chave: &str) -> bool {
    const PARTES: [&str; 19] = [
        "uninstall", "desinstal", "readme", "leia me", "release notes", "faq", "documentation", "documentacao", "manual", "website",
        "web site", "help", "ajuda do", "license", "licenca", "changelog", "bug report", "installation notes",
        "getting started",
    ];
    PARTES.iter().any(|p| chave.contains(p))
}

fn apps() -> Vec<App> {
    let usos = usos();
    let mut v: Vec<App> = vec![];
    let r = unsafe { SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) }.and_then(|p| {
        percorrer(&p, |i| unsafe {
            let nome = i.GetDisplayName(SIGDN_NORMALDISPLAY).map(texto).unwrap_or_default();
            let id = i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(texto).unwrap_or_default();
            if nome.is_empty() || id.is_empty() {
                return true;
            }
            let exe = i
                .cast::<IShellItem2>()
                .and_then(|i| i.GetString(&PKEY_Link_TargetParsingPath))
                .map(texto)
                .unwrap_or_default();
            let chave = simples(&nome);
            let uso = usos.get(&id.to_lowercase()).copied().unwrap_or(0.0);
            // links para sites também moram nessa lista
            let oculto = dispensavel(&chave) || exe.starts_with("http") || id.starts_with("http");
            v.push(App { id, nome, chave, exe, uso, oculto });
            true
        })
    });
    if let Err(e) = r {
        crate::log!("lista de apps: {e}");
    }
    v.sort_by(|a, b| a.chave.cmp(&b.chave));
    v
}

fn rot13(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'a'..='z' => ((c as u8 - b'a' + 13) % 26 + b'a') as char,
            'A'..='Z' => ((c as u8 - b'A' + 13) % 26 + b'A') as char,
            c => c,
        })
        .collect()
}

/// Quanto cada app é usado, pela contagem que o Windows já faz para o menu dele.
fn usos() -> HashMap<String, f32> {
    let mut m = HashMap::new();
    let onde = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\\Count");
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, onde, None, KEY_READ, &mut k).is_err() {
            return m;
        }
        let agora = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        for i in 0.. {
            let (mut nome, mut n) = ([0u16; 1024], 1024u32);
            let (mut d, mut t) = ([0u8; 128], 128u32);
            let r = RegEnumValueW(k, i, Some(PWSTR(nome.as_mut_ptr())), &mut n, None, None, Some(d.as_mut_ptr()), Some(&mut t));
            if r == ERROR_NO_MORE_ITEMS {
                break;
            }
            if r != ERROR_SUCCESS || t < 72 {
                continue;
            }
            let u32em = |p: usize| u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]);
            let vezes = u32em(4).min(200) as f32 + (u32em(12) as f32 / 600_000.0).min(200.0);
            // o Windows conta o tempo desde 1601, em pedaços de 100 nanossegundos
            let ultima = ((u32em(64) as u64) << 32 | u32em(60) as u64) as f64 / 1e7 - 11_644_473_600.0;
            let dias = ((agora - ultima) / 86400.0).max(0.0) as f32;
            if vezes > 0.0 && dias < 400.0 {
                m.insert(rot13(&String::from_utf16_lossy(&nome[..n as usize])).to_lowercase(), vezes * 0.5f32.powf(dias / 12.0));
            }
        }
        let _ = RegCloseKey(k);
    }
    m
}

fn imagem(i: &IShellItem, lado: i32, modo: SIIGBF) -> Option<Pixmap> {
    unsafe {
        let b = i.cast::<IShellItemImageFactory>().ok()?.GetImage(SIZE { cx: lado, cy: lado }, modo).ok()?;
        let p = imagens::do_bitmap(b);
        let _ = DeleteObject(b.into());
        p
    }
}

fn item(caminho: &str) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(caminho), None) }.ok()
}

fn icone_do_app(id: &str, lado: u32) -> Option<Pixmap> {
    let i = item(&format!("shell:AppsFolder\\{id}"))?;
    imagens::ajustado(imagem(&i, 256, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)?, lado)
}

/// Miniatura do arquivo, ou o ícone do tipo dele.
fn miniatura(caminho: &str, lado: u32) -> Option<Pixmap> {
    let p = imagem(&item(caminho)?, lado as i32, SIIGBF_RESIZETOFIT)?;
    // centraliza as que não são quadradas
    let mut q = Pixmap::new(lado, lado)?;
    let (dx, dy) = ((lado as i32 - p.width() as i32) / 2, (lado as i32 - p.height() as i32) / 2);
    q.draw_pixmap(dx, dy, p.as_ref(), &Default::default(), Default::default(), None);
    Some(q)
}

fn arquivo(p: &Path) -> Arquivo {
    Arquivo {
        caminho: p.to_string_lossy().to_string(),
        nome: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        pasta: p.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
    }
}

/// Os últimos arquivos abertos, pela pasta "Recentes" do Windows.
fn recentes(quantos: usize) -> Vec<Arquivo> {
    let Some(r) = std::env::var_os("APPDATA") else { return vec![] };
    let mut v: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(Path::new(&r).join("Microsoft\\Windows\\Recent"))
        .map(|d| {
            d.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<Arquivo> = vec![];
    for (_, l) in v.into_iter().take(60) {
        let Some(alvo) = crate::apps::alvo_do_atalho(&l) else { continue };
        // pastas de rede podem demorar para responder
        if alvo.starts_with("\\\\") {
            continue;
        }
        let p = Path::new(&alvo);
        if p.is_file() && !out.iter().any(|a| a.caminho.eq_ignore_ascii_case(&alvo)) {
            out.push(arquivo(p));
            if out.len() == quantos {
                break;
            }
        }
    }
    out
}

fn pessoa() -> (String, Option<Arc<Pixmap>>) {
    let mut b = [0u16; 256];
    let mut n = 256u32;
    let nome = unsafe {
        match GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) {
            true => String::from_utf16_lossy(&b[..n as usize]),
            false => std::env::var("USERNAME").unwrap_or_default(),
        }
    };
    let foto = || -> Option<Arc<Pixmap>> {
        // o Windows deixa cópias da foto da conta, em vários tamanhos, nesta pasta
        let base = std::env::var_os("PUBLIC")?;
        let mut achadas: Vec<(SystemTime, PathBuf)> = vec![];
        for d in std::fs::read_dir(Path::new(&base).join("AccountPictures")).ok()?.flatten() {
            // só dá para listar a pasta da própria conta
            for e in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                if e.file_name().to_string_lossy().contains("-Image192") {
                    achadas.push((e.metadata().ok()?.modified().ok()?, e.path()));
                }
            }
        }
        achadas.sort();
        let p = achadas.pop()?.1;
        imagens::do_arquivo(&p.to_string_lossy(), 96).ok().map(Arc::new)
    };
    (nome, foto())
}

// ------------------------------------------------------------------ o processo auxiliar

struct Cano<W: Write>(W);

impl<W: Write> Cano<W> {
    fn numero(&mut self, n: u32) {
        let _ = self.0.write_all(&n.to_le_bytes());
    }
    fn texto(&mut self, s: &str) {
        self.numero(s.len() as u32);
        let _ = self.0.write_all(s.as_bytes());
    }
    fn imagem(&mut self, p: &Pixmap) {
        self.numero(p.width());
        self.numero(p.height());
        let _ = self.0.write_all(p.data());
    }
    fn icone(&mut self, chave: &str, p: &Pixmap) {
        let _ = self.0.write_all(b"I");
        self.texto(chave);
        self.imagem(p);
        let _ = self.0.flush();
    }
    fn arquivos(&mut self, v: &[Arquivo]) {
        let _ = self.0.write_all(b"R");
        self.numero(v.len() as u32);
        for a in v {
            self.texto(&a.caminho);
            self.texto(&a.nome);
            self.texto(&a.pasta);
        }
        let _ = self.0.flush();
    }
}

/// Corpo do processo auxiliar. `modo` é "--vitrine" ou "--procurar"; o resto vem pela entrada.
pub fn ajudante(modo: &str, lado: u32) {
    let mut entrada = String::new();
    let _ = std::io::stdin().read_to_string(&mut entrada);
    let mut c = Cano(BufWriter::with_capacity(64 * 1024, std::io::stdout()));
    crate::casca::com_casca(|| match modo {
        "--vitrine" => vitrine(&mut c, lado, entrada.lines().collect()),
        _ => {
            let v = achar(entrada.trim());
            c.arquivos(&v);
            for a in v {
                if let Some(i) = miniatura(&a.caminho, lado) {
                    c.icone(&a.caminho, &i);
                }
            }
        }
    });
    let _ = c.0.flush();
}

/// `tem`: chaves dos ícones que o Cais já guardou, para não refazer.
fn vitrine(c: &mut Cano<impl Write>, lado: u32, tem: HashSet<&str>) {
    let lista = apps();
    let _ = c.0.write_all(b"A");
    c.numero(lista.len() as u32);
    for a in &lista {
        c.texto(&a.id);
        c.texto(&a.nome);
        c.texto(&a.exe);
        c.numero(a.uso.to_bits());
        c.numero(a.oculto as u32);
    }
    let _ = c.0.flush();
    let r = recentes(6);
    c.arquivos(&r);
    for a in &r {
        if !tem.contains(a.caminho.as_str()) {
            if let Some(i) = miniatura(&a.caminho, lado * 34 / 52) {
                c.icone(&a.caminho, &i);
            }
        }
    }
    let (nome, foto) = pessoa();
    let _ = c.0.write_all(b"P");
    c.texto(&nome);
    c.numero(foto.is_some() as u32);
    if let Some(f) = foto {
        c.imagem(&f);
    }
    // primeiro o que aparece sem rolar
    let mut ordem: Vec<&App> = lista.iter().filter(|a| a.uso > 0.0).collect();
    ordem.sort_by(|a, b| b.uso.total_cmp(&a.uso));
    ordem.truncate(14);
    ordem.extend(lista.iter().filter(|a| !a.oculto));
    ordem.extend(lista.iter().filter(|a| a.oculto));
    let mut feitos = tem;
    for a in ordem {
        if feitos.insert(&a.id) {
            if let Some(i) = icone_do_app(&a.id, lado) {
                c.icone(&a.id, &i);
            }
        }
    }
}

/// Tipos de arquivo que só interessam aos programas.
const TECNICOS: &[&str] = &[
    "asset", "bin", "bsp", "bundle", "cab", "cache", "cat", "class", "dat", "db", "dll", "etl", "idx", "inf", "ini", "json", "lib", "lock", "log",
    "manifest", "map", "meta", "mui", "o", "obj", "pak", "pdb", "pf", "properties", "pyc", "resource", "rlib", "rmeta", "so", "sys", "tmp", "uasset",
    "umap", "upk", "vpk", "xml", "xnb",
];
/// Pastas em que ninguém guarda arquivo seu.
const PASTAS_DE_PROGRAMA: &[&str] =
    &["$recycle.bin", ".cache", ".cargo", ".git", ".rustup", "__pycache__", "appdata", "node_modules", "site-packages", "steamapps"];

/// Quanto um arquivo achado combina com o que foi digitado. Zero: nem aparece.
fn peso(caminho: &str, busca: &str) -> f32 {
    let p = Path::new(caminho);
    let tipo = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let partes: Vec<String> = p.parent().into_iter().flat_map(|p| p.iter()).map(|c| c.to_string_lossy().to_lowercase()).collect();
    if TECNICOS.contains(&tipo.as_str()) || partes.iter().any(|c| PASTAS_DE_PROGRAMA.contains(&c.as_str())) {
        return 0.0;
    }
    let nome = |n: Option<&std::ffi::OsStr>| n.map(|n| crate::busca::simples(&n.to_string_lossy())).unwrap_or_default();
    let n = crate::busca::nota(&nome(p.file_stem()), busca).max(crate::busca::nota(&nome(p.file_name()), busca));
    // letras soltas no meio do nome não bastam
    if n < 50.0 {
        return 0.0;
    }
    // quanto mais fundo na pasta, menos provável que seja o que a pessoa quer
    n - partes.len() as f32 * 0.8
}

/// Procura arquivos pelo nome no índice do Windows, e traz só os que combinam mais.
fn achar(busca: &str) -> Vec<Arquivo> {
    let simples = crate::busca::simples(busca);
    let ini = Instant::now();
    let mut v: Vec<(f32, Arquivo)> = vec![];
    // primeiro nomes com uma palavra que começa assim; se não houver, em qualquer parte do nome
    for op in [COP_WORD_STARTSWITH, COP_VALUE_CONTAINS] {
        let mut vistos = 0;
        let mut f = || -> Result<()> {
            unsafe {
                let cf: IConditionFactory2 = CoCreateInstance(&ConditionFactory, None, CLSCTX_INPROC_SERVER)?;
                let b = HSTRING::from(busca);
                let c: ICondition = cf.CreateStringLeaf(&PKEY_ItemNameDisplay, op, &b, PCWSTR::null(), CONDITION_CREATION_DEFAULT)?;
                let s: ISearchFolderItemFactory = CoCreateInstance(&SearchFolderItemFactory, None, CLSCTX_INPROC_SERVER)?;
                s.SetCondition(&c)?;
                let perfil: IShellItem = SHGetKnownFolderItem(&FOLDERID_Profile, KF_FLAG_DEFAULT, None)?;
                let onde: IShellItemArray = SHCreateShellItemArrayFromShellItem(&perfil)?;
                s.SetScope(&onde)?;
                percorrer(&s.GetShellItem::<IShellItem>()?, |i| {
                    vistos += 1;
                    if let Ok(p) = i.GetDisplayName(SIGDN_FILESYSPATH).map(texto) {
                        let n = peso(&p, &simples);
                        if n > 0.0 && !v.iter().any(|a| a.1.caminho == p) {
                            v.push((n, arquivo(Path::new(&p))));
                        }
                    }
                    vistos < 600 && ini.elapsed() < Duration::from_millis(2500)
                })
            }
        };
        let _ = f();
        if v.len() >= 3 {
            break;
        }
    }
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v.truncate(6);
    v.into_iter().map(|a| a.1).collect()
}

// ------------------------------------------------------------------ do lado do Cais

struct Leitor<R: Read>(R);

impl<R: Read> Leitor<R> {
    fn bytes(&mut self, n: usize) -> Option<Vec<u8>> {
        // nada do que vem passa disto; mais que isso é defeito
        if n > 4 << 20 {
            return None;
        }
        let mut v = vec![0; n];
        self.0.read_exact(&mut v).ok()?;
        Some(v)
    }
    fn numero(&mut self) -> Option<u32> {
        let mut b = [0; 4];
        self.0.read_exact(&mut b).ok()?;
        Some(u32::from_le_bytes(b))
    }
    fn texto(&mut self) -> Option<String> {
        let n = self.numero()? as usize;
        String::from_utf8(self.bytes(n)?).ok()
    }
    fn imagem(&mut self) -> Option<Arc<Pixmap>> {
        let (w, h) = (self.numero()?, self.numero()?);
        if w > 512 || h > 512 {
            return None;
        }
        let d = self.bytes((w * h * 4) as usize)?;
        Pixmap::from_vec(d, tiny_skia::IntSize::from_wh(w, h)?).map(Arc::new)
    }
    /// A próxima notícia, ou `None` quando o auxiliar termina.
    fn proxima(&mut self) -> Option<Novidade> {
        let mut t = [0];
        self.0.read_exact(&mut t).ok()?;
        Some(match t[0] {
            b'A' => {
                let mut v = vec![];
                for _ in 0..self.numero()?.min(5000) {
                    let (id, nome, exe) = (self.texto()?, self.texto()?, self.texto()?);
                    let (uso, oculto) = (f32::from_bits(self.numero()?), self.numero()? != 0);
                    v.push(App { chave: simples(&nome), id, nome, exe, uso, oculto });
                }
                Novidade::Apps(v)
            }
            b'R' => {
                let mut v = vec![];
                for _ in 0..self.numero()?.min(100) {
                    v.push(Arquivo { caminho: self.texto()?, nome: self.texto()?, pasta: self.texto()? });
                }
                Novidade::Recentes(v)
            }
            b'I' => Novidade::Icone(self.texto()?, self.imagem()?),
            b'P' => {
                let nome = self.texto()?;
                Novidade::Pessoa { nome, foto: if self.numero()? != 0 { Some(self.imagem()?) } else { None } }
            }
            _ => return None,
        })
    }
}

fn chamar(modo: &str, lado: u32, entrada: &str) -> Option<Child> {
    const SEM_JANELA_E_SEM_PRESSA: u32 = 0x0800_0000 | 0x0000_4000;
    let mut p = Command::new(std::env::current_exe().ok()?)
        .args([modo, &lado.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(SEM_JANELA_E_SEM_PRESSA)
        .spawn()
        .inspect_err(|e| crate::log!("auxiliar: {e}"))
        .ok()?;
    if let Some(mut i) = p.stdin.take() {
        let _ = i.write_all(entrada.as_bytes());
    }
    Some(p)
}

pub fn iniciar(avisa: Avisa) -> Sender<Pedido> {
    let (tx, rx) = channel::<Pedido>();
    std::thread::Builder::new()
        .name("vitrine".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut tem: HashSet<String> = HashSet::new();
            let mut lado_antes = 0;
            while let Ok(mut p) = rx.recv() {
                // só o último pedido interessa
                while let Ok(q) = rx.try_recv() {
                    p = q;
                }
                if p.lado != lado_antes {
                    tem.clear();
                    lado_antes = p.lado;
                }
                let conhecidos = tem.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n");
                let Some(mut f) = chamar("--vitrine", p.lado, &conhecidos) else { continue };
                if let Some(o) = f.stdout.take() {
                    let mut l = Leitor(BufReader::new(o));
                    while let Some(n) = l.proxima() {
                        if let Novidade::Icone(k, _) = &n {
                            tem.insert(k.clone());
                        }
                        avisa.mandar(Nova::Inicio(n));
                    }
                }
                let _ = f.wait();
            }
        })
        .ok();
    tx
}

/// A busca mais nova; as anteriores param sozinhas.
static VEZ: AtomicU32 = AtomicU32::new(0);

/// Procura arquivos e espera o resultado. Só em um fio à parte: pode levar um segundo.
pub fn procurar_agora(busca: &str) -> Vec<Arquivo> {
    let Some(mut f) = chamar("--procurar", 16, busca) else { return vec![] };
    let r = match f.stdout.take().map(|o| Leitor(BufReader::new(o)).proxima()) {
        Some(Some(Novidade::Recentes(v))) => v,
        _ => vec![],
    };
    let _ = f.kill();
    let _ = f.wait();
    r
}

/// Procura arquivos em segundo plano. O resultado chega depois, com o número da vez.
pub fn procurar(avisa: Avisa, busca: String, lado: u32) -> u32 {
    let vez = VEZ.fetch_add(1, Ordering::SeqCst) + 1;
    if busca.chars().count() < 2 {
        return vez;
    }
    std::thread::spawn(move || {
        let velha = || VEZ.load(Ordering::SeqCst) != vez;
        // espera a pessoa parar de digitar
        std::thread::sleep(Duration::from_millis(170));
        if velha() {
            return;
        }
        let Some(mut f) = chamar("--procurar", lado, &busca) else { return };
        if let Some(o) = f.stdout.take() {
            let mut l = Leitor(BufReader::new(o));
            while let Some(n) = l.proxima() {
                if velha() {
                    break;
                }
                avisa.mandar(Nova::Inicio(match n {
                    Novidade::Recentes(arquivos) => Novidade::Achados { vez, arquivos },
                    n => n,
                }));
            }
        }
        let _ = f.kill();
        let _ = f.wait();
    });
    vez
}

#[cfg(test)]
mod testes {
    #[test]
    fn arquivos_de_gente_antes_dos_de_programa() {
        let p = |c: &str, b: &str| super::peso(c, b);
        assert_eq!(p(r"C:\Users\eu\Documents\My Games\ESportsTeam_SF.upk", "steam"), 0.0);
        assert_eq!(p(r"C:\Users\eu\AppData\Roaming\steam notas.txt", "steam"), 0.0);
        assert!(p(r"C:\Users\eu\Downloads\SteamSetup.exe", "steam") > 90.0);
        assert!(p(r"C:\Users\eu\Desktop\Culto de Natal.pptx", "natal") > p(r"C:\Users\eu\Desktop\a\b\c\Culto de Natal.pptx", "natal"));
        assert!(p(r"C:\Users\eu\Desktop\orçamento.xlsx", "orcamento") > 100.0);
    }

    use super::*;

    #[test]
    fn o_que_entra_no_cano_sai_igual() {
        let mut b = vec![];
        let mut c = Cano(&mut b);
        let a = Arquivo { caminho: "C:\\ç\\á.txt".into(), nome: "á.txt".into(), pasta: "ç".into() };
        c.arquivos(&[a.clone(), a.clone()]);
        let mut p = Pixmap::new(3, 2).unwrap();
        p.data_mut()[5] = 7;
        c.icone("x", &p);
        let mut l = Leitor(&b[..]);
        assert!(matches!(l.proxima(), Some(Novidade::Recentes(v)) if v == [a.clone(), a]));
        assert!(matches!(l.proxima(), Some(Novidade::Icone(k, q)) if k == "x" && *q == p));
        assert!(l.proxima().is_none());
        // um cano cortado no meio não derruba ninguém
        assert!(Leitor(&b[..b.len() - 4]).proxima().is_some());
        assert_eq!(rot13("Zvpebfbsg"), "Microsoft");
    }
}
