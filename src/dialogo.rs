//! As janelas de Abrir e de Salvar dos outros programas, vistas de fora. Nada é colocado dentro deles:
//! a janela do Windows continua lá, invisível, e a de Arquivos do Cais fica no lugar. Quando a pessoa
//! escolhe, o caminho vai para o campo de nome da original, e é ela quem recebe o clique em Salvar.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::{EM_REPLACESEL, EM_SETSEL};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::janelas_abertas::classe;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Para {
    Abrir,
    Salvar,
    Pasta,
}

/// As partes de uma janela dessas.
#[derive(Clone, Copy, Debug)]
pub struct Dialogo {
    pub h: HWND,
    pub para: Para,
    nome: HWND,
    tipo: Option<HWND>,
    confirma: HWND,
    cancela: HWND,
}

const ESPERA: u32 = 700;

fn mandar(h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
    let mut r = 0usize;
    unsafe { (SendMessageTimeoutW(h, m, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, ESPERA, Some(&mut r)).0 != 0).then_some(r as isize) }
}

/// O texto de um campo ou de um botão de outro programa.
fn texto(h: HWND) -> String {
    let mut b = vec![0u16; 4096];
    let n = mandar(h, WM_GETTEXT, b.len(), b.as_mut_ptr() as isize).unwrap_or(0).clamp(0, 4095);
    String::from_utf16_lossy(&b[..n as usize])
}

fn filhas(h: HWND) -> Vec<HWND> {
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    let mut v = vec![];
    let _ = unsafe { EnumChildWindows(Some(h), Some(cada), LPARAM(&mut v as *mut _ as isize)) };
    v
}

fn numero(h: HWND) -> i32 {
    unsafe { GetDlgCtrlID(h) }
}

fn pai(h: HWND) -> HWND {
    unsafe { GetParent(h) }.unwrap_or_default()
}

/// Só as janelas comuns de Abrir e Salvar. Se o programa pôs coisas dele ali (qualidade, codificação),
/// não é com a gente: elas fariam falta.
pub fn reconhecer(h: HWND) -> Option<Dialogo> {
    if classe(h) != "#32770" || !unsafe { IsWindowVisible(h) }.as_bool() {
        return None;
    }
    let v: Vec<(HWND, String)> = filhas(h).into_iter().map(|f| (f, classe(f))).collect();
    // a lista de arquivos do Windows só existe nessas janelas
    if !v.iter().any(|f| f.1 == "DUIViewWndClassName") {
        return None;
    }
    let direta = |id: i32| unsafe { GetDlgItem(Some(h), id) }.ok().filter(|f| !f.is_invalid());
    let (confirma, cancela) = (direta(1)?, direta(2)?);
    let a_vista = |f: HWND| unsafe { IsWindowVisible(f) }.as_bool();
    let campos: Vec<HWND> = v.iter().filter(|f| f.1 == "Edit" && a_vista(f.0)).map(|f| f.0).collect();
    let listas: Vec<HWND> = v.iter().filter(|f| f.1 == "ComboBox" && a_vista(f.0)).map(|f| f.0).collect();
    let da_lista = |f: HWND| campos.iter().any(|c| pai(*c) == f);
    let (para, nome) = match campos.iter().find(|c| numero(**c) == 1001) {
        Some(n) => (Para::Salvar, *n),
        None => match campos.iter().find(|c| numero(**c) == 1152) {
            Some(n) => (Para::Pasta, *n),
            None => (Para::Abrir, *campos.iter().find(|c| numero(**c) == 1148 || classe(pai(pai(**c))) == "ComboBoxEx32")?),
        },
    };
    // a barra do endereço e a busca não contam
    let em_cima = |f: HWND| {
        let mut p = f;
        while !p.is_invalid() && p != h {
            if matches!(classe(p).as_str(), "WorkerW" | "ReBarWindow32" | "UniversalSearchBand" | "Address Band Root") {
                return true;
            }
            p = pai(p);
        }
        false
    };
    let tipos: Vec<HWND> = listas.iter().copied().filter(|l| !da_lista(*l) && !em_cima(*l)).collect();
    let estranhos = v.iter().filter(|f| a_vista(f.0)).any(|(f, c)| match c.as_str() {
        "#32770" => true,
        "Edit" => *f != nome && !em_cima(*f),
        "Button" => !matches!(numero(*f), 1 | 2 | 9 | 1038) && !em_cima(*f),
        _ => false,
    });
    if estranhos || tipos.len() > 1 {
        crate::registro::detalhar(|| format!("janela de {para:?} com coisas do programa: fica a do Windows"));
        return None;
    }
    Some(Dialogo { h, para, nome, tipo: tipos.first().copied(), confirma, cancela })
}

impl Dialogo {
    pub fn titulo(&self) -> String {
        let mut b = [0u16; 256];
        let n = unsafe { InternalGetWindowText(self.h, &mut b) }.max(0);
        String::from_utf16_lossy(&b[..n as usize])
    }

    pub fn nome(&self) -> String {
        texto(self.nome)
    }

    /// O que está escrito no botão, sem o "&" da letra sublinhada.
    pub fn botao(&self) -> String {
        texto(self.confirma).replace('&', "")
    }

    /// Os tipos de arquivo, e qual está escolhido.
    pub fn tipos(&self) -> (Vec<String>, usize) {
        let Some(t) = self.tipo else { return (vec![], 0) };
        let n = mandar(t, CB_GETCOUNT, 0, 0).unwrap_or(0).clamp(0, 200);
        let um = |i: isize| {
            let tam = mandar(t, CB_GETLBTEXTLEN, i as usize, 0).filter(|n| (0..4000).contains(n))?;
            let mut b = vec![0u16; tam as usize + 1];
            mandar(t, CB_GETLBTEXT, i as usize, b.as_mut_ptr() as isize)?;
            Some(String::from_utf16_lossy(&b[..tam as usize]))
        };
        ((0..n).filter_map(um).collect(), mandar(t, CB_GETCURSEL, 0, 0).unwrap_or(0).max(0) as usize)
    }

    pub fn mudar_tipo(&self, n: usize) {
        if let Some(t) = self.tipo {
            mandar(t, CB_SETCURSEL, n, 0);
            // o Windows só repara se a lista contar que mudou
            for aviso in [CBN_SELENDOK, CBN_SELCHANGE] {
                mandar(pai(t), WM_COMMAND, (aviso as usize) << 16 | (numero(t) as usize & 0xFFFF), t.0 as isize);
            }
        }
    }

    /// A pasta em que ela está. Só o que a barra do endereço conta: "Endereço: C:\Fotos".
    pub fn pasta(&self) -> Option<String> {
        filhas(self.h).into_iter().filter(|f| classe(*f) == "ToolbarWindow32").find_map(|f| {
            let t = texto(f);
            let p = t.split_once(": ").map_or(t.as_str(), |p| p.1).trim().to_string();
            (!p.is_empty() && classe(pai(f)) == "Breadcrumb Parent").then_some(p)
        })
    }

    pub fn escrever(&self, o_que: &str) {
        let t = HSTRING::from(o_que);
        // como quem digita: tudo marcado, e o texto novo por cima. Só trocar o texto do campo não basta,
        // porque a de Salvar guarda o nome à parte e não repara
        mandar(self.nome, EM_SETSEL, 0, -1);
        mandar(self.nome, EM_REPLACESEL, 1, t.as_ptr() as isize);
        let caixa = pai(self.nome);
        if classe(caixa) == "ComboBox" {
            mandar(pai(caixa), WM_COMMAND, (CBN_EDITCHANGE as usize) << 16 | (numero(caixa) as usize & 0xFFFF), caixa.0 as isize);
        }
    }

    pub fn confirmar(&self, o_que: &str) {
        self.escrever(o_que);
        // pode abrir uma pergunta e só voltar depois dela: não espera
        let _ = unsafe { PostMessageW(Some(self.confirma), BM_CLICK, WPARAM(0), LPARAM(0)) };
    }

    pub fn cancelar(&self) {
        let _ = unsafe { PostMessageW(Some(self.cancela), BM_CLICK, WPARAM(0), LPARAM(0)) };
    }

    pub fn existe(&self) -> bool {
        unsafe { IsWindow(Some(self.h)).as_bool() && IsWindowVisible(self.h).as_bool() }
    }

    /// Ela fez uma pergunta ("já existe, substituir?") e espera a resposta.
    pub fn perguntando(&self) -> bool {
        let p = unsafe { GetWindow(self.h, GW_ENABLEDPOPUP) }.unwrap_or_default();
        let mut dono = 0;
        unsafe { GetWindowThreadProcessId(p, Some(&mut dono)) };
        !p.is_invalid() && p != self.h && dono != std::process::id() && unsafe { IsWindowVisible(p) }.as_bool()
    }
}

/// Já há uma janela do Cais presa a esta?
pub fn substituida(h: HWND) -> bool {
    unsafe extern "system" fn cada(j: HWND, l: LPARAM) -> BOOL {
        let p = unsafe { &mut *(l.0 as *mut (HWND, bool)) };
        p.1 |= unsafe { GetWindow(j, GW_OWNER) }.unwrap_or_default() == p.0 && classe(j) == "CaisArquivos";
        (!p.1).into()
    }
    let mut p = (h, false);
    let _ = unsafe { EnumWindows(Some(cada), LPARAM(&mut p as *mut _ as isize)) };
    p.1
}

/// Some com a janela do Windows sem fechá-la, ou a traz de volta. `false` se ela é de um programa
/// aberto como administrador, em que ninguém de fora mexe.
pub fn esconder(h: HWND, sim: bool) -> bool {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let camada = WS_EX_LAYERED.0 as isize;
        if sim {
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | camada);
            SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA).is_ok()
        } else {
            let r = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA).is_ok();
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !camada);
            r
        }
    }
}

/// "Imagens (*.png;*.jpg)" vira [".png", ".jpg"]. Vazio: vale qualquer arquivo.
pub fn extensoes(tipo: &str) -> Vec<String> {
    let v: Vec<&str> = tipo.split(|c: char| matches!(c, ';' | '(' | ')' | ',' | ' ')).map(str::trim).filter(|p| p.starts_with("*.")).collect();
    if v.iter().any(|p| matches!(*p, "*.*" | "*.")) {
        return vec![];
    }
    v.iter().map(|p| p[1..].to_lowercase()).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tipos_de_arquivo() {
        assert_eq!(extensoes("Imagens (*.PNG;*.jpg)"), [".png", ".jpg"]);
        assert_eq!(extensoes("Fotos (*.tar.gz, *.zip)"), [".tar.gz", ".zip"]);
        assert!(extensoes("Todos os arquivos (*.*)").is_empty());
        assert!(extensoes("PNG Image").is_empty());
    }
}
