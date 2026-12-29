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
