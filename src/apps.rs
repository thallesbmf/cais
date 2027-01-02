//! Os programas da dock: quais janelas estão abertas, de quem são, ícone, nome e como abrir.
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_ToastActivatorCLSID};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::imagens::{self, Icone};
use crate::janelas_abertas::{classe, escondida_pelo_sistema};

/// De quem é uma janela: a identidade que o Windows dá ao app (quando dá) e o programa.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quem {
    pub id: String,
    pub exe: String,
}

/// Um app preso na dock.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Fixado {
    pub nome: String,
    /// Atalho, programa ou `shell:AppsFolder\...`
    pub abrir: String,
    pub quem: Quem,
}

impl Fixado {
    pub fn texto(&self) -> String {
        format!("{}|{}|{}|{}", self.nome, self.abrir, self.quem.id, self.quem.exe)
    }
    pub fn ler(s: &str) -> Option<Fixado> {
        let p: Vec<&str> = s.split('|').collect();
        (p.len() == 4 && !p[1].is_empty()).then(|| Fixado {
            nome: p[0].into(),
            abrir: p[1].into(),
            quem: Quem { id: p[2].into(), exe: p[3].into() },
        })
    }
}

/// Programas que servem de casca para outros: o nome deles não diz qual app é.
const GENERICOS: [&str; 8] =
    ["update.exe", "applicationframehost.exe", "msedge_proxy.exe", "chrome_proxy.exe", "rundll32.exe", "cmd.exe", "wscript.exe", "javaw.exe"];

pub fn arquivo_de(p: &str) -> &str {
    p.rsplit(['\\', '/']).next().unwrap_or(p)
}

/// A janela `j` pertence ao app `a`?
pub fn mesmo(a: &Quem, j: &Quem) -> bool {
    if !a.id.is_empty() && !j.id.is_empty() && a.id.eq_ignore_ascii_case(&j.id) {
        return true;
    }
    // dois apps com identidade própria e diferente nunca se misturam, mesmo no mesmo programa
    if !a.id.is_empty() && !j.id.is_empty() && a.exe.eq_ignore_ascii_case(&j.exe) && !a.exe.is_empty() {
        let raiz = |s: &str| s.split(['.', '!', '_']).next().unwrap_or("").to_ascii_lowercase();
        return raiz(&a.id) == raiz(&j.id);
    }
    if a.exe.is_empty() || j.exe.is_empty() {
        return false;
    }
    if a.exe.eq_ignore_ascii_case(&j.exe) {
        return true;
    }
    // o mesmo programa em outra pasta (apps que se atualizam mudam de pasta a cada versão)
    let (x, y) = (arquivo_de(&a.exe), arquivo_de(&j.exe));
    x.eq_ignore_ascii_case(y) && !GENERICOS.iter().any(|g| g.eq_ignore_ascii_case(x))
}

fn id_do_processo(p: HANDLE) -> Option<String> {
    // o simulador usado nos testes de desenho não tem esta função
    if cfg!(feature = "demo") {
        return None;
    }
    let mut n = 260u32;
    let mut b = [0u16; 260];
    let r = unsafe { GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr()))) };
    (r == ERROR_SUCCESS && n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1]))
}

pub fn processo(pid: u32) -> Quem {
    let mut q = Quem::default();
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return q };
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() {
            q.exe = String::from_utf16_lossy(&b[..n as usize]);
        }
        q.id = id_do_processo(p).unwrap_or_default();
        let _ = CloseHandle(p);
    }
    q
}

fn pid_de(h: HWND) -> u32 {
    let mut p = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut p));
    }
    p
}

pub fn caminho_do_processo(pid: u32) -> String {
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if ok { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() }
    }
}

/// Caminho do programa dono da janela.
pub fn programa_da(h: HWND) -> String {
    processo(pid_de(h)).exe
}

fn quem(h: HWND) -> Quem {
    let pid = pid_de(h);
    let mut q = processo(pid);
    if arquivo_de(&q.exe).eq_ignore_ascii_case("ApplicationFrameHost.exe") {
        // apps da Loja moram dentro de uma moldura; o dono de verdade é a janela de dentro
        let dentro = unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) };
        if let Ok(d) = dentro {
            if pid_de(d) != pid {
                q = processo(pid_de(d));
            }
        }
    }
    unsafe {
        if let Ok(s) = SHGetPropertyStoreForWindow::<IPropertyStore>(h) {
            if let Ok(v) = s.GetValue(&PKEY_AppUserModel_ID) {
                let id = crate::sistema::texto_da_propriedade(&v);
                if !id.is_empty() {
                    q.id = id;
                }
            }
        }
    }
    q
}

pub fn titulo(h: HWND) -> String {
    let mut b = [0u16; 256];
    // lê o nome guardado pelo Windows: perguntar à janela trava o Cais se ela não responder
    let n = unsafe { InternalGetWindowText(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// As mesmas regras da barra de tarefas para saber o que merece um botão.
pub fn merece_botao(h: HWND) -> bool {
    parece_de_app(h) && !escondida_pelo_sistema(h)
}

/// O mesmo, sem olhar se ela está à vista: as de outra área de trabalho também servem.
pub fn parece_de_app(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || InternalGetWindowText(h, &mut [0u16; 4]) == 0 {
            return false;
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let app = ex & WS_EX_APPWINDOW.0 != 0;
        if !app {
            let dono = GetWindow(h, GW_OWNER).map(|d| !d.is_invalid()).unwrap_or(false);
            if dono || ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
                return false;
            }
        }
        !matches!(classe(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Windows.UI.Core.CoreWindow")
    }
}

unsafe extern "system" fn junta(h: HWND, l: LPARAM) -> BOOL {
    if merece_botao(h) {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
    }
    true.into()
}

/// Lembra de quem é cada janela, para não perguntar de novo ao Windows a cada mudança.
#[derive(Default)]
pub struct Janelas {
    donos: HashMap<isize, Quem>,
    /// O mesmo, para janelas com número no título que não estão na dock.
    com_aviso: HashMap<isize, Quem>,
    /// Janelas que já vieram para a frente, da mais recente para a mais antiga.
    recentes: Vec<isize>,
}

impl Janelas {
    /// Janelas abertas agora, da mais recente para a mais antiga.
    pub fn abertas(&mut self) -> Vec<(HWND, Quem)> {
        let mut v: Vec<HWND> = vec![];
        unsafe {
            let _ = EnumWindows(Some(junta), LPARAM(&mut v as *mut _ as isize));
        }
        self.donos.retain(|k, _| v.iter().any(|h| h.0 as isize == *k));
        v.into_iter().map(|h| (h, self.donos.entry(h.0 as isize).or_insert_with(|| quem(h)).clone())).collect()
    }
}

// ------------------------------------------------------------------ mensagens não lidas

/// O que um app conta de mensagens não lidas.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Aviso {
    /// Há algo novo, sem dizer quanto.
    Ponto,
    Numero(u32),
}

/// Os apps de conversa escrevem o número no título da janela: "(3) Discord", "Telegram (12)" ou
/// "• Discord" quando há só algo novo.
fn aviso_no_titulo(t: &str) -> Option<Aviso> {
    let t = t.trim();
    // só esta bolinha: a maior, ●, é a dos editores para "falta salvar"
    if let Some(r) = t.strip_prefix('•') {
        return r.starts_with(' ').then_some(Aviso::Ponto);
    }
    let numero = |s: &str| {
        let s = s.strip_suffix('+').unwrap_or(s);
        (!s.is_empty() && s.len() < 6 && s.bytes().all(|c| c.is_ascii_digit())).then(|| s.parse().ok()).flatten().filter(|n| *n > 0)
    };
    if let Some((n, r)) = t.strip_prefix('(').and_then(|r| r.split_once(')')) {
        return (r.starts_with(' ')).then(|| numero(n)).flatten().map(Aviso::Numero);
    }
    let (_, n) = t.strip_suffix(')')?.rsplit_once(" (")?;
    numero(n).map(Aviso::Numero)
}

/// No fim do título o número só vale nestes: em outros pode ser "Nova pasta (2)".
const NUMERO_NO_FIM: [&str; 4] = ["telegram.exe", "signal.exe", "unigram.exe", "slack.exe"];
/// Nos navegadores o número é da página aberta, não do app.
const NAVEGADORES: [&str; 9] = [
    "chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "brave.exe", "vivaldi.exe", "arc.exe", "zen.exe", "librewolf.exe",
];

fn vale_aviso(q: &Quem, titulo: &str) -> bool {
    let e = arquivo_de(&q.exe).to_ascii_lowercase();
    if e.is_empty() || e == "explorer.exe" {
        return false;
    }
    if NAVEGADORES.contains(&e.as_str()) {
        // um site instalado como app tem identidade própria
        return q.id.contains("_crx_") || q.id.contains("-_crx");
    }
    titulo.trim_start().starts_with(['(', '•']) || NUMERO_NO_FIM.contains(&e.as_str())
}

unsafe extern "system" fn junta_avisos(h: HWND, l: LPARAM) -> BOOL {
    // até janelas fechadas para a bandeja contam: o app continua escrevendo nelas
    if unsafe { GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 || IsWindowVisible(h).as_bool() } {
        if let Some(a) = aviso_no_titulo(&titulo(h)) {
            unsafe { (*(l.0 as *mut Vec<(HWND, Aviso)>)).push((h, a)) };
        }
    }
    true.into()
}

impl Janelas {
    pub fn usou(&mut self, h: HWND) {
        let k = h.0 as isize;
        self.recentes.retain(|r| *r != k);
        self.recentes.insert(0, k);
        self.recentes.truncate(64);
    }

    /// Janelas abertas na ordem em que foram usadas, a da frente primeiro.
    pub fn por_uso(&mut self, frente: HWND) -> Vec<(HWND, Quem)> {
        let mut v = self.abertas();
        let ordem = |h: &HWND| match self.recentes.iter().position(|r| *r == h.0 as isize) {
            _ if *h == frente => 0,
            Some(n) => n + 1,
            None => usize::MAX,
        };
        // a ordem entre as nunca usadas continua a da tela
        v.sort_by_key(|(h, _)| ordem(h));
        v
    }

    /// Quem tem mensagens não lidas agora, e quantas.
    pub fn avisos(&mut self) -> Vec<(Quem, Aviso)> {
        let mut v: Vec<(HWND, Aviso)> = vec![];
        unsafe {
            let _ = EnumWindows(Some(junta_avisos), LPARAM(&mut v as *mut _ as isize));
        }
        self.com_aviso.retain(|k, _| v.iter().any(|x| x.0 .0 as isize == *k));
        v.into_iter()
            .filter_map(|(h, a)| {
                let q = self.donos.get(&(h.0 as isize)).or_else(|| self.com_aviso.get(&(h.0 as isize))).cloned();
                let q = q.unwrap_or_else(|| {
                    let q = quem(h);
                    self.com_aviso.insert(h.0 as isize, q.clone());
                    q
                });
                vale_aviso(&q, &titulo(h)).then_some((q, a))
            })
            .collect()
    }
}

// ------------------------------------------------------------------ mandar nas janelas

pub fn trazer(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        let alvo = GetLastActivePopup(h);
        let alvo = if IsWindowVisible(alvo).as_bool() { alvo } else { h };
        crate::janela::pedir_a_vez();
        if !SetForegroundWindow(alvo).as_bool() {
            SwitchToThisWindow(alvo, true);
        }
    }
}

pub fn minimizar(h: HWND) {
    unsafe {
        let _ = ShowWindowAsync(h, SW_MINIMIZE);
    }
}

pub fn fechar(h: HWND) {
    unsafe {
        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

// ------------------------------------------------------------------ nome e ícone (no fio da casca)

fn descricao(exe: &str) -> Option<String> {
    unsafe {
        let f = HSTRING::from(exe);
        let n = GetFileVersionInfoSizeW(&f, None);
        if n == 0 {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(&f, None, n, b.as_mut_ptr() as *mut _).ok()?;
        let (mut p, mut t) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(b.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut p, &mut t).as_bool() || t < 4 {
            return None;
        }
        let l = *(p as *const [u16; 2]);
        let k = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", l[0], l[1]));
        if !VerQueryValueW(b.as_ptr() as *const _, &k, &mut p, &mut t).as_bool() || t < 2 {
            return None;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, t as usize - 1));
        let s = s.trim_matches(['\0', ' ']).to_string();
        (!s.is_empty()).then_some(s)
    }
}

fn da_casca(item: &str) -> (Option<String>, Option<imagens::Icone>) {
    unsafe {
        let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(item), None) else {
            return (None, None);
        };
        let nome = i.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        let img = i.cast::<IShellItemImageFactory>().ok().and_then(|f| {
            let b = f.GetImage(SIZE { cx: 256, cy: 256 }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
            let p = imagens::do_bitmap(b);
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(b.into());
            p
        });
        (nome, img.and_then(Icone::novo))
    }
}

/// O maior ícone guardado dentro do próprio programa.
fn do_programa(exe: &str) -> Option<Icone> {
    let mut nome = [0u16; 260];
    for (d, o) in nome[..259].iter_mut().zip(exe.encode_utf16()) {
        *d = o;
    }
    for lado in [256, 48] {
        let mut h = [HICON::default()];
        let n = unsafe { PrivateExtractIconsW(&nome, 0, lado, lado, Some(&mut h), None, 0) };
        if n == 0 || n == u32::MAX || h[0].is_invalid() {
            continue;
        }
        let p = imagens::do_icone(h[0], lado);
        unsafe {
            let _ = DestroyIcon(h[0]);
        }
        if let Some(i) = p.and_then(Icone::novo) {
            return Some(i);
        }
    }
    None
}

fn da_janela(h: isize) -> Option<Icone> {
    unsafe {
        let h = HWND(h as *mut _);
        for qual in [ICON_BIG, ICON_SMALL2] {
            let mut r = 0usize;
            SendMessageTimeoutW(h, WM_GETICON, WPARAM(qual as usize), LPARAM(0), SMTO_ABORTIFHUNG, 150, Some(&mut r));
            if r != 0 {
                return Icone::novo(imagens::do_icone(HICON(r as *mut _), 48)?);
            }
        }
        let c = GetClassLongPtrW(h, GCLP_HICON);
        (c != 0).then(|| imagens::do_icone(HICON(c as *mut _), 48)).flatten().and_then(Icone::novo)
    }
}

/// O que a dock mostra de um app.
#[derive(Default)]
pub struct Ficha {
    pub nome: Option<String>,
    pub icone: Option<Icone>,
    /// O que abrir para ter mais uma janela dele.
    pub abrir: Option<String>,
}

/// Descobre nome e ícone, da fonte mais fiel para a menos.
pub fn detalhar(abrir: &str, q: &Quem, janela: isize, catalogo: &mut Catalogo) -> Ficha {
    let mut f = Ficha::default();
    if q.id == crate::zap::APP {
        // é uma janela do próprio Cais: o Windows só saberia dar o ícone dele
        (f.nome, f.icone) = (Some("WhatsApp".into()), crate::zap::desenho(Icone::LADO).and_then(Icone::novo));
        return f;
    }
    let mut fontes = vec![];
    if !abrir.is_empty() {
        fontes.push(abrir.to_string());
    }
    if !q.id.is_empty() {
        fontes.push(format!("shell:AppsFolder\\{}", q.id));
    }
    if abrir.is_empty() {
        fontes.extend(catalogo.achar(q));
    }
    if !q.exe.is_empty() {
        fontes.push(q.exe.clone());
    }
    for o in fontes {
        if f.icone.is_some() && f.nome.is_some() {
            break;
        }
        let (n, i) = da_casca(&o);
        if f.abrir.is_none() && n.is_some() {
            f.abrir = Some(o.clone());
        }
        if f.nome.is_none() {
            f.nome = if o.to_lowercase().ends_with(".exe") { descricao(&o).or(n) } else { n };
        }
        if f.icone.is_none() {
            f.icone = i;
        }
    }
    if f.icone.is_none() && q.exe.contains('\\') {
        f.icone = do_programa(&q.exe);
    }
    if f.icone.is_none() && janela != 0 {
        f.icone = da_janela(janela);
    }
    f.nome = f.nome.map(|s| {
        let s = s.trim_end_matches(".lnk").trim_end_matches(".exe").to_string();
        s.replace(" - Atalho", "").replace(" - Shortcut", "")
    });
    f
}

// ------------------------------------------------------------------ apps já fixados no Windows

/// Lê um atalho. O segundo valor diz se ele abre o programa puro, sem nada a mais na linha.
fn ler_atalho(p: &Path) -> Option<(Fixado, bool)> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(p.as_os_str()), STGM_READ).ok()?;
        let texto = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
        let mut b = [0u16; 1024];
        let _ = l.GetPath(&mut b, std::ptr::null_mut(), 0);
        let mut exe = texto(&b);
        let mut a = [0u16; 1024];
        let _ = l.GetArguments(&mut a);
        let mut puro = texto(&a).trim().is_empty();
        // atalhos do tipo "Update.exe --processStart Discord.exe" abrem outro programa
        if let Some((_, r)) = texto(&a).split_once("--processStart") {
            puro = true;
            let alvo = r.trim_start_matches([' ', '=']).trim_matches('"');
            let alvo = alvo.split(['"', ' ']).next().unwrap_or("").to_string();
            if !alvo.is_empty() {
                exe = alvo;
            }
        }
        let id = l
            .cast::<IPropertyStore>()
            .and_then(|s| s.GetValue(&PKEY_AppUserModel_ID))
            .map(|v| crate::sistema::texto_da_propriedade(&v))
            .unwrap_or_default();
        let nome = p.file_stem()?.to_string_lossy().to_string();
        Some((Fixado { nome, abrir: p.to_string_lossy().to_string(), quem: Quem { id, exe } }, puro))
    }
}

/// Quem recebe os cliques nas notificações de um app, segundo o atalho dele no menu Iniciar.
pub fn ativador(id: &str) -> Option<String> {
    fn procurar(pasta: &Path, id: &str, fundo: u32) -> Option<GUID> {
        for e in std::fs::read_dir(pasta).ok()?.flatten() {
            let p = e.path();
            let achou = if p.is_dir() {
                if fundo < 4 { procurar(&p, id, fundo + 1) } else { None }
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                do_atalho(&p, id)
            } else {
                None
            };
            if achou.is_some() {
                return achou;
            }
        }
        None
    }
    fn do_atalho(p: &Path, id: &str) -> Option<GUID> {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(p.as_os_str()), STGM_READ).ok()?;
            let s: IPropertyStore = l.cast().ok()?;
            let dele = crate::sistema::texto_da_propriedade(&s.GetValue(&PKEY_AppUserModel_ID).ok()?);
            if !dele.eq_ignore_ascii_case(id) {
                return None;
            }
            crate::sistema::guid_da_propriedade(&s.GetValue(&PKEY_AppUserModel_ToastActivatorCLSID).ok()?)
        }
    }
    let da_pasta = |v: &str| procurar(&Path::new(&std::env::var_os(v)?).join("Microsoft\\Windows\\Start Menu\\Programs"), id, 0);
    let g = da_pasta("APPDATA").or_else(|| da_pasta("ProgramData"))?;
    Some(format!("{{{g:?}}}"))
}

/// Para onde um atalho aponta.
pub fn alvo_do_atalho(p: &Path) -> Option<String> {
    ler_atalho(p).map(|a| a.0.quem.exe).filter(|e| !e.is_empty())
}

// ------------------------------------------------------------------ menu Iniciar

/// Os atalhos do menu Iniciar. Eles sabem o nome que a pessoa conhece e o jeito certo de abrir
/// cada programa: a janela do Steam, por exemplo, é de um auxiliar que não abre sozinho.
#[derive(Default)]
pub struct Catalogo {
    atalhos: Vec<(Fixado, bool)>,
    lido: Option<Instant>,
}

impl Catalogo {
    fn ler(&mut self) {
        self.atalhos.clear();
        for v in ["APPDATA", "ProgramData"] {
            if let Some(r) = std::env::var_os(v) {
                juntar(&Path::new(&r).join("Microsoft\\Windows\\Start Menu\\Programs"), 0, &mut self.atalhos);
            }
        }
        self.lido = Some(Instant::now());
    }

    fn procurar(&self, q: &Quem) -> Option<String> {
        self.atalhos
            .iter()
            .map(|(a, puro)| (combina(&a.quem, *puro, q), a))
            .filter(|(n, _)| *n > 0)
            .max_by_key(|(n, a)| (*n, std::cmp::Reverse(a.nome.chars().count())))
            .map(|(_, a)| a.abrir.clone())
    }

    /// O atalho que abre este programa, se houver um.
    fn achar(&mut self, q: &Quem) -> Option<String> {
        if self.lido.is_none() {
            self.ler();
        }
        let achou = self.procurar(q);
        // pode ter sido instalado agora há pouco
        if achou.is_none() && self.lido.is_some_and(|t| t.elapsed().as_secs() > 60) {
            self.ler();
            return self.procurar(q);
        }
        achou
    }
}

fn juntar(pasta: &Path, fundo: u32, v: &mut Vec<(Fixado, bool)>) {
    let Ok(d) = std::fs::read_dir(pasta) else { return };
    for e in d.flatten() {
        let p = e.path();
        if p.is_dir() {
            if fundo < 4 {
                juntar(&p, fundo + 1, v);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            v.extend(ler_atalho(&p));
        }
    }
}

/// Quanto um atalho combina com o dono de uma janela. Zero é "nada a ver".
fn combina(a: &Quem, puro: bool, q: &Quem) -> u32 {
    if !a.id.is_empty() && a.id.eq_ignore_ascii_case(&q.id) {
        return 100;
    }
    let (x, y) = (a.exe.to_lowercase(), q.exe.to_lowercase());
    let (nx, ny) = (arquivo_de(&x), arquivo_de(&y));
    if x.is_empty() || y.is_empty() || GENERICOS.contains(&nx) || GENERICOS.contains(&ny) {
        return 0;
    }
    let extra = if puro { 10 } else { 0 };
    if x == y {
        return 80 + extra;
    }
    let pasta = |s: &str| s.rsplit_once('\\').map(|p| p.0.to_string()).unwrap_or_default();
    let (px, py) = (pasta(&x), pasta(&y));
    if nx == ny {
        // só o nome do programa (atalho que passa por um atualizador), ou outra versão ao lado
        let vizinhas = !px.is_empty() && pasta(&px) == pasta(&py) && px.matches('\\').count() > 2;
        return if px.is_empty() || vizinhas { 60 + extra } else { 0 };
    }
    // um auxiliar guardado dentro da pasta do programa principal, com o nome dele no começo
    let raiz = nx.trim_end_matches(".exe");
    let dentro = px.matches('\\').count() > 1 && py.starts_with(&format!("{px}\\")) && !px.starts_with("c:\\windows");
    if dentro && raiz.len() > 3 && ny.starts_with(raiz) {
        return 40 + extra;
    }
    0
}

/// Na primeira vez, a dock começa com o que já estava preso na barra de tarefas.
pub fn importar() -> Vec<Fixado> {
    let mut v = vec![];
    if let Some(r) = std::env::var_os("APPDATA") {
        let pasta = Path::new(&r).join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
        let mut arqs: Vec<_> = std::fs::read_dir(&pasta)
            .map(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
                    .collect()
            })
            .unwrap_or_default();
        arqs.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.created()).ok());
        for a in arqs {
            if let Some((f, _)) = ler_atalho(&a) {
                if !v.iter().any(|o: &Fixado| o.nome == f.nome) {
                    v.push(f);
                }
            }
        }
    }
    let explorador = Quem { id: "Microsoft.Windows.Explorer".into(), exe: "C:\\Windows\\explorer.exe".into() };
    match v.iter().position(|f| f.quem.id == explorador.id || arquivo_de(&f.quem.exe).eq_ignore_ascii_case("explorer.exe")) {
        Some(i) => {
            let mut e = v.remove(i);
            e.quem = explorador;
            v.insert(0, e);
        }
        None => v.insert(
            0,
            Fixado { nome: "Explorador de Arquivos".into(), abrir: "C:\\Windows\\explorer.exe".into(), quem: explorador },
        ),
    }
    let ajustes = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
    if !v.iter().any(|f| f.quem.id.eq_ignore_ascii_case(ajustes)) {
        v.push(Fixado {
            nome: "Configurações".into(),
            abrir: format!("shell:AppsFolder\\{ajustes}"),
            quem: Quem { id: ajustes.into(), exe: String::new() },
        });
    }
    v
}

// ------------------------------------------------------------------ lixeira

pub const LIXEIRA: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

pub fn lixeira_cheia() -> bool {
    unsafe {
        let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        SHQueryRecycleBinW(PCWSTR::null(), &mut i).is_ok() && i.i64NumItems > 0
    }
}

pub fn esvaziar_lixeira() {
    // sem opções extras: o próprio Windows pergunta antes de apagar
    unsafe {
        let _ = SHEmptyRecycleBinW(None, PCWSTR::null(), 0);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn nota(atalho: &str, puro: bool, janela: &str) -> u32 {
        let q = |e: &str| Quem { id: String::new(), exe: e.into() };
        combina(&q(atalho), puro, &q(janela))
    }

    #[test]
    fn numero_de_mensagens_no_titulo() {
        use Aviso::*;
        assert_eq!(aviso_no_titulo("(3) Discord | #geral"), Some(Numero(3)));
        assert_eq!(aviso_no_titulo("(99+) WhatsApp"), Some(Numero(99)));
        assert_eq!(aviso_no_titulo("Telegram (12)"), Some(Numero(12)));
        assert_eq!(aviso_no_titulo("• Discord | Amigos"), Some(Ponto));
        for t in ["Discord", "(ao vivo) Rádio", "(0) Discord", "● main.rs - Visual Studio Code", "(2)", "Foto (final).png", ""] {
            assert_eq!(aviso_no_titulo(t), None, "{t}");
        }
        let q = |id: &str, exe: &str| Quem { id: id.into(), exe: exe.into() };
        assert!(vale_aviso(&q("", r"C:\D\Discord.exe"), "(3) Discord"));
        assert!(!vale_aviso(&q("Chrome", r"C:\G\chrome.exe"), "(3) YouTube - Google Chrome"));
        assert!(vale_aviso(&q("Chrome._crx_abc", r"C:\G\chrome.exe"), "(3) WhatsApp"));
        assert!(!vale_aviso(&q("", r"C:\P\paint.exe"), "Desenho (2)"));
        assert!(vale_aviso(&q("", r"C:\T\Telegram.exe"), "Telegram (2)"));
    }

    #[test]
    fn atalho_certo_para_cada_janela() {
        let vm = r"C:\Program Files (x86)\VB\Voicemeeter\voicemeeter8.exe";
        assert!(nota(vm, true, vm) > nota(vm, false, vm));
        let steam = r"C:\Program Files (x86)\Steam\Steam.exe";
        assert!(nota(steam, true, r"C:\Program Files (x86)\Steam\bin\cef\cef.win64\steamwebhelper.exe") > 0);
        // um jogo dentro da pasta do Steam não é o Steam
        assert_eq!(nota(steam, true, r"C:\Program Files (x86)\Steam\steamapps\common\CS\game\cs2.exe"), 0);
        // atualizador que só diz o nome do programa, e versões em pastas vizinhas
        assert!(nota("Discord.exe", true, r"C:\Users\a\AppData\Local\Discord\app-1.0.9\Discord.exe") > 0);
        let v = |n: &str| format!(r"C:\Users\a\AppData\Local\Discord\{n}\Discord.exe");
        assert!(nota(&v("app-1"), true, &v("app-2")) > 0);
        assert_eq!(nota(r"C:\Apps\Um\launcher.exe", true, r"C:\Jogos\Dois\launcher.exe"), 0);
        assert_eq!(nota(r"C:\Windows\System32\cmd.exe", true, r"C:\Windows\System32\cmd.exe"), 0);
    }
}
