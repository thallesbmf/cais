//! Percebe quando o Claude está trabalhando neste PC, e o que ele está fazendo.
//!
//! Quem conta é o próprio Claude, em um recado de uma linha: pelo complemento do app dele (veja
//! `ponte`), ou no arquivo `claude.txt`, ao lado do Cais. Só de olhar não dá para saber: o app dele
//! conversa com a internet o tempo todo, trabalhando ou não.
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;

use crate::janela::VALE_O_RECADO;

/// O Claude trabalhando: o que ele está fazendo.
pub struct Obra {
    pub texto: String,
    /// Terminou. A ilha ainda mostra por uns segundos.
    pub fim: Option<Instant>,
}

/// Com que chave chegam o nome e o ícone do app do Claude.
pub const CHAVE: u32 = u32::MAX - 2;

/// A primeira linha do recado, no tamanho que cabe na ilha. Vazia, não há recado.
fn limpo(t: &str) -> Option<String> {
    let l = t.trim_start_matches('\u{feff}').lines().next()?;
    let l: String = l.chars().filter(|c| !c.is_control()).take(80).collect();
    let l = l.trim();
    (!l.is_empty()).then(|| l.to_string())
}

/// O processo mais antigo com este nome de arquivo.
fn com_nome(nome: &str) -> Option<u32> {
    let mut r: Option<u32> = None;
    unsafe {
        let f = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut tem = Process32FirstW(f, &mut p).is_ok();
        while tem {
            let n = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            if String::from_utf16_lossy(&p.szExeFile[..n]).eq_ignore_ascii_case(nome) {
                r = Some(r.map_or(p.th32ProcessID, |a| a.min(p.th32ProcessID)));
            }
            tem = Process32NextW(f, &mut p).is_ok();
        }
        let _ = CloseHandle(f);
    }
    r
}

pub struct Expediente {
    /// O que o complemento contou, e quando.
    contou: Option<(String, Instant)>,
    /// Onde fica o arquivo com o recado, de quando é o último que foi lido, e o que ele diz.
    arquivo: PathBuf,
    lido: Option<SystemTime>,
    recado: Option<String>,
    /// Até quando fingir que ele trabalha, para a pessoa ver como é.
    previa: Option<Instant>,
}

impl Expediente {
    pub fn novo() -> Expediente {
        let arquivo = std::env::current_exe().unwrap_or_default().with_file_name("claude.txt");
        Expediente { contou: None, arquivo, lido: None, recado: None, previa: None }
    }

    /// Mostra por uns segundos como fica.
    pub fn mostrar(&mut self) {
        self.previa = Some(Instant::now() + Duration::from_secs(7));
    }

    /// Chegou um recado do complemento. Vazio, o Claude terminou.
    pub fn recebeu(&mut self, texto: &str) {
        self.contou = limpo(texto).map(|t| (t, Instant::now()));
    }

    /// Uma vez por segundo: o que o Claude está fazendo neste PC, se estiver.
    pub fn conferir(&mut self) -> Option<String> {
        if self.previa.is_some_and(|t| t > Instant::now()) {
            return Some("É assim que ele avisa".into());
        }
        self.previa = None;
        self.contou.take_if(|(_, quando)| quando.elapsed() > VALE_O_RECADO);
        self.contou.as_ref().map(|c| c.0.clone()).or_else(|| self.no_arquivo())
    }

    fn no_arquivo(&mut self) -> Option<String> {
        let m = std::fs::metadata(&self.arquivo).ok()?;
        let quando = m.modified().ok()?;
        if quando.elapsed().unwrap_or_default() > VALE_O_RECADO || m.len() > 4096 {
            return None;
        }
        if self.lido != Some(quando) {
            // pode ainda estar sendo escrito: aí fica o de antes, e na próxima vez dá certo
            if let Ok(t) = std::fs::read_to_string(&self.arquivo) {
                (self.lido, self.recado) = (Some(quando), limpo(&t));
            }
        }
        self.recado.clone()
    }

    /// Um processo do app do Claude, para achar o ícone dele.
    pub fn app() -> Option<u32> {
        com_nome("claude.exe")
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn recado_de_uma_linha() {
        assert_eq!(limpo("\u{feff}Instalando o Cais 0.15.0\r\noutra linha"), Some("Instalando o Cais 0.15.0".into()));
        assert_eq!(limpo("  \t \nnada"), None);
        assert_eq!(limpo(""), None);
        assert_eq!(limpo(&"a".repeat(300)).unwrap().len(), 80);
    }

    #[test]
    fn o_complemento_vale_mais_que_o_arquivo() {
        let mut e = Expediente::novo();
        assert_eq!(e.conferir(), None);
        e.recebeu("Abrindo o navegador\n");
        assert_eq!(e.conferir().as_deref(), Some("Abrindo o navegador"));
        e.recebeu("");
        assert_eq!(e.conferir(), None);
    }
}
