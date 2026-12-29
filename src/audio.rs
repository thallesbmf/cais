//! Volume e saídas de som.
use std::cell::{Cell, RefCell};
use windows::core::*;
use windows::Win32::Devices::FunctionDiscovery::{PKEY_DeviceInterface_FriendlyName, PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::janela::{AVISO_SAIDA_SOM, AVISO_SOM};

fn avisar(h: isize, m: u32) {
    unsafe {
        let _ = PostMessageW(Some(HWND(h as *mut _)), m, WPARAM(0), LPARAM(0));
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct OuveVolume(isize);
impl IAudioEndpointVolumeCallback_Impl for OuveVolume_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        avisar(self.0, AVISO_SOM);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct OuveSaidas(isize);
impl IMMNotificationClient_Impl for OuveSaidas_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        avisar(self.0, AVISO_SAIDA_SOM);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, f: EDataFlow, r: ERole, _: &PCWSTR) -> Result<()> {
        if f == eRender && r == eMultimedia {
            avisar(self.0, AVISO_SAIDA_SOM);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Saida {
    pub id: String,
    pub nome: String,
    /// A segunda linha, menor: a marca ou o tipo do aparelho.
    pub detalhe: String,
    pub atual: bool,
}

/// Tira o número que o Windows põe na frente para não repetir nomes ("3- Fone", "2 - Monitor").
fn sem_numero(s: &str) -> String {
    let t = s.trim();
    match t.split_once('-') {
        Some((n, r)) if !n.trim().is_empty() && n.trim().chars().all(|c| c.is_ascii_digit()) && !r.trim().is_empty() => {
            r.trim().to_string()
        }
        _ => t.to_string(),
    }
}

/// O Windows chama quase tudo de "Alto-falantes (Marca Tal)". O que ajuda a escolher é a marca;
/// já um monitor tem o nome dele na frente e a placa de vídeo entre parênteses.
fn nomear(tipo: &str, aparelho: &str) -> (String, String) {
    const COMUNS: [&str; 15] = [
        "alto-falante", "altifalante", "fone", "auscultador", "speaker", "headphone", "headset", "earphone", "digital", "linha", "line",
        "hands-free", "spdif", "s/pdif", "output",
    ];
    let (t, a) = (sem_numero(tipo), sem_numero(aparelho));
    if a.is_empty() || t == a {
        return (t, String::new());
    }
    let minusculo = t.to_lowercase();
    match t.is_empty() || COMUNS.iter().any(|c| minusculo.contains(c)) {
        true => (a, t),
        false => (t, a),
    }
}

/// Aparelhos com o mesmo nome: usa o nome do conector, se ele ajudar; se não, numera.
fn desempatar(r: &mut [Saida], conector: impl Fn(usize) -> Option<String>) {
    let mut feitas = vec![false; r.len()];
    for i in 0..r.len() {
        let grupo: Vec<usize> =
            (i..r.len()).filter(|j| !feitas[*j] && r[*j].nome == r[i].nome && r[*j].detalhe == r[i].detalhe).collect();
        grupo.iter().for_each(|j| feitas[*j] = true);
        if grupo.len() < 2 {
            continue;
        }
        let nomes: Vec<String> = grupo.iter().map(|j| conector(*j).unwrap_or_default()).collect();
        let servem = nomes.iter().enumerate().all(|(n, s)| !s.is_empty() && !nomes[..n].contains(s));
        for (n, j) in grupo.into_iter().enumerate() {
            let s = &mut r[j];
            match servem {
                true => (s.nome, s.detalhe) = (nomes[n].clone(), std::mem::take(&mut s.nome)),
                false => s.nome = format!("{} {}", s.nome, n + 1),
            }
        }
    }
}

/// O nome que a própria placa dá ao conector por onde o som sai.
fn conector(d: &IMMDevice) -> Option<String> {
    unsafe {
        let t: IDeviceTopology = d.Activate(CLSCTX_ALL, None).ok()?;
        let p: IPart = t.GetConnector(0).ok()?.GetConnectedTo().ok()?.cast().ok()?;
        let n = p.GetName().ok()?;
        let s = n.to_string().unwrap_or_default();
        CoTaskMemFree(Some(n.0 as *const _));
        (!s.trim().is_empty()).then(|| s.trim().to_string())
    }
}

pub struct Audio {
    lista: Option<IMMDeviceEnumerator>,
    vol: Option<IAudioEndpointVolume>,
    medidor: Option<IAudioMeterInformation>,
    ouve: IAudioEndpointVolumeCallback,
    _saidas: IMMNotificationClient,
    /// Para achar o som quando ele não passa pela saída padrão.
    outros: RefCell<Vec<IAudioMeterInformation>>,
    fonte: Cell<usize>,
    calado: Cell<u32>,
    contou: Cell<bool>,
}

impl Audio {
    pub fn novo(central: HWND) -> Audio {
        let h = central.0 as isize;
        let ouve: IAudioEndpointVolumeCallback = OuveVolume(h).into();
        let saidas: IMMNotificationClient = OuveSaidas(h).into();
        let lista: Option<IMMDeviceEnumerator> =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        if let Some(l) = &lista {
            unsafe {
                let _ = l.RegisterEndpointNotificationCallback(&saidas);
            }
        }
        let mut a = Audio {
            lista,
            vol: None,
            medidor: None,
            ouve,
            _saidas: saidas,
            outros: RefCell::default(),
            fonte: Cell::new(0),
            calado: Cell::new(0),
            contou: Cell::new(false),
        };
        a.religar();
        a
    }

    /// Volta a apontar para a saída padrão (ao ligar um fone, por exemplo).
    pub fn religar(&mut self) {
        unsafe {
            if let Some(v) = self.vol.take() {
                let _ = v.UnregisterControlChangeNotify(&self.ouve);
            }
            self.medidor = None;
            self.outros.borrow_mut().clear();
            self.calado.set(0);
            let Some(l) = &self.lista else { return };
            let Ok(d) = l.GetDefaultAudioEndpoint(eRender, eMultimedia) else { return };
            self.vol = d.Activate(CLSCTX_ALL, None).ok();
            self.medidor = d.Activate(CLSCTX_ALL, None).ok();
            if let Some(v) = &self.vol {
                let _ = v.RegisterControlChangeNotify(&self.ouve);
            }
        }
    }

    pub fn nivel(&self) -> Option<(f32, bool)> {
        let v = self.vol.as_ref()?;
        unsafe { Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool())) }
    }

    pub fn definir(&self, n: f32) {
        if let Some(v) = &self.vol {
            unsafe {
                let _ = v.SetMasterVolumeLevelScalar(n.clamp(0.0, 1.0), std::ptr::null());
                if n > 0.0 {
                    let _ = v.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn calar(&self, sim: bool) {
        if let Some(v) = &self.vol {
            unsafe {
                let _ = v.SetMute(sim, std::ptr::null());
            }
        }
    }

    /// Força do som neste instante, de 0 a 1. Se a saída padrão está muda há meio segundo, procura
    /// nas outras: tocadores e mesas de som virtuais costumam usar a deles. Chamada 20 vezes por
    /// segundo, só com música tocando.
    pub fn pico(&self) -> f32 {
        const SOM: f32 = 0.0006;
        let ler = |m: &IAudioMeterInformation| unsafe { m.GetPeakValue().unwrap_or(0.0) };
        let p = self.medidor.as_ref().map(ler).unwrap_or(0.0);
        if p > SOM {
            self.calado.set(0);
            return p;
        }
        let n = self.calado.get().wrapping_add(1);
        self.calado.set(n);
        if n < 10 {
            return p;
        }
        let mut outros = self.outros.borrow_mut();
        if outros.is_empty() && n % 200 == 10 {
            *outros = self.ativas().iter().filter_map(|d| unsafe { d.Activate(CLSCTX_ALL, None).ok() }).collect();
        }
        if let Some(q) = outros.get(self.fonte.get()).map(ler).filter(|q| *q > SOM) {
            return q;
        }
        if n % 10 == 0 {
            let maior = outros.iter().map(ler).enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, q)) = maior.filter(|m| m.1 > SOM) {
                self.fonte.set(i);
                return q;
            }
        }
        0.0
    }

    fn ativas(&self) -> Vec<IMMDevice> {
        let Some(l) = &self.lista else { return vec![] };
        unsafe {
            let Ok(c) = l.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return vec![] };
            (0..c.GetCount().unwrap_or(0)).filter_map(|i| c.Item(i).ok()).collect()
        }
    }

    pub fn saidas(&self) -> Vec<Saida> {
        let Some(l) = &self.lista else { return vec![] };
        let id = |d: &IMMDevice| unsafe {
            d.GetId().ok().map(|p| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            })
        };
        let atual = unsafe { l.GetDefaultAudioEndpoint(eRender, eMultimedia) }.ok().and_then(|d| id(&d));
        let (mut r, mut placas) = (vec![], vec![]);
        for d in self.ativas() {
            let Some(id) = id(&d) else { continue };
            let p = unsafe { d.OpenPropertyStore(STGM_READ) }.ok();
            let texto = |k: &PROPERTYKEY| {
                p.as_ref()
                    .and_then(|p| unsafe { p.GetValue(k) }.ok())
                    .map(|v| crate::sistema::texto_da_propriedade(&v))
                    .unwrap_or_default()
            };
            let inteiro = texto(&PKEY_Device_FriendlyName);
            let (mut tipo, mut aparelho) = (texto(&PKEY_Device_DeviceDesc), texto(&PKEY_DeviceInterface_FriendlyName));
            if tipo.is_empty() || aparelho.is_empty() {
                (tipo, aparelho) = match inteiro.strip_suffix(')').and_then(|s| s.split_once(" (")) {
                    Some((a, b)) => (a.into(), b.into()),
                    None => (inteiro.clone(), String::new()),
                };
            }
            let (mut nome, detalhe) = nomear(&tipo, &aparelho);
            if nome.is_empty() {
                nome = "Saída de som".into();
            }
            if !self.contou.get() {
                crate::log!("saída de som: {inteiro} | {tipo} | {aparelho} | {:?} | {id}", conector(&d));
            }
            r.push(Saida { atual: Some(&id) == atual.as_ref(), id, nome, detalhe });
            placas.push(d);
        }
        self.contou.set(true);
        desempatar(&mut r, |i| conector(&placas[i]));
        r
    }

    /// Troca a saída padrão. O Windows não documenta essa chamada, mas é a que os
    /// trocadores de som usam há anos; se um dia ela sumir, nada acontece.
    pub fn usar(&self, id: &str) {
        const CLASSE: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
        const POLITICA: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
        type Definir = unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, ERole) -> HRESULT;
        unsafe {
            let Ok(u) = CoCreateInstance::<_, IUnknown>(&CLASSE, None, CLSCTX_ALL) else { return };
            let mut p = std::ptr::null_mut();
            if u.query(&POLITICA, &mut p).is_err() || p.is_null() {
                return;
            }
            let dono = IUnknown::from_raw(p);
            let tabela = *(p as *const *const usize);
            let f: Definir = std::mem::transmute(*tabela.add(13));
            let id = HSTRING::from(id);
            for papel in [eConsole, eMultimedia, eCommunications] {
                let _ = f(p, PCWSTR(id.as_ptr()), papel);
            }
            drop(dono);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_que_ajudam_a_escolher() {
        let n = |a: &str, b: &str| nomear(a, b).0;
        assert_eq!(n("Alto-falantes", "GS512 usb speaker"), "GS512 usb speaker");
        assert_eq!(n("2 - 24G2W1G4", "AMD High Definition Audio Device"), "24G2W1G4");
        assert_eq!(n("Fone de ouvido do headset", "3- Wireless Controller"), "Wireless Controller");
        assert_eq!(n("Voicemeeter Input", "VB-Audio Voicemeeter VAIO"), "Voicemeeter Input");
        assert_eq!(n("Alto-falantes", ""), "Alto-falantes");
    }

    #[test]
    fn repetidos_ganham_nome_ou_numero() {
        let s = |n: &str| Saida { id: String::new(), nome: n.into(), detalhe: "Alto-falantes".into(), atual: false };
        let mut r = vec![s("VAIO"), s("Fone"), s("VAIO"), s("VAIO")];
        desempatar(&mut r, |_| Some("Alto-falantes".into()));
        assert_eq!(r.iter().map(|s| s.nome.as_str()).collect::<Vec<_>>(), ["VAIO 1", "Fone", "VAIO 2", "VAIO 3"]);
        let mut r = vec![s("VAIO"), s("VAIO")];
        desempatar(&mut r, |i| Some(format!("Entrada {i}")));
        assert_eq!((r[1].nome.as_str(), r[1].detalhe.as_str()), ("Entrada 1", "VAIO"));
    }
}
