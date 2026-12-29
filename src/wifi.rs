//! Redes Wi-Fi: lista, conecta e desconecta, pelo serviço de Wi-Fi do próprio Windows.
//! A biblioteca é carregada na hora do uso: em computadores sem Wi-Fi ela pode nem existir.
use core::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::System::LibraryLoader::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rede {
    pub nome: String,
    /// De 0 a 100.
    pub sinal: u8,
    pub segura: bool,
    pub conectada: bool,
    /// O Windows já tem a senha guardada.
    pub conhecida: bool,
    /// Pede usuário e senha de uma empresa ou escola: isso fica com o Windows.
    pub empresa: bool,
    perfil: String,
    ssid: Vec<u8>,
    aut: i32,
    cifra: i32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Lista {
    #[default]
    Lendo,
    SemPlaca,
    /// O Windows só deixa ver as redes com a localização ligada.
    Negado,
    Redes(Vec<Rede>),
}

macro_rules! funcoes {
    ($($nome:ident = $orig:literal ( $($t:ty),* );)*) => {
        struct Funcoes { $($nome: unsafe extern "system" fn($($t),*) -> u32,)* }
        impl Funcoes {
            fn carregar() -> Option<Funcoes> {
                unsafe {
                    let d = LoadLibraryExW(w!("wlanapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                    Some(Funcoes {
                        $($nome: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn($($t),*) -> u32>(
                            GetProcAddress(d, s!($orig))?),)*
                    })
                }
            }
        }
    };
}
type Nada = *const c_void;
funcoes! {
    abrir = "WlanOpenHandle" (u32, Nada, *mut u32, *mut HANDLE);
    fechar = "WlanCloseHandle" (HANDLE, Nada);
    placas = "WlanEnumInterfaces" (HANDLE, Nada, *mut *mut WLAN_INTERFACE_INFO_LIST);
    redes = "WlanGetAvailableNetworkList" (HANDLE, *const GUID, u32, Nada, *mut *mut WLAN_AVAILABLE_NETWORK_LIST);
    procurar = "WlanScan" (HANDLE, *const GUID, Nada, Nada, Nada);
    conectar = "WlanConnect" (HANDLE, *const GUID, *const WLAN_CONNECTION_PARAMETERS, Nada);
    desconectar = "WlanDisconnect" (HANDLE, *const GUID, Nada);
    guardar = "WlanSetProfile" (HANDLE, *const GUID, u32, PCWSTR, PCWSTR, BOOL, Nada, *mut u32);
    esquecer = "WlanDeleteProfile" (HANDLE, *const GUID, PCWSTR, Nada);
    perguntar = "WlanQueryInterface" (HANDLE, *const GUID, WLAN_INTF_OPCODE, Nada, *mut u32, *mut *mut c_void, *mut i32);
    soltar = "WlanFreeMemory" (Nada);
}

pub struct Wifi {
    f: Funcoes,
    h: HANDLE,
    placa: GUID,
}

fn texto(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

impl Wifi {
    pub fn abrir() -> Option<Wifi> {
        let f = Funcoes::carregar()?;
        unsafe {
            let (mut v, mut h) = (0u32, HANDLE::default());
            if (f.abrir)(2, std::ptr::null(), &mut v, &mut h) != 0 {
                return None;
            }
            let mut p = std::ptr::null_mut();
            let mut placa = None;
            if (f.placas)(h, std::ptr::null(), &mut p) == 0 && !p.is_null() {
                if (*p).dwNumberOfItems > 0 {
                    placa = Some((*p).InterfaceInfo[0].InterfaceGuid);
                }
                (f.soltar)(p as *const _);
            }
            match placa {
                Some(placa) => Some(Wifi { f, h, placa }),
                None => {
                    (f.fechar)(h, std::ptr::null());
                    None
                }
            }
        }
    }

    pub fn procurar(&self) {
        unsafe {
            (self.f.procurar)(self.h, &self.placa, std::ptr::null(), std::ptr::null(), std::ptr::null());
        }
    }

    pub fn listar(&self) -> Lista {
        let mut v: Vec<Rede> = vec![];
        unsafe {
            let mut p = std::ptr::null_mut();
            let r = (self.f.redes)(self.h, &self.placa, 0, std::ptr::null(), &mut p);
            if r == ERROR_ACCESS_DENIED.0 {
                return Lista::Negado;
            }
            if r != 0 || p.is_null() {
                return Lista::Redes(v);
            }
            let itens = std::slice::from_raw_parts((*p).Network.as_ptr(), (*p).dwNumberOfItems as usize);
            for n in itens {
                let ssid = n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)].to_vec();
                if ssid.is_empty() {
                    continue; // rede escondida, sem nome para mostrar
                }
                let aut = n.dot11DefaultAuthAlgorithm.0;
                let nova = Rede {
                    nome: String::from_utf8_lossy(&ssid).to_string(),
                    sinal: n.wlanSignalQuality.min(100) as u8,
                    segura: n.bSecurityEnabled.as_bool(),
                    conectada: n.dwFlags & 1 != 0,
                    conhecida: n.dwFlags & 2 != 0,
                    // WPA, WPA2 e WPA3 de empresa
                    empresa: matches!(aut, 3 | 6 | 8 | 11),
                    perfil: texto(&n.strProfileName),
                    ssid,
                    aut,
                    cifra: n.dot11DefaultCipherAlgorithm.0,
                };
                // a mesma rede vem duas vezes quando há senha guardada
                match v.iter_mut().find(|r| r.ssid == nova.ssid) {
                    Some(r) => {
                        let sinal = r.sinal.max(nova.sinal);
                        if (nova.conectada, nova.conhecida) > (r.conectada, r.conhecida) {
                            *r = nova;
                        }
                        r.sinal = sinal;
                    }
                    None => v.push(nova),
                }
            }
            (self.f.soltar)(p as *const _);
        }
        v.sort_by_key(|r| (!r.conectada, !r.conhecida, std::cmp::Reverse(r.sinal / 10), r.nome.to_lowercase()));
        Lista::Redes(v)
    }

    pub fn desconectar(&self) {
        unsafe {
            (self.f.desconectar)(self.h, &self.placa, std::ptr::null());
        }
    }

    /// Nome da rede ligada agora, ou `None`.
    fn atual(&self) -> Option<Vec<u8>> {
        unsafe {
            let (mut n, mut p) = (0u32, std::ptr::null_mut());
            let q = wlan_intf_opcode_current_connection;
            if (self.f.perguntar)(self.h, &self.placa, q, std::ptr::null(), &mut n, &mut p, std::ptr::null_mut()) != 0 || p.is_null() {
                return None;
            }
            let c = &*(p as *const WLAN_CONNECTION_ATTRIBUTES);
            let s = c.wlanAssociationAttributes.dot11Ssid;
            let r = (c.isState == wlan_interface_state_connected).then(|| s.ucSSID[..(s.uSSIDLength as usize).min(32)].to_vec());
            (self.f.soltar)(p);
            r
        }
    }

    /// Conecta e espera o resultado. O erro já vem pronto para mostrar.
    pub fn conectar(&self, r: &Rede, senha: Option<&str>) -> std::result::Result<(), String> {
        let novo = senha.is_some() || !r.conhecida;
        let nome = if novo { r.nome.clone() } else { r.perfil.clone() };
        unsafe {
            if novo {
                let x = HSTRING::from(perfil_xml(r, senha));
                let mut motivo = 0u32;
                let mut guarda = |modo: u32| {
                    (self.f.guardar)(self.h, &self.placa, modo, PCWSTR(x.as_ptr()), PCWSTR::null(), BOOL(1), std::ptr::null(), &mut motivo)
                };
                // para todos os usuários, como o Windows faz; se não puder, só para este
                let mut e = guarda(0);
                if e == ERROR_ACCESS_DENIED.0 {
                    e = guarda(2);
                }
                if e != 0 {
                    crate::log!("wi-fi: o Windows recusou o perfil ({e}, motivo {motivo})");
                    return Err("Senha em formato inválido".into());
                }
            }
            let h = HSTRING::from(&nome);
            let c = WLAN_CONNECTION_PARAMETERS {
                wlanConnectionMode: wlan_connection_mode_profile,
                strProfile: PCWSTR(h.as_ptr()),
                dot11BssType: dot11_BSS_type_any,
                ..Default::default()
            };
            let e = (self.f.conectar)(self.h, &self.placa, &c, std::ptr::null());
            if e != 0 {
                crate::log!("wi-fi: não começou a conectar ({e})");
                return Err("Não deu para conectar".into());
            }
        }
        let ini = Instant::now();
        while ini.elapsed() < Duration::from_secs(16) {
            std::thread::sleep(Duration::from_millis(400));
            if self.atual().as_ref() == Some(&r.ssid) {
                return Ok(());
            }
            if ini.elapsed() > Duration::from_secs(3) && self.parada() {
                break;
            }
        }
        if novo {
            // uma senha errada não pode ficar guardada
            let h = HSTRING::from(&nome);
            unsafe {
                (self.f.esquecer)(self.h, &self.placa, PCWSTR(h.as_ptr()), std::ptr::null());
            }
        }
        Err(if r.segura { "Não conectou. Confira a senha." } else { "Não conectou. O sinal pode estar fraco." }.into())
    }

    /// A placa desistiu de conectar.
    fn parada(&self) -> bool {
        unsafe {
            let (mut n, mut p) = (0u32, std::ptr::null_mut());
            let q = wlan_intf_opcode_interface_state;
            if (self.f.perguntar)(self.h, &self.placa, q, std::ptr::null(), &mut n, &mut p, std::ptr::null_mut()) != 0 || p.is_null() {
                return false;
            }
            let e = *(p as *const i32);
            (self.f.soltar)(p);
            e == wlan_interface_state_disconnected.0
        }
    }
}

impl Drop for Wifi {
    fn drop(&mut self) {
        unsafe {
            (self.f.fechar)(self.h, std::ptr::null());
        }
    }
}

fn escapar(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&apos;".into(),
            c => c.to_string(),
        })
        .collect()
}

fn perfil_xml(r: &Rede, senha: Option<&str>) -> String {
    let hex: String = r.ssid.iter().map(|b| format!("{b:02X}")).collect();
    let aut = match r.aut {
        9 => "WPA3SAE",
        7 => "WPA2PSK",
        4 => "WPAPSK",
        10 => "OWE",
        _ => "open",
    };
    let cifra = match r.cifra {
        _ if aut == "open" => "none",
        2 => "TKIP",
        9 => "GCMP256",
        _ => "AES",
    };
    let chave = match senha {
        // uma chave de 64 dígitos hexadecimais já vem pronta; o resto é uma frase
        Some(s) if aut != "open" && aut != "OWE" => {
            let tipo = if s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()) { "networkKey" } else { "passPhrase" };
            format!("<sharedKey><keyType>{tipo}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", escapar(s))
        }
        _ => String::new(),
    };
    format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{n}</name>\
         <SSIDConfig><SSID><hex>{hex}</hex><name>{n}</name></SSID></SSIDConfig><connectionType>ESS</connectionType>\
         <connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{aut}</authentication>\
         <encryption>{cifra}</encryption><useOneX>false</useOneX></authEncryption>{chave}</security></MSM></WLANProfile>",
        n = escapar(&r.nome)
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn perfil_com_nome_e_senha_estranhos() {
        let r = Rede { nome: "Tom & Jerry <3".into(), ssid: b"Tom".to_vec(), aut: 7, cifra: 4, segura: true, ..Default::default() };
        let x = perfil_xml(&r, Some("a<b>&\"c"));
        assert!(x.contains("<name>Tom &amp; Jerry &lt;3</name>") && x.contains("<hex>546F6D</hex>"));
        assert!(x.contains("WPA2PSK") && x.contains("<keyMaterial>a&lt;b&gt;&amp;&quot;c</keyMaterial>"));
        let r = Rede { nome: "Praça".into(), ssid: b"P".to_vec(), aut: 1, ..Default::default() };
        assert!(perfil_xml(&r, None).contains("<authentication>open</authentication><encryption>none</encryption>"));
    }
}
