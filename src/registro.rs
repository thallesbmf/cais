//! Diário do app: um arquivo de texto pequeno para descobrir o que deu errado.
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static ARQUIVO: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// Pasta do app: %LOCALAPPDATA%\Cais
pub fn pasta() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Cais")
}

pub fn abrir(nome: &str) {
    let p = pasta();
    let _ = std::fs::create_dir_all(&p);
    let arq = p.join(nome);
    if std::fs::metadata(&arq).map(|m| m.len() > 200_000).unwrap_or(false) {
        let _ = std::fs::remove_file(&arq);
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(arq) {
        *ARQUIVO.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }
}

pub fn escrever(s: &str) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    if let Some(f) = ARQUIVO.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, s
        );
    }
}

#[macro_export]
macro_rules! log {
    ($($a:tt)*) => { $crate::registro::escrever(&format!($($a)*)) };
}

/// Diário detalhado, só quando existe um arquivo `diagnostico.txt` ao lado do programa. Não leva
/// títulos de janelas nem nada do que a pessoa escreve.
static DETALHES: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> = std::sync::OnceLock::new();

fn detalhes() -> Option<&'static std::sync::Mutex<std::fs::File>> {
    DETALHES
        .get_or_init(|| {
            let p = std::env::current_exe().ok()?.with_file_name("diagnostico.txt");
            let f = std::fs::OpenOptions::new().append(true).open(p).ok()?;
            Some(std::sync::Mutex::new(f))
        })
        .as_ref()
}

pub fn detalhado() -> bool {
    detalhes().is_some()
}

pub fn detalhar(texto: impl FnOnce() -> String) {
    use std::io::Write;
    if let Some(f) = detalhes() {
        let t = crate::sistema::agora();
        if let Ok(mut f) = f.lock() {
            let _ = writeln!(f, "{:02}:{:02}:{:02}.{:03} {}", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds, texto());
        }
    }
}
