//! Esconde a barra de tarefas do Windows enquanto a dock está no lugar dela, e garante que
//! ela volte: ao sair, e também se o app travar (um segundo processo pequeno fica de vigia).
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn barras() -> Vec<HWND> {
    let mut v = vec![];
    for classe in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut h: Option<HWND> = None;
        while let Ok(n) = unsafe { FindWindowExW(None, h, classe, PCWSTR::null()) } {
            let mut p = 0;
            unsafe {
                GetWindowThreadProcessId(n, Some(&mut p));
            }
            if p != std::process::id() {
                v.push(n);
            }
            h = Some(n);
        }
    }
    v
}

fn recado(m: u32, estado: u32) -> usize {
    let mut d = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: barras().first().copied().unwrap_or_default(),
        lParam: LPARAM(estado as isize),
        ..Default::default()
    };
    unsafe { SHAppBarMessage(m, &mut d) }
}

fn lembrete() -> std::path::PathBuf {
    crate::registro::pasta().join("barra.txt")
}

/// Se a barra estava fixa ou se já se escondia sozinha. Fica anotado em disco até ela voltar:
/// se o computador desligar no meio, a próxima abertura ainda sabe como era.
pub fn estado() -> u32 {
    if let Some(e) = std::fs::read_to_string(lembrete()).ok().and_then(|s| s.trim().parse().ok()) {
        return e;
    }
    let e = recado(ABM_GETSTATE, 0) as u32;
    let _ = std::fs::write(lembrete(), e.to_string());
    e
}

pub fn esconder() {
    // no modo "esconder sozinha" ela devolve o espaço que ocupava na tela
    recado(ABM_SETSTATE, ABS_AUTOHIDE);
    calar();
}

/// O Windows às vezes traz a barra de volta por conta própria (ao abrir o Iniciar).
pub fn calar() {
    for h in barras() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}

pub fn devolver(estado: u32) {
    recado(ABM_SETSTATE, estado);
    for h in barras() {
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
    }
    let _ = std::fs::remove_file(lembrete());
}

/// Abre o vigia: outra cópia do app que só espera esta terminar para devolver a barra.
pub fn chamar_vigia(estado: u32) {
    let Ok(exe) = std::env::current_exe() else { return };
    let r = std::process::Command::new(exe)
        .args(["--vigia", &std::process::id().to_string(), &estado.to_string()])
        .spawn();
    if let Err(e) = r {
        crate::log!("sem vigia: {e}");
    }
}

/// O que o vigia faz. Só ele executa isto.
pub fn vigiar(pid: u32, estado: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
            let _ = CloseHandle(p);
        }
    }
    devolver(estado);
}

// ------------------------------------------------------------------ espaço reservado para a dock

fn dados(central: HWND, tela: RECT, alt: i32) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: central,
        uCallbackMessage: WM_APP + 20,
        uEdge: ABE_BOTTOM,
        rc: RECT { top: tela.bottom - alt, ..tela },
        ..Default::default()
    }
}

/// Com a dock sempre à vista, as janelas maximizadas param acima dela.
pub fn reservar(central: HWND, tela: RECT, alt: i32) {
    let mut d = dados(central, tela, alt);
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut d);
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        d.rc.top = d.rc.bottom - alt;
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}

pub fn liberar(central: HWND) {
    let mut d = dados(central, RECT::default(), 0);
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut d);
    }
}
