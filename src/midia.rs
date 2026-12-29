//! Música: conversa com os controles de mídia do Windows em um fio próprio.
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::DataReader;

use crate::trabalho::{Avisa, Nova};

type Sessao = GlobalSystemMediaTransportControlsSession;
type Gerente = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Default)]
pub struct Midia {
    pub ativa: bool,
    pub titulo: String,
    pub artista: String,
    pub tocando: bool,
    pub pos: f64,
    pub dur: f64,
    pub taxa: f64,
    pub medido: Option<Instant>,
    pub capa: Option<Arc<Pixmap>>,
}

impl Midia {
    /// Posição agora, contando o tempo desde a última medida.
    pub fn agora(&self) -> f64 {
        let extra = match (self.tocando, self.medido) {
            (true, Some(m)) => m.elapsed().as_secs_f64() * if self.taxa > 0.0 { self.taxa } else { 1.0 },
            _ => 0.0,
        };
        (self.pos + extra).clamp(0.0, self.dur.max(0.0))
    }
}

pub enum Cmd {
    Alternar,
    Proxima,
    Anterior,
    Ir(f64),
    Mudou,
}

struct Ligada {
    s: Sessao,
    a: i64,
    b: i64,
    c: i64,
}

impl Ligada {
    fn nova(s: Sessao, tx: &Sender<Cmd>) -> Ligada {
        let (t1, t2, t3) = (tx.clone(), tx.clone(), tx.clone());
        let a = s
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t1.send(Cmd::Mudou);
                Ok(())
            }))
            .unwrap_or(0);
        let b = s
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t2.send(Cmd::Mudou);
                Ok(())
            }))
            .unwrap_or(0);
        let c = s
            .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t3.send(Cmd::Mudou);
                Ok(())
            }))
            .unwrap_or(0);
        Ligada { s, a, b, c }
    }
}

impl Drop for Ligada {
    fn drop(&mut self) {
        let _ = self.s.RemoveMediaPropertiesChanged(self.a);
        let _ = self.s.RemovePlaybackInfoChanged(self.b);
        let _ = self.s.RemoveTimelinePropertiesChanged(self.c);
    }
}

fn capa(s: &Sessao) -> Result<Pixmap> {
    let f = s.TryGetMediaPropertiesAsync()?.get()?.Thumbnail()?.OpenReadAsync()?.get()?;
    let n = f.Size()?.min(12_000_000) as u32;
    let l = DataReader::CreateDataReader(&f)?;
    l.LoadAsync(n)?.get()?;
    let mut v = vec![0u8; l.UnconsumedBufferLength()? as usize];
    l.ReadBytes(&mut v)?;
    crate::imagens::da_memoria(&v, 192)
}

/// Lê título, artista e tempo. A capa só é lida de novo quando a música muda.
fn ler(s: &Sessao, antes: &Midia) -> Result<Midia> {
    let p = s.TryGetMediaPropertiesAsync()?.get()?;
    let mut m = Midia {
        ativa: true,
        titulo: p.Title()?.to_string(),
        artista: p.Artist().map(|a| a.to_string()).unwrap_or_default(),
        ..Default::default()
    };
    if m.artista.is_empty() {
        m.artista = p.AlbumArtist().map(|a| a.to_string()).unwrap_or_default();
    }
    if let Ok(i) = s.GetPlaybackInfo() {
        m.tocando = i.PlaybackStatus().ok() == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
        m.taxa = i.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.0);
    }
    if let Ok(t) = s.GetTimelineProperties() {
        let seg = |d: Result<windows::Foundation::TimeSpan>| d.map(|d| d.Duration as f64 / 1e7).unwrap_or(0.0);
        let ini = seg(t.StartTime());
        m.dur = (seg(t.EndTime()) - ini).max(0.0);
        m.pos = (seg(t.Position()) - ini).max(0.0);
        // o programa informa a posição de tempos em tempos; desconta o que já passou
        if let Ok(q) = t.LastUpdatedTime() {
            let agora = unsafe {
                let f = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime();
                ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64
            };
            let atraso = (agora - q.UniversalTime) as f64 / 1e7;
            if m.tocando && (0.0..86_400.0).contains(&atraso) && q.UniversalTime > 0 {
                m.pos = (m.pos + atraso * m.taxa.max(0.0)).min(m.dur);
            }
        }
        m.medido = Some(Instant::now());
    }
    if m.titulo.is_empty() && m.artista.is_empty() {
        return Err(Error::empty());
    }
    m.capa = if antes.titulo == m.titulo && antes.artista == m.artista && antes.capa.is_some() {
        antes.capa.clone()
    } else {
        capa(s).ok().map(Arc::new)
    };
    Ok(m)
}

pub fn iniciar(avisa: Avisa) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    let volta = tx.clone();
    std::thread::Builder::new()
        .name("midia".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            unsafe {
                let _ = windows::Win32::System::WinRT::RoInitialize(
                    windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
                );
            }
            let g = match Gerente::RequestAsync().and_then(|o| o.get()) {
                Ok(g) => g,
                Err(e) => {
                    crate::log!("música indisponível: {e}");
                    return;
                }
            };
            let t = volta.clone();
            let _ = g.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t.send(Cmd::Mudou);
                Ok(())
            }));
            let mut ligada: Option<Ligada> = None;
            let mut ultima = Midia::default();
            loop {
                match g.GetCurrentSession() {
                    Ok(s) => {
                        if ligada.as_ref().map(|l| l.s.as_raw()) != Some(s.as_raw()) {
                            ligada = Some(Ligada::nova(s, &volta));
                        }
                    }
                    Err(_) => ligada = None,
                }
                let m = ligada.as_ref().and_then(|l| ler(&l.s, &ultima).ok()).unwrap_or_default();
                ultima = m.clone();
                avisa.mandar(Nova::Midia(m));
                // espera algo acontecer; várias mudanças seguidas viram uma leitura só
                let mut c = match rx.recv() {
                    Ok(c) => c,
                    Err(_) => return,
                };
                loop {
                    if let Some(l) = &ligada {
                        let _ = match c {
                            Cmd::Alternar => l.s.TryTogglePlayPauseAsync().map(|_| ()),
                            Cmd::Proxima => l.s.TrySkipNextAsync().map(|_| ()),
                            Cmd::Anterior => l.s.TrySkipPreviousAsync().map(|_| ()),
                            Cmd::Ir(t) => l.s.TryChangePlaybackPositionAsync((t * 1e7) as i64).map(|_| ()),
                            Cmd::Mudou => Ok(()),
                        };
                    }
                    c = match rx.recv_timeout(Duration::from_millis(60)) {
                        Ok(c) => c,
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(_) => return,
                    };
                }
            }
        })
        .ok();
    tx
}
