//! O que o menu Iniciar mostra: apps instalados, os mais usados, arquivos recentes e a busca de
//! arquivos. Tudo sai do próprio Windows, em um fio separado, e chega aos poucos.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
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

pub enum Pedido {
    /// Lista os apps e os recentes; os ícones vêm em seguida, no tamanho dado em pixels.
    Tudo { lado: u32 },
    Nomes,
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
    const PARTES: [&str; 17] = [
        "uninstall", "desinstal", "readme", "leia me", "release notes", "faq", "documentation", "documentacao", "manual", "website",
        "web site", "help", "ajuda do", "license", "licenca", "changelog", "bug report",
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

pub fn iniciar(avisa: Avisa) -> Sender<Pedido> {
    let (tx, rx) = channel::<Pedido>();
    std::thread::Builder::new()
        .name("vitrine".into())
        .stack_size(1024 * 1024)
        .spawn(move || {
            crate::casca::com_casca(|| {
                let mandar = |n: Novidade| avisa.mandar(Nova::Inicio(n));
                let mut lista: Vec<App> = vec![];
                let mut quando: Option<Instant> = None;
                let mut prontos: HashMap<String, u32> = HashMap::new();
                while let Ok(p) = rx.recv() {
                    if quando.is_none_or(|q| q.elapsed() > Duration::from_secs(20)) {
                        lista = apps();
                        quando = Some(Instant::now());
                        mandar(Novidade::Apps(lista.clone()));
                    }
                    let Pedido::Tudo { lado } = p else { continue };
                    let (nome, foto) = pessoa();
                    mandar(Novidade::Pessoa { nome, foto });
                    let r = recentes(6);
                    mandar(Novidade::Recentes(r.clone()));
                    // primeiro o que aparece sem rolar
                    let mut ordem: Vec<&App> = lista.iter().filter(|a| a.uso > 0.0).collect();
                    ordem.sort_by(|a, b| b.uso.total_cmp(&a.uso));
                    ordem.truncate(14);
                    ordem.extend(lista.iter().filter(|a| !a.oculto));
                    ordem.extend(lista.iter().filter(|a| a.oculto));
                    let mini = lado * 34 / 52;
                    for a in &r {
                        if prontos.get(&a.caminho) != Some(&mini) {
                            if let Some(i) = miniatura(&a.caminho, mini) {
                                prontos.insert(a.caminho.clone(), mini);
                                mandar(Novidade::Icone(a.caminho.clone(), Arc::new(i)));
                            }
                        }
                    }
                    for a in ordem {
                        if prontos.get(&a.id) == Some(&lado) {
                            continue;
                        }
                        prontos.insert(a.id.clone(), lado);
                        if let Some(i) = icone_do_app(&a.id, lado) {
                            mandar(Novidade::Icone(a.id.clone(), Arc::new(i)));
                        }
                    }
                }
            })
        })
        .ok();
    tx
}

/// A busca mais nova; as anteriores param sozinhas.
static VEZ: AtomicU32 = AtomicU32::new(0);

/// Procura arquivos pelo nome no índice do Windows. O resultado chega depois, com o número da vez.
pub fn procurar(avisa: Avisa, busca: String, lado: u32) -> u32 {
    let vez = VEZ.fetch_add(1, Ordering::SeqCst) + 1;
    if busca.chars().count() < 2 {
        return vez;
    }
    std::thread::spawn(move || {
        // espera a pessoa parar de digitar
        std::thread::sleep(Duration::from_millis(170));
        if VEZ.load(Ordering::SeqCst) != vez {
            return;
        }
        crate::casca::com_casca(|| {
            let mut v = vec![];
            let mut f = || -> Result<()> {
                unsafe {
                    let cf: IConditionFactory2 = CoCreateInstance(&ConditionFactory, None, CLSCTX_INPROC_SERVER)?;
                    let b = HSTRING::from(&busca);
                    let c: ICondition =
                        cf.CreateStringLeaf(&PKEY_ItemNameDisplay, COP_VALUE_CONTAINS, &b, PCWSTR::null(), CONDITION_CREATION_DEFAULT)?;
                    let s: ISearchFolderItemFactory = CoCreateInstance(&SearchFolderItemFactory, None, CLSCTX_INPROC_SERVER)?;
                    s.SetCondition(&c)?;
                    let perfil: IShellItem = SHGetKnownFolderItem(&FOLDERID_Profile, KF_FLAG_DEFAULT, None)?;
                    let onde: IShellItemArray = SHCreateShellItemArrayFromShellItem(&perfil)?;
                    s.SetScope(&onde)?;
                    let ini = Instant::now();
                    percorrer(&s.GetShellItem::<IShellItem>()?, |i| {
                        if let Ok(p) = i.GetDisplayName(SIGDN_FILESYSPATH).map(texto) {
                            v.push(arquivo(Path::new(&p)));
                        }
                        v.len() < 8 && VEZ.load(Ordering::SeqCst) == vez && ini.elapsed() < Duration::from_secs(4)
                    })
                }
            };
            if let Err(e) = f() {
                crate::log!("busca de arquivos: {e}");
            }
            if VEZ.load(Ordering::SeqCst) != vez {
                return;
            }
            avisa.mandar(Nova::Inicio(Novidade::Achados { vez, arquivos: v.clone() }));
            for a in v {
                if let Some(i) = miniatura(&a.caminho, lado) {
                    avisa.mandar(Nova::Inicio(Novidade::Icone(a.caminho, Arc::new(i))));
                }
            }
        });
    });
    vez
}
