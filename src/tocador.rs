//! O tocador do Cais: acha as músicas das pastas escolhidas e toca. Quem decodifica é o próprio
//! Windows, e as teclas de mídia, a ilha e a tela de bloqueio enxergam a música como a de qualquer
//! outro tocador.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::*;
use windows::Media::*;
use windows::Storage::FileProperties::{ThumbnailMode, ThumbnailOptions, ThumbnailType};
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, PostThreadMessageW, WaitMessage, MSG, PM_NOREMOVE, PM_REMOVE, WM_APP};

use crate::trabalho::{Avisa, Nova};

// ------------------------------------------------------------------ as músicas do PC

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Faixa {
    pub caminho: String,
    pub titulo: String,
    pub artista: String,
    pub album: String,
    pub dur: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Lista {
    pub nome: String,
    /// A pasta de onde ela veio, ou nada se é a de um artista.
    pub pasta: String,
    pub faixas: Vec<usize>,
}

#[derive(Default, Debug)]
pub struct Acervo {
    pub faixas: Vec<Faixa>,
    /// Uma por pasta que tem música dentro.
    pub listas: Vec<Lista>,
    pub artistas: Vec<Lista>,
    /// Já leu tudo; antes disso, só os nomes dos arquivos.
    pub pronto: bool,
}

const FINAIS: [&str; 9] = ["mp3", "m4a", "aac", "flac", "wav", "wma", "ogg", "opus", "aif"];
const MAXIMO: usize = 20_000;

fn e_musica(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| FINAIS.iter().any(|f| e.eq_ignore_ascii_case(f)))
}

/// "03 - Nome da música" vira "Nome da música", e "Artista - Nome" diz quem canta.
fn do_nome(p: &Path) -> (String, String) {
    let s = p.file_stem().map(|s| s.to_string_lossy().replace('_', " ")).unwrap_or_default();
    let sem = s.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['.', ')', ' ']).trim_start_matches("- ").trim();
    let s = if sem.is_empty() { s.trim() } else { sem };
    match s.split_once(" - ") {
        Some((a, t)) if !a.trim().is_empty() && !t.trim().is_empty() => (t.trim().into(), a.trim().into()),
        _ => (s.into(), String::new()),
    }
}

fn varrer(pasta: &Path, fundo: usize, v: &mut Vec<PathBuf>) {
    use std::os::windows::fs::MetadataExt;
    let Ok(d) = std::fs::read_dir(pasta) else { return };
    let mut pastas = vec![];
    for e in d.flatten() {
        let Ok(m) = e.metadata() else { continue };
        // escondido, do sistema, um atalho para outra pasta, ou só na nuvem: ler baixaria o arquivo
        if m.file_attributes() & (0x2 | 0x4 | 0x400 | 0x1000 | 0x40_0000) != 0 {
            continue;
        }
        match e.path() {
            p if m.is_dir() => pastas.push(p),
            p if e_musica(&p) && v.len() < MAXIMO => v.push(p),
            _ => {}
        }
    }
    if fundo > 0 {
        pastas.sort();
        for p in pastas {
            varrer(&p, fundo - 1, v);
        }
    }
}

fn guardado() -> PathBuf {
    crate::registro::pasta().join("musicas-lidas.txt")
}

/// Título, artista, álbum e duração guardados dentro do arquivo.
fn etiquetas(f: &mut Faixa) {
    use windows::Win32::Storage::EnhancedStorage::*;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::UI::Shell::PropertiesSystem::*;
    unsafe {
        let Ok(p) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(&f.caminho), None, GPS_DEFAULT) else { return };
        let ler = |k: &_| {
            let v = p.GetValue(k).ok()?;
            let t = PropVariantToStringAlloc(&v).ok()?;
            let s = t.to_string().unwrap_or_default().trim().to_string();
            CoTaskMemFree(Some(t.0 as *const _));
            (!s.is_empty()).then_some(s)
        };
        if let Some(t) = ler(&PKEY_Title) {
            f.titulo = t;
        }
        if let Some(a) = ler(&PKEY_Music_Artist) {
            f.artista = a.replace("; ", ", ");
        }
        f.album = ler(&PKEY_Music_AlbumTitle).unwrap_or_default();
        f.dur = ler(&PKEY_Media_Duration).and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.0) / 1e7;
    }
}

fn montar(faixas: Vec<Faixa>, raizes: &[String], pronto: bool) -> Acervo {
    let mut listas: Vec<Lista> = vec![];
    let mut artistas: Vec<Lista> = vec![];
    let (mut onde, mut quem) = (HashMap::new(), HashMap::new());
    for (n, f) in faixas.iter().enumerate() {
        let pasta = Path::new(&f.caminho).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let i = *onde.entry(pasta.clone()).or_insert_with(|| {
            let nome = Path::new(&pasta).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(pasta.clone());
            // a pasta de músicas do Windows tem nome em inglês por baixo
            let nome = if nome == "Music" && raizes.contains(&pasta) { "Músicas".into() } else { nome };
            listas.push(Lista { nome, pasta, faixas: vec![] });
            listas.len() - 1
        });
        listas[i].faixas.push(n);
        if !f.artista.is_empty() {
            let i = *quem.entry(f.artista.to_lowercase()).or_insert_with(|| {
                artistas.push(Lista { nome: f.artista.clone(), ..Default::default() });
                artistas.len() - 1
            });
            artistas[i].faixas.push(n);
        }
    }
    artistas.sort_by_key(|a| a.nome.to_lowercase());
    Acervo { faixas, listas, artistas, pronto }
}

/// Lê as pastas em um fio próprio: primeiro os nomes, que é rápido; depois o que há em cada arquivo.
pub fn procurar(raizes: Vec<String>, avisa: Avisa) {
    let r = std::thread::Builder::new().name("musicas".into()).spawn(move || {
        crate::casca::com_casca(|| {
            let t = Instant::now();
            let mut v = vec![];
            raizes.iter().for_each(|r| varrer(Path::new(r), 6, &mut v));
            let mut vistos = std::collections::HashSet::new();
            v.retain(|p| vistos.insert(p.clone()));
            let mut lidas: HashMap<String, Faixa> = HashMap::new();
            for l in std::fs::read_to_string(guardado()).unwrap_or_default().lines() {
                let c: Vec<&str> = l.split('\t').collect();
                if let [chave, titulo, artista, album, dur] = c[..] {
                    let f = Faixa { caminho: String::new(), titulo: titulo.into(), artista: artista.into(), album: album.into(), dur: dur.parse().unwrap_or(0.0) };
                    lidas.insert(chave.into(), f);
                }
            }
            // um arquivo trocado por outro do mesmo nome é lido de novo
            let chave = |p: &Path| {
                let m = std::fs::metadata(p).ok();
                let q = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                format!("{}|{}|{q}", p.to_string_lossy(), m.map_or(0, |m| m.len()))
            };
            let chaves: Vec<String> = v.iter().map(|p| chave(p)).collect();
            let mut faixas: Vec<Faixa> = v
                .iter()
                .zip(&chaves)
                .map(|(p, k)| {
                    let caminho = p.to_string_lossy().to_string();
                    match lidas.get(k) {
                        Some(f) => Faixa { caminho, ..f.clone() },
                        None => {
                            let (titulo, artista) = do_nome(p);
                            Faixa { caminho, titulo, artista, ..Default::default() }
                        }
                    }
                })
                .collect();
            let falta: Vec<usize> = (0..faixas.len()).filter(|n| !lidas.contains_key(&chaves[*n])).collect();
            if !falta.is_empty() {
                avisa.mandar(Nova::Acervo(Arc::new(montar(faixas.clone(), &raizes, false))));
                falta.iter().for_each(|n| etiquetas(&mut faixas[*n]));
            }
            if !falta.is_empty() || lidas.len() != faixas.len() {
                let limpo = |s: &str| s.replace(['\t', '\n', '\r'], " ");
                let t: String = faixas.iter().zip(&chaves).map(|(f, k)| format!("{}\t{}\t{}\t{}\t{:.1}\n", limpo(k), limpo(&f.titulo), limpo(&f.artista), limpo(&f.album), f.dur)).collect();
                let _ = std::fs::write(guardado(), t);
            }
            let a = montar(faixas, &raizes, true);
            crate::log!("músicas: {} em {} pastas, {} novas, em {} ms", a.faixas.len(), a.listas.len(), falta.len(), t.elapsed().as_millis());
            avisa.mandar(Nova::Acervo(Arc::new(a)));
        })
    });
    if let Err(e) = r {
        crate::log!("não procurou as músicas: {e}");
    }
}

// ------------------------------------------------------------------ tocar

pub enum Ordem {
    /// Toca esta lista a partir desta posição.
    Tocar(Vec<Faixa>, usize),
    Alternar,
    Continuar,
    Pausar,
    Proxima,
    Anterior,
    Ir(f64),
    Misturar(bool),
    Repetir(bool),
    /// Desligaram a barra: para a música e fecha.
    Sair,
    /// A faixa desta vez chegou ao fim, ou não abriu.
    Acabou(u32),
    Falhou(u32),
    Mudou,
}

/// O que está no tocador do Cais agora.
#[derive(Clone, Default)]
pub struct Tocando {
    pub faixa: Faixa,
    pub tocando: bool,
    pub pos: f64,
    pub medido: Option<Instant>,
    pub capa: Option<Arc<Pixmap>>,
    pub erro: Option<String>,
}

impl Tocando {
    pub fn agora(&self) -> f64 {
        let extra = self.medido.filter(|_| self.tocando).map_or(0.0, |m| m.elapsed().as_secs_f64());
        (self.pos + extra).clamp(0.0, self.faixa.dur.max(0.0))
    }
}

/// A ordem em que uma lista toca: a dela, ou embaralhada com a escolhida na frente.
fn ordenar(n: usize, primeira: usize, misturar: bool, mut acaso: u64) -> (Vec<usize>, usize) {
    let mut v: Vec<usize> = (0..n).collect();
    if !misturar || n < 2 {
        return (v, primeira);
    }
    v.swap(0, primeira);
    for i in (2..n).rev() {
        acaso ^= acaso << 13;
        acaso ^= acaso >> 7;
        acaso ^= acaso << 17;
        v.swap(i, 1 + (acaso % i as u64) as usize);
    }
    (v, 0)
}

fn acaso() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64) | 1
}

fn tempo(s: f64) -> TimeSpan {
    TimeSpan { Duration: (s.max(0.0) * 1e7) as i64 }
}

/// Quatro bytes que viram um número; nos títulos de MP3 mais novos, só sete bits de cada um contam.
fn numero(b: &[u8], sete: bool) -> usize {
    b.iter().take(4).fold(0, |n, v| if sete { n << 7 | (v & 0x7F) as usize } else { n << 8 | *v as usize })
}

/// O começo de uma imagem JPEG ou PNG dentro de um pedaço do arquivo.
fn imagem_em(b: &[u8]) -> Option<&[u8]> {
    let i = b.windows(4).take(600).position(|w| w[..3] == [0xFF, 0xD8, 0xFF] || w == [0x89, b'P', b'N', b'G'])?;
    Some(&b[i..])
}

/// A capa guardada em um MP3 (ID3) ou em um FLAC. `b` é o começo do arquivo.
fn capa_dentro(b: &[u8]) -> Option<&[u8]> {
    if b.starts_with(b"ID3") && b.len() > 10 {
        let (versao, fim) = (b[3], (10 + numero(&b[6..], true)).min(b.len()));
        let mut i = 10;
        if versao == 2 {
            while i + 6 < fim && b[i] != 0 {
                let n = (b[i + 3] as usize) << 16 | (b[i + 4] as usize) << 8 | b[i + 5] as usize;
                if &b[i..i + 3] == b"PIC" {
                    return imagem_em(&b[i + 6..(i + 6 + n).min(fim)]);
                }
                i += 6 + n;
            }
            return None;
        }
        if b[5] & 0x40 != 0 && i + 4 < fim {
            i += numero(&b[i..], versao == 4) + if versao == 4 { 0 } else { 4 };
        }
        while i + 10 < fim && b[i] != 0 {
            let n = numero(&b[i + 4..], versao == 4);
            if &b[i..i + 4] == b"APIC" {
                return imagem_em(&b[i + 10..(i + 10 + n).min(fim)]);
            }
            i += 10 + n;
        }
        return None;
    }
    if b.starts_with(b"fLaC") {
        let mut i = 4;
        while i + 4 < b.len() {
            let (tipo, n) = (b[i], (b[i + 1] as usize) << 16 | (b[i + 2] as usize) << 8 | b[i + 3] as usize);
            if tipo & 0x7F == 6 {
                return imagem_em(&b[i + 4..(i + 4 + n).min(b.len())]);
            }
            if tipo & 0x80 != 0 {
                break;
            }
            i += 4 + n;
        }
    }
    None
}

/// Os bytes da capa: de dentro do arquivo ou, nos outros formatos, a que o Windows mostra.
fn capa(f: &StorageFile, caminho: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut b = vec![];
    let _ = std::fs::File::open(caminho).ok()?.take(12_000_000).read_to_end(&mut b);
    if let Some(i) = capa_dentro(&b) {
        return Some(i.to_vec());
    }
    capa_do_windows(f).ok()
}

/// A mesma capa, do jeito que a tela de bloqueio e os outros programas recebem.
fn referencia(b: &[u8]) -> Result<RandomAccessStreamReference> {
    let m = InMemoryRandomAccessStream::new()?;
    let w = DataWriter::CreateDataWriter(&m)?;
    w.WriteBytes(b)?;
    w.StoreAsync()?.get()?;
    w.DetachStream()?;
    m.Seek(0)?;
    RandomAccessStreamReference::CreateFromStream(&m)
}

fn capa_do_windows(f: &StorageFile) -> Result<Vec<u8>> {
    let t = f.GetThumbnailAsync(ThumbnailMode::MusicView, 256, ThumbnailOptions::ResizeThumbnail)?.get()?;
    // sem capa, o Windows devolve o desenho do tipo de arquivo
    if t.Type()? != ThumbnailType::Image {
        return Err(Error::empty());
    }
    let n = t.Size()?.min(12_000_000) as u32;
    let l = DataReader::CreateDataReader(&t)?;
    l.LoadAsync(n)?.get()?;
    let mut v = vec![0u8; l.UnconsumedBufferLength()? as usize];
    l.ReadBytes(&mut v)?;
    Ok(v)
}

/// Manda ordens ao tocador. O Windows cria uma janela invisível no fio dele, então o fio espera por
/// mensagens, e cada ordem vai com uma para acordá-lo.
#[derive(Clone)]
pub struct Fio {
    tx: Sender<Ordem>,
    id: u32,
}

impl Fio {
    pub fn mandar(&self, o: Ordem) {
        if self.tx.send(o).is_ok() {
            unsafe {
                let _ = PostThreadMessageW(self.id, WM_APP, WPARAM(0), LPARAM(0));
            }
        }
    }
}

struct Aparelho {
    p: MediaPlayer,
    s: SystemMediaTransportControls,
}

impl Aparelho {
    fn novo(tx: &Fio) -> Result<Aparelho> {
        let p = MediaPlayer::new()?;
        p.SetAutoPlay(false)?;
        // quem cuida dos botões é este fio, e não o Windows
        p.CommandManager()?.SetIsEnabled(false)?;
        let s = p.SystemMediaTransportControls()?;
        for f in [
            SystemMediaTransportControls::SetIsPlayEnabled,
            SystemMediaTransportControls::SetIsPauseEnabled,
            SystemMediaTransportControls::SetIsNextEnabled,
            SystemMediaTransportControls::SetIsPreviousEnabled,
        ] {
            f(&s, true)?;
        }
        let t = tx.clone();
        s.ButtonPressed(&TypedEventHandler::new(move |_, a: Ref<'_, SystemMediaTransportControlsButtonPressedEventArgs>| {
            let o = match a.ok()?.Button()? {
                SystemMediaTransportControlsButton::Play => Ordem::Continuar,
                SystemMediaTransportControlsButton::Pause => Ordem::Pausar,
                SystemMediaTransportControlsButton::Next => Ordem::Proxima,
                SystemMediaTransportControlsButton::Previous => Ordem::Anterior,
                _ => return Ok(()),
            };
            t.mandar(o);
            Ok(())
        }))?;
        let t = tx.clone();
        s.PlaybackPositionChangeRequested(&TypedEventHandler::new(move |_, a: Ref<'_, PlaybackPositionChangeRequestedEventArgs>| {
            t.mandar(Ordem::Ir(a.ok()?.RequestedPlaybackPosition()?.Duration as f64 / 1e7));
            Ok(())
        }))?;
        let t = tx.clone();
        p.PlaybackSession()?.PlaybackStateChanged(&TypedEventHandler::new(move |_, _| {
            t.mandar(Ordem::Mudou);
            Ok(())
        }))?;
        Ok(Aparelho { p, s })
    }
}

struct Fila {
    faixas: Vec<Faixa>,
    ordem: Vec<usize>,
    em: usize,
    misturar: bool,
    repetir: bool,
}

struct Tocador {
    rx: Receiver<Ordem>,
    tx: Fio,
    avisa: Avisa,
    a: Option<Aparelho>,
    fila: Fila,
    /// Cada faixa aberta tem um número: o aviso de uma que já saiu não vale.
    vez: u32,
    /// Quantas seguidas não abriram.
    falhas: usize,
    agora: Tocando,
}

pub fn iniciar(avisa: Avisa) -> Option<Fio> {
    let (tx, rx) = channel();
    let (diz, ouve) = channel();
    let volta = tx.clone();
    let r = std::thread::Builder::new().name("tocador".into()).stack_size(1024 * 1024).spawn(move || {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
        }
        // olhar uma vez já cria a fila de mensagens do fio
        let id = unsafe {
            let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
            GetCurrentThreadId()
        };
        let _ = diz.send(id);
        let volta = Fio { tx: volta, id };
        let fila = Fila { faixas: vec![], ordem: vec![], em: 0, misturar: false, repetir: false };
        Tocador { rx, tx: volta, avisa, a: None, fila, vez: 0, falhas: 0, agora: Tocando::default() }.rodar();
    });
    if let Err(e) = r {
        crate::log!("sem o tocador: {e}");
    }
    ouve.recv().ok().map(|id| Fio { tx, id })
}

impl Tocador {
    fn rodar(&mut self) {
        'tudo: loop {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            while let Ok(o) = self.rx.try_recv() {
                if let Ordem::Sair = o {
                    break 'tudo;
                }
                if let Err(e) = self.fazer(o) {
                    crate::log!("tocador: {e}");
                }
            }
            unsafe {
                let _ = WaitMessage();
            }
        }
        if let Some(a) = self.a.take() {
            let _ = a.p.Close();
        }
        self.avisa.mandar(Nova::Tocador(Tocando::default()));
    }

    fn fazer(&mut self, o: Ordem) -> Result<()> {
        let n = self.fila.ordem.len();
        match o {
            Ordem::Tocar(v, i) if i < v.len() => {
                (self.fila.ordem, self.fila.em) = ordenar(v.len(), i, self.fila.misturar, acaso());
                (self.fila.faixas, self.falhas) = (v, 0);
                self.abrir()
            }
            Ordem::Tocar(..) | Ordem::Sair => Ok(()),
            Ordem::Misturar(sim) => {
                self.fila.misturar = sim;
                if n > 0 {
                    let atual = self.fila.ordem[self.fila.em];
                    (self.fila.ordem, self.fila.em) = ordenar(n, atual, sim, acaso());
                }
                Ok(())
            }
            Ordem::Repetir(sim) => {
                self.fila.repetir = sim;
                Ok(())
            }
            Ordem::Acabou(v) if v == self.vez => {
                if self.fila.em + 1 < n || self.fila.repetir {
                    self.andar(1)
                } else {
                    // fim da lista: fica no começo da última, parada
                    let Some(a) = &self.a else { return Ok(()) };
                    a.p.Pause()?;
                    a.p.PlaybackSession()?.SetPosition(tempo(0.0))?;
                    self.contar()
                }
            }
            Ordem::Falhou(v) if v == self.vez => {
                self.falhas += 1;
                self.agora.erro = Some("Este arquivo não abriu".into());
                if self.falhas < n.min(5) {
                    self.andar(1)
                } else {
                    self.agora.tocando = false;
                    self.avisa.mandar(Nova::Tocador(self.agora.clone()));
                    Ok(())
                }
            }
            Ordem::Acabou(_) | Ordem::Falhou(_) => Ok(()),
            _ if n == 0 => Ok(()),
            Ordem::Proxima => self.andar(1),
            Ordem::Anterior if self.posicao() > 4.0 => self.ir(0.0),
            Ordem::Anterior => self.andar(-1),
            Ordem::Ir(t) => self.ir(t),
            Ordem::Mudou => self.contar(),
            Ordem::Alternar | Ordem::Continuar | Ordem::Pausar => {
                let Some(a) = &self.a else { return Ok(()) };
                let toca = a.p.PlaybackSession()?.PlaybackState()? == MediaPlaybackState::Playing;
                match o {
                    Ordem::Pausar => a.p.Pause()?,
                    Ordem::Alternar if toca => a.p.Pause()?,
                    _ => a.p.Play()?,
                }
                self.contar()
            }
        }
    }

    fn posicao(&self) -> f64 {
        self.a.as_ref().and_then(|a| a.p.PlaybackSession().and_then(|s| s.Position()).ok()).map_or(0.0, |t| t.Duration as f64 / 1e7)
    }

    fn ir(&mut self, t: f64) -> Result<()> {
        if let Some(a) = &self.a {
            a.p.PlaybackSession()?.SetPosition(tempo(t))?;
        }
        self.contar()?;
        // a posição nova demora um instante para valer
        (self.agora.pos, self.agora.medido) = (t, Some(Instant::now()));
        self.avisa.mandar(Nova::Tocador(self.agora.clone()));
        Ok(())
    }

    fn andar(&mut self, d: i32) -> Result<()> {
        let n = self.fila.ordem.len() as i32;
        self.fila.em = (self.fila.em as i32 + d).rem_euclid(n.max(1)) as usize;
        self.abrir()
    }

    fn abrir(&mut self) -> Result<()> {
        let f = self.fila.faixas[self.fila.ordem[self.fila.em]].clone();
        self.vez += 1;
        let vez = self.vez;
        let erro = self.agora.erro.take().filter(|_| self.falhas > 0);
        self.agora = Tocando { faixa: f.clone(), tocando: true, pos: 0.0, medido: Some(Instant::now()), capa: None, erro };
        self.avisa.mandar(Nova::Tocador(self.agora.clone()));
        let r = self.abrir_mesmo(&f, vez);
        if let Err(e) = &r {
            crate::log!("não abriu a música: {e}");
            self.tx.mandar(Ordem::Falhou(vez));
        }
        Ok(())
    }

    fn abrir_mesmo(&mut self, f: &Faixa, vez: u32) -> Result<()> {
        if self.a.is_none() {
            self.a = Some(Aparelho::novo(&self.tx)?);
        }
        let Some(a) = &self.a else { return Ok(()) };
        let arq = StorageFile::GetFileFromPathAsync(&HSTRING::from(&f.caminho))?.get()?;
        let fonte = MediaPlaybackItem::Create(&MediaSource::CreateFromStorageFile(&arq)?)?;
        let t = self.tx.clone();
        let acabou = a.p.MediaEnded(&TypedEventHandler::new(move |_, _| {
            t.mandar(Ordem::Acabou(vez));
            Ok(())
        }))?;
        let t = self.tx.clone();
        let falhou = a.p.MediaFailed(&TypedEventHandler::new(move |_, a: Ref<'_, MediaPlayerFailedEventArgs>| {
            if let Ok(a) = a.ok() {
                crate::log!("a música parou: {:?} {:?}", a.Error(), a.ExtendedErrorCode());
            }
            t.mandar(Ordem::Falhou(vez));
            Ok(())
        }))?;
        // os da faixa de antes já não servem
        thread_local!(static ANTES: std::cell::Cell<Option<(i64, i64)>> = const { std::cell::Cell::new(None) });
        if let Some((x, y)) = ANTES.replace(Some((acabou, falhou))) {
            let _ = a.p.RemoveMediaEnded(x);
            let _ = a.p.RemoveMediaFailed(y);
        }
        a.p.SetSource(&fonte)?;
        a.p.Play()?;
        a.s.SetIsEnabled(true)?;
        let d = a.s.DisplayUpdater()?;
        // copia do arquivo também a capa; o nome vai por cima, igual ao da barra
        if d.CopyFromFileAsync(MediaPlaybackType::Music, &arq).and_then(|o| o.get()).is_err() {
            d.SetType(MediaPlaybackType::Music)?;
        }
        let m = d.MusicProperties()?;
        m.SetTitle(&HSTRING::from(&f.titulo))?;
        m.SetArtist(&HSTRING::from(&f.artista))?;
        let c = capa(&arq, &f.caminho);
        if let Some(r) = c.as_ref().and_then(|b| referencia(b).ok()) {
            d.SetThumbnail(&r)?;
        }
        d.Update()?;
        self.agora.capa = c.and_then(|b| crate::imagens::da_memoria(&b, 192).ok()).map(Arc::new);
        self.contar()
    }

    /// Diz à barra e ao Windows em que pé está a música.
    fn contar(&mut self) -> Result<()> {
        let Some(a) = &self.a else { return Ok(()) };
        let s = a.p.PlaybackSession()?;
        let estado = s.PlaybackState()?;
        let abrindo = matches!(estado, MediaPlaybackState::Opening | MediaPlaybackState::Buffering);
        if estado == MediaPlaybackState::Playing {
            (self.falhas, self.agora.erro) = (0, None);
        }
        self.agora.tocando = estado == MediaPlaybackState::Playing || abrindo;
        (self.agora.pos, self.agora.medido) = (s.Position()?.Duration as f64 / 1e7, (!abrindo).then(Instant::now));
        let dur = s.NaturalDuration().map_or(0.0, |d| d.Duration as f64 / 1e7);
        if dur > 0.5 {
            self.agora.faixa.dur = dur;
        }
        a.s.SetPlaybackStatus(if self.agora.tocando { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
        let l = SystemMediaTransportControlsTimelineProperties::new()?;
        l.SetStartTime(tempo(0.0))?;
        l.SetMinSeekTime(tempo(0.0))?;
        l.SetEndTime(tempo(self.agora.faixa.dur))?;
        l.SetMaxSeekTime(tempo(self.agora.faixa.dur))?;
        l.SetPosition(tempo(self.agora.pos))?;
        a.s.UpdateTimelineProperties(&l)?;
        self.avisa.mandar(Nova::Tocador(self.agora.clone()));
        Ok(())
    }
}

/// Quanto tempo a leitura das pastas vale antes de olhar de novo.
pub const VALE: Duration = Duration::from_secs(90);

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_nome_do_arquivo_diz_a_musica() {
        let d = |s: &str| do_nome(Path::new(s));
        assert_eq!(d("C:\\a\\03 - Aurora.mp3"), ("Aurora".into(), "".into()));
        assert_eq!(d("C:\\a\\Ana Lima - Mar_aberto.mp3"), ("Mar aberto".into(), "Ana Lima".into()));
        assert_eq!(d("C:\\a\\1999.mp3"), ("1999".into(), "".into()));
        assert!(e_musica(Path::new("x.MP3")) && !e_musica(Path::new("x.txt")));
    }

    #[test]
    fn acha_a_capa_dentro_do_arquivo() {
        let img = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        let mut q = b"\0image/jpeg\0\x03\0".to_vec();
        q.extend(img);
        let quadro = |nome: &[u8], c: &[u8]| [nome, &(c.len() as u32).to_be_bytes(), &[0, 0], c].concat();
        let corpo = [quadro(b"TIT2", b"\0Oi"), quadro(b"APIC", &q)].concat();
        let b = [b"ID3\x03\0\0".as_slice(), &[0, 0, 0, corpo.len() as u8], &corpo, &[0xFF, 0xFB, 0, 0]].concat();
        assert_eq!(capa_dentro(&b), Some(&img[..]));
        let f = [b"fLaC\0\0\0\x02ab\x86\0\0".as_slice(), &[q.len() as u8], &q].concat();
        assert_eq!(capa_dentro(&f), Some(&img[..]));
        // um arquivo cortado ou estranho não derruba nada
        for n in 0..b.len() {
            let _ = capa_dentro(&b[..n]);
        }
        assert_eq!(capa_dentro(b"ID3\x04\0\x40\x7f\x7f\x7f\x7f\x7f\x7f\x7f\x7f"), None);
    }

    #[test]
    fn embaralhar_toca_todas_uma_vez() {
        let (v, em) = ordenar(50, 7, true, 12345);
        assert_eq!((v[0], em), (7, 0));
        let mut o = v.clone();
        o.sort();
        assert_eq!(o, (0..50).collect::<Vec<_>>());
        assert_ne!(v[1..], o[1..]);
        assert_eq!(ordenar(3, 2, false, 1), (vec![0, 1, 2], 2));
        assert_eq!(ordenar(1, 0, true, 1), (vec![0], 0));
    }

    #[test]
    fn pastas_viram_listas() {
        let f = |c: &str, a: &str| Faixa { caminho: c.into(), artista: a.into(), ..Default::default() };
        let a = montar(vec![f("C:\\Music\\a.mp3", "Zé"), f("C:\\Music\\Culto\\b.mp3", "Ana"), f("C:\\Music\\Culto\\c.mp3", "ana")], &["C:\\Music".into()], true);
        assert_eq!(a.listas.iter().map(|l| (l.nome.as_str(), l.faixas.len())).collect::<Vec<_>>(), [("Músicas", 1), ("Culto", 2)]);
        assert_eq!(a.artistas.iter().map(|l| (l.nome.as_str(), l.faixas.len())).collect::<Vec<_>>(), [("Ana", 2), ("Zé", 1)]);
    }
}
