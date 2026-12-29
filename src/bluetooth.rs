//! Aparelhos Bluetooth pareados: quais são, quais estão ligados, e conectar ou soltar os de som.
use windows::core::*;
use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::{IPropertyValue, IReference};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::System::Com::*;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Tipo {
    #[default]
    Outro,
    Som,
    Celular,
    Computador,
    Mouse,
    Teclado,
    Joystick,
    Relogio,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Aparelho {
    pub nome: String,
    pub conectado: bool,
    pub tipo: Tipo,
    /// Dá para conectar e soltar por aqui (fones e caixas de som).
    pub liga: bool,
    /// O aparelho físico, para o Windows.
    pub grupo: GUID,
    /// O endereço dele, só os números: "41420A0B0C0D".
    pub endereco: String,
}

const LIGADO: &str = "System.Devices.Aep.IsConnected";
const GRUPO: &str = "System.Devices.Aep.ContainerId";
const ENDERECO: &str = "System.Devices.Aep.DeviceAddress";
const MAIOR: &str = "System.Devices.Aep.Bluetooth.Cod.Major";
const MENOR: &str = "System.Devices.Aep.Bluetooth.Cod.Minor";
const CARA: &str = "System.Devices.Aep.Bluetooth.Le.Appearance";

fn tipo(maior: u32, menor: u32, cara: u32) -> Tipo {
    match (maior, cara >> 6) {
        (1, _) => Tipo::Computador,
        (2, _) | (_, 1) => Tipo::Celular,
        (4, _) | (_, 0x25) => Tipo::Som,
        (7, _) | (_, 3) => Tipo::Relogio,
        // periféricos: os dois bits de cima dizem teclado e mouse; os de baixo, controle de jogo
        (5, _) if matches!(menor & 0xF, 1 | 2) => Tipo::Joystick,
        (5, _) if menor & 0x10 != 0 => Tipo::Teclado,
        (5, _) if menor & 0x20 != 0 => Tipo::Mouse,
        (_, 0xF) => match cara & 0x3F {
            1 => Tipo::Teclado,
            2 => Tipo::Mouse,
            3 | 4 => Tipo::Joystick,
            _ => Tipo::Outro,
        },
        _ => Tipo::Outro,
    }
}

/// Os aparelhos que o Windows já conhece. O filtro é o dele mesmo para os pareados, e isso importa: com um
/// filtro feito à mão, ele põe o rádio para procurar aparelhos novos por meio minuto a cada pergunta, o
/// que atrasa a resposta e atrapalha o som de um fone Bluetooth.
fn pareados() -> Result<Vec<DeviceInformation>> {
    let campos: windows_collections::IIterable<HSTRING> =
        [LIGADO, GRUPO, ENDERECO, MAIOR, MENOR, CARA].map(|s| HSTRING::from(s)).to_vec().into();
    let de = |filtro: Result<HSTRING>| -> Result<Vec<DeviceInformation>> {
        let l = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&filtro?, &campos)?.get()?;
        Ok(l.into_iter().collect())
    };
    let desde = std::time::Instant::now();
    let classicos = de(BluetoothDevice::GetDeviceSelectorFromPairingState(true));
    let le = de(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true));
    crate::registro::detalhar(|| format!("Bluetooth: lista em {} ms", desde.elapsed().as_millis()));
    match (classicos, le) {
        (Ok(mut a), Ok(b)) => {
            a.extend(b);
            Ok(a)
        }
        (Ok(v), Err(_)) | (Err(_), Ok(v)) => Ok(v),
        (Err(e), Err(_)) => Err(e),
    }
}

pub fn listar() -> Result<Vec<Aparelho>> {
    let achados = pareados()?;
    let saidas = saidas_por_grupo();
    let mut v: Vec<Aparelho> = vec![];
    for d in achados {
        let p = d.Properties()?;
        let valor = |k: &str| p.Lookup(&HSTRING::from(k)).ok();
        let numero = |k: &str| {
            let x = valor(k)?.cast::<IPropertyValue>().ok()?;
            x.GetUInt32().ok().or_else(|| x.GetUInt16().ok().map(|n| n as u32)).or_else(|| x.GetUInt8().ok().map(|n| n as u32))
        };
        let nome = d.Name()?.to_string();
        if nome.trim().is_empty() {
            continue;
        }
        let grupo = valor(GRUPO)
            .and_then(|x| x.cast::<IPropertyValue>().ok()?.GetGuid().ok())
            .unwrap_or_default();
        let endereco = valor(ENDERECO)
            .and_then(|x| x.cast::<IPropertyValue>().ok()?.GetString().ok())
            .map(|s| s.to_string().to_uppercase().replace(':', ""))
            .unwrap_or_default();
        // um fone tocando está ligado, diga a lista o que disser
        let conectado = valor(LIGADO).and_then(|x| x.cast::<IReference<bool>>().ok()?.Value().ok()).unwrap_or(false)
            || grupo != GUID::zeroed() && saidas.iter().any(|s| s.0 == grupo && s.1);
        let mut t = tipo(numero(MAIOR).unwrap_or(0), numero(MENOR).unwrap_or(0), numero(CARA).unwrap_or(0));
        let liga = grupo != GUID::zeroed() && saidas.iter().any(|s| s.0 == grupo);
        if liga && t == Tipo::Outro {
            t = Tipo::Som;
        }
        // aparelhos com Bluetooth clássico e LE aparecem duas vezes
        match v.iter_mut().find(|a| a.nome == nome && (a.grupo == grupo || grupo == GUID::zeroed())) {
            Some(a) => {
                a.conectado |= conectado;
                a.liga |= liga;
                if a.tipo == Tipo::Outro {
                    a.tipo = t;
                }
            }
            None => v.push(Aparelho { nome, conectado, tipo: t, liga, grupo, endereco }),
        }
    }
    v.sort_by_key(|a| (!a.conectado, !a.liga, a.nome.to_lowercase()));
    Ok(v)
}

/// Saídas de som de cada aparelho físico, mesmo as desligadas agora.
fn cada_saida(mut f: impl FnMut(&IMMDeviceEnumerator, &IMMDevice, GUID)) {
    unsafe {
        let Ok(l) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
        for lado in [eRender, eCapture] {
            let Ok(c) = l.EnumAudioEndpoints(lado, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0)) else { continue };
            for i in 0..c.GetCount().unwrap_or(0) {
                let Ok(d) = c.Item(i) else { continue };
                let g = d
                    .OpenPropertyStore(STGM_READ)
                    .and_then(|p| p.GetValue(&windows::Win32::Devices::FunctionDiscovery::PKEY_Device_ContainerId))
                    .ok()
                    .and_then(|v| crate::sistema::guid_da_propriedade(&v));
                if let Some(g) = g {
                    f(&l, &d, g);
                }
            }
        }
    }
}

/// O aparelho de cada saída, e se ela está ligada agora.
fn saidas_por_grupo() -> Vec<(GUID, bool)> {
    let mut v = vec![];
    cada_saida(|_, d, g| v.push((g, unsafe { d.GetState() } == Ok(DEVICE_STATE_ACTIVE))));
    v
}

/// Pede para um aparelho de som conectar ou soltar. É o mesmo pedido do botão do Windows.
pub fn ligar(a: &Aparelho, sim: bool) -> bool {
    let mut ok = false;
    cada_saida(|l, d, g| {
        if g != a.grupo {
            return;
        }
        let pedir = || -> Result<()> {
            unsafe {
                let t: IDeviceTopology = d.Activate(CLSCTX_ALL, None)?;
                let id = t.GetConnector(0)?.GetDeviceIdConnectedTo()?;
                let placa = l.GetDevice(PCWSTR(id.0));
                CoTaskMemFree(Some(id.0 as *const _));
                let k: IKsControl = placa?.Activate(CLSCTX_ALL, None)?;
                let qual = if sim { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
                let p = KSIDENTIFIER {
                    Anonymous: KSIDENTIFIER_0 {
                        Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: qual.0 as u32, Flags: KSPROPERTY_TYPE_GET },
                    },
                };
                let mut n = 0;
                k.KsProperty(&p, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut n)
            }
        };
        ok |= pedir().is_ok();
    });
    ok
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tipos_pela_classe() {
        assert_eq!(tipo(4, 1, 0), Tipo::Som);
        assert_eq!(tipo(5, 0x20, 0), Tipo::Mouse);
        assert_eq!(tipo(5, 0x10, 0), Tipo::Teclado);
        assert_eq!(tipo(5, 0x02, 0), Tipo::Joystick);
        assert_eq!(tipo(2, 3, 0), Tipo::Celular);
        assert_eq!(tipo(0, 0, 0x03C2), Tipo::Mouse);
        assert_eq!(tipo(0, 0, 0x0941), Tipo::Som);
    }
}
