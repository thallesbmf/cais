//! A foto da maré na tela de bloqueio do próprio Windows, a do Windows+L e a de quando o PC liga. Lá o
//! Windows só deixa trocar a imagem, e é só isso que o Cais troca. A de antes fica guardada.
use std::path::PathBuf;
use windows::core::*;
use windows::Storage::Streams::{DataReader, FileRandomAccessStream};
use windows::Storage::{FileAccessMode, StorageFile};
use windows::System::UserProfile::LockScreen;
use windows::Win32::Foundation::RECT;

use super::cena::{self, Cena};
use crate::config::Config;
use crate::registro::pasta;

/// A imagem que a pessoa usava antes.
fn de_antes() -> PathBuf {
    pasta().join("bloqueio-antes.img")
}

/// Na primeira linha, de qual papel de parede a foto foi feita; na segunda, uma marca para reconhecer
/// a foto no Windows.
fn anotacao() -> PathBuf {
    pasta().join("bloqueio-foto.txt")
}

fn anotado() -> Option<(String, String)> {
    let s = std::fs::read_to_string(anotacao()).ok()?;
    let (origem, marca) = s.split_once('\n').unwrap_or((&s, ""));
    Some((origem.into(), marca.into()))
}

fn origem(r: RECT) -> String {
    let a = crate::vidro::arquivo(r).unwrap_or_default();
    let quando = std::fs::metadata(&a).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    format!("{}x{} {} {a}", r.right - r.left, r.bottom - r.top, quando.map_or(0, |d| d.as_secs()))
}

/// O Windows está com uma foto nossa?
pub fn no_lugar() -> bool {
    anotacao().exists()
}

/// O papel de parede ou a tela mudaram desde a última foto?
pub fn precisa(r: RECT) -> bool {
    anotado().is_none_or(|a| a.0 != origem(r))
}

fn erro(e: std::io::Error) -> Error {
    Error::new(HRESULT(0x80004005u32 as i32), e.to_string())
}

/// A imagem que está agora na tela de bloqueio do Windows.
fn atual() -> Result<Vec<u8>> {
    let s = LockScreen::GetImageStream()?;
    let n = s.Size()?.min(60_000_000) as u32;
    let l = DataReader::CreateDataReader(&s.GetInputStreamAt(0)?)?;
    l.LoadAsync(n)?.get()?;
    let mut v = vec![0u8; l.UnconsumedBufferLength()? as usize];
    l.ReadBytes(&mut v)?;
    Ok(v)
}

fn marca(b: &[u8]) -> String {
    let soma = b.iter().fold(0xcbf2_9ce4_8422_2325u64, |s, b| (s ^ *b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{} {soma:016x}", b.len())
}

/// Esta imagem é a que o Cais pôs, ou a pessoa já escolheu outra no Windows? Na dúvida, é a do Cais.
fn e_nossa(b: &[u8]) -> bool {
    anotado().is_some_and(|a| a.1.is_empty() || a.1 == marca(b))
}

/// Uma foto por vez: ligar e desligar depressa não pode embaralhar as duas coisas.
fn minha_vez() {
    use windows::Win32::System::Threading::*;
    unsafe {
        if let Ok(m) = CreateMutexW(None, false, w!("Local\\CaisFoto")) {
            // solta sozinho quando este processo termina
            WaitForSingleObject(m, 20_000);
        }
    }
}

/// Faz a foto e pede para o Windows usar.
pub fn por() -> Result<()> {
    minha_vez();
    let r = *super::monitores().first().ok_or_else(Error::empty)?;
    let papel = cena::papel(r);
    let cena = Cena::nova(&Config::ler())?;
    let foto = cena.retrato((papel.width(), papel.height()), &papel, cena::claridade(&papel))?;
    let j = crate::imagens::em_jpeg(foto.data(), foto.width(), foto.height())?;
    let arq = pasta().join("mare.jpg");
    std::fs::write(&arq, j).map_err(erro)?;
    crate::log!("foto da maré pronta: {}x{}", foto.width(), foto.height());
    let velha = atual().inspect_err(|e| crate::log!("não deu para ler a imagem de antes: {e}")).unwrap_or_default();
    if !velha.is_empty() && !e_nossa(&velha) {
        std::fs::write(de_antes(), &velha).map_err(erro)?;
    }
    let f = StorageFile::GetFileFromPathAsync(&HSTRING::from(arq.as_os_str()))?.get()?;
    LockScreen::SetImageFileAsync(&f)?.get()?;
    // o Windows pode levar um instante para trocar
    let mut nova = String::new();
    for _ in 0..20 {
        nova = atual().map(|b| marca(&b)).unwrap_or_default();
        if nova != marca(&velha) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    std::fs::write(anotacao(), format!("{}\n{nova}", origem(r))).map_err(erro)?;
    crate::log!("a tela de bloqueio do Windows está com a foto da maré");
    Ok(())
}

/// Devolve a imagem de antes. Sem ela, abre a página do Windows em que se escolhe outra.
pub fn tirar() -> Result<()> {
    minha_vez();
    let nossa = atual().map_or(true, |b| e_nossa(&b));
    let _ = std::fs::remove_file(anotacao());
    let _ = std::fs::remove_file(pasta().join("mare.jpg"));
    if !nossa {
        let _ = std::fs::remove_file(de_antes());
        crate::log!("a tela de bloqueio do Windows já está com outra imagem, que a pessoa escolheu");
        return Ok(());
    }
    let devolver = || -> Result<()> {
        let s = FileRandomAccessStream::OpenAsync(&HSTRING::from(de_antes().as_os_str()), FileAccessMode::Read)?.get()?;
        LockScreen::SetImageStreamAsync(&s)?.get()
    };
    match devolver() {
        Ok(()) => {
            let _ = std::fs::remove_file(de_antes());
            crate::log!("a tela de bloqueio do Windows voltou a ser a de antes");
        }
        Err(e) => {
            crate::log!("a imagem de antes não voltou: {e}");
            crate::sistema::abrir("ms-settings:lockscreen", "");
        }
    }
    Ok(())
}
