//! Volume, saídas de som e volume por programa.
use windows::core::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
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
    pub atual: bool,
}

pub struct Audio {
    lista: Option<IMMDeviceEnumerator>,
    vol: Option<IAudioEndpointVolume>,
    medidor: Option<IAudioMeterInformation>,
    ouve: IAudioEndpointVolumeCallback,
    _saidas: IMMNotificationClient,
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
        let mut a = Audio { lista, vol: None, medidor: None, ouve, _saidas: saidas };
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

    /// Força do som neste instante, de 0 a 1.
    pub fn pico(&self) -> f32 {
        self.medidor.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0)
    }

    pub fn saidas(&self) -> Vec<Saida> {
        let mut r = vec![];
        let Some(l) = &self.lista else { return r };
        unsafe {
            let id = |d: &IMMDevice| {
                d.GetId().ok().map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
            };
            let atual = l.GetDefaultAudioEndpoint(eRender, eMultimedia).ok().and_then(|d| id(&d));
            let Ok(c) = l.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return r };
            for i in 0..c.GetCount().unwrap_or(0) {
                let Ok(d) = c.Item(i) else { continue };
                let Some(id) = id(&d) else { continue };
                let nome = d
                    .OpenPropertyStore(STGM_READ)
                    .and_then(|p| p.GetValue(&PKEY_Device_FriendlyName))
                    .map(|v| crate::sistema::texto_da_propriedade(&v))
                    .ok()
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "Saída de som".into());
                r.push(Saida { atual: Some(&id) == atual.as_ref(), id, nome });
            }
        }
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
