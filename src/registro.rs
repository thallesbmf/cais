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
/// títulos de janelas nem nada do que a pessoa escreve. Ninguém precisa lembrar dele: cheio, ele
/// para de crescer, e na vez seguinte em que o Cais abre, é apagado.
static DETALHES: std::sync::OnceLock<Option<Mutex<(std::fs::File, u64)>>> = std::sync::OnceLock::new();
const CHEIO: u64 = 4_000_000;

fn detalhes() -> Option<&'static Mutex<(std::fs::File, u64)>> {
    DETALHES
        .get_or_init(|| {
            let p = std::env::current_exe().ok()?.with_file_name("diagnostico.txt");
            let tam = std::fs::metadata(&p).ok()?.len();
            if tam >= CHEIO {
                let _ = std::fs::remove_file(&p);
                return None;
            }
            let f = std::fs::OpenOptions::new().append(true).open(p).ok()?;
            Some(Mutex::new((f, tam)))
        })
        .as_ref()
}

pub fn detalhado() -> bool {
    detalhes().is_some()
}

pub fn detalhar(texto: impl FnOnce() -> String) {
    let Some(Ok(mut d)) = detalhes().map(|d| d.lock()) else { return };
    if d.1 < CHEIO {
        let t = crate::sistema::agora();
        let l = format!("{:02}:{:02}:{:02}.{:03} {}\n", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds, texto());
        d.1 += l.len() as u64;
        let _ = d.0.write_all(l.as_bytes());
    }
}
