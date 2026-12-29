//! Campo de texto de uma linha, com cursor, seleção e área de transferência.
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Default)]
pub struct Campo {
    pub letras: Vec<char>,
    pub cursor: usize,
    /// Onde a seleção começou; vai daqui até o cursor.
    pub ancora: usize,
    /// Mostra pontos no lugar das letras.
    pub oculto: bool,
}

/// O que uma tecla pediu para quem cuida do campo.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pedido {
    Nada,
    Mudou,
    Enviar,
    Sair,
    Outra(VIRTUAL_KEY),
}

impl Campo {
    pub fn texto(&self) -> String {
        self.letras.iter().collect()
    }

    pub fn limpar(&mut self) {
        // senhas não ficam esquecidas na memória
        self.letras.iter_mut().for_each(|c| *c = '\0');
        self.letras.clear();
        (self.cursor, self.ancora) = (0, 0);
    }

    pub fn selecao(&self) -> (usize, usize) {
        (self.cursor.min(self.ancora), self.cursor.max(self.ancora))
    }

    /// Como o texto aparece na tela, até a posição dada.
    pub fn visto(&self, ate: usize) -> String {
        match self.oculto {
            true => "•".repeat(ate),
            false => self.letras[..ate].iter().collect(),
        }
    }

    fn trocar(&mut self, novo: impl Iterator<Item = char>) {
        let (a, b) = self.selecao();
        let v: Vec<char> = novo.filter(|c| !c.is_control()).take(2000).collect();
        self.cursor = a + v.len();
        self.ancora = self.cursor;
        self.letras.splice(a..b, v);
    }

    /// Põe um texto qualquer na área de transferência.
    pub fn copiar(&self, s: &str) {
        copiar(s);
    }

    pub fn letra(&mut self, c: char) -> Pedido {
        if c.is_control() {
            return Pedido::Nada;
        }
        self.trocar(std::iter::once(c));
        Pedido::Mudou
    }

    fn mover(&mut self, para: usize, segura: bool) -> Pedido {
        self.cursor = para.min(self.letras.len());
        if !segura {
            self.ancora = self.cursor;
        }
        Pedido::Mudou
    }

    /// Fim da palavra vizinha, para Ctrl com setas ou com Backspace.
    fn palavra(&self, para_tras: bool) -> usize {
        let l = |i: usize| self.letras[i].is_alphanumeric();
        let mut i = self.cursor;
        if para_tras {
            while i > 0 && !l(i - 1) {
                i -= 1;
            }
            while i > 0 && l(i - 1) {
                i -= 1;
            }
        } else {
            while i < self.letras.len() && !l(i) {
                i += 1;
            }
            while i < self.letras.len() && l(i) {
                i += 1;
            }
        }
        i
    }

    pub fn tecla(&mut self, k: VIRTUAL_KEY) -> Pedido {
        let baixa = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (ctrl, shift) = (baixa(VK_CONTROL) && !baixa(VK_MENU), baixa(VK_SHIFT));
        let (a, b) = self.selecao();
        match k {
            VK_RETURN => Pedido::Enviar,
            VK_ESCAPE => Pedido::Sair,
            VK_LEFT if !shift && a != b => self.mover(a, false),
            VK_RIGHT if !shift && a != b => self.mover(b, false),
            VK_LEFT => self.mover(if ctrl { self.palavra(true) } else { self.cursor.saturating_sub(1) }, shift),
            VK_RIGHT => self.mover(if ctrl { self.palavra(false) } else { self.cursor + 1 }, shift),
            VK_HOME => self.mover(0, shift),
            VK_END => self.mover(self.letras.len(), shift),
            VK_BACK | VK_DELETE => {
                if a == b {
                    self.ancora = match (k == VK_BACK, ctrl) {
                        (true, true) => self.palavra(true),
                        (true, false) => self.cursor.saturating_sub(1),
                        (false, true) => self.palavra(false),
                        (false, false) => (self.cursor + 1).min(self.letras.len()),
                    };
                }
                self.trocar(std::iter::empty());
                Pedido::Mudou
            }
            VK_A if ctrl => {
                (self.ancora, self.cursor) = (0, self.letras.len());
                Pedido::Mudou
            }
            VK_V if ctrl => {
                self.trocar(colar().chars());
                Pedido::Mudou
            }
            VK_C | VK_X if ctrl && a != b && !self.oculto => {
                copiar(&self.letras[a..b].iter().collect::<String>());
                if k == VK_X {
                    self.trocar(std::iter::empty());
                }
                Pedido::Mudou
            }
            _ => Pedido::Outra(k),
        }
    }
}

const TEXTO: u32 = 13; // CF_UNICODETEXT

/// A primeira linha do texto copiado.
pub fn colar() -> String {
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let r = GetClipboardData(TEXTO).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let max = GlobalSize(g) / 2;
            let n = (0..max).take_while(|i| *p.add(*i) != 0).count().min(4096);
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        });
        let _ = CloseClipboard();
        r.unwrap_or_default().lines().next().unwrap_or("").to_string()
    }
}

/// Põe um texto na área de transferência.
pub fn copiar(s: &str) {
    let u: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, u.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(u.as_ptr(), p, u.len());
                let _ = GlobalUnlock(g);
                let _ = SetClipboardData(TEXTO, Some(HANDLE(g.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn escrever_apagar_e_selecionar() {
        let mut c = Campo::default();
        "olá mundo".chars().for_each(|l| _ = c.letra(l));
        assert_eq!((c.texto().as_str(), c.cursor), ("olá mundo", 9));
        assert_eq!(c.palavra(true), 4);
        c.tecla(VK_BACK);
        assert_eq!(c.texto(), "olá mund");
        (c.ancora, c.cursor) = (0, 3);
        c.letra('E');
        assert_eq!((c.texto().as_str(), c.cursor), ("E mund", 1));
        c.tecla(VK_DELETE);
        assert_eq!(c.texto(), "Emund");
        c.oculto = true;
        assert_eq!(c.visto(2), "••");
        c.limpar();
        assert_eq!(c.tecla(VK_LEFT), Pedido::Mudou);
        assert_eq!(c.cursor, 0);
    }
}
