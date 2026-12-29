//! Os sons do Cais: toques curtos na ilha, na dock, no menu Iniciar e nas janelas. São do pacote
//! "Interface Sounds", do Kenney, de uso livre, e vão dentro do programa.
//!
//! Quem toca é um fio separado, que só existe enquanto há o que tocar: ele abre a saída de som,
//! mistura o que estiver tocando e fecha tudo depois de uns segundos em silêncio. Parado, o Cais
//! não gasta nada com isso, e o som sai sempre pela saída que o Windows estiver usando.
use crate::config::Config;
use std::cell::Cell;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;

/// Um dos sons que vêm com o Cais, pela ordem de `SONS`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Som(u8);

struct Dados {
    nome: &'static str,
    /// Como aparece nos ajustes.
    rotulo: &'static str,
    onda: &'static [u8],
    /// Quanto baixar para todos parecerem igualmente altos ao ouvido, em decibéis.
    baixa: f32,
}

macro_rules! som {
    ($nome:literal, $rotulo:literal, $baixa:literal) => {
        Dados { nome: $nome, rotulo: $rotulo, onda: include_bytes!(concat!("../recursos/sons/", $nome, ".wav")), baixa: $baixa }
    };
}

const SONS: [Dados; 8] = [
    som!("maximize-006", "Maximize 6", 3.6),
    som!("maximize-008", "Maximize 8", 3.5),
    som!("maximize-009", "Maximize 9", 13.9),
    som!("select-003", "Select 3", 11.3),
    som!("select-004", "Select 4", 9.8),
    som!("select-005", "Select 5", 8.7),
    som!("select-006", "Select 6", 7.9),
    som!("switch-007", "Switch 7", 0.0),
];

/// Amostras por segundo dos arquivos. O Windows converte para o que a saída usar.
const TAXA: u32 = 44_100;
/// O começo de um arquivo .wav, antes das amostras.
const CABECALHO: usize = 44;

impl Som {
    pub fn ler(s: &str) -> Option<Som> {
        SONS.iter().position(|d| d.nome == s).map(|i| Som(i as u8))
    }

    pub fn nome(self) -> &'static str {
        SONS[self.0 as usize].nome
    }

    pub fn rotulo(self) -> &'static str {
        SONS[self.0 as usize].rotulo
    }

    fn amostras(self) -> &'static [u8] {
        &SONS[self.0 as usize].onda[CABECALHO..]
    }

    /// Os que sobem tocam ao contrário quando algo se fecha. Um clique ao contrário não teria graça.
    fn tem_volta(self) -> bool {
        self.nome().starts_with("maximize")
    }
}

/// O próximo da lista para um lado ou para o outro. Entre o último e o primeiro fica o silêncio.
pub fn vizinho(s: Option<Som>, passo: i32) -> Option<Som> {
    let n = SONS.len() as i32 + 1;
    let i = (s.map_or(n - 1, |s| s.0 as i32) + passo).rem_euclid(n);
    (i < n - 1).then_some(Som(i as u8))
}

pub const QUANTOS: usize = 9;

/// O que faz barulho no Cais.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Quando {
    /// A ilha e o menu Iniciar.
    Abrir,
    /// Maximizar, restaurar e minimizar.
    Janela,
    Chave,
    Botao,
    /// Um app da dock ou do menu Iniciar.
    App,
    /// De uma janela para a outra no Alt+Tab, e a hora de soltar.
    Passar,
    Escolher,
    Faro,
    /// O Claude terminou o que estava fazendo no PC.
    Claude,
}

/// Na ordem de `Quando`: o nome no arquivo de ajustes, o que aparece na tela e o som de fábrica.
pub const QUANDO: [(Quando, &str, &str, Som); QUANTOS] = [
    (Quando::Abrir, "abrir", "Abrir a ilha e o menu Iniciar", Som(1)),
    (Quando::Janela, "janela", "Maximizar e minimizar", Som(2)),
    (Quando::Chave, "chave", "Chaves de ligar e desligar", Som(7)),
    (Quando::Botao, "botao", "Botões", Som(4)),
    (Quando::App, "app", "Abrir um app", Som(5)),
    (Quando::Passar, "passar", "Passar as janelas no Alt+Tab", Som(3)),
    (Quando::Escolher, "escolher", "Soltar o Alt+Tab", Som(6)),
    (Quando::Faro, "faro", "Conversar com o Faro", Som(0)),
    (Quando::Claude, "claude", "O Claude terminou", Som(0)),
];

impl Quando {
    /// Quando duas coisas acontecem juntas, só uma faz barulho: a de número maior.
    fn peso(self) -> u8 {
        match self {
            Quando::Botao => 1,
            Quando::Abrir => 2,
            Quando::Janela => 3,
            Quando::Faro => 4,
            Quando::Passar => 5,
            Quando::Escolher => 6,
            Quando::App => 7,
            Quando::Chave => 8,
            Quando::Claude => 9,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Pedido {
    q: Quando,
    volta: bool,
    /// Escolhido agora nos ajustes, para a pessoa ouvir: toca sempre.
    previa: bool,
}

impl Pedido {
    fn peso(&self) -> u8 {
        if self.previa { 10 } else { self.q.peso() }
    }
}

thread_local! {
    static PEDIDO: Cell<Option<Pedido>> = const { Cell::new(None) };
    static ULTIMO: Cell<Option<(Instant, u8)>> = const { Cell::new(None) };
}

fn pedir(p: Pedido) {
    PEDIDO.with(|x| {
        if x.get().is_none_or(|a| p.peso() > a.peso()) {
            x.set(Some(p));
        }
    });
}

/// Algo aconteceu. Só toca em `soltar`, no fim da volta do programa.
pub fn tocar(q: Quando) {
    pedir(Pedido { q, volta: false, previa: false });
}

/// O mesmo, para o que abre e fecha: `sim` é abrir.
pub fn tocar_se(q: Quando, sim: bool) {
    pedir(Pedido { q, volta: !sim, previa: false });
}

pub fn ouvir(q: Quando) {
    pedir(Pedido { q, volta: false, previa: true });
}

/// Toca o mais importante do que aconteceu nesta volta do programa.
pub fn soltar(c: &Config, mudo: bool) {
    let Some(p) = PEDIDO.take() else { return };
    let agora = Instant::now();
    if !c.sons || mudo || ULTIMO.get().is_some_and(|u| cala(agora - u.0, u.1, p.peso())) {
        return;
    }
    let Some(som) = c.som[p.q as usize] else { return };
    ULTIMO.set(Some((agora, p.peso())));
    let volta = p.volta && som.tem_volta();
    crate::registro::detalhar(|| format!("som: {}{} ({:?})", som.nome(), if volta { " ao contrário" } else { "" }, p.q));
    despachar(som, volta, ganho(som, c.sons_volume));
}

/// Logo depois de um som, só outro mais importante: o clique na dock que minimiza uma janela não
/// precisa do som da janela também. O mesmo som pode se repetir, mas não encavalado.
fn cala(faz: Duration, antes: u8, agora: u8) -> bool {
    faz < Duration::from_millis(if agora < antes { 220 } else { 30 }) && agora <= antes
}

/// O ouvido percebe volume em potências: a metade da barra precisa soar como a metade.
fn ganho(s: Som, volume: f32) -> f32 {
    volume.clamp(0.0, 1.0).powi(2) * 10f32.powf(-SONS[s.0 as usize].baixa / 20.0)
}

// ------------------------------------------------------------------ o fio que toca

/// Um som que está tocando.
struct Voz {
    onda: &'static [u8],
    feitas: usize,
    volta: bool,
    ganho: f32,
}

impl Voz {
    fn proxima(&mut self) -> Option<f32> {
        let n = self.onda.len() / 2;
        if self.feitas >= n {
            return None;
        }
        let i = if self.volta { n - 1 - self.feitas } else { self.feitas } * 2;
        self.feitas += 1;
        Some(i16::from_le_bytes([self.onda[i], self.onda[i + 1]]) as f32 / 32768.0 * self.ganho)
    }
}

/// Soma as vozes nos dois lados. As que terminam saem da lista.
fn misturar(vozes: &mut Vec<Voz>, saida: &mut [f32]) {
    saida.fill(0.0);
    vozes.retain_mut(|v| {
        for lados in saida.chunks_exact_mut(2) {
            let Some(x) = v.proxima() else { return false };
            lados[0] += x;
            lados[1] += x;
        }
        true
    });
    saida.iter_mut().for_each(|x| *x = x.clamp(-1.0, 1.0));
}

struct Fila {
    novas: Vec<Voz>,
    /// O fio está de pé e vai olhar a fila de novo.
    viva: bool,
}

static FILA: Mutex<Fila> = Mutex::new(Fila { novas: vec![], viva: false });

fn fila() -> MutexGuard<'static, Fila> {
    FILA.lock().unwrap_or_else(|e| e.into_inner())
}

fn despachar(s: Som, volta: bool, ganho: f32) {
    let mut f = fila();
    f.novas.push(Voz { onda: s.amostras(), feitas: 0, volta, ganho });
    if !f.viva {
        f.viva = std::thread::Builder::new().name("sons".into()).stack_size(256 * 1024).spawn(correr).is_ok();
    }
}

fn correr() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    if let Err(e) = tocar_a_fila() {
        // sem saída de som, ou ela saiu no meio: o próximo som tenta de novo
        crate::registro::detalhar(|| format!("som: {e}"));
        let mut f = fila();
        f.novas.clear();
        f.viva = false;
    }
    unsafe { CoUninitialize() };
}

/// Quanto tempo em silêncio a saída fica aberta. Um clique costuma vir depois do outro, e abrir de
/// novo atrasaria cada um deles.
const ESPERA: Duration = Duration::from_secs(3);

fn tocar_a_fila() -> Result<()> {
    let desde = Instant::now();
    let s = Saida::abrir()?;
    let mut vozes = std::mem::take(&mut fila().novas);
    s.encher(&mut vozes)?;
    unsafe { s.cliente.Start()? };
    crate::registro::detalhar(|| format!("som: saída aberta em {} ms", desde.elapsed().as_millis()));
    let mut calada = Instant::now();
    loop {
        if unsafe { WaitForSingleObject(*s.sinal, 500) } != WAIT_OBJECT_0 {
            return Err(Error::new(E_FAIL, "a saída parou de pedir som"));
        }
        vozes.append(&mut fila().novas);
        s.encher(&mut vozes)?;
        if !vozes.is_empty() {
            calada = Instant::now();
        } else if calada.elapsed() > ESPERA {
            let mut f = fila();
            if f.novas.is_empty() {
                f.viva = false;
                break;
            }
        }
    }
    let _ = unsafe { s.cliente.Stop() };
    Ok(())
}

struct Saida {
    cliente: IAudioClient,
    pinta: IAudioRenderClient,
    sinal: Owned<HANDLE>,
    cabem: u32,
}

impl Saida {
    fn abrir() -> Result<Saida> {
        unsafe {
            let l: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let cliente: IAudioClient = l.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            if let Ok(c) = cliente.cast::<IAudioClient2>() {
                // para o Windows, são efeitos: não abaixam a música nem contam como mídia
                let p = AudioClientProperties { cbSize: size_of::<AudioClientProperties>() as u32, eCategory: AudioCategory_SoundEffects, ..Default::default() };
                let _ = c.SetClientProperties(&p);
            }
            let f = WAVEFORMATEX {
                // amostras de 32 bits com vírgula
                wFormatTag: 3,
                nChannels: 2,
                nSamplesPerSec: TAXA,
                nAvgBytesPerSec: TAXA * 8,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            let modo = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            cliente.Initialize(AUDCLNT_SHAREMODE_SHARED, modo, 0, 0, &f, None)?;
            let sinal = Owned::new(CreateEventW(None, false, false, None)?);
            cliente.SetEventHandle(*sinal)?;
            Ok(Saida { pinta: cliente.GetService()?, cabem: cliente.GetBufferSize()?, cliente, sinal })
        }
    }

    fn encher(&self, vozes: &mut Vec<Voz>) -> Result<()> {
        unsafe {
            let n = self.cabem - self.cliente.GetCurrentPadding()?;
            if n == 0 {
                return Ok(());
            }
            let p = self.pinta.GetBuffer(n)?;
            if vozes.is_empty() {
                return self.pinta.ReleaseBuffer(n, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32);
            }
            misturar(vozes, std::slice::from_raw_parts_mut(p as *mut f32, n as usize * 2));
            self.pinta.ReleaseBuffer(n, 0)
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn arquivos_no_formato_certo() {
        for d in &SONS {
            let n = |i: usize| u32::from_le_bytes(d.onda[i..i + 4].try_into().unwrap());
            assert_eq!((&d.onda[..4], &d.onda[8..16], &d.onda[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]), "{}", d.nome);
            // sem compressão, um canal só, 16 bits
            assert_eq!((n(20), n(24), n(32)), (0x0001_0001, TAXA, 0x0010_0002), "{}", d.nome);
            assert_eq!(n(40) as usize, d.onda.len() - CABECALHO, "{}", d.nome);
            // curto, e sem estalo no começo nem no fim, nem tocando ao contrário
            let v: Vec<i16> = d.onda[CABECALHO..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            assert!(v.len() < TAXA as usize / 2 && v[0].abs() < 100 && v[v.len() - 1].abs() < 100, "{}", d.nome);
        }
    }

    #[test]
    fn nomes_vao_e_voltam() {
        for (i, d) in SONS.iter().enumerate() {
            assert_eq!(Som::ler(d.nome), Some(Som(i as u8)));
        }
        assert_eq!(Som::ler("nenhum"), None);
        for (i, q) in QUANDO.iter().enumerate() {
            assert_eq!(q.0 as usize, i);
        }
        // uma volta inteira passa por todos e pelo silêncio
        let mut v = vec![Some(Som(3))];
        while v.len() < 9 {
            v.push(vizinho(v[v.len() - 1], 1));
        }
        assert!((0..8).all(|i| v.contains(&Some(Som(i)))) && v.contains(&None));
        assert_eq!(vizinho(v[8], 1), v[0]);
        assert_eq!(vizinho(vizinho(None, 1), -1), None);
    }

    #[test]
    fn mistura() {
        let onda: &'static [u8] = &[0x00, 0x40, 0x00, 0x20, 0x00, 0x10];
        let voz = |volta| Voz { onda, feitas: 0, volta, ganho: 1.0 };
        let (mut v, mut s) = (vec![voz(false), voz(true)], [9.0f32; 8]);
        misturar(&mut v, &mut s);
        assert_eq!(s, [0.625, 0.625, 0.5, 0.5, 0.625, 0.625, 0.0, 0.0]);
        assert!(v.is_empty());
        // um som maior que o pedaço continua no seguinte
        let (mut v, mut s) = (vec![voz(false)], [0.0f32; 4]);
        misturar(&mut v, &mut s);
        assert_eq!((s, v.len()), ([0.5, 0.5, 0.25, 0.25], 1));
        misturar(&mut v, &mut s);
        assert_eq!((s, v.len()), ([0.125, 0.125, 0.0, 0.0], 0));
    }

    #[test]
    fn um_som_por_vez() {
        let ms = Duration::from_millis;
        let p = |q: Quando| q.peso();
        // o clique na dock que minimiza: só o do clique
        assert!(cala(ms(40), p(Quando::App), p(Quando::Janela)));
        assert!(!cala(ms(400), p(Quando::App), p(Quando::Janela)));
        // soltar o Alt logo depois de passar toca os dois
        assert!(!cala(ms(40), p(Quando::Passar), p(Quando::Escolher)));
        // Tab segurado repete
        assert!(!cala(ms(40), p(Quando::Passar), p(Quando::Passar)));
        assert!(cala(ms(10), p(Quando::Passar), p(Quando::Passar)));
        // de duas coisas na mesma volta, fica a mais importante
        tocar(Quando::Botao);
        tocar_se(Quando::Abrir, true);
        assert_eq!(PEDIDO.take().map(|p| (p.q, p.volta)), Some((Quando::Abrir, false)));
        tocar_se(Quando::Abrir, false);
        tocar(Quando::App);
        tocar(Quando::Botao);
        assert_eq!(PEDIDO.take().map(|p| p.q), Some(Quando::App));
    }
}
