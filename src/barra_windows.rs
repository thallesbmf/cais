//! Esconde a barra de tarefas do Windows enquanto a dock está no lugar dela, e garante que
//! ela volte: ao sair, e também se o app travar (um segundo processo pequeno fica de vigia).
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::Lado;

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

/// O que está anotado: como a barra era, e quem a escondeu.
fn anotado() -> Option<(u32, u32)> {
    let s = std::fs::read_to_string(lembrete()).ok()?;
    let mut n = s.split_whitespace().map(|n| n.parse().unwrap_or(0));
    Some((n.next()?, n.next().unwrap_or(0)))
}

/// Se a barra estava fixa ou se já se escondia sozinha. Fica anotado em disco até ela voltar:
/// se o computador desligar no meio, a próxima abertura ainda sabe como era.
pub fn estado() -> u32 {
    let e = anotado().map_or_else(|| recado(ABM_GETSTATE, 0) as u32, |a| a.0);
    let _ = std::fs::write(lembrete(), format!("{e} {}", std::process::id()));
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

/// Abre o vigia: outra cópia do app que só espera esta terminar. Se ela cair sem arrumar as
/// coisas, ele devolve a barra e os ponteiros do mouse.
pub fn chamar_vigia() {
    let Ok(exe) = std::env::current_exe() else { return };
    let r = std::process::Command::new(exe).args(["--vigia", &std::process::id().to_string()]).spawn();
    if let Err(e) = r {
        crate::log!("sem vigia: {e}");
    }
}

/// O que o vigia faz. Só ele executa isto.
pub fn vigiar(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
            let _ = CloseHandle(p);
        }
    }
    // quem fecha direito já apagou as anotações; e uma versão nova já anotou as dela
    if let Some((estado, _)) = anotado().filter(|a| a.1 == pid) {
        devolver(estado);
    }
    if crate::cursor::ficou_trocado(pid) {
        crate::cursor::restaurar();
    }
}

// ------------------------------------------------------------------ espaço reservado para a dock

fn dados(central: HWND, tela: RECT, lado: Lado) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: central,
        uCallbackMessage: WM_APP + 20,
        uEdge: match lado {
            Lado::Baixo => ABE_BOTTOM,
            Lado::Esquerda => ABE_LEFT,
            Lado::Direita => ABE_RIGHT,
        },
        rc: tela,
        ..Default::default()
    }
}

/// Com a dock sempre à vista, as janelas maximizadas param antes dela.
pub fn reservar(central: HWND, tela: RECT, lado: Lado, quanto: i32) {
    let mut d = dados(central, tela, lado);
    let encolher = |r: &mut RECT| match lado {
        Lado::Baixo => r.top = r.bottom - quanto,
        Lado::Esquerda => r.right = r.left + quanto,
        Lado::Direita => r.left = r.right - quanto,
    };
    encolher(&mut d.rc);
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut d);
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        encolher(&mut d.rc);
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}

pub fn liberar(central: HWND) {
    let mut d = dados(central, RECT::default(), Lado::Baixo);
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut d);
    }
}
