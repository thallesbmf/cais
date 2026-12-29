//! A bateria de tudo o que está por perto: o próprio computador, os aparelhos Bluetooth, os
//! controles de jogo e o iPhone. Um fio próprio olha de tempos em tempos e conta o que achou.
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::Devices::Bluetooth::GenericAttributeProfile::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::DeviceInformation;
use windows::Storage::Streams::DataReader;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Devices::Properties::DEVPROPTYPE;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;

use crate::bluetooth::{self, Tipo};
use crate::trabalho::{Avisa, Nova};

/// De quanto em quanto tempo olha tudo.
const VOLTA: Duration = Duration::from_secs(60);
/// Uma leitura antiga do celular ainda vale por esse tempo, com a hora dela embaixo.
const VALE: Duration = Duration::from_secs(12 * 3600);

/// De que aparelho é a bateria.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum De {
    Notebook,
    Bluetooth(Tipo),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Carga {
    pub nome: String,
    pub de: De,
    /// De 0 a 1.
    pub nivel: f32,
    pub carregando: bool,
    /// Quando foi lida; `None` é agora.
    pub lida: Option<SystemTime>,
}

impl Carga {
    fn celular(&self) -> bool {
        self.de == De::Bluetooth(Tipo::Celular)
    }
}

// ------------------------------------------------------------------ o que o Windows já sabe

const NIVEL: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
const GRUPO: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c), pid: 2 };

fn propriedade<const N: usize>(no: u32, chave: &DEVPROPKEY) -> Option<[u8; N]> {
    let (mut b, mut n, mut t) = ([0u8; N], N as u32, DEVPROPTYPE::default());
    let r = unsafe { CM_Get_DevNode_PropertyW(no, chave, &mut t, Some(b.as_mut_ptr()), &mut n, 0) };
    (r == CR_SUCCESS && n as usize == N).then_some(b)
}

/// O nível que um aparelho contou ao Windows.
struct Nivel {
    grupo: GUID,
    /// Como o Windows chama o aparelho; nos de Bluetooth, tem o endereço dele no meio.
    id: String,
    nivel: f32,
}

impl Nivel {
    fn e_de(&self, a: &bluetooth::Aparelho) -> bool {
        self.grupo == a.grupo || a.endereco.len() == 12 && self.id.contains(&a.endereco)
    }
}

fn niveis_do_windows() -> Vec<Nivel> {
    let mut v: Vec<Nivel> = vec![];
    for familia in [w!("BTHENUM"), w!("BTHLE"), w!("BTHLEDEVICE"), w!("HID")] {
        // 1 = só esta família; 0x100 = só os presentes
        let (modo, mut n) = (0x101, 0u32);
        let mut b = unsafe {
            if CM_Get_Device_ID_List_SizeW(&mut n, familia, modo) != CR_SUCCESS || n < 2 {
                continue;
            }
            vec![0u16; n as usize]
        };
        if unsafe { CM_Get_Device_ID_ListW(familia, &mut b, modo) } != CR_SUCCESS {
            continue;
        }
        for id in b.split(|c| *c == 0).filter(|s| !s.is_empty()) {
            let id = HSTRING::from_wide(id);
            let mut no = 0;
            if unsafe { CM_Locate_DevNodeW(&mut no, &id, CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
                continue;
            }
            let Some([nivel]) = propriedade::<1>(no, &NIVEL) else { continue };
            let Some(g) = propriedade::<16>(no, &GRUPO) else { continue };
            let g = GUID::from_values(
                u32::from_le_bytes([g[0], g[1], g[2], g[3]]),
                u16::from_le_bytes([g[4], g[5]]),
                u16::from_le_bytes([g[6], g[7]]),
                [g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]],
            );
            if nivel <= 100 {
                v.push(Nivel { grupo: g, id: id.to_string().to_uppercase(), nivel: nivel as f32 / 100.0 });
            }
        }
    }
    v
}

// ------------------------------------------------------------------ controles de PlayStation

/// O que o controle conta de si mesmo no relatório de botões que ele já manda o tempo todo.
fn bateria_do_controle(produto: u32, r: &[u8]) -> Option<(f32, bool)> {
    let dualsense = matches!(produto, 0x0CE6 | 0x0DF2);
    let em = |i: usize| r.get(i).copied();
    let s = match (dualsense, em(0)?) {
        (true, 0x01) if r.len() >= 64 => em(53)?,
        (true, 0x31) => em(54)?,
        (false, 0x01) if r.len() >= 64 => em(30)?,
        (false, 0x11) => em(32)?,
        // por Bluetooth, sem um jogo usando, o relatório é curto e não traz a bateria
        _ => return None,
    };
    let (n, alto) = ((s & 0xF) as f32, s >> 4);
    if dualsense {
        return match alto {
            0 | 1 => Some(((n * 0.1 + 0.05).min(1.0), alto == 1)),
            2 => Some((1.0, true)),
            _ => None,
        };
    }
    let no_cabo = alto & 1 != 0;
    Some(((n * 0.1 + if n < 10.0 { 0.05 } else { 0.0 }).min(1.0), no_cabo && n < 11.0))
}

/// Um pedido ao aparelho, com prazo. Devolve quantos bytes passaram.
fn com_prazo(h: HANDLE, ms: u32, faz: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> Option<usize> {
    unsafe {
        let e = CreateEventW(None, true, false, None).ok()?;
        let (mut o, mut n) = (OVERLAPPED { hEvent: e, ..Default::default() }, 0);
        let foi = match faz(&mut o) {
            Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => false,
            _ => {
                if WaitForSingleObject(e, ms) != WAIT_OBJECT_0 {
                    let _ = CancelIo(h);
                }
                // espera o cancelamento terminar: até lá, o sistema ainda pode mexer no que foi passado
                GetOverlappedResult(h, &o, &mut n, true).is_ok()
            }
        };
        let _ = CloseHandle(e);
        foi.then_some(n as usize)
    }
}

/// Abre um aparelho HID sem tirar ele de ninguém. `acesso` 0 só pergunta o que ele é.
fn abrir(caminho: &HSTRING, acesso: u32) -> Option<Owned<HANDLE>> {
    unsafe {
        let h = CreateFileW(caminho, acesso, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?;
        Some(Owned::new(h))
    }
}

fn ler_relatorio(h: HANDLE, ms: u32) -> Option<Vec<u8>> {
    let mut b = vec![0u8; 547];
    let n = com_prazo(h, ms, |o| unsafe { ReadFile(h, Some(&mut b), None, Some(o)) })?;
    b.truncate(n);
    (n > 0).then_some(b)
}

/// Os caminhos dos aparelhos HID ligados agora: teclados, mouses, controles e seus receptores.
fn aparelhos_hid() -> Vec<HSTRING> {
    let hid = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);
    let mut n = 0;
    unsafe {
        if CM_Get_Device_Interface_List_SizeW(&mut n, &hid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || n < 2 {
            return vec![];
        }
        let mut b = vec![0u16; n as usize];
        if CM_Get_Device_Interface_ListW(&hid, PCWSTR::null(), &mut b, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        b.split(|c| *c == 0).filter(|s| !s.is_empty()).map(HSTRING::from_wide).collect()
    }
}

/// Para que serve um aparelho HID, e o tamanho do que ele manda e recebe.
fn sobre(h: HANDLE) -> Option<HIDP_CAPS> {
    unsafe {
        let mut p = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(h, &mut p) {
            return None;
        }
        let mut c = HIDP_CAPS::default();
        let ok = HidP_GetCaps(p, &mut c) == HIDP_STATUS_SUCCESS;
        let _ = HidD_FreePreparsedData(p);
        ok.then_some(c)
    }
}

fn controles(hid: &[HSTRING]) -> Vec<Carga> {
    let mut v: Vec<Carga> = vec![];
    for p in hid {
        let s = p.to_string().to_ascii_lowercase();
        let Some(produto) = [0x05C4u32, 0x09CC, 0x0CE6, 0x0DF2].into_iter().find(|p| s.contains("054c") && s.contains(&format!("pid_{p:04x}")) || s.contains("054c") && s.contains(&format!("pid&{p:04x}"))) else { continue };
        if let Some((nivel, carregando)) = abrir(p, GENERIC_READ.0).and_then(|h| ler_relatorio(*h, 250)).and_then(|r| bateria_do_controle(produto, &r)) {
            v.push(Carga { nome: if matches!(produto, 0x0CE6 | 0x0DF2) { "Controle PS5" } else { "Controle PS4" }.into(), de: De::Bluetooth(Tipo::Joystick), nivel, carregando, lida: None });
        }
    }
    v.extend(do_xbox());
    v
}

/// Os controles de Xbox sem fio só dizem vazia, baixa, média ou cheia.
fn do_xbox() -> Vec<Carga> {
    #[repr(C)]
    #[derive(Default)]
    struct Info {
        tipo: u8,
        nivel: u8,
    }
    type Ler = unsafe extern "system" fn(u32, u8, *mut Info) -> u32;
    let Some(ler) = (unsafe {
        LoadLibraryExW(w!("xinput1_4.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().and_then(|d| GetProcAddress(d, s!("XInputGetBatteryInformation"))).map(|f| std::mem::transmute::<_, Ler>(f))
    }) else {
        return vec![];
    };
    (0..4)
        .filter_map(|n| {
            let mut i = Info::default();
            // 2 e 3 = pilha comum e recarregável; por cabo não há o que contar
            let ok = unsafe { ler(n, 0, &mut i) } == 0 && matches!(i.tipo, 2 | 3) && i.nivel < 4;
            ok.then(|| Carga { nome: "Controle Xbox".into(), de: De::Bluetooth(Tipo::Joystick), nivel: [0.05, 0.3, 0.65, 1.0][i.nivel as usize], carregando: false, lida: None })
        })
        .collect()
}

// ------------------------------------------------------------------ mouse K-Snake X11

/// Ele só conta a bateria a quem pergunta, por um canal próprio do receptor (ou do cabo).
fn canal_do_mouse(hid: &[HSTRING]) -> Option<&HSTRING> {
    hid.iter().find(|p| {
        let s = p.to_string().to_ascii_lowercase();
        ["vid_a8a5&pid_2255", "vid_a8a4&pid_2255"].iter().any(|m| s.contains(m))
            && abrir(p, 0).and_then(|h| sobre(*h)).is_some_and(|c| (c.UsagePage, c.Usage) == (0xFF01, 0x10))
    })
}

/// O nível e se está carregando, na resposta do mouse ou no aviso que ele manda sozinho.
fn bateria_do_mouse(r: &[u8]) -> Option<(f32, bool)> {
    let r = if r.first() == Some(&0) { &r[1..] } else { r };
    let i = match (r.first()?, r.get(1)?) {
        (0xAA, 0x30) => 8,
        (0xAA, 0xFA) if r.get(8) == Some(&0xD0) => 9,
        _ => return None,
    };
    let (n, carregando) = (*r.get(i)?, *r.get(i + 1)?);
    matches!(n, 1..=100).then(|| (n as f32 / 100.0, carregando == 1))
}

fn perguntar_ao_mouse(canal: &HSTRING) -> Option<(f32, bool)> {
    let h = abrir(canal, GENERIC_READ.0 | GENERIC_WRITE.0)?;
    let mut p = [0u8; 65];
    p[1..8].copy_from_slice(&[0x55, 0x30, 0xA5, 0x0B, 0x2E, 1, 1]);
    com_prazo(*h, 300, |o| unsafe { WriteFile(*h, Some(&p), None, Some(o)) })?;
    // no meio podem vir outros avisos dele
    for _ in 0..8 {
        let r = ler_relatorio(*h, 300)?;
        crate::registro::detalhar(|| format!("bateria do mouse: {:02X?}", &r[..r.len().min(14)]));
        if let Some(b) = bateria_do_mouse(&r) {
            return Some(b);
        }
    }
    None
}

/// Um jogo, um vídeo ou uma apresentação ocupando a tela toda.
fn tela_cheia() -> bool {
    use windows::Win32::UI::Shell::*;
    matches!(unsafe { SHQueryUserNotificationState() }, Ok(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE))
}

/// Há quanto tempo ninguém mexe no mouse nem no teclado.
fn sem_mexer() -> Duration {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        let _ = GetLastInputInfo(&mut i);
        Duration::from_millis(windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) as u64)
    }
}

// ------------------------------------------------------------------ perguntar direto por Bluetooth

fn curto(n: u32) -> GUID {
    GUID::from_u128((n as u128) << 96 | 0x0000_1000_8000_00805f9b34fb)
}

/// Pergunta a bateria ao próprio aparelho, pelo serviço padrão do Bluetooth LE. É por onde o iPhone
/// conta a dele a quem está pareado.
fn perguntar(id: &HSTRING) -> Result<Option<f32>> {
    let d = BluetoothLEDevice::FromIdAsync(id)?.get()?;
    let r = (|| {
        let s = d.GetGattServicesForUuidWithCacheModeAsync(curto(0x180F), BluetoothCacheMode::Uncached)?.get()?;
        if s.Status()? != GattCommunicationStatus::Success {
            crate::registro::detalhar(|| format!("bateria por Bluetooth: serviço {:?}", s.Status()));
            return Ok(None);
        }
        for s in s.Services()? {
            let c = s.GetCharacteristicsForUuidWithCacheModeAsync(curto(0x2A19), BluetoothCacheMode::Uncached)?.get()?;
            crate::registro::detalhar(|| format!("bateria por Bluetooth: nível {:?}", c.Status()));
            if c.Status()? != GattCommunicationStatus::Success {
                continue;
            }
            for c in c.Characteristics()? {
                let v = c.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)?.get()?;
                crate::registro::detalhar(|| format!("bateria por Bluetooth: leitura {:?}", v.Status()));
                if v.Status()? == GattCommunicationStatus::Success {
                    let l = DataReader::FromBuffer(&v.Value()?)?;
                    if l.UnconsumedBufferLength()? > 0 {
                        return Ok(Some((l.ReadByte()? as f32 / 100.0).min(1.0)));
                    }
                }
            }
        }
        Ok(None)
    })();
    // sem isto a conexão ficaria presa a nós
    let _ = d.Close();
    r
}

/// Os celulares pareados por Bluetooth LE.
fn celulares() -> Result<Vec<(HSTRING, String)>> {
    let mut v = vec![];
    for d in DeviceInformation::FindAllAsyncAqsFilter(&BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?)?.get()? {
        let nome = d.Name()?.to_string();
        let n = nome.to_lowercase();
        let id = d.Id()?;
        // 1 = celular, na lista de aparências do Bluetooth
        let celular = n.contains("iphone")
            || n.contains("ipad")
            || BluetoothLEDevice::FromIdAsync(&id).and_then(|o| o.get()).and_then(|d| {
                let c = d.Appearance()?.Category()?;
                let _ = d.Close();
                Ok(c == 1)
            }) == Ok(true);
        crate::registro::detalhar(|| format!("Bluetooth LE pareado, celular: {celular}"));
        if celular {
            v.push((id, nome));
        }
    }
    Ok(v)
}

// ------------------------------------------------------------------ o recado do iPhone pelo iCloud

/// O que o atalho do iPhone escreveu: o nível, e se está carregando.
fn ler_recado(s: &str) -> Option<(f32, bool)> {
    let ini = s.find(|c: char| c.is_ascii_digit())?;
    let n: String = s[ini..].chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: f32 = n.parse().ok()?;
    let t = s.to_lowercase();
    (n <= 100.0).then(|| (n / 100.0, ["sim", "yes", "carregando"].iter().any(|p| t.contains(p))))
}

/// Os arquivos que o atalho deixa na pasta "Cais" do iCloud Drive. O nome do arquivo é o do aparelho.
fn do_icloud() -> Vec<Carga> {
    let Some(casa) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return vec![] };
    let nuvem = casa.join("iCloudDrive");
    let mut v = vec![];
    // o app Atalhos guarda na pasta dele quando a pessoa não escolhe outra
    for p in [nuvem.join("Cais"), nuvem.join("iCloud~is~workflow~my~workflows\\Cais")] {
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("txt")) {
                continue;
            }
            let Ok(quando) = e.metadata().and_then(|m| m.modified()) else { continue };
            if quando.elapsed().unwrap_or_default() > VALE {
                continue;
            }
            let Some((nivel, carregando)) = std::fs::read_to_string(&p).ok().and_then(|s| ler_recado(&s)) else { continue };
            let nome = p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            v.push(Carga { nome, de: De::Bluetooth(Tipo::Celular), nivel, carregando, lida: Some(quando) });
        }
    }
    v
}

// ------------------------------------------------------------------ o fio

struct Vigia {
    /// A última resposta do celular por Bluetooth.
    celular: Option<Carga>,
    /// Depois de ele não responder, espera um pouco para perguntar de novo.
    perguntar_em: Instant,
    /// A última resposta do mouse, e quando perguntar de novo.
    mouse: Option<Carga>,
    mouse_em: Instant,
    subidas: Subidas,
    /// Os aparelhos já foram anotados no diário detalhado.
    anotou: bool,
}

/// Quem não conta se está carregando se entrega pela carga subindo.
#[derive(Default)]
struct Subidas(Vec<(String, f32, Option<Instant>)>);

impl Subidas {
    /// Sem subir por esse tempo, já saiu da tomada.
    const DURA: Duration = Duration::from_secs(12 * 60);

    fn ver(&mut self, c: &mut Carga, agora: Instant) {
        let Some(x) = self.0.iter_mut().find(|x| x.0 == c.nome) else {
            return self.0.push((c.nome.clone(), c.nivel, None));
        };
        if c.nivel > x.1 + 0.004 {
            x.2 = Some(agora);
        } else if c.nivel < x.1 - 0.004 {
            x.2 = None;
        }
        x.1 = c.nivel;
        c.carregando |= x.2.is_some_and(|t| agora.duration_since(t) < Self::DURA);
    }
}

/// Fica a leitura mais nova de cada celular; o resto é tudo de agora.
fn juntar(mut v: Vec<Carga>, celulares: Vec<Carga>) -> Vec<Carga> {
    let mut c = celulares;
    c.sort_by_key(|c| std::cmp::Reverse(c.lida.unwrap_or_else(SystemTime::now)));
    // o mesmo iPhone tem um nome no Bluetooth e outro no arquivo: vale só o mais novo
    if let Some(c) = c.into_iter().next().filter(|_| !v.iter().any(|x| x.celular())) {
        v.insert(v.iter().take_while(|x| x.de == De::Notebook).count(), c);
    }
    v
}

impl Vigia {
    /// A bateria do mouse muda devagar: basta perguntar de vez em quando, numa hora em que ele não
    /// está em uso. A pergunta passa pelo mesmo rádio dos movimentos.
    fn ver_mouse(&mut self, hid: &[HSTRING]) -> Option<Carga> {
        let Some(canal) = canal_do_mouse(hid) else {
            self.mouse = None;
            return None;
        };
        // parado, na base, dá para perguntar mais: é quando ele começa e termina de carregar
        let parado = sem_mexer() > Duration::from_secs(40) && Instant::now() + VOLTA * 4 >= self.mouse_em;
        if (Instant::now() >= self.mouse_em || parado) && !tela_cheia() {
            for _ in 0..12 {
                if sem_mexer() > Duration::from_millis(600) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            let r = perguntar_ao_mouse(canal);
            crate::registro::detalhar(|| format!("bateria do mouse: {r:?}"));
            if let Some((nivel, carregando)) = r {
                self.mouse = Some(Carga { nome: "K-Snake X11".into(), de: De::Bluetooth(Tipo::Mouse), nivel, carregando, lida: Some(SystemTime::now()) });
            }
            self.mouse_em = Instant::now() + if r.is_some() { VOLTA * 5 } else { VOLTA };
        }
        let mut c = self.mouse.clone()?;
        let idade = c.lida?.elapsed().unwrap_or_default();
        // dormindo ele não responde: a última resposta continua valendo
        if idade < VOLTA * 30 {
            c.lida = None;
        }
        (idade < VALE).then_some(c)
    }

    fn olhar(&mut self) -> Vec<Carga> {
        let mut v: Vec<Carga> = vec![];
        if let Some(b) = crate::sistema::bateria() {
            v.push(Carga { nome: "Notebook".into(), de: De::Notebook, nivel: b.carga, carregando: b.tomada, lida: None });
        }
        let niveis = niveis_do_windows();
        let pareados = bluetooth::listar().unwrap_or_default();
        crate::registro::detalhar(|| format!("baterias: {} no Windows, {} aparelhos, {} ligados", niveis.len(), pareados.len(), pareados.iter().filter(|a| a.conectado).count()));
        for a in pareados.iter().filter(|a| a.conectado) {
            if let Some(n) = niveis.iter().find(|n| n.e_de(a)) {
                v.push(Carga { nome: a.nome.clone(), de: De::Bluetooth(a.tipo), nivel: n.nivel, carregando: false, lida: None });
            }
        }
        let hid = aparelhos_hid();
        if !std::mem::replace(&mut self.anotou, true) {
            for a in &pareados {
                crate::registro::detalhar(|| format!("Bluetooth: {a:?}"));
            }
            for n in &niveis {
                crate::registro::detalhar(|| format!("bateria no Windows: {:.0}% de {} {:?}", n.nivel * 100.0, n.id, n.grupo));
            }
            for p in &hid {
                let c = abrir(p, 0).and_then(|h| sobre(*h)).map(|c| (c.UsagePage, c.Usage, c.InputReportByteLength, c.OutputReportByteLength, c.FeatureReportByteLength));
                crate::registro::detalhar(|| format!("bateria, aparelho HID: {} {c:04X?}", p.to_string().chars().take(60).collect::<String>()));
            }
        }
        v.extend(self.ver_mouse(&hid));
        // o controle também pode estar na lista do Bluetooth
        for c in controles(&hid) {
            if !v.iter().any(|x| x.de == c.de) {
                v.push(c);
            }
        }
        // celular pareado: o nível que o Windows guarda dele vem em degraus; a pergunta direta, não
        if Instant::now() >= self.perguntar_em {
            let mut respondeu = false;
            for (id, nome) in celulares().unwrap_or_default() {
                match perguntar(&id) {
                    Ok(Some(nivel)) => {
                        self.celular = Some(Carga { nome, de: De::Bluetooth(Tipo::Celular), nivel, carregando: false, lida: Some(SystemTime::now()) });
                        respondeu = true;
                    }
                    Ok(None) => {}
                    Err(e) => crate::registro::detalhar(|| format!("bateria por Bluetooth: {e}")),
                }
            }
            self.perguntar_em = Instant::now() + if respondeu { Duration::ZERO } else { VOLTA * 3 };
        }
        let mut c = do_icloud();
        if let Some(x) = self.celular.clone().filter(|x| x.lida.is_some_and(|t| t.elapsed().unwrap_or_default() < VALE)) {
            v.retain(|y| !y.celular());
            c.push(x);
        }
        let mut v = juntar(v, c);
        let agora = Instant::now();
        // o notebook, o mouse e os controles contam eles mesmos
        for c in v.iter_mut().filter(|c| matches!(c.de, De::Bluetooth(t) if !matches!(t, Tipo::Mouse | Tipo::Joystick))) {
            self.subidas.ver(c, agora);
        }
        v
    }
}

/// Começa a acompanhar as baterias. Soltar o que isto devolve encerra o fio.
pub fn iniciar(avisa: Avisa) -> Sender<()> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("baterias".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            unsafe {
                let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
            }
            let mut w = Vigia { celular: None, perguntar_em: Instant::now(), mouse: None, mouse_em: Instant::now(), subidas: Subidas::default(), anotou: false };
            loop {
                avisa.mandar(Nova::Baterias(w.olhar()));
                if rx.recv_timeout(VOLTA) == Err(RecvTimeoutError::Disconnected) {
                    return;
                }
            }
        })
        .ok();
    tx
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn controles_de_playstation() {
        let mut r = vec![0u8; 64];
        r[0] = 1;
        r[53] = 0x07;
        assert_eq!(bateria_do_controle(0x0CE6, &r), Some((0.75, false)));
        r[53] = 0x14;
        assert_eq!(bateria_do_controle(0x0CE6, &r).map(|x| x.1), Some(true));
        r[53] = 0x2A;
        assert_eq!(bateria_do_controle(0x0CE6, &r), Some((1.0, true)));
        r[53] = 0xF0;
        assert_eq!(bateria_do_controle(0x0CE6, &r), None);
        r[30] = 0x1B;
        assert_eq!(bateria_do_controle(0x09CC, &r), Some((1.0, false)));
        r[30] = 0x03;
        assert_eq!(bateria_do_controle(0x05C4, &r).map(|x| ((x.0 * 100.0).round(), x.1)), Some((35.0, false)));
        // relatório curto, sem bateria
        assert_eq!(bateria_do_controle(0x09CC, &r[..10]), None);
    }

    #[test]
    fn mouse_k_snake() {
        let mut r = vec![0u8; 65];
        (r[1], r[2], r[9], r[10]) = (0xAA, 0x30, 85, 1);
        assert_eq!(bateria_do_mouse(&r), Some((0.85, true)));
        (r[2], r[9], r[10], r[11]) = (0xFA, 0xD0, 42, 0);
        assert_eq!(bateria_do_mouse(&r), Some((0.42, false)));
        // aviso de outra coisa, e mouse dormindo
        r[9] = 1;
        assert_eq!(bateria_do_mouse(&r), None);
        (r[2], r[9]) = (0x30, 0);
        assert_eq!(bateria_do_mouse(&r), None);
        assert_eq!(bateria_do_mouse(&[0]), None);
    }

    #[test]
    fn nivel_achado_pelo_endereco() {
        let n = Nivel { grupo: GUID::zeroed(), id: "BTHENUM\\{0000111E-0000-1000-8000-00805F9B34FB}_LOCALMFG&0002\\7&1&0&41420A0B0C0D_C00000000".into(), nivel: 0.7 };
        let a = |e: &str| bluetooth::Aparelho { grupo: GUID::from_u128(7), endereco: e.into(), ..Default::default() };
        assert!(n.e_de(&a("41420A0B0C0D")));
        assert!(!n.e_de(&a("41420A0B0C0E")) && !n.e_de(&a("")));
    }

    #[test]
    fn carregando_pela_subida() {
        let (mut s, t) = (Subidas::default(), Instant::now());
        let mut ve = |nivel: f32, min: u64| {
            let mut c = Carga { nome: "iPhone".into(), de: De::Bluetooth(Tipo::Celular), nivel, carregando: false, lida: None };
            s.ver(&mut c, t + Duration::from_secs(min * 60));
            c.carregando
        };
        assert_eq!([ve(0.80, 0), ve(0.80, 1), ve(0.81, 2), ve(0.81, 5), ve(0.82, 8)], [false, false, true, true, true]);
        // parou de subir, e depois caiu
        assert_eq!([ve(0.82, 19), ve(0.82, 21), ve(0.83, 22), ve(0.82, 23), ve(0.82, 24)], [true, false, true, false, false]);
    }

    #[test]
    fn recado_do_iphone() {
        assert_eq!(ler_recado("83"), Some((0.83, false)));
        assert_eq!(ler_recado("Bateria: 100%\ncarregando"), Some((1.0, true)));
        assert_eq!(ler_recado("7\nSim"), Some((0.07, true)));
        assert_eq!(ler_recado("nada"), None);
        assert_eq!(ler_recado("983"), None);
    }

    #[test]
    fn vale_a_leitura_mais_nova_do_celular() {
        let c = |nome: &str, seg: u64| Carga { nome: nome.into(), de: De::Bluetooth(Tipo::Celular), nivel: 0.5, carregando: false, lida: Some(SystemTime::now() - Duration::from_secs(seg)) };
        let nb = Carga { nome: "Notebook".into(), de: De::Notebook, nivel: 1.0, carregando: true, lida: None };
        let v = juntar(vec![nb], vec![c("arquivo", 600), c("bluetooth", 20)]);
        assert_eq!(v.iter().map(|x| x.nome.as_str()).collect::<Vec<_>>(), ["Notebook", "bluetooth"]);
    }
}
