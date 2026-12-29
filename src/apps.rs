//! Os programas da dock: quais janelas estão abertas, de quem são, ícone, nome e como abrir.
use std::collections::HashMap;
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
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

fn processo(pid: u32) -> Quem {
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
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// As mesmas regras da barra de tarefas para saber o que merece um botão.
pub fn merece_botao(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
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
        if escondida_pelo_sistema(h) {
            return false;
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

// ------------------------------------------------------------------ mandar nas janelas

pub fn trazer(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        let alvo = GetLastActivePopup(h);
        let alvo = if IsWindowVisible(alvo).as_bool() { alvo } else { h };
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

/// Descobre nome e ícone, da fonte mais fiel para a menos.
pub fn detalhar(abrir: &str, q: &Quem, janela: isize) -> (Option<String>, Option<Icone>) {
    let (mut nome, mut icone) = (None, None);
    let mut fontes = vec![];
    if !abrir.is_empty() {
        fontes.push(abrir.to_string());
    }
    if !q.id.is_empty() {
        fontes.push(format!("shell:AppsFolder\\{}", q.id));
    }
    if !q.exe.is_empty() {
        fontes.push(q.exe.clone());
    }
    for f in fontes {
        if icone.is_some() && nome.is_some() {
            break;
        }
        let (n, i) = da_casca(&f);
        let programa = f.to_lowercase().ends_with(".exe");
        if nome.is_none() {
            nome = if programa { descricao(&f).or(n) } else { n };
        }
        if icone.is_none() {
            icone = i;
        }
    }
    if icone.is_none() && q.exe.contains('\\') {
        icone = do_programa(&q.exe);
    }
    if icone.is_none() && janela != 0 {
        icone = da_janela(janela);
    }
    let limpa = |s: String| {
        let s = s.trim_end_matches(".lnk").trim_end_matches(".exe").to_string();
        s.replace(" - Atalho", "").replace(" - Shortcut", "")
    };
    (nome.map(limpa), icone)
}

// ------------------------------------------------------------------ apps já fixados no Windows

fn ler_atalho(p: &Path) -> Option<Fixado> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(p.as_os_str()), STGM_READ).ok()?;
        let texto = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
        let mut b = [0u16; 1024];
        let _ = l.GetPath(&mut b, std::ptr::null_mut(), 0);
        let mut exe = texto(&b);
        let mut a = [0u16; 1024];
        let _ = l.GetArguments(&mut a);
        // atalhos do tipo "Update.exe --processStart Discord.exe" abrem outro programa
        if let Some((_, r)) = texto(&a).split_once("--processStart") {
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
        Some(Fixado { nome, abrir: p.to_string_lossy().to_string(), quem: Quem { id, exe } })
    }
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
            if let Some(f) = ler_atalho(&a) {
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
