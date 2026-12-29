//! O volume de cada programa. Mora em um fio próprio, que só nasce no primeiro pedido: perguntar
//! ao Windows quem está com o som aberto leva alguns milésimos por saída, e a ilha não pode
//! engasgar por isso.
use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

use crate::apps::{arquivo_de, caminho_do_processo};
use crate::trabalho::{Avisa, Nova};

/// Um programa com o som aberto. Ele pode ter várias sessões, em várias saídas: todas andam juntas.
#[derive(Clone, PartialEq, Debug)]
pub struct Programa {
    /// Caminho do programa. Vazio são os sons do próprio Windows.
    pub exe: String,
    pub volume: f32,
    pub mudo: bool,
    /// Com som saindo agora.
    pub toca: bool,
}

pub enum Pedido {
    Listar,
    Volume(String, f32),
    Mudo(String, bool),
    /// A roda do mouse em cima de um app da dock.
    Passo { chave: u32, exe: String, janelas: Vec<isize>, passos: f32 },
}

struct Sessao {
    exe: String,
    toca: bool,
    vol: ISimpleAudioVolume,
}

impl Sessao {
    fn nivel(&self) -> (f32, bool) {
        unsafe { (self.vol.GetMasterVolume().unwrap_or(1.0), self.vol.GetMute().is_ok_and(|m| m.as_bool())) }
    }
    fn definir(&self, v: f32) {
        unsafe {
            let _ = self.vol.SetMasterVolume(v.clamp(0.0, 1.0), std::ptr::null());
            if v > 0.0 {
                let _ = self.vol.SetMute(false, std::ptr::null());
            }
        }
    }
}

/// Processos abertos: de cada um, quem o abriu e o nome do arquivo.
fn processos() -> HashMap<u32, (u32, String)> {
    let mut r = HashMap::new();
    unsafe {
        let Ok(f) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return r };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut tem = Process32FirstW(f, &mut p).is_ok();
        while tem {
            let n = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            r.insert(p.th32ProcessID, (p.th32ParentProcessID, String::from_utf16_lossy(&p.szExeFile[..n])));
            tem = Process32NextW(f, &mut p).is_ok();
        }
        let _ = CloseHandle(f);
    }
    r
}

/// De que programa é um processo. Quem mostra páginas da internet por dentro toca o som em um
/// processo ajudante: aí vale quem abriu o ajudante.
fn dono(mut pid: u32, todos: &HashMap<u32, (u32, String)>) -> u32 {
    const AJUDANTES: [&str; 5] =
        ["msedgewebview2.exe", "steamwebhelper.exe", "epicwebhelper.exe", "cefsharp.browsersubprocess.exe", "qtwebengineprocess.exe"];
    for _ in 0..8 {
        match todos.get(&pid) {
            Some((pai, nome)) if AJUDANTES.iter().any(|a| nome.eq_ignore_ascii_case(a)) && todos.contains_key(pai) => pid = *pai,
            _ => break,
        }
    }
    pid
}

fn caminho(pid: u32, todos: &HashMap<u32, (u32, String)>) -> String {
    let c = caminho_do_processo(pid);
    if c.is_empty() { todos.get(&pid).map(|p| p.1.clone()).unwrap_or_default() } else { c }
}

fn sessoes() -> Result<Vec<Sessao>> {
    let mut r = vec![];
    let todos = processos();
    unsafe {
        let l: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let saidas = l.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..saidas.GetCount()? {
            let abre = || -> Result<IAudioSessionEnumerator> { saidas.Item(i)?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator() };
            let Ok(e) = abre() else { continue };
            for n in 0..e.GetCount().unwrap_or(0) {
                let Ok(c) = e.GetSession(n).and_then(|c| c.cast::<IAudioSessionControl2>()) else { continue };
                let estado = c.GetState().unwrap_or(AudioSessionStateExpired);
                if estado == AudioSessionStateExpired {
                    continue;
                }
                let exe = if c.IsSystemSoundsSession() == S_OK {
                    String::new()
                } else {
                    let pid = c.GetProcessId().unwrap_or(0);
                    if pid == std::process::id() {
                        // os sons do próprio Cais têm o volume nos ajustes
                        continue;
                    }
                    let exe = caminho(dono(pid, &todos), &todos);
                    // de um processo que já fechou não há o que mostrar
                    if pid == 0 || exe.is_empty() {
                        continue;
                    }
                    exe
                };
                if let Ok(vol) = c.cast() {
                    r.push(Sessao { exe, toca: estado == AudioSessionStateActive, vol });
                }
            }
        }
    }
    Ok(r)
}

fn mesmo(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Junta as sessões de cada programa: primeiro quem está tocando.
fn juntar(s: &[Sessao]) -> Vec<Programa> {
    let mut r: Vec<Programa> = vec![];
    for s in s {
        match r.iter_mut().find(|p| mesmo(&p.exe, &s.exe)) {
            // quem está tocando manda no número que aparece
            Some(p) if s.toca && !p.toca => (p.volume, p.mudo, p.toca) = (s.nivel().0, s.nivel().1, true),
            Some(_) => {}
            None => {
                let (volume, mudo) = s.nivel();
                r.push(Programa { exe: s.exe.clone(), volume, mudo, toca: s.toca });
            }
        }
    }
    r.sort_by_key(|p| (!p.toca, p.exe.is_empty()));
    r
}

struct Mesa {
    sessoes: Vec<Sessao>,
    lida: Option<Instant>,
}

impl Mesa {
    fn ler(&mut self) {
        match sessoes() {
            Ok(s) => self.sessoes = s,
            Err(e) => crate::log!("volume dos programas: {e}"),
        }
        self.lida = Some(Instant::now());
    }

    /// As sessões de um app da dock: pelo programa dele ou pelo dono das janelas.
    fn do_app(&self, exe: &str, janelas: &[isize]) -> Vec<&Sessao> {
        let arquivo = arquivo_de(exe).to_lowercase();
        let acha = |f: &dyn Fn(&Sessao) -> bool| self.sessoes.iter().filter(|s| !s.exe.is_empty() && f(s)).collect::<Vec<_>>();
        let v = acha(&|s| mesmo(&s.exe, exe) || (!arquivo.is_empty() && arquivo_de(&s.exe).to_lowercase() == arquivo));
        if !v.is_empty() {
            return v;
        }
        let todos = processos();
        let donos: Vec<String> = janelas
            .iter()
            .map(|h| {
                let mut p = 0;
                unsafe {
                    GetWindowThreadProcessId(HWND(*h as *mut _), Some(&mut p));
                }
                caminho(dono(p, &todos), &todos)
            })
            .collect();
        acha(&|s| donos.iter().any(|d| mesmo(d, &s.exe)))
    }
}

pub fn iniciar(avisa: Avisa) -> Sender<Pedido> {
    let (tx, rx) = channel::<Pedido>();
    let f = std::thread::Builder::new().name("mesa".into()).stack_size(512 * 1024).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut m = Mesa { sessoes: vec![], lida: None };
        let mut guardado = None;
        while let Some(p) = guardado.take().or_else(|| rx.recv().ok()) {
            match p {
                Pedido::Listar => {
                    m.ler();
                    avisa.mandar(Nova::Mesa(juntar(&m.sessoes)));
                }
                Pedido::Volume(exe, mut v) => {
                    // arrastar gera dezenas de pedidos: só o último interessa
                    while let Ok(p) = rx.try_recv() {
                        match p {
                            Pedido::Volume(e, n) if e == exe => v = n,
                            p => {
                                guardado = Some(p);
                                break;
                            }
                        }
                    }
                    m.sessoes.iter().filter(|s| mesmo(&s.exe, &exe)).for_each(|s| s.definir(v));
                }
                Pedido::Mudo(exe, sim) => m.sessoes.iter().filter(|s| mesmo(&s.exe, &exe)).for_each(|s| unsafe {
                    let _ = s.vol.SetMute(sim, std::ptr::null());
                }),
                Pedido::Passo { chave, exe, janelas, passos } => {
                    if m.lida.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                        m.ler();
                    }
                    let v = m.do_app(&exe, &janelas);
                    let nivel = v.iter().find(|s| s.toca).or(v.first()).map(|s| s.nivel());
                    let novo = nivel.map(|(n, mudo)| {
                        let n = (((n + passos * 0.02) * 100.0).round() / 100.0).clamp(0.0, 1.0);
                        v.iter().for_each(|s| s.definir(n));
                        (n, mudo && n == 0.0)
                    });
                    if novo.is_some() {
                        // enquanto a pessoa gira a roda, a lista de agora serve
                        m.lida = Some(Instant::now());
                    }
                    avisa.mandar(Nova::VolumeDe { chave, passos, volume: novo });
                }
            }
        }
    });
    if let Err(e) = f {
        crate::log!("sem o volume dos programas: {e}");
    }
    tx
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ajudante_vale_por_quem_abriu() {
        let t: HashMap<u32, (u32, String)> = [
            (10, (4, "explorer.exe".to_string())),
            (20, (10, "WhatsApp.exe".into())),
            (30, (20, "msedgewebview2.exe".into())),
            (40, (30, "msedgewebview2.exe".into())),
            (50, (99, "steamwebhelper.exe".into())),
        ]
        .into();
        assert_eq!(dono(40, &t), 20);
        assert_eq!(dono(20, &t), 20);
        // quem o abriu já fechou: fica ele mesmo
        assert_eq!(dono(50, &t), 50);
    }
}
