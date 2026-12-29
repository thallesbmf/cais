//! As áreas de trabalho do Windows. Para saber quais existem, basta ler o registro. Trocar, criar e
//! fechar, ele só documenta pelos atalhos do teclado: Ctrl+Windows com as setas, D e F4. Há também um
//! gerente das áreas dentro do Explorer, sem documentação, que faz tudo isso sem sair do lugar e leva
//! uma janela de uma para a outra.
use core::ffi::c_void;
use std::collections::VecDeque;
use std::io::Write;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::janela::teclas;
use crate::janelas_abertas::escondida_pelo_sistema;
use crate::notas::do_registro;

const ONDE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

#[derive(Clone, Debug, PartialEq)]
pub struct Mesa {
    pub id: GUID,
    pub nome: String,
}

fn valor(chave: &str, nome: PCWSTR, tipo: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    unsafe {
        let k = HSTRING::from(chave);
        let mut n = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, &k, nome, tipo, None, None, Some(&mut n)).ok().ok()?;
        let mut b = vec![0u8; n as usize];
        RegGetValueW(HKEY_CURRENT_USER, &k, nome, tipo, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)).ok().ok()?;
        b.truncate(n as usize);
        Some(b)
    }
}

fn identidade(b: &[u8]) -> Option<GUID> {
    let b: &[u8; 16] = b.try_into().ok()?;
    Some(GUID {
        data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        data2: u16::from_le_bytes([b[4], b[5]]),
        data3: u16::from_le_bytes([b[6], b[7]]),
        data4: [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]],
    })
}

/// Todas, na ordem, e qual está na tela agora. Quem nunca criou nenhuma tem uma só.
pub fn listar() -> (Vec<Mesa>, usize) {
    let ids: Vec<GUID> = valor(ONDE, w!("VirtualDesktopIDs"), RRF_RT_REG_BINARY).unwrap_or_default().chunks_exact(16).filter_map(identidade).collect();
    let atual = valor(ONDE, w!("CurrentVirtualDesktop"), RRF_RT_REG_BINARY).and_then(|b| identidade(&b));
    let k = ids.iter().position(|i| Some(*i) == atual).unwrap_or(0);
    let nome = |(n, id): (usize, &GUID)| {
        let escolhido = valor(&format!("{ONDE}\\Desktops\\{{{id:?}}}"), w!("Name"), RRF_RT_REG_SZ).map(|b| {
            let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&u)
        });
        escolhido.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| format!("Área {}", n + 1))
    };
    let v: Vec<Mesa> = ids.iter().enumerate().map(|x| Mesa { id: *x.1, nome: nome(x) }).collect();
    if v.is_empty() { (vec![Mesa { id: GUID::zeroed(), nome: "Área 1".into() }], 0) } else { (v, k) }
}

/// As janelas que estão nas outras áreas, de cima para baixo, com o número da área de cada uma.
pub fn janelas_das_outras(mesas: &[Mesa], atual: usize) -> Vec<(usize, HWND)> {
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        let mut v = 0u32;
        unsafe {
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut u32 as *mut _, 4);
            if v == DWM_CLOAKED_SHELL && crate::apps::parece_de_app(h) {
                (*(l.0 as *mut Vec<HWND>)).push(h);
            }
        }
        true.into()
    }
    if mesas.len() < 2 {
        return vec![];
    }
    let mut v: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut v as *mut _ as isize));
        let Ok(m) = CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER) else { return vec![] };
        v.into_iter()
            .filter_map(|h| {
                let id = m.GetWindowDesktopId(h).ok()?;
                mesas.iter().position(|x| x.id == id).filter(|k| *k != atual).map(|k| (k, h))
            })
            .collect()
    }
}

/// Tira a vez de quem está na frente. Sem isto, quando a visão geral some, o Windows passa a vez para
/// uma janela desta área, e volta para cá para mostrá-la.
pub fn largar_a_vez() {
    unsafe {
        let _ = SetForegroundWindow(GetShellWindow());
    }
}

/// Anda este tanto de áreas para a direita; negativo, para a esquerda.
pub fn andar(passos: i32) {
    let seta = if passos > 0 { VK_RIGHT } else { VK_LEFT };
    for _ in 0..passos.abs() {
        teclas(&[VK_CONTROL, VK_LWIN, seta]);
    }
}

// ------------------------------------------------------------------ a porta sem documentação

/// O método de número `n` de um objeto que o Windows não documenta.
unsafe fn metodo<F: Copy>(o: &IUnknown, n: usize) -> F {
    unsafe {
        let tabela = *(o.as_raw() as *const *const usize);
        std::mem::transmute_copy(&*tabela.add(n))
    }
}

/// Recebe um objeto como o Windows devolve, por um ponteiro.
fn receber(pedir: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<IUnknown> {
    let mut p = std::ptr::null_mut();
    pedir(&mut p).ok()?;
    if p.is_null() { Err(E_POINTER.into()) } else { Ok(unsafe { IUnknown::from_raw(p) }) }
}

/// Quem não deu certo foi a janela: algumas não saem de onde estão. As áreas vão bem.
const NAO_VAI: HRESULT = HRESULT(0xA000_0001_u32 as i32);

type Devolve = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
type ComDois = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT;

/// O gerente das áreas, dentro do Explorer. É por ele que os trocadores de área falam com o Windows há
/// anos: só ele leva a janela de outro programa, e fecha uma área sem ir até ela.
struct Gerente {
    chefe: IUnknown,
    vistas: IUnknown,
    /// O Windows 11 24H2 pôs um método novo no meio da fila, e os seguintes andaram uma casa.
    depois: usize,
}

impl Gerente {
    fn novo() -> Result<Gerente> {
        const CASCA: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
        const CHEFE: GUID = GUID::from_u128(0xc5e0cdca_7b6e_41b2_9fc4_d93975cc467b);
        const CARA_DO_CHEFE: GUID = GUID::from_u128(0x53f5ca0b_158f_4124_900c_057158060b27);
        const VISTAS: GUID = GUID::from_u128(0x1841c6d7_4f9d_42c0_af41_8747538f10e5);
        let casca: IServiceProvider = unsafe { CoCreateInstance(&CASCA, None, CLSCTX_LOCAL_SERVER)? };
        let pedir = |servico: &GUID, cara: &GUID| receber(|p| unsafe { (Interface::vtable(&casca).QueryService)(casca.as_raw(), servico, cara, p) });
        let versao = do_registro(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber");
        let nova = versao.and_then(|v| v.parse::<u32>().ok()).is_none_or(|v| v >= 26100);
        Ok(Gerente { chefe: pedir(&CHEFE, &CARA_DO_CHEFE)?, vistas: pedir(&VISTAS, &VISTAS)?, depois: nova as usize })
    }

    fn area(&self, qual: GUID) -> Result<IUnknown> {
        const CARA: GUID = GUID::from_u128(0x3f07f4be_b107_441a_af0f_39d82529072c);
        type Id = unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT;
        let c = &self.chefe;
        let todas: IObjectArray = receber(|p| unsafe { metodo::<Devolve>(c, 7)(c.as_raw(), p) })?.cast()?;
        for i in 0..unsafe { todas.GetCount()? } {
            let a = receber(|p| unsafe { (Interface::vtable(&todas).GetAt)(todas.as_raw(), i, &CARA, p) })?;
            let mut id = GUID::zeroed();
            unsafe { metodo::<Id>(&a, 4)(a.as_raw(), &mut id).ok()? };
            if id == qual {
                return Ok(a);
            }
        }
        Err(E_BOUNDS.into())
    }

    fn levar(&self, h: HWND, area: &IUnknown) -> Result<()> {
        type Achar = unsafe extern "system" fn(*mut c_void, HWND, *mut *mut c_void) -> HRESULT;
        let vista = receber(|p| unsafe { metodo::<Achar>(&self.vistas, 6)(self.vistas.as_raw(), h, p) })?;
        unsafe { metodo::<ComDois>(&self.chefe, 4)(self.chefe.as_raw(), vista.as_raw(), area.as_raw()) }.ok()
    }

    fn criar(&self) -> Result<IUnknown> {
        receber(|p| unsafe { metodo::<Devolve>(&self.chefe, 10 + self.depois)(self.chefe.as_raw(), p) })
    }

    /// As janelas da que fecha vão para a que fica.
    fn fechar(&self, qual: &IUnknown, fica: &IUnknown) -> Result<()> {
        unsafe { metodo::<ComDois>(&self.chefe, 12 + self.depois)(self.chefe.as_raw(), qual.as_raw(), fica.as_raw()).ok() }
    }

    /// Faz o que uma linha pede. As áreas vêm pela identidade, e a janela, pelo número dela.
    fn atender(&self, linha: &str) -> Result<()> {
        // um Windows em que a ordem dos métodos mudou
        #[cfg(feature = "demo")]
        if std::env::var_os("CAIS_AJUDANTE_CAI").is_some() {
            unsafe { std::ptr::null_mut::<u8>().write_volatile(1) };
        }
        let id = |s: &str| u128::from_str_radix(s, 16).map(GUID::from_u128).map_err(|_| Error::from(E_INVALIDARG));
        let janela = |s: &str| s.parse::<isize>().map(|h| HWND(h as *mut _)).map_err(|_| Error::from(E_INVALIDARG));
        match linha.split_whitespace().collect::<Vec<_>>()[..] {
            ["criar"] => self.criar().map(|_| ()),
            ["fechar", qual, fica] => self.fechar(&self.area(id(qual)?)?, &self.area(id(fica)?)?),
            ["levar", h, area] => self.levar(janela(h)?, &self.area(id(area)?)?),
            // para uma área nova, que não fica se a janela não puder ir
            ["levar-para-nova", h, fica] => {
                let (h, fica) = (janela(h)?, self.area(id(fica)?)?);
                let nova = self.criar()?;
                self.levar(h, &nova).or_else(|_| self.fechar(&nova, &fica).and(Err(NAO_VAI.into())))
            }
            _ => Err(E_INVALIDARG.into()),
        }
    }
}

/// `cais.exe --areas`: atende um pedido por linha, até o Cais fechar a conversa. É um processo à parte
/// porque, se um Windows novo mudar de novo a ordem dos métodos, quem cai é ele, e o Cais segue pelos
/// atalhos. No primeiro pedido que não dá certo, ele sai com o número do erro.
pub fn ajudar() -> i32 {
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let r = Gerente::novo().and_then(|g| std::io::stdin().lines().map_while(std::result::Result::ok).try_for_each(|l| g.atender(&l)));
    r.map_or_else(|e| e.code().0, |_| 0)
}

/// O processo que atende os pedidos. Fica esperando enquanto a visão geral está aberta.
pub struct Ajudante {
    processo: HANDLE,
    fala: std::fs::File,
}

impl Ajudante {
    pub fn novo() -> Result<Ajudante> {
        let eu = std::env::current_exe().map_err(|_| Error::from(E_FAIL))?;
        let mut linha: Vec<u16> = format!("\"{}\" --areas\0", eu.display()).encode_utf16().collect();
        unsafe {
            let herda = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, bInheritHandle: true.into(), ..Default::default() };
            let (mut ouve, mut fala) = (HANDLE::default(), HANDLE::default());
            CreatePipe(&mut ouve, &mut fala, Some(&herda), 0)?;
            let fala = std::fs::File::from_raw_handle(fala.0);
            let _ = SetHandleInformation(HANDLE(fala.as_raw_handle()), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
            // sem a rodinha de espera no ponteiro
            let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, dwFlags: STARTF_FORCEOFFFEEDBACK | STARTF_USESTDHANDLES, hStdInput: ouve, ..Default::default() };
            let mut pi = PROCESS_INFORMATION::default();
            let r = CreateProcessW(None, Some(PWSTR(linha.as_mut_ptr())), None, None, true, PROCESS_CREATION_FLAGS(0), None, None, &si, &mut pi);
            let _ = CloseHandle(ouve);
            r?;
            let _ = CloseHandle(pi.hThread);
            Ok(Ajudante { processo: pi.hProcess, fala })
        }
    }

    fn pedir(&mut self, pedido: &str) -> Result<()> {
        writeln!(self.fala, "{pedido}").map_err(|_| Error::from(self.erro().unwrap_or(E_FAIL)))
    }

    /// Saiu, porque não conseguiu?
    fn erro(&self) -> Option<HRESULT> {
        let mut c = 0;
        let saiu = unsafe { WaitForSingleObject(self.processo, 0) == WAIT_OBJECT_0 && GetExitCodeProcess(self.processo, &mut c).is_ok() };
        saiu.then_some(HRESULT(c as i32))
    }
}

impl Drop for Ajudante {
    fn drop(&mut self) {
        unsafe {
            let _ = TerminateProcess(self.processo, 0);
            let _ = CloseHandle(self.processo);
        }
    }
}

// ------------------------------------------------------------------ uma coisa de cada vez

/// Está nesta área, e à vista só se ela for a da tela?
fn chegou(h: HWND, area: GUID, na_tela: bool) -> bool {
    let em = || unsafe { CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER)?.GetWindowDesktopId(h) };
    escondida_pelo_sistema(h) != na_tela && em().is_ok_and(|id| id == area)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Passo {
    /// Mais uma, no fim da fila, sem sair desta.
    Criar,
    /// As janelas dela passam para a vizinha.
    Fechar(GUID),
    /// Uma janela para esta área ou, sem nenhuma, para uma nova.
    Levar(HWND, Option<GUID>),
    // Sem o ajudante, cada um dos dois primeiros vira vários destes: pelos atalhos, o Windows só fecha a
    // área que está na tela, e quem cria uma vai para ela.
    Ir(GUID),
    Voltar,
    ApertarCriar,
    ApertarFechar(GUID),
    LevarParaUltima(HWND),
}

/// O ajudante já falhou neste Windows: daqui em diante, só os atalhos.
static SO_ATALHOS: AtomicBool = AtomicBool::new(false);

pub fn so_atalhos() -> bool {
    SO_ATALHOS.load(Ordering::Relaxed) || cfg!(feature = "demo") && std::env::var_os("CAIS_SO_ATALHOS").is_some()
}

/// Áreas de trabalho sendo criadas ou fechadas, e janelas indo de uma para a outra. O Windows leva um
/// instante em cada passo.
pub struct Mudanca {
    passos: VecDeque<Passo>,
    /// A área em que tudo começou.
    aqui: GUID,
    /// Quando o passo de agora foi pedido, e quantas áreas havia.
    pedido: Option<(Instant, usize)>,
    /// Quando o último passo terminou, e se ele pode ter trazido janelas para cá.
    acabou: Option<Instant>,
    chegando: bool,
}

impl Mudanca {
    pub fn nova() -> Mudanca {
        let (v, atual) = listar();
        Mudanca::daqui(v[atual].id)
    }

    fn daqui(aqui: GUID) -> Mudanca {
        Mudanca { passos: VecDeque::new(), aqui, pedido: None, acabou: None, chegando: false }
    }

    /// Cria uma área, sem sair desta.
    pub fn criar(&mut self) {
        self.passos.push_back(Passo::Criar);
    }

    pub fn fechar(&mut self, qual: GUID) {
        self.passos.push_back(Passo::Fechar(qual));
    }

    /// Leva uma janela para outra área ou, sem nenhuma, para uma nova.
    pub fn levar(&mut self, h: HWND, para: Option<GUID>) {
        self.passos.push_back(Passo::Levar(h, para));
    }

    /// Troca o próximo passo pelos que fazem a mesma coisa só com os atalhos.
    fn destrinchar(&mut self) {
        let v = match self.passos.front() {
            Some(Passo::Criar) => vec![Passo::ApertarCriar, Passo::Voltar],
            Some(Passo::Fechar(g)) => vec![Passo::Ir(*g), Passo::ApertarFechar(*g), Passo::Voltar],
            Some(Passo::Levar(h, None)) => vec![Passo::ApertarCriar, Passo::Voltar, Passo::LevarParaUltima(*h)],
            _ => return,
        };
        self.passos.pop_front();
        v.into_iter().rev().for_each(|p| self.passos.push_front(p));
    }

    /// Antes de existir a segunda área, o Windows não diz qual é a primeira.
    fn origem(&self, ids: &[GUID]) -> GUID {
        if self.aqui == GUID::zeroed() { ids.first().copied().unwrap_or_default() } else { self.aqui }
    }

    /// Este passo já aconteceu?
    fn feito(&self, p: Passo, ids: &[GUID], atual: usize) -> bool {
        // se a área sumiu, não há mais para onde ir
        let em = |g: GUID| ids.get(atual) == Some(&g) || !ids.contains(&g);
        let criou = self.pedido.is_some_and(|(_, n)| ids.len() > n);
        let na_ultima = |h: HWND| ids.last().is_some_and(|g| chegou(h, *g, ids.get(atual) == Some(g)));
        match p {
            Passo::Criar | Passo::ApertarCriar => criou,
            Passo::Fechar(g) | Passo::ApertarFechar(g) => !ids.contains(&g),
            Passo::Levar(h, Some(g)) => chegou(h, g, ids.get(atual) == Some(&g)),
            Passo::Levar(h, None) => criou && na_ultima(h),
            Passo::LevarParaUltima(h) => na_ultima(h),
            Passo::Ir(g) => em(g),
            Passo::Voltar => em(self.origem(ids)),
        }
    }

    fn pedir(&self, p: Passo, ids: &[GUID], atual: usize, ajudante: &mut Option<Ajudante>) -> Result<()> {
        let ir = |g: GUID| andar(ids.iter().position(|i| *i == g).unwrap_or(atual) as i32 - atual as i32);
        let n = |g: GUID| format!("{:032x}", g.to_u128());
        let ultima = || ids.last().copied().unwrap_or_default();
        let pedido = match p {
            Passo::Criar => "criar".into(),
            Passo::Fechar(g) => {
                // a vizinha da esquerda, como faz o Windows
                let k = ids.iter().position(|i| *i == g).unwrap_or(0);
                format!("fechar {} {}", n(g), n(ids.get(if k > 0 { k - 1 } else { 1 }).copied().unwrap_or_default()))
            }
            Passo::Levar(h, Some(g)) => format!("levar {} {}", h.0 as isize, n(g)),
            Passo::Levar(h, None) => format!("levar-para-nova {} {}", h.0 as isize, n(self.origem(ids))),
            Passo::LevarParaUltima(h) => format!("levar {} {}", h.0 as isize, n(ultima())),
            Passo::Ir(g) => return Ok(ir(g)),
            Passo::Voltar => return Ok(ir(self.origem(ids))),
            Passo::ApertarFechar(g) if ids.get(atual) != Some(&g) => return Err(E_BOUNDS.into()),
            Passo::ApertarFechar(_) => return Ok(teclas(&[VK_CONTROL, VK_LWIN, VK_F4])),
            Passo::ApertarCriar => return Ok(teclas(&[VK_CONTROL, VK_LWIN, VK_D])),
        };
        if ajudante.is_none() {
            *ajudante = Some(Ajudante::novo()?);
        }
        ajudante.as_mut().map_or(Ok(()), |a| a.pedir(&pedido))
    }

    /// Chamada muitas vezes por segundo. Devolve `true` quando acabou, tenha dado certo ou não.
    pub fn batida(&mut self, ajudante: &mut Option<Ajudante>) -> bool {
        let (v, atual) = listar();
        let ids: Vec<GUID> = v.iter().map(|m| m.id).collect();
        while let Some(p) = self.passos.front().copied().filter(|p| self.feito(*p, &ids, atual)) {
            if let Some((t, _)) = self.pedido.take() {
                crate::registro::detalhar(|| format!("áreas de trabalho: {p:?} em {} ms", t.elapsed().as_millis()));
            }
            self.passos.pop_front();
            self.chegando |= !matches!(p, Passo::Criar | Passo::Levar(..));
        }
        if self.pedido.is_none() && so_atalhos() {
            self.destrinchar();
        }
        let Some(p) = self.passos.front().copied() else {
            // depois de fechar uma área, o Windows ainda leva um instante para mostrar as janelas dela
            let espera = Duration::from_millis(if self.chegando { 90 } else { 0 });
            return self.acabou.get_or_insert_with(Instant::now).elapsed() >= espera;
        };
        self.acabou = None;
        // o ajudante pode ainda estar abrindo
        let limite = Duration::from_millis(if matches!(p, Passo::Ir(_) | Passo::Voltar | Passo::ApertarCriar | Passo::ApertarFechar(_)) { 1500 } else { 3000 });
        let erro = match self.pedido {
            None => {
                self.pedido = Some((Instant::now(), ids.len()));
                self.pedir(p, &ids, atual, ajudante).err()
            }
            Some((t, _)) if t.elapsed() > limite => Some(ERROR_TIMEOUT.into()),
            Some(_) => ajudante.as_ref().and_then(Ajudante::erro).map(Error::from),
        };
        if let Some(e) = erro {
            crate::log!("áreas de trabalho: {p:?} não deu: {e}");
            (self.pedido, *ajudante) = (None, None);
            match p {
                // ainda dá para tentar de outro jeito
                Passo::Criar | Passo::Fechar(_) | Passo::Levar(_, None) if e.code() != NAO_VAI => {
                    // se ele só demorou, da próxima vez vale chamar de novo
                    SO_ATALHOS.fetch_or(e.code() != ERROR_TIMEOUT.to_hresult(), Ordering::Relaxed);
                    self.destrinchar();
                }
                Passo::Ir(_) | Passo::ApertarCriar | Passo::ApertarFechar(_) => self.passos = [Passo::Voltar].into(),
                _ => _ = self.passos.pop_front(),
            }
        }
        false
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn um_passo_de_cada_vez() {
        let g = |n: u128| GUID::from_u128(n);
        let (todas, h) = ([g(1), g(2), g(3)], HWND::default());
        let mut m = Mudanca::daqui(g(1));
        m.fechar(g(3));
        assert!(!m.feito(m.passos[0], &todas, 0) && m.feito(m.passos[0], &todas[..2], 0));
        // sem o ajudante, um vira três
        m.destrinchar();
        assert_eq!(m.passos, [Passo::Ir(g(3)), Passo::ApertarFechar(g(3)), Passo::Voltar]);
        assert!(!m.feito(Passo::Ir(g(3)), &todas, 0) && m.feito(Passo::Ir(g(3)), &todas, 2));
        assert!(!m.feito(Passo::Voltar, &todas[..2], 1) && m.feito(Passo::Voltar, &todas[..2], 0));
        // nunca fecha a errada
        assert!(m.pedir(Passo::ApertarFechar(g(3)), &todas, 1, &mut None).is_err());
        // fechou a área em que estava: fica na vizinha
        assert!(m.feito(Passo::Voltar, &todas[1..], 0));
        // só conta como criada depois de pedida
        assert!(!m.feito(Passo::Criar, &todas, 2));
        m.pedido = Some((Instant::now(), 2));
        assert!(m.feito(Passo::Criar, &todas, 2) && !m.feito(Passo::Criar, &todas[..2], 1));
        let mut m = Mudanca::daqui(g(1));
        m.levar(h, Some(g(2)));
        m.destrinchar();
        assert_eq!(m.passos, [Passo::Levar(h, Some(g(2)))]);
        m.passos.clear();
        m.levar(h, None);
        m.criar();
        m.destrinchar();
        assert_eq!(m.passos, [Passo::ApertarCriar, Passo::Voltar, Passo::LevarParaUltima(h), Passo::Criar]);
        // antes de existir a segunda área, não se sabia qual era a primeira
        let z = Mudanca::daqui(GUID::zeroed());
        assert!(!z.feito(Passo::Voltar, &todas[..2], 1) && z.feito(Passo::Voltar, &todas[..2], 0));
    }

    #[test]
    fn identidade_como_o_registro_guarda() {
        let b = [0x78, 0x56, 0x34, 0x12, 0xBC, 0x9A, 0xF0, 0xDE, 1, 2, 3, 4, 5, 6, 7, 8];
        let g = identidade(&b).unwrap();
        assert_eq!(format!("{g:?}"), "12345678-9ABC-DEF0-0102-030405060708");
        assert_eq!(identidade(&b[..15]), None);
    }
}
