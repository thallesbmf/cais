//! O WhatsApp em uma janela do Cais, só para quem quiser. É o WhatsApp Web de verdade, a página
//! oficial, aberta no navegador que já vem no Windows: a pessoa entra com o QR code, e o Cais não
//! põe nada dentro da página nem lê conversas. Daqui de fora ele só ouve o que qualquer navegador
//! ouve: o título, que traz o número de mensagens, e as notificações que a página manda.
//!
//! A janela vive em outro processo: quem não usa não carrega nada a mais, e se ela cair o Cais
//! continua. Os dois se falam por linhas de texto.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tiny_skia::*;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Error, Interface, Result, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::grafico::{arredondado, cor};
use crate::trabalho::{Avisa, Nova};

/// Como o Windows e a dock chamam esta janela.
pub const APP: &str = "Cais.WhatsApp";
const SITE: &str = "https://web.whatsapp.com/";
const DONO: &str = "web.whatsapp.com";
const FUNDO: u32 = 0x161717;
/// As notas daqui têm números próprios, longe dos do Windows.
const NOTAS: i64 = -1_000_000;

fn casa() -> PathBuf {
    crate::registro::pasta().join("whatsapp")
}

/// Alguém já usou aqui, e pode estar com a conta aberta.
pub fn usado() -> bool {
    casa().is_dir()
}

/// Um balão de conversa em um quadrado verde, desenhado pelo Cais.
pub fn desenho(lado: u32) -> Option<Pixmap> {
    let mut p = Pixmap::new(lado, lado)?;
    let k = lado as f32 / 48.0;
    let t = Transform::from_scale(k, k);
    let tinta = |c: u32| Paint { shader: Shader::SolidColor(cor(c, 1.0)), anti_alias: true, ..Default::default() };
    let fundo = arredondado(crate::grafico::Ret::novo(2.0, 2.0, 44.0, 44.0), 11.0)?;
    let pontos = vec![GradientStop::new(0.0, cor(0x57D97B, 1.0)), GradientStop::new(1.0, cor(0x169C55, 1.0))];
    let g = LinearGradient::new(Point::from_xy(0.0, 2.0), Point::from_xy(0.0, 46.0), pontos, SpreadMode::Pad, Transform::identity())?;
    p.fill_path(&fundo, &Paint { shader: g, anti_alias: true, ..Default::default() }, FillRule::Winding, t, None);
    p.fill_path(&PathBuilder::from_circle(24.5, 23.5, 12.5)?, &tinta(0xFFFFFF), FillRule::Winding, t, None);
    let mut b = PathBuilder::new();
    b.move_to(12.5, 24.0);
    b.line_to(11.5, 36.5);
    b.line_to(24.0, 35.5);
    b.close();
    p.fill_path(&b.finish()?, &tinta(0xFFFFFF), FillRule::Winding, t, None);
    for x in [19.0, 24.5, 30.0] {
        p.fill_path(&PathBuilder::from_circle(x, 23.5, 1.9)?, &tinta(0x169C55), FillRule::Winding, t, None);
    }
    Some(p)
}

fn icone(lado: u32) -> Option<HICON> {
    let p = desenho(lado)?;
    // o formato de um ícone dentro de um programa: cabeçalho, pontos de baixo para cima e a máscara
    let mut b: Vec<u8> = vec![];
    for v in [40u32, lado, lado * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    for l in p.data().chunks_exact(lado as usize * 4).rev() {
        for q in l.chunks_exact(4) {
            let a = q[3].max(1) as u32;
            b.extend([0, 1, 2].map(|i| (q[i] as u32 * 255 / a).min(255) as u8));
            b.push(q[3]);
        }
    }
    b.resize(b.len() + (lado.div_ceil(32) * 4 * lado) as usize, 0);
    unsafe { CreateIconFromResourceEx(&b, true, 0x0003_0000, lado as i32, lado as i32, LR_DEFAULTCOLOR).ok() }
}

/// "(3) WhatsApp" são três conversas com mensagem nova.
fn numero(titulo: &str) -> u32 {
    let n = titulo.trim_start().strip_prefix('(').and_then(|r| r.split_once(')')).map_or("", |p| p.0);
    n.trim_end_matches('+').parse().unwrap_or(0)
}

/// O endereço do site, sem confundir "web.whatsapp.com.outro.com" com ele.
fn dono(u: &str) -> Option<String> {
    let r = u.strip_prefix("https://")?;
    let d = r.split(['/', '?', '#']).next()?;
    (!d.contains('@')).then(|| d.trim_end_matches(":443").to_lowercase())
}

fn do_site(u: &str) -> bool {
    dono(u).is_some_and(|d| d == DONO)
}

fn limpo(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(600).collect()
}

// ------------------------------------------------------------------ do lado de dentro: a janela

const ABRIR: u32 = WM_APP + 1;
const SAIR: u32 = WM_APP + 2;
const CLICOU: u32 = WM_APP + 3;
const AVISOS: u32 = WM_APP + 4;
const FUNDO_SIM: u32 = WM_APP + 5;

fn dizer(s: &str) {
    let mut o = std::io::stdout().lock();
    if writeln!(o, "{s}").and_then(|_| o.flush()).is_err() {
        // o Cais saiu: esta janela sai junto
        std::process::exit(0);
    }
}

#[derive(Default)]
struct Casa {
    /// O navegador desta janela, para esperar por ele na saída.
    navegador: Option<HANDLE>,
    c: Option<ICoreWebView2Controller>,
    v: Option<ICoreWebView2>,
    /// As últimas notificações, para o clique chegar à conversa certa.
    notas: VecDeque<(i64, ICoreWebView2Notification)>,
    feitas: i64,
    /// Quem mostra os avisos é a ilha; se não, o Windows.
    ilha: bool,
    /// Fechar a janela só a esconde, para os avisos continuarem.
    fica: bool,
    a_vista: bool,
}

thread_local!(static C: RefCell<Casa> = RefCell::new(Casa::default()));

fn com<R>(f: impl FnOnce(&mut Casa) -> R) -> Option<R> {
    C.with(|c| c.try_borrow_mut().ok().map(|mut c| f(&mut c)))
}

/// Entrega um texto do navegador e solta a memória dele.
fn texto(f: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut p = PWSTR::null();
    if f(&mut p).is_err() || p.is_null() {
        return String::new();
    }
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Um link da conversa abre no navegador da pessoa. Só páginas da internet.
fn la_fora(u: &str) {
    if u.starts_with("https://") || u.starts_with("http://") {
        crate::sistema::abrir(u, "");
    }
}

fn mostrar(h: HWND, sim: bool) {
    unsafe {
        let _ = ShowWindow(h, if !sim { SW_HIDE } else if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
        if sim {
            let _ = SetForegroundWindow(h);
        }
    }
    acordar(h);
    if sim {
        if let Some(Some(c)) = com(|c| c.c.clone()) {
            let _ = unsafe { c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }
}

/// Escondida ou minimizada, a página gasta menos; à vista, volta ao normal.
fn acordar(h: HWND) {
    let sim = unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() };
    let Some((c, v, mudou)) = com(|c| (c.c.clone(), c.v.clone(), std::mem::replace(&mut c.a_vista, sim) != sim)) else { return };
    let (Some(c), Some(v), true) = (c, v, mudou) else { return };
    unsafe {
        let _ = c.SetIsVisible(sim);
        if let Ok(v) = v.cast::<ICoreWebView2_19>() {
            let _ = v.SetMemoryUsageTargetLevel(if sim { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW });
        }
    }
}

fn caber(h: HWND) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut r);
        if let Some(Some(c)) = com(|c| c.c.clone()) {
            let _ = c.SetBounds(r);
        }
    }
}

fn lembrete() -> PathBuf {
    crate::registro::pasta().join("whatsapp-janela.txt")
}

unsafe extern "system" fn procedimento(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_SIZE => {
                caber(h);
                acordar(h);
            }
            WM_MOVE => {
                if let Some(Some(c)) = com(|c| c.c.clone()) {
                    let _ = c.NotifyParentWindowPositionChanged();
                }
            }
            WM_SETFOCUS => {
                if let Some(Some(c)) = com(|c| c.c.clone()) {
                    let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            WM_GETMINMAXINFO => {
                let e = GetDpiForWindow(h).max(96) as f32 / 96.0;
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (520.0 * e) as i32, y: (480.0 * e) as i32 };
            }
            WM_CLOSE => {
                guardar(h);
                match com(|c| c.fica).unwrap_or(false) {
                    true => mostrar(h, false),
                    false => _ = DestroyWindow(h),
                }
                return LRESULT(0);
            }
            ABRIR => mostrar(h, true),
            SAIR => {
                guardar(h);
                let _ = DestroyWindow(h);
            }
            AVISOS => _ = com(|c| c.ilha = w.0 != 0),
            FUNDO_SIM => _ = com(|c| c.fica = w.0 != 0),
            CLICOU => {
                // a própria página abre a conversa de quem escreveu
                let n = com(|c| c.notas.iter().position(|n| n.0 == w.0 as i64).and_then(|i| c.notas.remove(i))).flatten();
                mostrar(h, true);
                if let Some((_, n)) = n {
                    let _ = n.ReportClicked();
                }
            }
            WM_DESTROY => {
                if let Some(Some(c)) = com(|c| c.c.take()) {
                    // só na versão de teste: um navegador que não fecha sozinho
                    match cfg!(feature = "demo") && std::env::var_os("CAIS_ZAP_PRESO").is_some() {
                        true => std::mem::forget(c),
                        false => _ = c.Close(),
                    }
                }
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

fn guardar(h: HWND) {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    if unsafe { GetWindowPlacement(h, &mut p) }.is_ok() {
        let r = p.rcNormalPosition;
        let _ = std::fs::write(lembrete(), format!("{} {} {} {}", r.left, r.top, r.right, r.bottom));
    }
}

fn lugar() -> RECT {
    let m = crate::janela::Monitor::principal();
    let v: Vec<i32> = std::fs::read_to_string(lembrete()).unwrap_or_default().split_whitespace().filter_map(|n| n.parse().ok()).collect();
    if let [left, top, right, bottom] = v[..] {
        let r = RECT { left, top, right, bottom };
        // o monitor em que ela estava pode não existir mais
        let meio = POINT { x: (left + right) / 2, y: top + 20 };
        let existe = unsafe { !windows::Win32::Graphics::Gdi::MonitorFromPoint(meio, windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONULL).is_invalid() };
        if existe && right - left > 200 && bottom - top > 200 {
            return r;
        }
    }
    let t = m.livre;
    let (w, a) = (((1060.0 * m.escala) as i32).min(t.right - t.left), ((720.0 * m.escala) as i32).min(t.bottom - t.top - 20));
    let (x, y) = (m.cx() - w / 2, (t.top + t.bottom - a) / 2);
    RECT { left: x, top: y, right: x + w, bottom: y + a }
}

/// Arruma o navegador: o que pode e o que não pode, e o que ele conta ao Cais.
unsafe fn arrumar(c: &ICoreWebView2Controller) -> Result<ICoreWebView2> {
    unsafe {
        let v = c.CoreWebView2()?;
        let mut quem = 0u32;
        if v.BrowserProcessId(&mut quem).is_ok() {
            let n = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, quem).ok();
            com(|c| c.navegador = n);
        }
        let s = v.Settings()?;
        s.SetAreDevToolsEnabled(false)?;
        s.SetIsStatusBarEnabled(false)?;
        // nenhuma ponte entre a página e o Cais
        s.SetIsWebMessageEnabled(false)?;
        s.SetAreHostObjectsAllowed(false)?;
        let (r, g, b) = ((FUNDO >> 16) as u8, (FUNDO >> 8) as u8, FUNDO as u8);
        if let Ok(c) = c.cast::<ICoreWebView2Controller2>() {
            let _ = c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: r, G: g, B: b });
        }
        let mut t = 0i64;
        v.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, a| {
                let Some(a) = a else { return Ok(()) };
                let u = texto(|p| a.Uri(p));
                if !do_site(&u) && u != "about:blank" {
                    a.SetCancel(true)?;
                    let mut pessoa = BOOL::default();
                    a.IsUserInitiated(&mut pessoa)?;
                    if pessoa.as_bool() {
                        la_fora(&u);
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        v.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, a| {
                let Some(a) = a else { return Ok(()) };
                let u = texto(|p| a.Uri(p));
                // a janela de uma ligação é da própria página
                if !do_site(&u) && u != "about:blank" {
                    a.SetHandled(true)?;
                    la_fora(&u);
                }
                Ok(())
            })),
            &mut t,
        )?;
        v.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, a| {
                let Some(a) = a else { return Ok(()) };
                let mut k = COREWEBVIEW2_PERMISSION_KIND::default();
                a.PermissionKind(&mut k)?;
                // microfone e câmera continuam perguntando à pessoa
                if k == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS && do_site(&texto(|p| a.Uri(p))) {
                    a.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
                }
                Ok(())
            })),
            &mut t,
        )?;
        v.add_DocumentTitleChanged(
            &DocumentTitleChangedEventHandler::create(Box::new(|v, _| {
                if let Some(v) = v {
                    dizer(&format!("numero\t{}", numero(&texto(|p| v.DocumentTitle(p)))));
                }
                Ok(())
            })),
            &mut t,
        )?;
        v.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(|v, a| {
                let Some(a) = a else { return Ok(()) };
                let mut ok = BOOL::default();
                a.IsSuccess(&mut ok)?;
                let u = v.map(|v| texto(|p| v.Source(p))).unwrap_or_default();
                dizer(if ok.as_bool() && do_site(&u) { "abriu" } else { "falhou\tO WhatsApp não carregou. Confira a internet" });
                Ok(())
            })),
            &mut t,
        )?;
        if let Ok(v) = v.cast::<ICoreWebView2_24>() {
            v.add_NotificationReceived(
                &NotificationReceivedEventHandler::create(Box::new(|_, a| {
                    let Some(a) = a else { return Ok(()) };
                    if !com(|c| c.ilha).unwrap_or(false) || !do_site(&format!("{}/", texto(|p| a.SenderOrigin(p)))) {
                        return Ok(());
                    }
                    let n = a.Notification()?;
                    let (titulo, corpo) = (limpo(&texto(|p| n.Title(p))), limpo(&texto(|p| n.Body(p))));
                    a.SetHandled(true)?;
                    let _ = n.ReportShown();
                    let id = com(|c| {
                        c.feitas += 1;
                        c.notas.push_back((c.feitas, n));
                        if c.notas.len() > 60 {
                            c.notas.pop_front();
                        }
                        c.feitas
                    });
                    dizer(&format!("nota\t{}\t{titulo}\t{corpo}", id.unwrap_or(0)));
                    Ok(())
                })),
                &mut t,
            )?;
        }
        v.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(|v, a| {
                let Some(a) = a else { return Ok(()) };
                let mut k = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                a.ProcessFailedKind(&mut k)?;
                match k {
                    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => std::process::exit(3),
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => v.map_or(Ok(()), |v| v.Reload()),
                    _ => Ok(()),
                }
            })),
            &mut t,
        )?;
        // ligar o WhatsApp no Cais já é querer os avisos dele: a página não precisa perguntar
        if let Ok(p) = v.cast::<ICoreWebView2_13>().and_then(|v| v.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile4>()) {
            let feito = SetPermissionStateCompletedHandler::create(Box::new(|_| Ok(())));
            let _ = p.SetPermissionState(COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, &HSTRING::from(SITE.trim_end_matches('/')), COREWEBVIEW2_PERMISSION_STATE_ALLOW, &feito);
        }
        v.Navigate(&HSTRING::from(SITE))?;
        // só na versão de teste: uma mensagem de mentira, para ver o caminho dela até a ilha
        #[cfg(feature = "demo")]
        if std::env::var_os("CAIS_ZAP_TESTE").is_some() {
            let v2 = v.clone();
            v.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                    let js = w!("setTimeout(()=>{document.title='(3) WhatsApp';const n=new Notification('Ana do Porto',{body:'Ensaio hoje às sete?'});n.onclick=()=>{document.title='(2) WhatsApp'}},7000);setTimeout(()=>{navigator.serviceWorker&&navigator.serviceWorker.getRegistration().then(r=>{document.title=r?'(7) WhatsApp':'(6) WhatsApp '+Notification.permission;r&&r.showNotification('Pelo outro caminho',{body:'Oi'})})},30000)");
                    v2.ExecuteScript(js, &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))))
                })),
                &mut t,
            )?;
        }
        Ok(v)
    }
}

/// Não sai antes do navegador que esta janela abriu: às vezes ele fica de pé sozinho, com a conta
/// aberta e segurando os arquivos dela.
fn esperar_navegador() {
    let n = com(|c| {
        (c.c, c.v) = (None, None);
        c.notas.clear();
        c.navegador.take()
    });
    let Some(n) = n.flatten() else { return };
    unsafe {
        if WaitForSingleObject(n, 3000) != WAIT_OBJECT_0 {
            crate::registro::abrir("cais.log");
            crate::log!("whatsapp: o navegador não fechou sozinho, encerrado");
            let _ = TerminateProcess(n, 0);
            WaitForSingleObject(n, 2000);
        }
        let _ = CloseHandle(n);
    }
}

/// `--zap`: a janela, no processo dela. Começa escondida, e o Cais manda abrir.
pub fn servir() {
    if let Err(e) = rodar() {
        dizer(&format!("falhou\tA janela do WhatsApp não abriu ({})", limpo(&e.message())));
        std::process::exit(2);
    }
}

fn rodar() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP));
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let inst = GetModuleHandleW(None)?;
        let c = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedimento),
            hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: icone(48).unwrap_or_default(),
            hIconSm: icone(16).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(COLORREF(FUNDO.swap_bytes() >> 8)),
            lpszClassName: w!("CaisWhatsApp"),
            ..Default::default()
        };
        RegisterClassExW(&c);
        let r = lugar();
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), c.lpszClassName, w!("WhatsApp"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(inst.into()), None)?;
        let (escuro, barra) = (1u32, COLORREF(FUNDO.swap_bytes() >> 8));
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &escuro as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, &barra as *const _ as *const _, 4);

        // a dock e o Alt+Tab reconhecem a janela por este nome
        if let Ok(s) = SHGetPropertyStoreForWindow::<IPropertyStore>(h) {
            let _ = s.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(APP));
            let _ = s.Commit();
        }

        // as ordens do Cais chegam por aqui; se ele sair, a entrada acaba e a janela fecha
        let alvo = h.0 as isize;
        std::thread::spawn(move || {
            let manda = |m, v: usize| _ = PostMessageW(Some(HWND(alvo as *mut _)), m, WPARAM(v), LPARAM(0));
            for l in std::io::stdin().lock().lines() {
                let Ok(l) = l else { break };
                let (o, v) = l.split_once('\t').unwrap_or((&l, ""));
                let v = v.parse::<usize>().unwrap_or(0);
                match o {
                    "abrir" => manda(ABRIR, 0),
                    "clicou" => manda(CLICOU, v),
                    "ilha" => manda(AVISOS, v),
                    "fica" => manda(FUNDO_SIM, v),
                    "sair" => break,
                    _ => {}
                }
            }
            manda(SAIR, 0);
        });

        let falha: Rc<RefCell<Option<Error>>> = Rc::default();
        let f = falha.clone();
        let pronta = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |r, a| {
            let caiu = move |e: Error| {
                *f.borrow_mut() = Some(e);
                PostQuitMessage(2);
            };
            let Some(a) = a.filter(|_| r.is_ok()) else {
                caiu(r.err().unwrap_or_else(Error::empty));
                return Ok(());
            };
            let chegou = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |r, c| {
                let Some(c) = c.filter(|_| r.is_ok()) else {
                    caiu(r.err().unwrap_or_else(Error::empty));
                    return Ok(());
                };
                match arrumar(&c) {
                    Ok(v) => {
                        let _ = c.SetIsVisible(false);
                        com(|x| (x.c, x.v, x.a_vista) = (Some(c), Some(v), false));
                        caber(h);
                        acordar(h);
                    }
                    Err(e) => caiu(e),
                }
                Ok(())
            }));
            a.CreateCoreWebView2Controller(h, &chegou)
        }));
        let onde = HSTRING::from(casa().as_os_str());
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &onde, None, &pronta)?;

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        esperar_navegador();
        match falha.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

// ------------------------------------------------------------------ do lado do Cais

/// O que a janela contou.
pub enum Disse {
    Abriu,
    Numero(u32),
    Nota(i64, String, String),
    Falhou(String),
    Saiu,
}

fn entender(l: &str) -> Option<Disse> {
    let c: Vec<&str> = l.splitn(4, '\t').collect();
    Some(match c[..] {
        ["abriu"] => Disse::Abriu,
        ["numero", n] => Disse::Numero(n.parse().ok()?),
        ["nota", id, titulo, texto] => Disse::Nota(id.parse().ok()?, titulo.into(), texto.into()),
        ["falhou", t] => Disse::Falhou(t.into()),
        _ => return None,
    })
}

/// A janela aberta, vista do Cais. Ao sair de cena, ela fecha.
pub struct Zap {
    filho: Option<Child>,
    entra: Option<ChildStdin>,
    pub vez: u32,
    pub desde: Instant,
}

impl Zap {
    pub fn ligar(vez: u32, avisa: Avisa) -> std::io::Result<Zap> {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        let mut f = Command::new(std::env::current_exe()?).arg("--zap").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn()?;
        unsafe {
            // a janela pode vir para a frente quando a pessoa clicar na ilha
            let _ = AllowSetForegroundWindow(f.id());
        }
        let (entra, sai) = (f.stdin.take(), f.stdout.take());
        std::thread::Builder::new().name("whatsapp".into()).spawn(move || {
            for l in sai.into_iter().flat_map(|s| std::io::BufReader::new(s).lines()) {
                let Ok(l) = l else { break };
                if let Some(d) = entender(&l) {
                    avisa.mandar(Nova::Zap(vez, d));
                }
            }
            avisa.mandar(Nova::Zap(vez, Disse::Saiu));
        })?;
        Ok(Zap { filho: Some(f), entra, vez, desde: Instant::now() })
    }

    pub fn mandar(&mut self, s: &str) {
        if let Some(f) = self.filho.as_ref().filter(|_| s.starts_with("abrir") || s.starts_with("clicou")) {
            let _ = unsafe { AllowSetForegroundWindow(f.id()) };
        }
        if let Some(e) = &mut self.entra {
            let _ = writeln!(e, "{s}").and_then(|_| e.flush());
        }
    }

    /// Fecha a janela e, em outro fio, espera ela terminar. Com `apaga`, tira do PC tudo o que era dela.
    fn fechar(&mut self, apaga: Option<Avisa>) {
        self.mandar("sair");
        self.entra = None;
        let Some(mut f) = self.filho.take() else { return };
        std::thread::spawn(move || {
            let desde = Instant::now();
            while matches!(f.try_wait(), Ok(None)) {
                if desde.elapsed() > Duration::from_secs(8) {
                    let _ = f.kill();
                    let _ = f.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            if let Some(a) = apaga {
                limpar(a);
            }
        });
    }

    pub fn apagar(mut self, avisa: Avisa) {
        self.fechar(Some(avisa));
    }
}

impl Drop for Zap {
    fn drop(&mut self) {
        self.fechar(None);
    }
}

/// Tira do PC a conta e as conversas guardadas pela página.
pub fn limpar(avisa: Avisa) {
    // o navegador ainda segura os arquivos por uns instantes depois de fechar
    let mut r = Ok(());
    for _ in 0..40 {
        r = std::fs::remove_dir_all(casa());
        if !usado() {
            r = Ok(());
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    let _ = std::fs::remove_file(lembrete());
    if let Err(e) = &r {
        crate::log!("whatsapp: não apagou tudo: {e}");
    }
    avisa.mandar(Nova::ZapApagado(r.is_ok()));
}

/// Uma mensagem, do jeito que a ilha mostra.
pub fn nota(id: i64, titulo: &str, texto: &str, icone: Option<std::sync::Arc<crate::imagens::Icone>>) -> crate::notas::Nota {
    let mut n = crate::notas::Nota::nossa(titulo, texto);
    (n.id, n.app, n.nome, n.icone) = (NOTAS - id, APP.into(), "WhatsApp".into(), icone);
    n
}

/// O número que a janela deu a esta nota, se ela veio de lá.
pub fn de_qual(n: &crate::notas::Nota) -> Option<i64> {
    (n.id <= NOTAS).then_some(NOTAS - n.id)
}

/// O que os ajustes e a ilha mostram, e o que a pessoa pediu.
#[derive(Default)]
pub struct Estado {
    pub numero: u32,
    pub recado: String,
    pub icone: Option<std::sync::Arc<crate::imagens::Icone>>,
    pub abrir: bool,
    pub apagar: bool,
    pub clicou: Option<i64>,
    /// Os ajustes mudaram: a janela precisa saber.
    pub mudou: bool,
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_titulo_traz_o_numero() {
        assert_eq!(["(3) WhatsApp", "WhatsApp", "(99+) WhatsApp", "(oi) WhatsApp", "", "WhatsApp (2)"].map(numero), [3, 0, 99, 0, 0, 0]);
    }

    #[test]
    fn so_o_site_de_verdade_fica_na_janela() {
        assert!(do_site("https://web.whatsapp.com/") && do_site("https://WEB.whatsapp.com:443/send?phone=1") && do_site("https://web.whatsapp.com"));
        for u in ["http://web.whatsapp.com/", "https://web.whatsapp.com.golpe.com/", "https://golpe.com/web.whatsapp.com", "https://web.whatsapp.com@golpe.com/", "https://whatsapp.com/", "file:///c:/a", "javascript:1", ""] {
            assert!(!do_site(u), "{u}");
        }
    }

    #[test]
    fn as_linhas_sao_entendidas() {
        assert!(matches!(entender("numero\t4"), Some(Disse::Numero(4))));
        assert!(matches!(entender("nota\t7\tAna\tOi\tcom tab"), Some(Disse::Nota(7, a, b)) if a == "Ana" && b == "Oi\tcom tab"));
        assert!(entender("qualquer coisa").is_none() && entender("nota\tx\ta\tb").is_none());
        assert_eq!(limpo("a\tb\nc"), "a b c");
        let n = nota(12, "Ana", "Oi", None);
        assert_eq!((de_qual(&n), de_qual(&crate::notas::Nota::nossa("a", "b")), n.e_nossa()), (Some(12), None, false));
    }

    #[test]
    fn o_desenho_sai_inteiro() {
        let p = desenho(48).unwrap();
        assert_eq!(p.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(p.pixel(24, 15).unwrap().alpha(), 255);
    }
}
