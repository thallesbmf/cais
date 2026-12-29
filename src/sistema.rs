//! O que a ilha mostra sobre o computador: hora, rede, bateria, cores, energia.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Texto guardado em uma propriedade do Windows (nome de um dispositivo, identidade de um app).
pub fn texto_da_propriedade(v: &windows::Win32::System::Com::StructuredStorage::PROPVARIANT) -> String {
    use windows::Win32::System::Variant::{VT_BSTR, VT_LPWSTR};
    unsafe {
        let d = &v.Anonymous.Anonymous;
        match d.vt {
            VT_LPWSTR if !d.Anonymous.pwszVal.is_null() => d.Anonymous.pwszVal.to_string().unwrap_or_default(),
            VT_BSTR => d.Anonymous.bstrVal.to_string(),
            _ => String::new(),
        }
    }
}

pub fn guid_da_propriedade(v: &windows::Win32::System::Com::StructuredStorage::PROPVARIANT) -> Option<GUID> {
    unsafe {
        let d = &v.Anonymous.Anonymous;
        (d.vt == windows::Win32::System::Variant::VT_CLSID && !d.Anonymous.puuid.is_null()).then(|| *d.Anonymous.puuid)
    }
}

fn ate_zero(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

pub fn agora() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}

/// Data no idioma do Windows, no formato pedido ("ddd d MMM").
pub fn data(t: Option<SYSTEMTIME>, formato: &str) -> String {
    let mut b = [0u16; 120];
    let f = HSTRING::from(formato);
    let t = t.unwrap_or_else(agora);
    unsafe {
        GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(&t), &f, Some(&mut b), PCWSTR::null());
    }
    ate_zero(&b)
}

/// Hora do jeito que está configurada no Windows (24 h, AM/PM ou texto próprio).
pub fn hora(segundos: bool) -> String {
    let mut b = [0u16; 80];
    let f = if segundos { TIME_FORMAT_FLAGS(0) } else { TIME_NOSECONDS };
    unsafe {
        GetTimeFormatEx(PCWSTR::null(), f, None, PCWSTR::null(), Some(&mut b));
    }
    ate_zero(&b)
}

/// 0 = domingo. O Windows conta a partir de segunda.
pub fn primeiro_dia_semana() -> u32 {
    let mut b = [0u16; 8];
    unsafe {
        GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut b));
    }
    (ate_zero(&b).trim().parse::<u32>().unwrap_or(6) + 1) % 7
}

pub fn dias_no_mes(ano: i32, mes: u32) -> u32 {
    match mes {
        4 | 6 | 9 | 11 => 30,
        2 if (ano % 4 == 0 && ano % 100 != 0) || ano % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// Dia da semana (0 = domingo).
pub fn dia_semana(ano: i32, mes: u32, dia: u32) -> u32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let a = if mes < 3 { ano - 1 } else { ano };
    ((a + a / 4 - a / 100 + a / 400 + t[(mes - 1) as usize] + dia as i32) % 7) as u32
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bateria {
    pub carga: f32,
    pub tomada: bool,
}

pub fn bateria() -> Option<Bateria> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    // 128 = sem bateria, 255 = não sabe
    if s.BatteryFlag & 128 != 0 || s.BatteryFlag == 255 || s.BatteryLifePercent == 255 {
        return None;
    }
    Some(Bateria { carga: s.BatteryLifePercent as f32 / 100.0, tomada: s.ACLineStatus == 1 })
}

const TEMA: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

fn ler_numero(chave: PCWSTR, nome: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            chave,
            nome,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut n),
        )
        .ok()
        .ok()?;
    }
    Some(v)
}

/// Cor de destaque escolhida no Windows, clareada se for escura demais para o fundo preto.
pub fn acento() -> u32 {
    let v = ler_numero(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")).unwrap_or(0xFFFF840A);
    let (r, g, b) = (v & 255, (v >> 8) & 255, (v >> 16) & 255);
    let c = (r << 16) | (g << 8) | b;
    let luz = 0.30 * r as f32 + 0.59 * g as f32 + 0.11 * b as f32;
    if luz < 95.0 {
        crate::grafico::entre(c, 0xFFFFFF, (95.0 - luz) / 160.0)
    } else {
        c
    }
}

pub fn modo_escuro() -> bool {
    ler_numero(TEMA, w!("AppsUseLightTheme")) == Some(0)
}

/// Tamanho do ponteiro do mouse escolhido na acessibilidade do Windows; o normal é 32.
pub fn ponteiro() -> u32 {
    ler_numero(w!("Control Panel\\Cursors"), w!("CursorBaseSize")).unwrap_or(32).clamp(32, 128)
}

/// "Efeitos de transparência", nas configurações do Windows.
pub fn transparencia() -> bool {
    ler_numero(TEMA, w!("EnableTransparency")) != Some(0)
}

pub fn definir_modo_escuro(sim: bool) {
    unsafe {
        let v: u32 = if sim { 0 } else { 1 };
        for nome in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, TEMA, nome, REG_DWORD.0, Some(&v as *const u32 as *const _), 4);
        }
        let mut r = 0usize;
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            Some(&mut r),
        );
    }
}

/// Abre um programa, uma pasta ou um endereço (ms-settings:...).
pub fn abrir(o_que: &str, args: &str) {
    let (a, b) = (HSTRING::from(o_que), HSTRING::from(args));
    unsafe {
        let r = ShellExecuteW(None, w!("open"), &a, &b, PCWSTR::null(), SW_SHOWNORMAL);
        if r.0 as isize <= 32 {
            crate::log!("não abriu {o_que}: {}", r.0 as isize);
        }
    }
}

/// O Windows pergunta antes, como sempre.
pub fn abrir_como_admin(exe: &str) {
    let e = HSTRING::from(exe);
    std::thread::spawn(move || unsafe {
        ShellExecuteW(None, w!("runas"), &e, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    });
}

pub fn mostrar_na_pasta(arquivo: &str) {
    if crate::arquivos::LIGADA.load(std::sync::atomic::Ordering::Relaxed) {
        let pasta = std::path::Path::new(arquivo).parent().map(|p| p.to_string_lossy().to_string());
        return crate::arquivos::outra_janela(pasta.as_deref(), Some(arquivo));
    }
    abrir("explorer.exe", &format!("/select,\"{arquivo}\""));
}

/// A tela de bloqueio do Windows. Nos testes, que rodam em uma máquina sem ninguém para destrancar, só
/// anota o pedido.
pub fn bloquear() {
    if std::env::var_os("CAIS_TESTE").is_some() {
        return crate::log!("aqui o Windows seria trancado");
    }
    unsafe {
        let _ = windows::Win32::System::Shutdown::LockWorkStation();
    }
}

/// Algum programa pediu para a tela não apagar: um vídeo, uma apresentação, uma chamada.
pub fn tela_em_uso() -> bool {
    use windows::Win32::System::Power::*;
    let mut v = 0u32;
    let r = unsafe { CallNtPowerInformation(SystemExecutionState, None, 0, Some(&mut v as *mut _ as *mut _), 4) };
    r.is_ok() && v & ES_DISPLAY_REQUIRED.0 != 0
}

pub fn suspender() {
    std::thread::spawn(|| unsafe {
        let _ = SetSuspendState(false, false, false);
    });
}

pub fn desligar(reiniciar: bool) {
    abrir("shutdown.exe", if reiniciar { "/r /t 0" } else { "/s /t 0" });
}

const EXECUTAR: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn inicia_com_windows() -> bool {
    let mut n = 0u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, EXECUTAR, w!("Cais"), RRF_RT_REG_SZ, None, None, Some(&mut n)).is_ok() && n > 2
    }
}

pub fn definir_inicio(sim: bool) {
    unsafe {
        if sim {
            let Ok(exe) = std::env::current_exe() else { return };
            let v = HSTRING::from(format!("\"{}\"", exe.display()));
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                EXECUTAR,
                w!("Cais"),
                REG_SZ.0,
                Some(v.as_ptr() as *const _),
                (v.len() as u32 + 1) * 2,
            );
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, EXECUTAR, w!("Cais"));
        }
    }
}

/// Há quanto tempo ninguém mexe no mouse nem no teclado.
pub fn sem_mexer() -> std::time::Duration {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        let _ = GetLastInputInfo(&mut i);
        std::time::Duration::from_millis(windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) as u64)
    }
}
