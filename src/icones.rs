//! Transforma os desenhos dos ícones em formas prontas para pintar (uma vez só cada).
pub use crate::icones_dados::Ico;
use crate::icones_dados::DADOS;
use std::cell::RefCell;
use std::rc::Rc;
use tiny_skia::{Path, PathBuilder};

thread_local! {
    static PRONTOS: RefCell<Vec<Option<Rc<Path>>>> = RefCell::new(vec![None; DADOS.len()]);
}

pub fn forma(i: Ico) -> Option<Rc<Path>> {
    PRONTOS.with(|p| {
        let mut p = p.borrow_mut();
        if p[i as usize].is_none() {
            p[i as usize] = ler(DADOS[i as usize]).map(Rc::new);
        }
        p[i as usize].clone()
    })
}

fn ler(d: &str) -> Option<Path> {
    let mut b = PathBuilder::new();
    let bytes = d.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let op = bytes[i];
        let mut f = i + 1;
        while f < bytes.len() && !bytes[f].is_ascii_alphabetic() {
            f += 1;
        }
        let n: Vec<f32> = d[i + 1..f].split_ascii_whitespace().filter_map(|x| x.parse().ok()).collect();
        match (op, n.len()) {
            (b'M', 2) => b.move_to(n[0], n[1]),
            (b'L', 2) => b.line_to(n[0], n[1]),
            (b'C', 6) => b.cubic_to(n[0], n[1], n[2], n[3], n[4], n[5]),
            (b'Z', _) => b.close(),
            _ => return None,
        }
        i = f;
    }
    b.finish()
}
