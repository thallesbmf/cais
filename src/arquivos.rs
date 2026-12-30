//! A janela de Arquivos. A lista do meio é a do próprio Windows, então copiar, renomear e arrastar
//! continuam iguais, e o menu do botão direito tem as mesmas opções; o desenho em volta é do Cais.
//!
//! Roda em um processo só dela: se uma extensão de outro programa travar aqui dentro, a ilha e a
//! dock nem percebem.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tiny_skia::Color;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, FILE_ATTRIBUTE_DIRECTORY};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::Search::Common::*;
use windows::Win32::System::Search::*;
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Controls::{SetWindowTheme, MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::campo::{self, Campo};
use crate::config::Config;
use crate::dialogo::{Dialogo, Para};
use crate::grafico::*;
use crate::icones::Ico;
use crate::sistema;
use crate::texto::*;
use crate::ui::*;

mod espaco;
use crate::tamanhos::{legivel, Conta};
use espaco::Espaco;

pub const CLASSE: PCWSTR = w!("CaisArquivos");
const CAIXA: PCWSTR = w!("CaisArquivosLista");
const LADO: f32 = 212.0;
const TOPO: f32 = 54.0;
const PE: f32 = 30.0;
/// Altura de um lugar na lateral.
const LINHA: f32 = 30.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum A {
    Lugar(usize),
    Voltar,
    Avancar,
    Trilha(usize),
    Modo(Modo),
    /// Mostra ou tira "o que ocupa espaço".
    Espaco,
    Linha(usize),
    Mais,
    PastaNova,
    Busca,
    Limpar,
    Tamanho,
    Fechar,
    Minimizar,
    Maximizar,
    /// No lugar da janela de Abrir ou Salvar de um programa.
    Nome,
    Tipo,
    Confirmar,
    Cancelar,
    DoWindows,
}

/// Jeitos de mostrar a pasta.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Modo {
    Icones,
    Lista,
    Detalhes,
}

impl Modo {
    fn do_windows(self) -> FOLDERVIEWMODE {
        match self {
            Modo::Icones => FVM_ICON,
            Modo::Lista => FVM_LIST,
            Modo::Detalhes => FVM_DETAILS,
        }
    }
    fn nome(self) -> &'static str {
        match self {
            Modo::Icones => "icones",
            Modo::Lista => "lista",
            Modo::Detalhes => "detalhes",
        }
    }
}

/// O que aconteceu com a janela, para ser tratado fora das chamadas do Windows.
#[derive(Clone, Debug)]
enum E {
    Move(i32, i32),
    Sai,
    Baixo(i32, i32),
    Cima(i32, i32),
    Dois,
    Roda(i32),
    Letra(char),
    Tecla(VIRTUAL_KEY),
    Foco(bool),
    Navegou(IShellItem),
    Vista,
    Falhou,
    Tamanho,
    Dpi,
    Tema,
    Relogio,
    Quadro,
    Voltar,
    Avancar,
    /// O que está marcado na lista mudou.
    Marcou,
    /// Escolheram um arquivo com dois cliques ou Enter.
    Escolheu,
}

/// O que mexe com a lista do Windows: ela responde chamando esta janela de volta, e por isso só
/// é feito quando nada daqui está em uso.
enum Depois {
    Ir(IShellItem),
    Viajar(u32),
    Buscar(String),
    Ajeitar(Modo, i32),
    Menu(i32, i32),
    /// O botão direito na lista, neste ponto da tela. Sem ponto, foi pelo teclado.
    MenuDaLista(Option<(i32, i32)>),
    PastaNova,
    Focar,
    Marcar(String),
    /// Mostra ou esconde a lista do Windows.
    Lista(bool),
    /// A lista dos tipos de arquivo, aberta neste ponto.
    Tipos(i32, i32),
    /// Leva a escolha para a janela do programa.
    Confirmar,
    Reler,
}

thread_local! {
    static FILA: RefCell<VecDeque<E>> = const { RefCell::new(VecDeque::new()) };
    static DEPOIS: RefCell<VecDeque<Depois>> = const { RefCell::new(VecDeque::new()) };
    static J: RefCell<Option<Janela>> = const { RefCell::new(None) };
    static TELA: RefCell<Option<Tela>> = const { RefCell::new(None) };
    /// Onde há algo para clicar, em pixels, e o botão verde: o resto da moldura arrasta a janela.
    static CLICAVEIS: RefCell<(Vec<RECT>, RECT)> = const { RefCell::new((Vec::new(), RECT { left: 0, top: 0, right: 0, bottom: 0 })) };
    static ESCALA: Cell<f32> = const { Cell::new(1.0) };
}

fn anotar(e: E) {
    FILA.with(|f| f.borrow_mut().push_back(e));
}

fn depois(d: Depois) {
    DEPOIS.with(|f| f.borrow_mut().push_back(d));
}

fn com<R>(f: impl FnOnce(&mut Janela) -> R) -> Option<R> {
    J.with(|j| j.try_borrow_mut().ok().and_then(|mut j| j.as_mut().map(f)))
}

// ------------------------------------------------------------------ avisos da lista

#[implement(IExplorerBrowserEvents)]
struct Ouvinte;

impl IExplorerBrowserEvents_Impl for Ouvinte_Impl {
    fn OnNavigationPending(&self, _: *const ITEMIDLIST) -> Result<()> {
        Ok(())
    }
    fn OnViewCreated(&self, _: Ref<'_, IShellView>) -> Result<()> {
        anotar(E::Vista);
        Ok(())
    }
    fn OnNavigationComplete(&self, p: *const ITEMIDLIST) -> Result<()> {
        if let Ok(i) = unsafe { SHCreateItemFromIDList::<IShellItem>(p) } {
            anotar(E::Navegou(i));
        }
        Ok(())
    }
    fn OnNavigationFailed(&self, _: *const ITEMIDLIST) -> Result<()> {
        anotar(E::Falhou);
        Ok(())
    }
}

// ------------------------------------------------------------------ escolhendo para um programa

/// O que a janela de Abrir ou Salvar do programa espera.
struct Escolha {
    d: Dialogo,
    titulo: String,
    botao: String,
    nome: Campo,
    foco: bool,
    tipos: Vec<String>,
    tipo: usize,
    /// O clique já foi dado, e falta ver se a janela do programa fechou ou perguntou algo.
    esperando: Option<Instant>,
    perguntou: bool,
    /// O teclado já foi para a lista, na chegada.
    comecou: bool,
}

thread_local! {
    /// Os finais de nome que aparecem na lista. Vazio: todos.
    static SO_ESTES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static SO_PASTAS: Cell<bool> = const { Cell::new(false) };
}

/// O serviço com que a lista procura quem a hospeda.
const SID_HOSPEDE: GUID = GUID::from_u128(0x000214F1_0000_0000_C000_000000000046);

/// A lista do Windows pergunta aqui o que mostrar, e avisa quando um arquivo é escolhido.
#[implement(IServiceProvider, ICommDlgBrowser)]
struct Porteiro;

impl IServiceProvider_Impl for Porteiro_Impl {
    fn QueryService(&self, qual: *const GUID, riid: *const GUID, saida: *mut *mut core::ffi::c_void) -> Result<()> {
        unsafe {
            *saida = std::ptr::null_mut();
            if *qual != SID_HOSPEDE {
                return Err(E_NOINTERFACE.into());
            }
            let eu: IServiceProvider = self.to_interface();
            Interface::query(&eu, riid, saida).ok()
        }
    }
}

impl ICommDlgBrowser_Impl for Porteiro_Impl {
    fn OnDefaultCommand(&self, v: Ref<'_, IShellView>) -> Result<()> {
        let arquivo = v.as_ref().and_then(|v| v.cast::<IFolderView2>().ok()).is_some_and(|v| marcados(&v).iter().any(|p| p.is_file()));
        if arquivo {
            anotar(E::Escolheu);
            return Ok(());
        }
        // as pastas a lista abre sozinha
        Err(Error::from_hresult(S_FALSE))
    }
    fn OnStateChange(&self, _: Ref<'_, IShellView>, o_que: u32) -> Result<()> {
        if o_que == CDBOSC_SELCHANGE {
            anotar(E::Marcou);
        }
        Ok(())
    }
    fn IncludeObject(&self, v: Ref<'_, IShellView>, p: *const ITEMIDLIST) -> Result<()> {
        let fora = || Error::from_hresult(S_FALSE);
        let so_pastas = SO_PASTAS.get();
        SO_ESTES.with(|e| {
            let e = e.borrow();
            if e.is_empty() && !so_pastas {
                return Ok(());
            }
            let v: IFolderView = v.ok()?.cast()?;
            let i: IShellItem = unsafe {
                let pasta: IShellFolder = v.GetFolder()?;
                SHCreateItemWithParent(None, &pasta, p)?
            };
            // um .zip se diz pasta, mas para um programa ele é um arquivo
            let a = unsafe { i.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM) }.unwrap_or_default();
            if a.contains(SFGAO_FOLDER) && !a.contains(SFGAO_STREAM) {
                return Ok(());
            }
            let n = nome_de(&i, SIGDN_PARENTRELATIVEPARSING).to_lowercase();
            if !so_pastas && e.iter().any(|f| n.ends_with(f)) { Ok(()) } else { Err(fora()) }
        })
    }
}

impl Escolha {
    fn nova(d: Dialogo) -> Escolha {
        let (tipos, tipo) = d.tipos();
        let mut e = Escolha { d, titulo: d.titulo(), botao: d.botao(), nome: Campo::default(), foco: d.para == Para::Salvar, tipos, tipo, esperando: None, perguntou: false, comecou: false };
        e.escrever(&d.nome());
        e.filtrar();
        e
    }

    /// Põe um nome no campo, com o começo dele marcado: digitar troca o nome e mantém o final.
    fn escrever(&mut self, s: &str) {
        self.nome.letras = s.chars().collect();
        let ponto = s.chars().count() - s.rsplit_once('.').map_or(0, |p| p.1.chars().count() + 1);
        (self.nome.ancora, self.nome.cursor) = (0, ponto);
    }

    fn filtrar(&self) {
        let v = match self.d.para {
            Para::Pasta => vec![],
            _ => self.tipos.get(self.tipo).map(|t| crate::dialogo::extensoes(t)).unwrap_or_default(),
        };
        SO_ESTES.with(|e| *e.borrow_mut() = v);
        SO_PASTAS.set(self.d.para == Para::Pasta);
    }

    fn alto(&self) -> f32 {
        if self.tipos.is_empty() { 60.0 } else { 98.0 }
    }
}

/// Um endereço como a janela do programa escreve: um caminho, ou o nome de um dos lugares da lateral.
fn pasta_escrita(s: &str) -> Option<IShellItem> {
    if std::path::Path::new(s).is_dir() {
        return item_de(s);
    }
    lugares().0.into_iter().find(|l| l.nome.eq_ignore_ascii_case(s)).map(|l| l.item)
}

// ------------------------------------------------------------------ lugares

struct Lugar {
    nome: String,
    detalhe: String,
    icone: Ico,
    item: IShellItem,
    chave: String,
}

enum Fila {
    Titulo(&'static str),
    Lugar(usize),
}

fn nome_de(i: &IShellItem, qual: SIGDN) -> String {
    unsafe {
        i.GetDisplayName(qual)
            .map(|p| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            })
            .unwrap_or_default()
    }
}

/// O mesmo lugar pode chegar por caminhos diferentes (preso no Acesso rápido, dentro do
/// computador); o endereço no disco é um só.
fn chave(i: &IShellItem) -> String {
    let c = nome_de(i, SIGDN_FILESYSPATH);
    (if c.is_empty() { nome_de(i, SIGDN_DESKTOPABSOLUTEPARSING) } else { c }).to_lowercase()
}

fn item_de(caminho: &str) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(caminho), None).ok() }
}

/// "412 GB livres"
fn livre(raiz: &str) -> Option<String> {
    let mut l = 0u64;
    unsafe {
        GetDiskFreeSpaceExW(&HSTRING::from(raiz), None, None, Some(&mut l)).ok()?;
    }
    let g = l as f64 / (1u64 << 30) as f64;
    Some(if g >= 1024.0 { format!("{:.1} TB livres", g / 1024.0).replace('.', ",") } else { format!("{g:.0} GB livres") })
}

fn lugares() -> (Vec<Lugar>, Vec<Fila>) {
    let (mut v, mut f): (Vec<Lugar>, Vec<Fila>) = (vec![], vec![]);
    let por = |v: &mut Vec<Lugar>, f: &mut Vec<Fila>, i: Option<IShellItem>, icone: Ico, detalhe: String| {
        let Some(item) = i else { return };
        let chave = chave(&item);
        if v.iter().any(|l| l.chave == chave) {
            return;
        }
        f.push(Fila::Lugar(v.len()));
        v.push(Lugar { nome: nome_de(&item, SIGDN_NORMALDISPLAY), detalhe, icone, item, chave });
    };
    let conhecida = |id: &GUID| unsafe { SHGetKnownFolderItem::<IShellItem>(id, KF_FLAG_DEFAULT, None).ok() };
    f.push(Fila::Titulo("Favoritos"));
    for (id, icone) in [
        (&FOLDERID_Recent, Ico::Tempo),
        (&FOLDERID_Desktop, Ico::Mesa),
        (&FOLDERID_Downloads, Ico::Baixar),
        (&FOLDERID_Documents, Ico::Documento),
        (&FOLDERID_Pictures, Ico::Imagem),
        (&FOLDERID_Music, Ico::Notas),
        (&FOLDERID_Videos, Ico::Filme),
    ] {
        por(&mut v, &mut f, conhecida(id), icone, String::new());
    }
    // o que a pessoa prendeu no Acesso rápido do Windows
    for i in presas() {
        por(&mut v, &mut f, Some(i), Ico::Pasta, String::new());
    }
    f.push(Fila::Titulo("Locais"));
    for l in 'A'..='Z' {
        let r = format!("{l}:\\");
        let tipo = unsafe { GetDriveTypeW(&HSTRING::from(&r)) };
        // 2 é removível, 3 é disco, 4 é rede; leitores vazios ficam de fora
        if matches!(tipo, 2..=4) {
            if let Some(d) = livre(&r) {
                por(&mut v, &mut f, item_de(&r), Ico::Disco, d);
            }
        }
    }
    for p in [std::env::var("OneDrive").ok(), std::env::var("USERPROFILE").ok().map(|p| p + "\\iCloudDrive")].into_iter().flatten() {
        if std::path::Path::new(&p).is_dir() {
            por(&mut v, &mut f, item_de(&p), Ico::Nuvem, String::new());
        }
    }
    por(&mut v, &mut f, conhecida(&FOLDERID_ComputerFolder), Ico::Monitor, String::new());
    por(&mut v, &mut f, conhecida(&FOLDERID_RecycleBinFolder), Ico::Lixeira, String::new());
    (v, f)
}

/// Pastas presas no Acesso rápido.
fn presas() -> Vec<IShellItem> {
    let mut v = vec![];
    let mut f = || -> Result<()> {
        unsafe {
            let raiz = item_de("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}").ok_or_else(Error::empty)?;
            let e: IEnumShellItems = raiz.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut um = [None];
                let mut n = 0;
                e.Next(&mut um, Some(&mut n))?;
                let Some(i) = um[0].take().filter(|_| n == 1) else { return Ok(()) };
                // System.Home.IsPinned
                let k = PROPERTYKEY { fmtid: GUID::from_u128(0x30c8eef4_a832_41e2_ab32_e3c3ca28fd29), pid: 4 };
                let pasta = i.GetAttributes(SFGAO_FOLDER).is_ok_and(|a| a.contains(SFGAO_FOLDER));
                let presa = i.cast::<IShellItem2>().and_then(|i| i.GetBool(&k)).is_ok_and(|b| b.as_bool());
                if pasta && presa && v.len() < 12 {
                    v.push(i);
                }
            }
        }
    };
    let _ = f();
    v
}

/// Do computador até a pasta.
fn trilha(i: &IShellItem) -> Vec<(String, IShellItem)> {
    let mut v = vec![(nome_de(i, SIGDN_NORMALDISPLAY), i.clone())];
    let mut a = i.clone();
    while let Ok(p) = unsafe { a.GetParent() } {
        v.push((nome_de(&p, SIGDN_NORMALDISPLAY), p.clone()));
        a = p;
        if v.len() > 24 {
            break;
        }
    }
    // a raiz de tudo é a área de trabalho, que não ajuda a se achar
    if v.len() > 1 {
        v.pop();
    }
    v.reverse();
    v
}

// ------------------------------------------------------------------ a janela

struct Janela {
    h: HWND,
    /// Janela por fora da lista: corta a borda clara que o Windows põe em volta.
    caixa: HWND,
    lista: IExplorerBrowser,
    tipos: Tipos,
    cfg: Config,
    escuro: bool,
    acento: u32,
    /// O Windows põe o vidro atrás da lateral.
    vidro: bool,
    e: f32,
    larg: i32,
    alt: i32,
    lugares: Vec<Lugar>,
    fila: Vec<Fila>,
    rolou: f32,
    atual: Option<IShellItem>,
    chave: String,
    nome: String,
    trilha: Vec<(String, IShellItem)>,
    /// Quantas pastas há para trás e para a frente, e para onde a viagem de agora vai.
    atras: usize,
    adiante: usize,
    viagem: i32,
    modo: Modo,
    icones: i32,
    busca: Campo,
    buscando: bool,
    foco_busca: bool,
    busca_em: Option<Instant>,
    /// De onde a busca saiu, para voltar.
    antes_da_busca: Option<IShellItem>,
    mouse: Option<(f32, f32)>,
    apertada: Option<Zona<A>>,
    zonas: Vec<Zona<A>>,
    itens: (i32, i32),
    espaco: Option<Espaco>,
    /// O relógio rápido está ligado, e quando foi o último quadro.
    animando: Option<Instant>,
    /// O que está marcado na lista, desde quando, e quanto isso pesa.
    marcados: (Vec<std::path::PathBuf>, Instant),
    peso: Option<Conta>,
    /// Arquivo para marcar assim que a pasta abrir.
    marcar: Option<String>,
    /// Está no lugar da janela de Abrir ou Salvar de um programa.
    escolha: Option<Escolha>,
    na_frente: bool,
    sujo: bool,
}

/// Cores que mudam com o modo claro ou escuro.
impl Janela {
    fn fundo(&self) -> u32 {
        if self.escuro { 0x191919 } else { 0xFFFFFF }
    }
    fn tinta(&self, a: f32) -> Color {
        if self.escuro { branco(a) } else { cor(0x000000, a) }
    }
}

fn guardado() -> std::path::PathBuf {
    crate::registro::pasta().join("arquivos.txt")
}

/// Lugar e tamanho da janela, e o jeito de mostrar, da última vez.
fn lembrar() -> (Option<RECT>, Modo, i32) {
    let s = std::fs::read_to_string(guardado()).unwrap_or_default();
    let v: Vec<&str> = s.split_whitespace().collect();
    let n = |i: usize| v.get(i).and_then(|t| t.parse::<i32>().ok());
    let r = match (n(0), n(1), n(2), n(3)) {
        (Some(left), Some(top), Some(right), Some(bottom)) if right - left > 200 && bottom - top > 200 => Some(RECT { left, top, right, bottom }),
        _ => None,
    };
    let modo = [Modo::Lista, Modo::Detalhes].into_iter().find(|m| v.get(4) == Some(&m.nome())).unwrap_or(Modo::Icones);
    (r, modo, n(5).unwrap_or(96).clamp(48, 256))
}

impl Janela {
    fn nova(h: HWND, modo: Modo, icones: i32, escolha: Option<Escolha>) -> Result<Janela> {
        unsafe {
            let inst = GetModuleHandleW(None)?;
            let caixa = CreateWindowExW(WINDOW_EX_STYLE(0), CAIXA, None, WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 10, 10, Some(h), None, Some(inst.into()), None)?;
            let lista: IExplorerBrowser = CoCreateInstance(&ExplorerBrowser, None, CLSCTX_INPROC_SERVER)?;
            if escolha.is_some() {
                let p: IServiceProvider = Porteiro.into();
                IUnknown_SetSite(&lista, &p)?;
            }
            let fs = FOLDERSETTINGS { ViewMode: modo.do_windows().0 as u32, fFlags: (FWF_AUTOARRANGE.0 | FWF_NOWEBVIEW.0 | FWF_NOCLIENTEDGE.0 | FWF_NOHEADERINALLVIEWS.0) as u32 };
            lista.Initialize(caixa, &RECT { left: 0, top: 0, right: 10, bottom: 10 }, Some(&fs))?;
            lista.SetOptions(EBO_NOBORDER | EBO_NOPERSISTVIEWSTATE)?;
            let o: IExplorerBrowserEvents = Ouvinte.into();
            lista.Advise(&o)?;
            let e = GetDpiForWindow(h).max(96) as f32 / 96.0;
            let (lugares, fila) = lugares();
            let mut j = Janela {
                h,
                caixa,
                lista,
                tipos: Tipos::novo()?,
                cfg: Config::ler(),
                escuro: sistema::modo_escuro(),
                acento: sistema::acento(),
                vidro: false,
                e,
                larg: 0,
                alt: 0,
                lugares,
                fila,
                rolou: 0.0,
                atual: None,
                chave: String::new(),
                nome: String::new(),
                trilha: vec![],
                atras: 0,
                adiante: 0,
                viagem: 0,
                modo,
                icones,
                busca: Campo::default(),
                buscando: false,
                foco_busca: false,
                busca_em: None,
                antes_da_busca: None,
                mouse: None,
                apertada: None,
                zonas: vec![],
                itens: (0, 0),
                espaco: None,
                animando: None,
                marcados: (vec![], Instant::now()),
                peso: None,
                marcar: None,
                escolha,
                na_frente: true,
                sujo: true,
            };
            j.vestir();
            j.medir();
            Ok(j)
        }
    }

    /// Modo escuro, vidro e cantos: o que o Windows desenha em volta.
    fn vestir(&mut self) {
        self.escuro = sistema::modo_escuro();
        self.acento = sistema::acento();
        let n = size_of::<u32>() as u32;
        let liga = |a: i32, v: u32| unsafe { DwmSetWindowAttribute(self.h, DWMWINDOWATTRIBUTE(a), &v as *const u32 as *const _, n).is_ok() };
        liga(DWMWA_USE_IMMERSIVE_DARK_MODE.0, self.escuro as u32);
        // 38 é o material do fundo; 3 é o vidro das janelinhas do Windows 11
        self.vidro = sistema::transparencia() && liga(38, 3);
        let lado = if self.vidro { (LADO * self.e) as i32 } else { 0 };
        let m = MARGINS { cxLeftWidth: lado, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 };
        unsafe {
            let _ = DwmExtendFrameIntoClientArea(self.h, &m);
        }
        self.sujo = true;
    }

    /// Onde a lista do Windows fica, em pixels.
    fn lugar_da_lista(&self) -> RECT {
        let p = |v: f32| (v * self.e).round() as i32;
        RECT { left: p(LADO), top: p(TOPO), right: self.larg, bottom: self.alt - p(PE + self.barra()) }
    }

    /// A altura da barra com o nome e os botões, se esta janela escolhe para um programa.
    fn barra(&self) -> f32 {
        self.escolha.as_ref().map_or(0.0, Escolha::alto)
    }

    /// O que está marcado vai para o campo do nome.
    fn nomear(&mut self) {
        let Some(v) = self.vista() else { return };
        let Some(e) = &mut self.escolha else { return };
        let m = marcados(&v);
        let nome = |p: &std::path::PathBuf| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let quais: Vec<_> = m.iter().filter(|p| p.is_dir() == (e.d.para == Para::Pasta)).collect();
        match quais[..] {
            [] => return,
            [p] => e.escrever(&nome(p)),
            _ if e.d.para == Para::Abrir => e.escrever(&quais.iter().map(|p| format!("\"{}\"", nome(p))).collect::<Vec<_>>().join(" ")),
            [p, ..] => e.escrever(&nome(p)),
        }
        self.sujo = true;
    }

    fn focar_nome(&mut self) {
        if let Some(e) = &mut self.escolha {
            e.foco = true;
            (self.foco_busca, self.sujo) = (false, true);
            unsafe {
                let _ = SetFocus(Some(self.h));
            }
        }
    }

    /// Depois do clique: ou a janela do programa fechou, e esta fecha junto, ou ela perguntou algo.
    fn acompanhar(&mut self) {
        let Some(e) = &mut self.escolha else { return };
        if !e.d.existe() {
            unsafe {
                let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return;
        }
        if !std::mem::replace(&mut e.comecou, true) && !e.foco {
            depois(Depois::Focar);
        }
        let Some(t) = e.esperando else { return };
        if e.d.perguntando() {
            e.perguntou = true;
        } else if e.perguntou || t.elapsed() > Duration::from_millis(1500) {
            // a resposta foi não, ou o nome não serviu: volta para a pessoa escolher de novo
            (e.esperando, e.perguntou) = (None, false);
            unsafe {
                let _ = ShowWindow(self.h, SW_SHOW);
                let _ = SetForegroundWindow(self.h);
            }
            self.focar_nome();
        }
    }

    fn medir(&mut self) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.h, &mut r);
        }
        if (r.right, r.bottom) != (self.larg, self.alt) {
            (self.larg, self.alt, self.sujo) = (r.right.max(1), r.bottom.max(1), true);
            let l = self.lugar_da_lista();
            let (w, h) = (l.right - l.left, l.bottom - l.top);
            unsafe {
                let _ = SetWindowPos(self.caixa, None, l.left, l.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            encaixar(self.caixa, &self.lista);
        }
    }

    fn vista(&self) -> Option<IFolderView2> {
        unsafe { self.lista.GetCurrentView().ok() }
    }

    /// Quantos itens há e quantos estão marcados.
    fn contar(&mut self) {
        let Some(v) = self.vista() else { return };
        let n = |q: _SVGIO| unsafe { v.ItemCount(q) }.unwrap_or(0);
        let novo = (n(SVGIO_ALLVIEW), n(SVGIO_SELECTION));
        let mudou = novo != self.itens;
        self.sujo |= mudou;
        self.itens = novo;
        if self.espaco.is_some() {
            return;
        }
        self.pesar(&v, mudou);
        // a roda do mouse com Ctrl muda o tamanho direto na lista
        let (mut m, mut t) = (FVM_ICON, 0);
        if unsafe { v.GetViewModeAndIconSize(&mut m, &mut t) }.is_ok() {
            let modo = match m {
                FVM_DETAILS => Modo::Detalhes,
                FVM_LIST | FVM_SMALLICON => Modo::Lista,
                _ => Modo::Icones,
            };
            if modo != self.modo || (modo == Modo::Icones && t != self.icones) {
                (self.modo, self.sujo) = (modo, true);
                if modo == Modo::Icones {
                    self.icones = t;
                }
                self.guardar();
            }
        }
    }

    /// Soma o tamanho do que está marcado, pastas inclusive, sem pressa e sem incomodar o disco.
    fn pesar(&mut self, v: &IFolderView2, mudou: bool) {
        if self.itens.1 == 0 {
            self.sujo |= self.peso.take().is_some();
            self.marcados.0.clear();
            return;
        }
        // com muita coisa marcada, só olha de novo quando a quantidade muda
        if mudou || self.itens.1 <= 40 {
            let agora = marcados(v);
            if agora != self.marcados.0 {
                (self.marcados, self.peso) = ((agora, Instant::now()), None);
            }
        }
        match &self.peso {
            Some(p) => self.sujo |= !p.pronta(),
            None if !self.marcados.0.is_empty() && self.marcados.1.elapsed() > Duration::from_millis(300) => {
                (self.peso, self.sujo) = (Some(Conta::nova(&self.marcados.0, true)), true);
            }
            None => {}
        }
    }

    /// Liga e desliga "o que ocupa espaço" para a pasta aberta.
    fn ver_espaco(&mut self, sim: bool) {
        if sim {
            let p = self.atual.as_ref().filter(|_| !self.buscando).map(|i| nome_de(i, SIGDN_FILESYSPATH)).filter(|p| !p.is_empty());
            self.espaco = Some(Espaco::novo(p.map(Into::into)));
            self.animar(true);
        } else {
            self.espaco = None;
        }
        depois(Depois::Lista(!sim));
        self.sujo = true;
    }

    /// Liga o relógio rápido só enquanto há movimento.
    fn animar(&mut self, sim: bool) {
        if sim != self.animando.is_some() {
            self.animando = sim.then(Instant::now);
            unsafe {
                match sim {
                    true => _ = SetTimer(Some(self.h), 2, 15, None),
                    false => _ = KillTimer(Some(self.h), 2),
                }
            }
        }
    }

    fn guardar(&self) {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe {
            if GetWindowPlacement(self.h, &mut p).is_ok() {
                let r = p.rcNormalPosition;
                let _ = std::fs::write(guardado(), format!("{} {} {} {} {} {}", r.left, r.top, r.right, r.bottom, self.modo.nome(), self.icones));
            }
        }
    }

    // ------------------------------------------------------------ eventos

    fn tratar(&mut self, ev: E) {
        let p = |x: i32, y: i32, e: f32| (x as f32 / e, y as f32 / e);
        match ev {
            E::Move(x, y) => {
                self.mouse = Some(p(x, y, self.e));
                if let Some(z) = self.apertada.filter(|z| z.arrasta) {
                    self.arrastar(z, x);
                }
                self.sujo = true;
            }
            E::Sai => (self.mouse, self.sujo) = (None, true),
            E::Baixo(x, y) => {
                let q = p(x, y, self.e);
                self.mouse = Some(q);
                self.apertada = self.zonas.iter().rev().find(|z| z.r.tem(q)).copied();
                if let Some(z) = self.apertada.filter(|z| z.arrasta) {
                    self.arrastar(z, x);
                }
                match self.apertada.map(|z| z.acao) {
                    Some(A::Busca) => self.focar_busca(),
                    Some(A::Nome) => {
                        self.focar_nome();
                        if let Some(e) = &mut self.escolha {
                            (e.nome.ancora, e.nome.cursor) = (0, e.nome.letras.len());
                        }
                    }
                    _ => {}
                }
                self.sujo = true;
            }
            E::Cima(x, y) => {
                let q = p(x, y, self.e);
                let z = self.apertada.take();
                self.sujo = true;
                if let Some(z) = z.filter(|z| !z.arrasta && self.zonas.iter().rev().find(|w| w.r.tem(q)).is_some_and(|w| w.acao == z.acao)) {
                    self.agir(z.acao, x, y);
                } else if z.is_some_and(|z| z.arrasta) {
                    self.guardar();
                }
            }
            E::Marcou => self.nomear(),
            E::Escolheu => {
                self.nomear();
                depois(Depois::Confirmar);
            }
            E::Dois => unsafe {
                let _ = ShowWindow(self.h, if IsZoomed(self.h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            },
            E::Roda(d) => {
                if self.mouse.is_some_and(|m| m.0 < LADO) {
                    self.rolou -= d as f32 / 120.0 * 46.0;
                    self.sujo = true;
                } else if let Some(x) = &mut self.espaco {
                    x.rolar(d as f32 / 120.0, self.alt as f32 / self.e - TOPO - PE);
                    self.animar(true);
                }
            }
            E::Letra(c) if self.foco_busca => {
                let r = self.busca.letra(c);
                self.resposta(r);
            }
            E::Letra(c) => {
                if let Some(e) = self.escolha.as_mut().filter(|e| e.foco) {
                    e.nome.letra(c);
                    self.sujo = true;
                }
            }
            E::Tecla(k) if self.foco_busca => {
                let r = self.busca.tecla(k);
                self.resposta(r);
            }
            E::Tecla(k) => {
                if let Some(e) = self.escolha.as_mut().filter(|e| e.foco) {
                    self.sujo = true;
                    match e.nome.tecla(k) {
                        campo::Pedido::Enviar => depois(Depois::Confirmar),
                        campo::Pedido::Sair => e.d.cancelar(),
                        _ => {}
                    }
                }
            }
            E::Foco(sim) => {
                self.na_frente = sim;
                if sim {
                    // os ajustes podem ter mudado enquanto outra janela estava na frente
                    self.cfg = Config::ler();
                    (self.lugares, self.fila) = lugares();
                } else {
                    self.foco_busca = false;
                }
                self.sujo = true;
            }
            E::Vista => {
                depois(Depois::Ajeitar(self.modo, self.icones));
                self.sujo = true;
            }
            E::Navegou(i) => self.chegou(i),
            E::Falhou => {
                self.viagem = 0;
                self.sujo = true;
            }
            E::Tamanho => self.medir(),
            E::Dpi => {
                self.e = unsafe { GetDpiForWindow(self.h) }.max(96) as f32 / 96.0;
                ESCALA.set(self.e);
                self.larg = 0;
                self.vestir();
                self.medir();
            }
            E::Tema => self.vestir(),
            E::Relogio => {
                if self.busca_em.is_some_and(|t| t <= Instant::now()) {
                    self.busca_em = None;
                    depois(Depois::Buscar(self.busca.texto()));
                }
                if self.na_frente {
                    self.contar();
                }
                self.acompanhar();
                self.sujo |= self.foco_busca || self.escolha.as_ref().is_some_and(|e| e.foco);
            }
            E::Quadro => {
                let dt = self.animando.replace(Instant::now()).map_or(0.016, |t| t.elapsed().as_secs_f32().min(0.05));
                let (desenha, segue) = self.espaco.as_mut().map_or((false, false), |x| x.passo(dt));
                self.sujo |= desenha;
                self.animar(segue);
            }
            E::Voltar => self.viajar(-1),
            E::Avancar => self.viajar(1),
        }
    }

    fn resposta(&mut self, r: campo::Pedido) {
        self.sujo = true;
        match r {
            campo::Pedido::Mudou => self.busca_em = Some(Instant::now() + Duration::from_millis(450)),
            campo::Pedido::Enviar => {
                self.busca_em = None;
                depois(Depois::Buscar(self.busca.texto()));
                depois(Depois::Focar);
                self.foco_busca = false;
            }
            campo::Pedido::Sair => self.limpar_busca(),
            _ => {}
        }
    }

    fn focar_busca(&mut self) {
        self.foco_busca = true;
        if let Some(e) = &mut self.escolha {
            e.foco = false;
        }
        self.sujo = true;
        unsafe {
            let _ = SetFocus(Some(self.h));
        }
    }

    fn limpar_busca(&mut self) {
        self.busca.limpar();
        self.busca_em = None;
        self.foco_busca = false;
        if let Some(i) = self.antes_da_busca.take().filter(|_| self.buscando) {
            depois(Depois::Ir(i));
        }
        depois(Depois::Focar);
        self.sujo = true;
    }

    fn arrastar(&mut self, z: Zona<A>, x: i32) {
        let v = ((x as f32 / self.e - z.r.x - 7.0) / (z.r.w - 14.0)).clamp(0.0, 1.0);
        if z.acao == A::Tamanho {
            let t = 48 + (v * 13.0).round() as i32 * 16;
            if t != self.icones || self.modo != Modo::Icones {
                (self.icones, self.modo) = (t, Modo::Icones);
                depois(Depois::Ajeitar(self.modo, t));
            }
        }
    }

    fn viajar(&mut self, para: i32) {
        let pode = if para < 0 { self.atras } else { self.adiante };
        if pode > 0 && self.viagem == 0 {
            self.viagem = para;
            depois(Depois::Viajar(if para < 0 { SBSP_NAVIGATEBACK } else { SBSP_NAVIGATEFORWARD }));
        }
    }

    fn chegou(&mut self, i: IShellItem) {
        match std::mem::take(&mut self.viagem) {
            n if n < 0 => (self.atras, self.adiante) = (self.atras.saturating_sub(1), self.adiante + 1),
            n if n > 0 => (self.atras, self.adiante) = (self.atras + 1, self.adiante.saturating_sub(1)),
            _ if self.atual.is_some() => (self.atras, self.adiante) = (self.atras + 1, 0),
            _ => {}
        }
        self.nome = nome_de(&i, SIGDN_NORMALDISPLAY);
        self.buscando = nome_de(&i, SIGDN_DESKTOPABSOLUTEPARSING).to_lowercase().starts_with("search-ms:") || self.nome == TITULO_BUSCA;
        if self.buscando {
            self.nome = format!("Busca por “{}”", self.busca.texto().trim());
        } else {
            self.trilha = trilha(&i);
            if !self.foco_busca && !self.busca.letras.is_empty() {
                self.busca.limpar();
            }
        }
        unsafe {
            let _ = SetWindowTextW(self.h, &HSTRING::from(&self.nome));
        }
        self.chave = chave(&i);
        self.atual = Some(i);
        if let Some(m) = self.marcar.take() {
            depois(Depois::Marcar(m));
        }
        if self.espaco.is_some() {
            self.ver_espaco(true);
        }
        self.contar();
        self.sujo = true;
    }

    fn agir(&mut self, a: A, x: i32, y: i32) {
        match a {
            A::Lugar(n) => {
                if let Some(l) = self.lugares.get(n) {
                    depois(Depois::Ir(l.item.clone()));
                    depois(Depois::Focar);
                }
            }
            A::Trilha(n) => {
                if let Some(t) = self.trilha.get(n) {
                    depois(Depois::Ir(t.1.clone()));
                    depois(Depois::Focar);
                }
            }
            A::Voltar => self.viajar(-1),
            A::Avancar => self.viajar(1),
            A::Espaco => {
                self.ver_espaco(self.espaco.is_none());
                if self.espaco.is_none() {
                    depois(Depois::Focar);
                }
            }
            A::Linha(n) => match self.espaco.as_ref().and_then(|x| x.alvo(n)) {
                Some((p, true)) => item_de(&p.to_string_lossy()).into_iter().for_each(|i| depois(Depois::Ir(i))),
                // um arquivo: volta para a lista, com ele marcado
                Some((p, false)) => {
                    self.ver_espaco(false);
                    depois(Depois::Marcar(p.to_string_lossy().into()));
                    depois(Depois::Focar);
                }
                None => {}
            },
            A::Modo(m) => {
                if self.espaco.is_some() {
                    self.ver_espaco(false);
                }
                self.modo = m;
                self.guardar();
                depois(Depois::Ajeitar(m, self.icones));
            }
            A::Mais => depois(Depois::Menu(x, y)),
            A::PastaNova => depois(Depois::PastaNova),
            A::Limpar => self.limpar_busca(),
            A::Fechar | A::Cancelar if self.escolha.is_some() => {
                if let Some(e) = &self.escolha {
                    e.d.cancelar();
                }
            }
            A::Confirmar => depois(Depois::Confirmar),
            A::Tipo => depois(Depois::Tipos(x, y)),
            A::DoWindows => {
                if let Some(e) = &self.escolha {
                    crate::dialogo::esconder(e.d.h, false);
                    let _ = unsafe { SetForegroundWindow(e.d.h) };
                }
                self.escolha = None;
                let _ = unsafe { PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            }
            A::Nome | A::Cancelar => {}
            A::Fechar => unsafe {
                let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            A::Minimizar => unsafe {
                let _ = ShowWindow(self.h, SW_MINIMIZE);
            },
            A::Maximizar => self.tratar(E::Dois),
            A::Busca | A::Tamanho => {}
        }
    }

    // ------------------------------------------------------------ desenho

    fn desenhar(&mut self) {
        self.sujo = false;
        let (e, w, h) = (self.e, self.larg as f32 / self.e, self.alt as f32 / self.e);
        let total: f32 = self.fila.iter().map(|f| if matches!(f, Fila::Titulo(_)) { 30.0 } else { LINHA }).sum::<f32>() + 24.0;
        self.rolou = self.rolou.clamp(0.0, (total - h).max(0.0));
        let mut zonas = vec![];
        let mut verde = RECT::default();
        TELA.with(|t| {
            let mut t = t.borrow_mut();
            if !matches!(&*t, Some(t) if t.larg == self.larg && t.alt == self.alt) {
                *t = None;
                *t = Tela::nova(self.larg, self.alt);
            }
            let Some(t) = &mut *t else { return };
            t.bytes().fill(0);
            let mut ui: Ui<A> = Ui::nova(t.pix(), e, 0.0, 0.0, self.mouse, &self.tipos);
            ui.claro = !self.escuro;
            let toda = h;
            let h = h - self.barra();
            self.lateral(&mut ui, toda);
            ui.apagar(Ret::novo(LADO, 0.0, w - LADO + 1.0, TOPO), cor(self.fundo(), 1.0));
            ui.apagar(Ret::novo(LADO, h - PE, w - LADO + 1.0, PE + 1.0), cor(self.fundo(), 1.0));
            ui.apagar(Ret::novo(LADO, TOPO, w - LADO + 1.0, h - TOPO - PE), cor(self.fundo(), 1.0));
            ui.apagar(Ret::novo(LADO, h, w - LADO + 1.0, toda - h + 1.0), cor(self.fundo(), 1.0));
            ui.caixa(Ret::novo(LADO, 0.0, 1.0 / e, toda), 0.0, self.tinta(if self.escuro { 0.10 } else { 0.12 }));
            self.alto(&mut ui, w);
            self.pe(&mut ui, w, h);
            self.embaixo(&mut ui, w, h);
            if let Some(x) = &self.espaco {
                x.desenhar(&mut ui, Ret::novo(LADO + 1.0, TOPO, w - LADO - 1.0, h - TOPO - PE), |a| self.tinta(a), self.acento);
            }
            zonas = std::mem::take(&mut ui.zonas);
            if let Some(z) = zonas.iter().find(|z| z.acao == A::Maximizar) {
                verde = em_pixels(&z.r, e);
            }
        });
        CLICAVEIS.with(|c| *c.borrow_mut() = (zonas.iter().map(|z| em_pixels(&z.r, e)).collect(), verde));
        self.zonas = zonas;
        entregar(self.h, None);
    }

    fn lateral(&self, ui: &mut Ui<A>, h: f32) {
        let (c, a) = if self.escuro { (0x1E1F26, 0.52) } else { (0xF3F4F8, 0.62) };
        ui.apagar(Ret::novo(0.0, 0.0, LADO, h + 1.0), cor(c, if self.vidro { a } else { 1.0 }));
        let mut y = 12.0 - self.rolou;
        let r = Ret::novo(0.0, 0.0, LADO, h);
        ui.janelinha(r, |ui| {
            for f in &self.fila {
                match f {
                    Fila::Titulo(t) => {
                        ui.texto(t, 18.0, y + 18.0, 11.5, FORTE, self.tinta(0.45), LADO - 30.0);
                        y += 30.0;
                    }
                    Fila::Lugar(n) => {
                        let Some(l) = self.lugares.get(*n) else { continue };
                        let q = Ret::novo(10.0, y, LADO - 20.0, LINHA);
                        let sobre = ui.zona(q, A::Lugar(*n));
                        let aqui = !self.buscando && self.chave == l.chave;
                        if aqui || sobre {
                            ui.caixa(q, 8.0, self.tinta(if aqui { 0.14 } else { 0.07 }));
                        }
                        ui.icone(l.icone, 27.0, q.cy(), 16.0, cor(self.acento, 1.0));
                        let livre = if l.detalhe.is_empty() { 0.0 } else { 74.0 };
                        ui.texto(&l.nome, 43.0, q.cy(), 13.0, MEDIO, self.tinta(0.92), LADO - 66.0 - livre);
                        if !l.detalhe.is_empty() {
                            ui.texto_dir(&l.detalhe, LADO - 19.0, q.cy(), 10.5, NORMAL, self.tinta(0.45), 78.0);
                        }
                        y += LINHA;
                    }
                }
            }
        });
    }

    fn botao(&self, ui: &mut Ui<A>, i: Ico, cx: f32, tam: f32, a: A, pode: bool) {
        let r = Ret::novo(cx - 15.0, TOPO / 2.0 - 15.0, 30.0, 30.0);
        if pode && ui.zona(r, a) {
            ui.caixa(r, 9.0, self.tinta(0.10));
        }
        ui.icone(i, cx, TOPO / 2.0, tam, self.tinta(if pode { 0.85 } else { 0.25 }));
    }

    fn alto(&self, ui: &mut Ui<A>, w: f32) {
        let cy = TOPO / 2.0;
        self.botao(ui, Ico::SetaEsq, LADO + 24.0, 15.0, A::Voltar, self.atras > 0);
        self.botao(ui, Ico::SetaDir, LADO + 54.0, 15.0, A::Avancar, self.adiante > 0);

        // da direita para a esquerda: bolinhas, busca, ações, jeitos de ver
        let d = self.cfg.botoes_tam;
        let passo = d * 1.72;
        let fim = w - 12.0 - d / 2.0;
        let ini = fim - passo * 2.0;
        let ordem = if self.cfg.botoes_mac { [A::Fechar, A::Minimizar, A::Maximizar] } else { [A::Minimizar, A::Maximizar, A::Fechar] };
        let perto = self.mouse.is_some_and(|m| m.0 > ini - d && m.0 < fim + d && (m.1 - cy).abs() < d * 1.3);
        for (n, a) in ordem.into_iter().enumerate() {
            let x = ini + passo * n as f32;
            ui.zona(Ret::novo(x - passo / 2.0, cy - d, passo, d * 2.0), a);
            let b = match a {
                A::Fechar => crate::botoes::B::Fechar,
                A::Minimizar => crate::botoes::B::Minimizar,
                _ => crate::botoes::B::Maximizar,
            };
            let viva = perto || (self.na_frente && !self.cfg.botoes_cinza);
            crate::botoes::bolinha(ui, b, x, cy, d, viva as u8 as f32, perto as u8 as f32, self.apertada.is_some_and(|z| z.acao == a), !self.escuro);
        }
        let mut x = ini - d - 14.0;

        let lb = if w > 860.0 { 190.0 } else { 140.0 };
        let r = Ret::novo(x - lb, cy - 15.0, lb, 30.0);
        ui.caixa(r, 10.0, self.tinta(if self.foco_busca { 0.12 } else { 0.07 }));
        if self.foco_busca {
            ui.contorno(r, 10.0, 1.5 * self.e, cor(self.acento, 0.9));
        }
        ui.icone(Ico::Lupa, r.x + 16.0, cy, 13.5, self.tinta(0.55));
        let pisca = self.foco_busca.then(|| unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } % 1060 < 560);
        let tem = !self.busca.letras.is_empty();
        ui.campo(Ret::novo(r.x + 29.0, r.y, lb - if tem { 58.0 } else { 38.0 }, r.h), &self.busca, "Buscar", 13.0, pisca, self.acento, A::Busca);
        if tem {
            let q = Ret::novo(r.x + r.w - 26.0, cy - 11.0, 22.0, 22.0);
            let s = ui.zona(q, A::Limpar);
            ui.icone(Ico::Fechar, q.cx(), cy, 10.0, self.tinta(if s { 0.9 } else { 0.5 }));
        }
        x = r.x - 26.0;
        self.botao(ui, Ico::Pontos, x, 18.0, A::Mais, true);
        self.botao(ui, Ico::PastaNova, x - 34.0, 17.0, A::PastaNova, !self.buscando);
        x -= 34.0 + 30.0;

        let r = Ret::novo(x - 126.0, cy - 14.0, 126.0, 28.0);
        ui.caixa(r, 9.0, self.tinta(0.07));
        for (n, (a, i)) in [(A::Modo(Modo::Icones), Ico::Grade), (A::Modo(Modo::Lista), Ico::Linhas), (A::Modo(Modo::Detalhes), Ico::Lista), (A::Espaco, Ico::Barras)].into_iter().enumerate() {
            let q = Ret::novo(r.x + 2.0 + 30.5 * n as f32, r.y + 2.0, 30.5, 24.0);
            let s = ui.zona(q, a);
            let este = if self.espaco.is_some() { a == A::Espaco } else { a == A::Modo(self.modo) };
            if este || s {
                ui.caixa(q, 7.5, self.tinta(if este { 0.17 } else { 0.06 }));
            }
            ui.icone(i, q.cx(), cy, 14.0, self.tinta(if este { 0.95 } else { 0.6 }));
        }
        let titulo = self.escolha.as_ref().map_or(&self.nome, |e| &e.titulo);
        ui.texto(titulo, LADO + 80.0, cy, 15.0, FORTE, self.tinta(0.96), (r.x - LADO - 96.0).max(20.0));
    }

    /// O nome, o tipo e os botões de quem escolhe para um programa. `y` é onde a barra começa.
    fn embaixo(&self, ui: &mut Ui<A>, w: f32, y: f32) {
        let Some(e) = &self.escolha else { return };
        ui.caixa(Ret::novo(LADO + 1.0, y, w - LADO, 1.0 / self.e), 0.0, self.tinta(0.10));
        let (x0, bw) = (LADO + 16.0, 108.0);
        let um_so = e.tipos.is_empty();
        let direita = w - 16.0;
        let fim = if um_so { direita - 2.0 * bw - 20.0 } else { direita };
        let campo = x0 + 48.0;
        ui.texto(if e.d.para == Para::Pasta { "Pasta" } else { "Nome" }, x0, y + 30.0, 12.5, MEDIO, self.tinta(0.6), 48.0);
        let r = Ret::novo(campo, y + 14.0, (fim - campo).max(80.0), 32.0);
        ui.caixa(r, 10.0, self.tinta(if e.foco { 0.12 } else { 0.08 }));
        if e.foco {
            ui.contorno(r, 10.0, 1.5 * self.e, cor(self.acento, 0.9));
        }
        let pisca = e.foco.then(|| unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } % 1060 < 560);
        ui.campo(Ret::novo(r.x + 12.0, r.y, r.w - 24.0, r.h), &e.nome, "Nome do arquivo", 13.5, pisca, self.acento, A::Nome);
        let by = if um_so { y + 14.0 } else { y + 54.0 };
        if let Some(t) = e.tipos.get(e.tipo) {
            ui.texto("Tipo", x0, by + 16.0, 12.5, MEDIO, self.tinta(0.6), 48.0);
            let q = Ret::novo(campo, by, (direita - 2.0 * bw - 60.0 - campo).max(80.0), 32.0);
            let s = ui.zona(q, A::Tipo);
            ui.caixa(q, 10.0, self.tinta(if s { 0.12 } else { 0.08 }));
            ui.texto(t, q.x + 12.0, q.cy(), 13.0, NORMAL, self.tinta(0.92), q.w - 40.0);
            ui.icone(Ico::SetaBaixo, q.x + q.w - 16.0, q.cy(), 10.0, self.tinta(0.55));
            // para o que só a janela do Windows tem
            let o = Ret::novo(direita - 2.0 * bw - 48.0, by + 1.0, 30.0, 30.0);
            if ui.zona(o, A::DoWindows) {
                ui.caixa(o, 9.0, self.tinta(0.10));
            }
            ui.icone(Ico::Janela, o.cx(), o.cy(), 14.0, self.tinta(0.5));
        }
        let b = Ret::novo(direita - bw, by, bw, 32.0);
        let s = ui.zona(b, A::Confirmar);
        ui.caixa(b, 16.0, cor(self.acento, if s { 1.0 } else { 0.92 }));
        ui.texto_meio(&e.botao, b.cx(), b.cy(), 13.0, FORTE, cor(tinta_sobre(self.acento), 1.0), bw - 12.0);
        let b = Ret::novo(direita - 2.0 * bw - 8.0, by, bw, 32.0);
        let s = ui.zona(b, A::Cancelar);
        ui.caixa(b, 16.0, self.tinta(if s { 0.18 } else { 0.11 }));
        ui.texto_meio("Cancelar", b.cx(), b.cy(), 13.0, MEDIO, self.tinta(0.92), bw - 12.0);
    }

    fn pe(&self, ui: &mut Ui<A>, w: f32, h: f32) {
        let cy = h - PE / 2.0;
        ui.caixa(Ret::novo(LADO + 1.0, h - PE, w - LADO, 1.0 / self.e), 0.0, self.tinta(0.08));
        let (n, m) = self.espaco.as_ref().map_or(self.itens, |x| (x.quantos() as i32, 0));
        let mut conta = match (n, m) {
            (1, 0) => "1 item".to_string(),
            (n, 0) => format!("{n} itens"),
            (n, m) => format!("{m} de {n} marcados"),
        };
        if let Some(t) = self.peso.as_ref().filter(|_| m > 0).map(|p| p.total()) {
            conta += &format!(", {}{}", legivel(t.bytes), if t.pronto { "" } else { "..." });
        }
        let mut x = w - 16.0;
        if self.modo == Modo::Icones && self.espaco.is_none() {
            let r = Ret::novo(x - 96.0, cy - 3.0, 96.0, 6.0);
            let v = (self.icones - 48) as f32 / 208.0;
            let sobre = ui.zona_arrasta(r.folga(7.0), A::Tamanho);
            ui.caixa(Ret::novo(r.x, cy - 1.5, r.w, 3.0), 1.5, self.tinta(0.18));
            ui.circulo(r.x + r.w * v.clamp(0.0, 1.0), cy, if sobre { 6.5 } else { 5.5 }, self.tinta(0.85));
            x = r.x - 18.0;
        }
        ui.texto_dir(&conta, x, cy, 11.5, NORMAL, self.tinta(0.6), 260.0);
        let limite = x - self.tipos.larg(&conta, 11.5, NORMAL) - 24.0;

        // o caminho, com os primeiros pedaços sumindo se não couberem
        let larg = |s: &str| self.tipos.linha(s, 11.5, MEDIO, 170.0).larg;
        let mut de = 0;
        let soma = |de: usize| self.trilha[de..].iter().map(|t| larg(&t.0) + 24.0).sum::<f32>();
        while de + 1 < self.trilha.len() && LADO + 14.0 + soma(de) > limite {
            de += 1;
        }
        let mut x = LADO + 14.0;
        for (n, (t, _)) in self.trilha.iter().enumerate().skip(de) {
            let l = larg(t);
            let q = Ret::novo(x - 5.0, cy - 10.0, l + 10.0, 20.0);
            let fim = n + 1 == self.trilha.len();
            if ui.zona(q, A::Trilha(n)) {
                ui.caixa(q, 6.0, self.tinta(0.08));
            }
            ui.texto(t, x, cy, 11.5, MEDIO, self.tinta(if fim { 0.85 } else { 0.55 }), 170.0);
            x += l + 8.0;
            if !fim {
                ui.icone(Ico::SetaDir, x + 4.0, cy, 8.0, self.tinta(0.35));
                x += 16.0;
            }
        }
    }
}

fn em_pixels(r: &Ret, e: f32) -> RECT {
    RECT { left: (r.x * e) as i32, top: (r.y * e) as i32, right: ((r.x + r.w) * e).ceil() as i32, bottom: ((r.y + r.h) * e).ceil() as i32 }
}

/// Põe o desenho pronto na janela.
fn entregar(h: HWND, dc: Option<HDC>) {
    TELA.with(|t| {
        if let Ok(t) = t.try_borrow() {
            if let Some(t) = &*t {
                unsafe {
                    let _ = GdiFlush();
                    let d = dc.unwrap_or_else(|| GetDC(Some(h)));
                    let _ = BitBlt(d, 0, 0, t.larg, t.alt, Some(t.dc), 0, 0, SRCCOPY);
                    if dc.is_none() {
                        ReleaseDC(Some(h), d);
                    }
                }
            }
        }
    });
}

// ------------------------------------------------------------------ mexer com a lista

const TITULO_BUSCA: &str = "Busca do Cais";

fn buscar(onde: &IShellItem, o_que: &str) -> Result<IShellItem> {
    unsafe {
        let cf: IConditionFactory2 = CoCreateInstance(&ConditionFactory, None, CLSCTX_INPROC_SERVER)?;
        let c: ICondition = cf.CreateStringLeaf(&PKEY_ItemNameDisplay, COP_VALUE_CONTAINS, &HSTRING::from(o_que), PCWSTR::null(), CONDITION_CREATION_DEFAULT)?;
        let s: ISearchFolderItemFactory = CoCreateInstance(&SearchFolderItemFactory, None, CLSCTX_INPROC_SERVER)?;
        s.SetDisplayName(&HSTRING::from(TITULO_BUSCA))?;
        s.SetCondition(&c)?;
        let a: IShellItemArray = SHCreateShellItemArrayFromShellItem(onde)?;
        s.SetScope(&a)?;
        s.GetShellItem()
    }
}

fn fazer(d: Depois) {
    let Some((h, caixa, lista, atual, aqui)) = com(|j| (j.h, j.caixa, j.lista.clone(), j.atual.clone(), j.chave.clone())) else { return };
    let pasta = atual.as_ref().map(|i| nome_de(i, SIGDN_FILESYSPATH)).filter(|p| !p.is_empty());
    let vista = || unsafe { lista.GetCurrentView::<IFolderView2>() }.ok();
    unsafe {
        match d {
            Depois::Ir(i) => {
                if atual.is_none() || chave(&i) != aqui {
                    if let Err(e) = lista.BrowseToObject(&i, SBSP_ABSOLUTE) {
                        crate::log!("arquivos: {e}");
                    }
                }
            }
            Depois::Viajar(p) => {
                if lista.BrowseToIDList(std::ptr::null(), p).is_err() {
                    anotar(E::Falhou);
                }
            }
            Depois::Ajeitar(m, t) => {
                if let Some(v) = vista() {
                    let _ = v.SetViewModeAndIconSize(m.do_windows(), if m == Modo::Icones { t } else { 16 });
                }
                escurecer_lista(h);
                encaixar(caixa, &lista);
            }
            Depois::Buscar(s) => {
                let s = s.trim().to_string();
                let de = com(|j| {
                    if !j.buscando {
                        j.antes_da_busca = j.atual.clone();
                    }
                    j.antes_da_busca.clone()
                });
                let Some(de) = de.flatten() else { return };
                let r = if s.is_empty() { Ok(de) } else { buscar(&de, &s) };
                if let Err(e) = r.and_then(|i| lista.BrowseToObject(&i, SBSP_ABSOLUTE)) {
                    crate::log!("busca de arquivos: {e}");
                }
            }
            Depois::PastaNova => {
                let Some(p) = pasta else { return };
                let p = std::path::PathBuf::from(p);
                let nome = (1..).map(|n| if n == 1 { "Nova pasta".to_string() } else { format!("Nova pasta ({n})") }).find(|n| !p.join(n).exists());
                let Some(nome) = nome else { return };
                // pelo Windows, para o Ctrl+Z desfazer e a permissão ser pedida quando precisa
                let r = CoCreateInstance::<_, IFileOperation>(&FileOperation, None, CLSCTX_ALL).and_then(|f| {
                    f.SetOwnerWindow(h)?;
                    f.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)?;
                    let onde: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None)?;
                    f.NewItem(&onde, FILE_ATTRIBUTE_DIRECTORY.0, &HSTRING::from(&nome), PCWSTR::null(), None)?;
                    f.PerformOperations()
                });
                if let Err(e) = r {
                    crate::log!("pasta nova: {e}");
                    return;
                }
                marcar_item(&lista, &p.join(nome), true);
            }
            Depois::Menu(x, y) => menu(h, &lista, pasta, x, y),
            Depois::MenuDaLista(p) => menu_da_lista(h, &lista, p),
            Depois::Marcar(m) => marcar_item(&lista, std::path::Path::new(&m), false),
            Depois::Lista(sim) => {
                let _ = ShowWindow(caixa, if sim { SW_SHOWNA } else { SW_HIDE });
                if !sim {
                    let _ = SetFocus(Some(h));
                }
            }
            Depois::Reler => {
                if let Ok(v) = lista.GetCurrentView::<IShellView>() {
                    let _ = v.Refresh();
                }
            }
            Depois::Tipos(x, y) => {
                let Some(Some((d, tipos, tipo))) = com(|j| j.escolha.as_ref().map(|e| (e.d, e.tipos.clone(), e.tipo))) else { return };
                let Ok(m) = CreatePopupMenu() else { return };
                for (n, t) in tipos.iter().enumerate() {
                    let _ = AppendMenuW(m, if n == tipo { MF_STRING | MF_CHECKED } else { MF_STRING }, n + 1, &HSTRING::from(t.replace('&', "&&")));
                }
                let mut p = POINT { x, y };
                let _ = ClientToScreen(h, &mut p);
                let r = meu_menu(h, m, (p.x, p.y), false, &|_, _, _| {}, &|_| (None, false));
                let _ = DestroyMenu(m);
                if let Some(n) = r.map(|n| n as usize - 1).filter(|n| *n != tipo) {
                    // o final do nome pode mudar com o tipo: quem sabe é a janela do programa
                    let escrito = com(|j| j.escolha.as_ref().map(|e| e.nome.texto())).flatten().unwrap_or_default();
                    d.escrever(&escrito);
                    d.mudar_tipo(n);
                    let novo = d.nome();
                    com(|j| {
                        if let Some(e) = &mut j.escolha {
                            e.tipo = n;
                            e.filtrar();
                            e.escrever(&novo);
                        }
                        j.sujo = true;
                    });
                    depois(Depois::Reler);
                }
            }
            Depois::Confirmar => confirmar(h, pasta),
            Depois::Focar if !IsWindowVisible(caixa).as_bool() => {}
            Depois::Focar => {
                if let Ok(v) = lista.GetCurrentView::<IShellView>() {
                    let _ = v.UIActivate(SVUIA_ACTIVATE_FOCUS.0 as u32);
                }
            }
        }
    }
}

/// Leva a escolha para a janela do programa e some até saber o que ela achou.
fn confirmar(h: HWND, pasta: Option<String>) {
    let Some(Some((d, escrito))) = com(|j| j.escolha.as_ref().filter(|e| e.esperando.is_none()).map(|e| (e.d, e.nome.texto().trim().to_string()))) else { return };
    let aqui = pasta.map(std::path::PathBuf::from);
    let inteiro = |n: &str| match &aqui {
        Some(p) => p.join(n).to_string_lossy().to_string(),
        None => n.to_string(),
    };
    let o_que = match d.para {
        Para::Pasta if escrito.is_empty() => match &aqui {
            Some(p) => p.to_string_lossy().to_string(),
            None => return,
        },
        _ if escrito.is_empty() => return,
        // vários: cada um entre aspas
        Para::Abrir if escrito.contains('"') => escrito.split('"').map(str::trim).filter(|n| !n.is_empty()).map(|n| format!("\"{}\"", inteiro(n))).collect::<Vec<_>>().join(" "),
        // o nome de uma pasta só entra nela
        p => {
            let c = inteiro(&escrito);
            if p != Para::Pasta && std::path::Path::new(&c).is_dir() {
                if let Some(i) = item_de(&c) {
                    depois(Depois::Ir(i));
                }
                return;
            }
            c
        }
    };
    com(|j| {
        if let Some(e) = &mut j.escolha {
            e.esperando = Some(Instant::now());
        }
    });
    crate::registro::detalhar(|| format!("escolha para {:?}: {} caminhos", d.para, o_que.matches('"').count().max(2) / 2));
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
    }
    d.confirmar(&o_que);
}

/// Os caminhos do que está marcado na lista.
fn marcados(v: &IFolderView2) -> Vec<std::path::PathBuf> {
    unsafe {
        let Ok(a) = v.Items::<IShellItemArray>(SVGIO_SELECTION) else { return vec![] };
        let n = a.GetCount().unwrap_or(0).min(4000);
        (0..n).filter_map(|i| a.GetItemAt(i).ok()).map(|i| nome_de(&i, SIGDN_FILESYSPATH)).filter(|p| !p.is_empty()).map(Into::into).collect()
    }
}

/// Marca um item. Com `escrever`, já abre o nome dele para trocar.
fn marcar_item(lista: &IExplorerBrowser, p: &std::path::Path, escrever: bool) {
    unsafe {
        let mut id = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(p.as_os_str()), None, &mut id, 0, None).is_ok() {
            if let Ok(v) = lista.GetCurrentView::<IShellView>() {
                if escrever {
                    let _ = v.Refresh();
                }
                let s = SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0 | if escrever { SVSI_EDIT.0 } else { SVSI_FOCUSED.0 };
                let _ = v.SelectItem(ILFindLastID(id), s as u32);
            }
            CoTaskMemFree(Some(id as *const _));
        }
    }
}

fn meu_menu(h: HWND, m: HMENU, onde: (i32, i32), da_direita: bool, avisar: &dyn Fn(u32, WPARAM, LPARAM), enfeite: &dyn Fn(u32) -> (Option<Ico>, bool)) -> Option<u32> {
    thread_local! {
        static LETRAS: Option<Tipos> = Tipos::novo().ok();
    }
    let d = crate::menu_janela::Dono { janela: h, escuro: sistema::modo_escuro(), acento: sistema::acento(), avisar, enfeite };
    LETRAS.with(|t| crate::menu_janela::mostrar(&d, m, onde, da_direita, t.as_ref()?))
}

/// O nome que os programas dão para uma opção do menu: "copy", "delete"...
fn verbo(c: &IContextMenu, id: usize) -> String {
    let mut b = [0u16; 128];
    let r = unsafe { c.GetCommandString(id, GCS_VERBW, None, PSTR(b.as_mut_ptr() as *mut u8), b.len() as u32) };
    let n = b.iter().position(|c| *c == 0).unwrap_or(0);
    if r.is_ok() { String::from_utf16_lossy(&b[..n]).to_lowercase() } else { String::new() }
}

/// O menu do botão direito na lista: o Windows e os outros programas montam as opções, e o Cais mostra.
fn menu_da_lista(h: HWND, lista: &IExplorerBrowser, onde: Option<(i32, i32)>) {
    if let Err(e) = tentar_menu(h, lista, onde) {
        crate::log!("menu da lista: {e}");
    }
}

fn tentar_menu(h: HWND, lista: &IExplorerBrowser, onde: Option<(i32, i32)>) -> Result<()> {
    const PRIMEIRO: u32 = 1;
    unsafe {
        let v: IFolderView2 = lista.GetCurrentView()?;
        let vista: IShellView = v.cast()?;
        let marcados = v.ItemCount(SVGIO_SELECTION).unwrap_or(0);
        let c: IContextMenu = vista.GetItemObject(if marcados > 0 { SVGIO_SELECTION } else { SVGIO_BACKGROUND })?;
        // com a lista por trás, as opções dela (colar, classificar, novo) sabem onde agir
        let _ = IUnknown_SetSite(&c, &vista);
        let m = CreatePopupMenu()?;
        let mais = if GetKeyState(VK_SHIFT.0 as i32) < 0 { CMF_EXTENDEDVERBS } else { 0 };
        c.QueryContextMenu(m, 0, PRIMEIRO, 0x7FFF, CMF_NORMAL | CMF_CANRENAME | CMF_ITEMMENU * (marcados > 0) as u32 | mais).ok()?;
        let avisar = |msg: u32, w: WPARAM, l: LPARAM| {
            if let Ok(c) = c.cast::<IContextMenu3>() {
                let mut r = LRESULT(0);
                let _ = c.HandleMenuMsg2(msg, w, l, Some(&mut r));
            } else if let Ok(c) = c.cast::<IContextMenu2>() {
                let _ = c.HandleMenuMsg(msg, w, l);
            }
        };
        avisar(WM_INITMENUPOPUP, WPARAM(m.0 as usize), LPARAM(0));
        let enfeite = |id: u32| {
            let v = if (PRIMEIRO..0x7FFF).contains(&id) { verbo(&c, (id - PRIMEIRO) as usize) } else { String::new() };
            let i = match v.as_str() {
                "open" | "explore" => Some(Ico::Pasta),
                "opennewwindow" | "opennewtab" | "opennewprocess" => Some(Ico::Janela),
                "pintohome" | "unpinfromhome" | "pintohomefile" | "pintostartscreen" | "taskbarpin" => Some(Ico::Alfinete),
                "copyaspath" | "copy" => Some(Ico::Copiar),
                "paste" => Some(Ico::Documento),
                "delete" => Some(Ico::Lixeira),
                "properties" => Some(Ico::Info),
                "link" | "pastelink" => Some(Ico::AbrirFora),
                "previousversions" => Some(Ico::Tempo),
                "refresh" => Some(Ico::Reiniciar),
                "runas" => Some(Ico::Chave),
                "print" => Some(Ico::Documento),
                "edit" => Some(Ico::Documento),
                _ => None,
            };
            (i, v == "delete")
        };
        let p = onde.unwrap_or_else(|| {
            let mut r = RECT::default();
            let _ = GetWindowRect(vista.GetWindow().unwrap_or(h), &mut r);
            (r.left + 40, r.top + 40)
        });
        let id = meu_menu(h, m, p, false, &avisar, &enfeite);
        let Some(id) = id.filter(|i| (PRIMEIRO..0x7FFF).contains(i)) else {
            let _ = DestroyMenu(m);
            return Ok(());
        };
        let n = (id - PRIMEIRO) as usize;
        let qual = verbo(&c, n);
        crate::registro::detalhar(|| format!("menu da lista: {id} {qual:?}"));
        match qual.as_str() {
            // quem troca o nome é a própria lista
            "rename" => {
                let i = v.GetSelectedItem(-1)?;
                v.SelectItem(i, (SVSI_EDIT.0 | SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0 | SVSI_FOCUSED.0) as u32)?;
            }
            // uma pasta abre aqui mesmo
            "open" if marcados == 1 => {
                let i = v.GetSelectedItem(-1)?;
                let item: IShellItem = v.GetItem(i)?;
                let e_pasta = item.GetAttributes(SFGAO_FOLDER).is_ok_and(|a| a.contains(SFGAO_FOLDER)) && std::path::Path::new(&nome_de(&item, SIGDN_FILESYSPATH)).is_dir();
                match e_pasta {
                    true => depois(Depois::Ir(item)),
                    false => invocar(&c, h, n, p)?,
                }
            }
            _ => invocar(&c, h, n, p)?,
        }
        let _ = DestroyMenu(m);
        Ok(())
    }
}

unsafe fn invocar(c: &IContextMenu, h: HWND, n: usize, p: (i32, i32)) -> Result<()> {
    let i = CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE | SEE_MASK_ASYNCOK,
        hwnd: h,
        lpVerb: PCSTR(n as *const u8),
        lpVerbW: PCWSTR(n as *const u16),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: POINT { x: p.0, y: p.1 },
        ..Default::default()
    };
    unsafe { c.InvokeCommand(&i as *const _ as *const CMINVOKECOMMANDINFO) }
}

/// O botão direito na lista do Windows chega aqui antes de chegar nela.
unsafe extern "system" fn da_lista(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe extern "system" fn titulo(h: HWND, l: LPARAM) -> BOOL {
        let achou = unsafe { &mut *(l.0 as *mut (POINT, bool)) };
        let mut r = RECT::default();
        if crate::janelas_abertas::classe(h) == "SysHeader32" && unsafe { IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() } {
            let p = achou.0;
            achou.1 |= p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom;
        }
        true.into()
    }
    if m == WM_CONTEXTMENU && Config::ler().arquivos_menu {
        let p = POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: ((l.0 >> 16) & 0xFFFF) as i16 as i32 };
        let teclado = l.0 as i32 == -1;
        // nos títulos das colunas, o menu escolhe as colunas: esse continua sendo o do Windows
        let mut t = (p, false);
        let _ = unsafe { EnumChildWindows(Some(h), Some(titulo), LPARAM(&mut t as *mut _ as isize)) };
        if teclado || !t.1 {
            depois(Depois::MenuDaLista((!teclado).then_some((p.x, p.y))));
            return LRESULT(0);
        }
    }
    unsafe { DefSubclassProc(h, m, w, l) }
}

fn menu(h: HWND, lista: &IExplorerBrowser, pasta: Option<String>, x: i32, y: i32) {
    let ordens = [("Nome", PKEY_ItemNameDisplay, SORT_ASCENDING), ("Data", PKEY_DateModified, SORT_DESCENDING), ("Tipo", PKEY_ItemTypeText, SORT_ASCENDING), ("Tamanho", PKEY_Size, SORT_DESCENDING)];
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (n, o) in ordens.iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING, 1 + n, &HSTRING::from(format!("Classificar por {}", o.0.to_lowercase())));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, 10, w!("Marcar tudo\tCtrl+A"));
        let _ = AppendMenuW(m, MF_STRING, 11, w!("Atualizar\tF5"));
        let so_pasta = if pasta.is_some() { MF_STRING } else { MF_STRING | MF_GRAYED };
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, so_pasta, 12, w!("Copiar o caminho"));
        let _ = AppendMenuW(m, so_pasta, 13, w!("Abrir no Terminal"));
        let _ = AppendMenuW(m, MF_STRING, 14, w!("Outra janela\tCtrl+N"));
        let _ = AppendMenuW(m, so_pasta, 15, w!("Abrir no Explorador do Windows"));
        let mut p = POINT { x, y };
        let _ = ClientToScreen(h, &mut p);
        let r = if Config::ler().arquivos_menu {
            let ico = |id: u32| (match id { 10 => Some(Ico::Certo), 11 => Some(Ico::Reiniciar), 12 => Some(Ico::Copiar), 14 => Some(Ico::Janela), 15 => Some(Ico::AbrirFora), _ => None }, false);
            meu_menu(h, m, (p.x + 12, p.y + 14), true, &|_, _, _| {}, &ico).unwrap_or(0) as i32
        } else {
            TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_TOPALIGN).0, p.x + 12, p.y + 14, h, None).0
        };
        let _ = DestroyMenu(m);
        let v = lista.GetCurrentView::<IFolderView2>().ok();
        match (r, v, pasta) {
            (n @ 1..=4, Some(v), _) => {
                let o = &ordens[n as usize - 1];
                let _ = v.SetSortColumns(&[SORTCOLUMN { propkey: o.1, direction: o.2 }]);
            }
            (10, Some(v), _) => {
                let n = v.ItemCount(SVGIO_ALLVIEW).unwrap_or(0);
                (0..n).for_each(|i| _ = v.SelectItem(i, SVSI_SELECT.0 as u32));
            }
            (11, Some(v), _) => _ = v.cast::<IShellView>().and_then(|v| v.Refresh()),
            (12, _, Some(p)) => Campo::default().copiar(&p),
            (13, _, Some(p)) => {
                if std::process::Command::new("wt.exe").args(["-d", &p]).spawn().is_err() {
                    let _ = std::process::Command::new("powershell.exe").current_dir(&p).spawn();
                }
            }
            (14, _, p) => outra_janela(p.as_deref(), None),
            (15, _, Some(p)) => sistema::abrir("explorer.exe", &format!("\"{p}\"")),
            _ => {}
        }
    }
}

/// Ligada nos ajustes: pastas abrem aqui, e não no Explorador.
pub static LIGADA: AtomicBool = AtomicBool::new(false);

/// O que a pessoa pediu para abrir é uma pasta, ou o próprio Explorador? Se for, devolve qual.
pub fn e_comigo(o: &str) -> Option<Option<String>> {
    if !LIGADA.load(Ordering::Relaxed) {
        return None;
    }
    let m = o.to_lowercase();
    let explorador = |m: &str| m.ends_with("microsoft.windows.explorer") || m.ends_with("\\explorer.exe") || m == "explorer.exe";
    if explorador(&m) || m.ends_with("\\file explorer.lnk") || m.ends_with("\\explorador de arquivos.lnk") {
        return Some(None);
    }
    if m.ends_with(".lnk") {
        let alvo = crate::apps::alvo_do_atalho(std::path::Path::new(o))?;
        return (explorador(&alvo.to_lowercase())).then_some(None).or_else(|| e_comigo(&alvo).filter(|a| a.is_some()));
    }
    let da_casca = ["shell:usersfilesfolder", "shell:personal", "shell:downloads", "shell:my pictures", "shell:recyclebinfolder"];
    (da_casca.contains(&m.as_str()) || std::path::Path::new(o).is_dir()).then(|| Some(o.to_string()))
}

/// Mais uma janela, em outro processo. `marcar` é um arquivo para já deixar marcado.
pub fn outra_janela(pasta: Option<&str>, marcar: Option<&str>) {
    let Ok(eu) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(eu);
    c.arg("--arquivos").arg(pasta.unwrap_or("")).args(marcar);
    match c.spawn() {
        // sem esta licença a janela nova abriria atrás das outras
        Ok(f) => unsafe { _ = AllowSetForegroundWindow(f.id()) },
        Err(e) => crate::log!("arquivos: {e}"),
    }
}

/// A lista do Windows só fica escura se alguém pedir a cada parte dela.
fn escurecer_lista(h: HWND) {
    unsafe extern "system" fn cada(h: HWND, _: LPARAM) -> BOOL {
        let c = crate::janelas_abertas::classe(h);
        let tema = match c.as_str() {
            "SysListView32" | "SysHeader32" => w!("ItemsView"),
            "ScrollBar" => w!("Explorer"),
            // com outro tema, os arquivos marcados perdem o destaque
            "SHELLDLL_DefView" | "DirectUIHWND" => {
                permitir_escuro(h);
                return true.into();
            }
            _ => return true.into(),
        };
        unsafe {
            permitir_escuro(h);
            let _ = SetWindowTheme(h, if sistema::modo_escuro() { w!("DarkMode_Explorer") } else { tema }, None);
        }
        true.into()
    }
    unsafe {
        let _ = EnumChildWindows(Some(h), Some(cada), LPARAM(0));
    }
}

/// A lista do Windows vem com uma moldura clara: ela sai, e o miolo cobre a caixa inteira.
fn encaixar(caixa: HWND, lista: &IExplorerBrowser) {
    let filha = |de: HWND, c: PCWSTR| unsafe { FindWindowExW(Some(de), None, c, None) }.ok();
    unsafe {
        let mut c = RECT::default();
        let _ = GetClientRect(caixa, &mut c);
        let _ = lista.SetRect(None, c);
        let Some(fora) = filha(caixa, w!("ExplorerBrowserControl")) else { return };
        let Some(vista) = filha(fora, w!("SHELLDLL_DefView")) else { return };
        // cada pasta tem a sua lista; na mesma, isto não muda nada
        let _ = SetWindowSubclass(vista, Some(da_lista), 1, 0);
        let Some(miolo) = filha(vista, w!("DirectUIHWND")) else { return };
        for h in [fora, vista, miolo] {
            let (e, x) = (GetWindowLongPtrW(h, GWL_STYLE), GetWindowLongPtrW(h, GWL_EXSTYLE));
            let (e2, x2) = (e & !(WS_BORDER.0 as isize), x & !((WS_EX_CLIENTEDGE | WS_EX_STATICEDGE).0 as isize));
            if (e, x) != (e2, x2) {
                SetWindowLongPtrW(h, GWL_STYLE, e2);
                SetWindowLongPtrW(h, GWL_EXSTYLE, x2);
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            }
        }
        // o que ainda sobrar de folga em algum lado vai para fora da caixa
        let mut r = c;
        for _ in 0..3 {
            let mut m = RECT::default();
            let _ = GetClientRect(miolo, &mut m);
            let mut p = [POINT { x: m.left, y: m.top }, POINT { x: m.right, y: m.bottom }];
            MapWindowPoints(Some(miolo), Some(caixa), &mut p);
            let falta = [c.left - p[0].x, c.top - p[0].y, c.right - p[1].x, c.bottom - p[1].y];
            if falta.iter().all(|f| *f == 0) || falta.iter().any(|f| f.abs() > 40) {
                break;
            }
            r = RECT { left: r.left + falta[0], top: r.top + falta[1], right: r.right + falta[2], bottom: r.bottom + falta[3] };
            let _ = lista.SetRect(None, r);
        }
    }
}

/// Funções do tema escuro que o Windows usa nos próprios programas; só têm número, não nome.
fn do_tema(n: usize) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe {
        let m = LoadLibraryW(w!("uxtheme.dll")).ok()?;
        GetProcAddress(m, PCSTR(n as *const u8))
    }
}

fn permitir_escuro(h: HWND) {
    if let Some(f) = do_tema(133) {
        let f: unsafe extern "system" fn(HWND, BOOL) -> BOOL = unsafe { std::mem::transmute(f) };
        unsafe {
            let _ = f(h, true.into());
        }
    }
}

fn programa_escuro() {
    if let Some(f) = do_tema(135) {
        let f: unsafe extern "system" fn(i32) -> i32 = unsafe { std::mem::transmute(f) };
        unsafe {
            // 1: segue o modo claro ou escuro do Windows
            f(1);
        }
    }
}

// ------------------------------------------------------------------ mensagens

unsafe extern "system" fn procedimento(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (x, y) = ((l.0 & 0xFFFF) as i16 as i32, ((l.0 >> 16) & 0xFFFF) as i16 as i32);
    let e = ESCALA.get();
    let na_janela = |x: i32, y: i32| {
        let mut p = POINT { x, y };
        let _ = unsafe { ScreenToClient(h, &mut p) };
        p
    };
    match m {
        WM_NCCALCSIZE if w.0 != 0 => unsafe {
            // tira só a barra de título: as bordas de redimensionar continuam
            let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
            let topo = p.rgrc[0].top;
            let r = DefWindowProcW(h, m, w, l);
            p.rgrc[0].top = topo;
            if IsZoomed(h).as_bool() {
                let d = GetDpiForWindow(h);
                p.rgrc[0].top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d);
            }
            return r;
        },
        WM_NCHITTEST => unsafe {
            let r = DefWindowProcW(h, m, w, l);
            if r.0 as u32 != HTCLIENT {
                return r;
            }
            let p = na_janela(x, y);
            let dentro = |r: &RECT| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom;
            if p.y < (5.0 * e) as i32 && !IsZoomed(h).as_bool() {
                return LRESULT(HTTOP as isize);
            }
            return CLICAVEIS.with(|c| {
                let c = c.borrow();
                LRESULT(match () {
                    // aqui o Windows 11 mostra as divisões de tela
                    _ if dentro(&c.1) => HTMAXBUTTON,
                    _ if c.0.iter().any(dentro) => HTCLIENT,
                    _ if p.y < (TOPO * e) as i32 => HTCAPTION,
                    _ => HTCLIENT,
                } as isize)
            });
        },
        // o botão verde é "da moldura" para o Windows, mas quem cuida dele somos nós
        WM_NCLBUTTONDOWN if w.0 as u32 == HTMAXBUTTON => {
            let p = na_janela(x, y);
            anotar(E::Baixo(p.x, p.y));
            return LRESULT(0);
        }
        WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => {
            let p = na_janela(x, y);
            anotar(E::Cima(p.x, p.y));
            return LRESULT(0);
        }
        WM_NCMOUSEMOVE => {
            let p = na_janela(x, y);
            anotar(E::Move(p.x, p.y));
            seguir_mouse(h, TME_LEAVE | TME_NONCLIENT);
        }
        WM_MOUSEMOVE => {
            anotar(E::Move(x, y));
            seguir_mouse(h, TME_LEAVE);
        }
        WM_MOUSELEAVE | WM_NCMOUSELEAVE => anotar(E::Sai),
        WM_LBUTTONDOWN => {
            unsafe {
                SetCapture(h);
            }
            anotar(E::Baixo(x, y));
        }
        WM_LBUTTONUP => {
            unsafe {
                let _ = ReleaseCapture();
            }
            anotar(E::Cima(x, y));
        }
        WM_MOUSEWHEEL => anotar(E::Roda(((w.0 >> 16) & 0xFFFF) as i16 as i32)),
        WM_XBUTTONUP | WM_NCXBUTTONUP => anotar(if (w.0 >> 16) & 1 != 0 { E::Voltar } else { E::Avancar }),
        WM_APPCOMMAND => match (l.0 >> 16) & 0xFFF {
            1 => {
                anotar(E::Voltar);
                return LRESULT(1);
            }
            2 => {
                anotar(E::Avancar);
                return LRESULT(1);
            }
            _ => {}
        },
        WM_CHAR => {
            if let Some(c) = char::from_u32(w.0 as u32) {
                anotar(E::Letra(c));
            }
            return LRESULT(0);
        }
        WM_KEYDOWN => anotar(E::Tecla(VIRTUAL_KEY(w.0 as u16))),
        WM_ACTIVATE => anotar(E::Foco(w.0 & 0xFFFF != 0)),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => unsafe {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut p);
            entregar(h, Some(dc));
            let _ = EndPaint(h, &p);
            return LRESULT(0);
        },
        WM_SIZE => {
            // durante o arrasto da borda o Windows não devolve o controle: desenha já
            if com(|j| {
                j.medir();
                j.desenhar();
            })
            .is_none()
            {
                anotar(E::Tamanho);
            }
        }
        WM_GETMINMAXINFO => unsafe {
            let i = &mut *(l.0 as *mut MINMAXINFO);
            i.ptMinTrackSize = POINT { x: (720.0 * e) as i32, y: (400.0 * e) as i32 };
        },
        WM_DPICHANGED => unsafe {
            let r = &*(l.0 as *const RECT);
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            anotar(E::Dpi);
        },
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => anotar(E::Tema),
        WM_TIMER => anotar(if w.0 == 2 { E::Quadro } else { E::Relogio }),
        WM_CLOSE => {
            // no lugar da de um programa, o tamanho e o canto não são os dela
            com(|j| if j.escolha.is_none() { j.guardar() });
            unsafe {
                let _ = DestroyWindow(h);
            }
            return LRESULT(0);
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

unsafe extern "system" fn da_caixa(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_ERASEBKGND {
        // a mesma cor da lista: nada pisca antes de ela aparecer
        let c = if sistema::modo_escuro() { 0x191919 } else { 0xFFFFFF };
        unsafe {
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let p = CreateSolidBrush(COLORREF(c));
            FillRect(HDC(w.0 as *mut _), &r, p);
            let _ = DeleteObject(p.into());
        }
        return LRESULT(1);
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn seguir_mouse(h: HWND, f: TRACKMOUSEEVENT_FLAGS) {
    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: f, hwndTrack: h, dwHoverTime: 0 };
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

/// Atalhos da janela. Devolve `true` se a tecla já foi usada.
fn atalho(m: &MSG) -> bool {
    // escolhendo para um programa, Esc desiste, e Enter em uma pasta de escolher pasta confirma
    if m.message == WM_KEYDOWN {
        let k = VIRTUAL_KEY(m.wParam.0 as u16);
        let solto = com(|j| j.escolha.as_ref().is_some_and(|e| !e.foco) && !j.foco_busca).unwrap_or(false);
        if solto && k == VK_ESCAPE && com(|j| j.h) != Some(m.hwnd) && crate::janelas_abertas::classe(m.hwnd) != "Edit" {
            com(|j| j.escolha.as_ref().map(|e| e.d.cancelar()));
            return true;
        }
        if k == VK_TAB && com(|j| j.escolha.as_ref().is_some_and(|e| e.foco)).unwrap_or(false) {
            com(|j| {
                if let Some(e) = &mut j.escolha {
                    (e.foco, j.sujo) = (false, true);
                }
            });
            depois(Depois::Focar);
            return true;
        }
    }
    let seg = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let k = VIRTUAL_KEY(m.wParam.0 as u16);
    match (m.message, seg(VK_CONTROL), seg(VK_MENU), k) {
        (WM_KEYDOWN, true, false, VK_F | VK_E | VK_L) => _ = com(|j| j.focar_busca()),
        (WM_KEYDOWN, true, false, VK_N) if !seg(VK_SHIFT) => {
            let p = com(|j| j.atual.as_ref().map(|i| nome_de(i, SIGDN_FILESYSPATH))).flatten();
            outra_janela(p.as_deref(), None);
        }
        (WM_KEYDOWN, true, false, VK_N) => depois(Depois::PastaNova),
        (WM_KEYDOWN, true, false, VK_W) => unsafe {
            let h = com(|j| j.h);
            let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
        },
        (WM_SYSKEYDOWN, _, true, VK_LEFT) => anotar(E::Voltar),
        (WM_SYSKEYDOWN, _, true, VK_RIGHT) => anotar(E::Avancar),
        (WM_SYSKEYDOWN, _, true, VK_UP) => {
            let p = com(|j| j.trilha.len().checked_sub(2).and_then(|n| j.trilha.get(n)).map(|t| t.1.clone())).flatten();
            p.into_iter().for_each(|p| depois(Depois::Ir(p)));
        }
        _ => return false,
    }
    true
}

/// No lugar da janela de Abrir ou Salvar de outro programa. Se algo der errado, a do Windows volta.
pub fn escolher(h: isize) {
    preparar();
    let h = HWND(h as *mut _);
    let r = crate::dialogo::reconhecer(h).ok_or(Error::from(E_INVALIDARG)).and_then(|d| rodar(None, None, Some(d)));
    if let Err(e) = r {
        crate::log!("no lugar da janela de escolher: {e}");
    }
    crate::dialogo::esconder(h, false);
    unsafe {
        OleUninitialize();
    }
}

fn preparar() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // para a dock e o Alt+Tab, é a mesma família do Explorador que está preso na barra
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("Microsoft.Windows.Explorer"));
        if let Err(e) = OleInitialize(None) {
            crate::log!("arquivos: {e}");
        }
    }
    crate::registro::abrir("arquivos.log");
    std::panic::set_hook(Box::new(|p| crate::log!("arquivos parou: {p}")));
}

pub fn abrir(alvo: Option<&str>, marcar: Option<&str>) {
    preparar();
    if let Err(e) = rodar(alvo.filter(|a| !a.is_empty()), marcar, None) {
        crate::log!("arquivos não abriu: {e}");
    }
    unsafe {
        OleUninitialize();
    }
}

fn rodar(alvo: Option<&str>, marcar: Option<&str>, escolha: Option<Dialogo>) -> Result<()> {
    unsafe {
        programa_escuro();
        let inst = GetModuleHandleW(None)?;
        let mut icone = SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
        let _ = SHGetStockIconInfo(SIID_FOLDER, SHGSI_ICON | SHGSI_LARGEICON, &mut icone);
        let c = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(procedimento),
            hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: icone.hIcon,
            lpszClassName: CLASSE,
            ..Default::default()
        };
        RegisterClassExW(&c);
        RegisterClassExW(&WNDCLASSEXW { lpfnWndProc: Some(da_caixa), lpszClassName: CAIXA, hIcon: HICON::default(), ..c });
        let (onde, modo, icones) = lembrar();
        let m = crate::janela::Monitor::principal();
        let (w, a) = ((1060.0 * m.escala) as i32, (660.0 * m.escala) as i32);
        let r = onde.filter(|_| escolha.is_none()).unwrap_or(RECT { left: m.cx() - w / 2, top: (m.livre.top + m.livre.bottom - a) / 2, right: m.cx() + w / 2, bottom: (m.livre.top + m.livre.bottom + a) / 2 });
        // cada janela nova abre um pouco ao lado da que já estava aberta
        let n = if escolha.is_none() && FindWindowW(CLASSE, None).is_ok() { (28.0 * m.escala) as i32 } else { 0 };
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASSE,
            w!("Arquivos"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            r.left + n,
            r.top + n,
            r.right - r.left,
            r.bottom - r.top,
            // presa à do programa: fica sempre na frente dela e fecha junto
            escolha.map(|d| d.h),
            None,
            Some(inst.into()),
            None,
        )?;
        permitir_escuro(h);
        ESCALA.set(GetDpiForWindow(h).max(96) as f32 / 96.0);
        let j = Janela::nova(h, modo, icones, escolha.map(Escolha::nova))?;
        let (lista, io) = (j.lista.clone(), j.lista.cast::<IInputObject>()?);
        J.with(|x| *x.borrow_mut() = Some(j));
        // refaz a moldura já sem a barra de título
        let f = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, f);
        let da_outra = escolha.and_then(|d| d.pasta()).and_then(|p| pasta_escrita(&p));
        let ini = da_outra.or_else(|| alvo.and_then(item_de)).or_else(|| SHGetKnownFolderItem(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok());
        if let Some(i) = ini {
            depois(Depois::Ir(i));
        }
        com(|j| {
            j.marcar = marcar.map(|m| m.to_string());
            j.desenhar();
        });
        // a dock e a barra do Windows juntam as janelas por este nome
        if let Ok(s) = SHGetPropertyStoreForWindow::<IPropertyStore>(h) {
            let _ = s.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from("Microsoft.Windows.Explorer"));
            let _ = s.Commit();
        }
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        SetTimer(Some(h), 1, if escolha.is_some() { 150 } else { 350 }, None);
        if escolha.is_some_and(|d| d.para == Para::Salvar) {
            com(|j| j.focar_nome());
        }

        let mut m = MSG::default();
        loop {
            esvaziar();
            if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                break;
            }
            let da_lista = m.hwnd != h && IsChild(h, m.hwnd).as_bool();
            // `S_OK` quer dizer que a lista usou a tecla
            let usou = || da_lista && (Interface::vtable(&io).TranslateAcceleratorIO)(Interface::as_raw(&io), &m) == S_OK;
            if matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN) && (atalho(&m) || usou()) {
                continue;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        J.with(|x| *x.borrow_mut() = None);
        let _ = lista.Destroy();
    }
    Ok(())
}

/// Trata tudo que se juntou enquanto o Windows chamava esta janela.
fn esvaziar() {
    loop {
        if let Some(e) = FILA.with(|f| f.borrow_mut().pop_front()) {
            com(|j| j.tratar(e));
        } else if let Some(d) = DEPOIS.with(|f| f.borrow_mut().pop_front()) {
            fazer(d);
        } else {
            break;
        }
    }
    com(|j| {
        if j.sujo {
            j.desenhar();
        }
    });
}
