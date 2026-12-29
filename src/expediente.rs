//! Percebe quando o app do Claude está trabalhando neste PC. Só olha o que o Gerenciador de Tarefas
//! também mostra dele: quanto leu, escreveu e ocupou do processador. O que ele lê ou escreve, não.
use core::ffi::c_void;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;

use crate::registro;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(h: HANDLE, o_que: i32, dados: *mut c_void, tam: u32, volta: *mut u32) -> i32;
}

/// Que parte do app é este processo, pela linha de comando com que ele foi aberto.
fn papel(linha: &str) -> &str {
    let valor = |nome: &str| linha.split(nome).nth(1).map(|r| r.split([' ', '"']).next().unwrap_or(""));
    match valor("--utility-sub-type=").or_else(|| valor("--type=")) {
        Some(t) => t.rsplit('.').next().unwrap_or(t),
        None => "principal",
    }
}

/// O que um processo já fez desde que abriu.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Conta {
    ler: u64,
    escrever: u64,
    outras: u64,
    bytes: u64,
    /// Em décimos de microssegundo.
    cpu: u64,
}

impl Conta {
    fn desde(self, a: Conta) -> Conta {
        Conta {
            ler: self.ler.saturating_sub(a.ler),
            escrever: self.escrever.saturating_sub(a.escrever),
            outras: self.outras.saturating_sub(a.outras),
            bytes: self.bytes.saturating_sub(a.bytes),
            cpu: self.cpu.saturating_sub(a.cpu),
        }
    }
}

struct Processo {
    pid: u32,
    h: HANDLE,
    papel: String,
    antes: Conta,
}

impl Drop for Processo {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.h);
        }
    }
}

impl Processo {
    fn abrir(pid: u32) -> Option<Processo> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            // a resposta é um cabeçalho com o tamanho e o endereço do texto, que vem logo depois
            let mut b = vec![0u64; 1024];
            let r = NtQueryInformationProcess(h, 60, b.as_mut_ptr().cast(), (b.len() * 8) as u32, std::ptr::null_mut());
            let linha = if r >= 0 {
                let t = &*(b.as_ptr() as *const UNICODE_STRING);
                String::from_utf16_lossy(std::slice::from_raw_parts(t.Buffer.0, t.Length as usize / 2))
            } else {
                String::new()
            };
            let mut p = Processo { pid, h, papel: papel(&linha).into(), antes: Conta::default() };
            p.antes = p.conta()?;
            Some(p)
        }
    }

    fn conta(&self) -> Option<Conta> {
        let (mut c, mut t) = (IO_COUNTERS::default(), [FILETIME::default(); 4]);
        let [nasceu, morreu, nucleo, usuario] = &mut t;
        unsafe {
            GetProcessIoCounters(self.h, &mut c).ok()?;
            GetProcessTimes(self.h, nasceu, morreu, nucleo, usuario).ok()?;
        }
        if morreu.dwHighDateTime != 0 {
            return None;
        }
        let soma = |t: &FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        Some(Conta {
            ler: c.ReadOperationCount,
            escrever: c.WriteOperationCount,
            outras: c.OtherOperationCount,
            bytes: c.ReadTransferCount + c.WriteTransferCount + c.OtherTransferCount,
            cpu: soma(nucleo) + soma(usuario),
        })
    }
}

/// Os processos com este nome de arquivo.
fn com_nome(nome: &str) -> Vec<u32> {
    let mut r = vec![];
    unsafe {
        let Ok(f) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return r };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut tem = Process32FirstW(f, &mut p).is_ok();
        while tem {
            let n = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            if String::from_utf16_lossy(&p.szExeFile[..n]).eq_ignore_ascii_case(nome) {
                r.push(p.th32ProcessID);
            }
            tem = Process32NextW(f, &mut p).is_ok();
        }
        let _ = CloseHandle(f);
    }
    r
}

pub struct Expediente {
    processos: Vec<Processo>,
    revisto: Option<Instant>,
}

impl Expediente {
    pub fn novo() -> Expediente {
        Expediente { processos: vec![], revisto: None }
    }

    /// Uma vez a cada dois segundos. Por enquanto só anota no diário detalhado, em números.
    pub fn medir(&mut self) {
        if !registro::detalhado() {
            return;
        }
        if self.revisto.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            self.revisto = Some(Instant::now());
            let v = com_nome("claude.exe");
            self.processos.retain(|p| v.contains(&p.pid));
            for pid in v {
                if !self.processos.iter().any(|p| p.pid == pid) {
                    self.processos.extend(Processo::abrir(pid));
                }
            }
        }
        let mut linha = String::new();
        for p in &mut self.processos {
            let Some(c) = p.conta() else { continue };
            let d = c.desde(p.antes);
            p.antes = c;
            let ms = d.cpu / 10_000;
            if d.ler + d.escrever + d.outras >= 8 || ms >= 30 {
                linha += &format!(" | {} {}+{}+{} {} KB {ms} ms", p.papel, d.ler, d.escrever, d.outras, d.bytes / 1024);
            }
        }
        if !linha.is_empty() {
            registro::detalhar(|| format!("claude{linha}"));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn papel_de_cada_processo() {
        let exe = r#""C:\Program Files\WindowsApps\Claude_1.0_x64__abc\app\claude.exe""#;
        assert_eq!(papel(exe), "principal");
        assert_eq!(papel(&format!("{exe} --type=renderer --user-data-dir=\"C:\\x\"")), "renderer");
        assert_eq!(papel(&format!("{exe} --type=utility --utility-sub-type=network.mojom.NetworkService --lang=pt-BR")), "NetworkService");
        assert_eq!(papel(&format!("{exe} --type=utility --utility-sub-type=node.mojom.NodeService")), "NodeService");
    }

    #[test]
    fn mede_o_proprio_processo() {
        let p = Processo::abrir(std::process::id()).unwrap();
        assert_eq!(p.papel, "principal");
        assert_eq!(p.conta().unwrap().desde(p.antes).cpu, p.conta().unwrap().cpu - p.antes.cpu);
        assert!(com_nome("nao-existe.exe").is_empty());
    }
}
