//! Conversas com o Explorer que podem demorar: ícones, nomes, abrir apps, papel de parede.
use std::sync::mpsc::{channel, Sender};
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::*;

use crate::apps::{self, Quem};
use crate::trabalho::{Avisa, Nova};

pub enum Pedido {
    Detalhe { chave: u32, abrir: String, quem: Quem, janela: isize },
    Abrir(String),
    Vidro(RECT),
    /// Tem algo na lixeira?
    Lixeira,
    EsvaziarLixeira,
}

pub fn com_casca(f: impl FnOnce()) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        f();
        CoUninitialize();
    }
}

pub fn iniciar(avisa: Avisa) -> Sender<Pedido> {
    let (tx, rx) = channel::<Pedido>();
    std::thread::Builder::new()
        .name("casca".into())
        .stack_size(1024 * 1024)
        .spawn(move || {
            com_casca(|| {
                let mut origem = None;
                let mut catalogo = apps::Catalogo::default();
                while let Ok(p) = rx.recv() {
                    match p {
                        Pedido::Detalhe { chave, abrir, quem, janela } => {
                            let ficha = apps::detalhar(&abrir, &quem, janela, &mut catalogo);
                            avisa.mandar(Nova::Detalhe { chave, ficha });
                        }
                        // abrir pode esperar uma permissão do usuário: não segura a fila
                        Pedido::Abrir(o) => {
                            std::thread::spawn(move || {
                                com_casca(|| match crate::arquivos::e_comigo(&o) {
                                    Some(pasta) => crate::arquivos::outra_janela(pasta.as_deref(), None),
                                    None => crate::sistema::abrir(&o, ""),
                                })
                            });
                        }
                        Pedido::Lixeira => avisa.mandar(Nova::Lixeira(apps::lixeira_cheia())),
                        Pedido::EsvaziarLixeira => {
                            std::thread::spawn(|| com_casca(apps::esvaziar_lixeira));
                        }
                        Pedido::Vidro(tela) => {
                            if let Some(v) = crate::vidro::atualizar(tela, &mut origem) {
                                avisa.mandar(Nova::Vidro(v));
                            }
                        }
                    }
                }
            })
        })
        .ok();
    tx
}
