//! Cópias de pedaços da tela, para achar a cor das barras de título e os botões das janelas. O
//! Windows só entrega a cópia no quadro seguinte, e quem desenha não pode ficar parado até lá: o
//! pedido vem para este fio, e a foto volta como um recado.
use std::sync::mpsc::{channel, Sender};
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

use crate::grafico::Tela;
use crate::trabalho::{Avisa, Nova};

/// O que se procura na foto.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Procura {
    Cor,
    Botoes,
}

pub struct Pedido {
    pub janela: isize,
    pub r: RECT,
    pub procura: Procura,
}

pub struct Foto {
    pub de: Pedido,
    /// Os pontos, em azul, verde, vermelho e um que não serve. Vazio se o Windows não deixou copiar.
    pub bgra: Vec<u8>,
    /// Quando ela foi tirada, e quanto demorou.
    pub quando: Instant,
    pub levou: u32,
}

fn copiar(r: &RECT) -> Option<Vec<u8>> {
    let (larg, alt) = (r.right - r.left, r.bottom - r.top);
    let mut t = Tela::nova(larg, alt)?;
    unsafe {
        let dc = GetDC(None);
        let ok = BitBlt(t.dc, 0, 0, larg, alt, Some(dc), r.left, r.top, SRCCOPY);
        ReleaseDC(None, dc);
        ok.ok()?;
        let _ = GdiFlush();
    }
    Some(t.bytes().to_vec())
}

pub fn iniciar(avisa: Avisa) -> Sender<Pedido> {
    let (tx, rx) = channel::<Pedido>();
    std::thread::Builder::new()
        .name("olho".into())
        .spawn(move || {
            while let Ok(de) = rx.recv() {
                let desde = Instant::now();
                let bgra = copiar(&de.r).unwrap_or_default();
                let quando = Instant::now();
                avisa.mandar(Nova::Olho(Foto { de, bgra, quando, levou: quando.duration_since(desde).as_micros() as u32 }));
            }
        })
        .ok();
    tx
}
