//! "O que ocupa espaço": cada pasta e cada arquivo em uma barra, do maior para o menor.
use super::*;
use crate::anim::Mola;
use crate::tamanhos::{legivel, listar, milhares, Conta, Parcial};
use std::path::{Path, PathBuf};

const LINHA: f32 = 36.0;
/// Onde a lista começa, com o total em cima dela.
const TOPO_LISTA: f32 = 92.0;
/// De quanto em quanto tempo as linhas trocam de lugar enquanto conta.
const TROCA: Duration = Duration::from_millis(450);

struct Item {
    nome: String,
    /// O número dela na contagem. Arquivos já chegam com o tamanho certo.
    pasta: Option<usize>,
    agora: Parcial,
    y: Mola,
    barra: Mola,
}

pub struct Espaco {
    /// `None`: aqui não é uma pasta do disco (a Lixeira, uma busca).
    onde: Option<PathBuf>,
    conta: Conta,
    itens: Vec<Item>,
    total: Parcial,
    /// Tamanho do disco e quanto está livre, quando a pasta é a raiz dele.
    disco: Option<(u64, u64)>,
    rola: Mola,
    trocou: Instant,
    pintou: Instant,
    /// Já arrumou as linhas depois do fim da contagem.
    fim: bool,
}

fn do_disco(p: &Path) -> Option<(u64, u64)> {
    if p.parent().is_some() {
        return None;
    }
    let (mut l, mut t) = (0, 0);
    unsafe {
        GetDiskFreeSpaceExW(&HSTRING::from(p.as_os_str()), None, Some(&mut t), Some(&mut l)).ok()?;
    }
    Some((t, l))
}

impl Espaco {
    pub fn novo(onde: Option<PathBuf>) -> Espaco {
        let (v, pastas) = onde.as_deref().map(listar).unwrap_or_default();
        let novo = |(nome, pasta, bytes): (String, Option<usize>, u64)| {
            let agora = Parcial { bytes, arquivos: pasta.is_none() as u32, pronto: pasta.is_none() };
            Item { nome, pasta, agora, y: Mola::nova(0.0, 230.0, 27.0).fina(), barra: Mola::nova(0.0, 120.0, 22.0).fina() }
        };
        let agora = Instant::now();
        let mut e = Espaco {
            disco: onde.as_deref().and_then(do_disco),
            conta: Conta::nova(&pastas, false),
            onde,
            itens: v.into_iter().map(novo).collect(),
            total: Parcial::default(),
            rola: Mola::nova(0.0, 420.0, 41.0),
            trocou: agora,
            pintou: agora,
            fim: false,
        };
        e.ler();
        e.arrumar();
        for i in &mut e.itens {
            i.y.saltar(i.y.alvo);
        }
        e
    }

    fn ler(&mut self) {
        self.total = Parcial { pronto: self.conta.pronta(), ..Default::default() };
        for i in &mut self.itens {
            if let Some(n) = i.pasta {
                i.agora = self.conta.ler(n);
            }
            self.total.bytes += i.agora.bytes;
            self.total.arquivos += i.agora.arquivos;
        }
    }

    /// Do maior para o menor.
    fn arrumar(&mut self) {
        let mut v: Vec<usize> = (0..self.itens.len()).collect();
        v.sort_by(|a, b| {
            let (a, b) = (&self.itens[*a], &self.itens[*b]);
            b.agora.bytes.cmp(&a.agora.bytes).then_with(|| a.nome.to_lowercase().cmp(&b.nome.to_lowercase()))
        });
        let maior = v.first().map_or(1, |i| self.itens[*i].agora.bytes).max(1) as f32;
        for (y, i) in v.into_iter().enumerate() {
            let i = &mut self.itens[i];
            i.y.ir(y as f32);
            i.barra.ir(i.agora.bytes as f32 / maior);
        }
        self.trocou = Instant::now();
    }

    /// Avança um pouco. Devolve se precisa desenhar de novo, e se ainda há o que esperar.
    pub fn passo(&mut self, dt: f32) -> (bool, bool) {
        if !self.fim && (self.conta.pronta() || self.trocou.elapsed() >= TROCA) {
            self.fim = self.conta.pronta();
            self.ler();
            self.arrumar();
        }
        let mut mexe = self.rola.passo(dt);
        for i in &mut self.itens {
            mexe |= i.y.passo(dt) | i.barra.passo(dt);
        }
        let desenha = mexe || self.fim || self.pintou.elapsed() > Duration::from_millis(90);
        if desenha {
            self.pintou = Instant::now();
            if !self.fim {
                self.ler();
            }
        }
        (desenha, mexe || !self.fim)
    }

    pub fn rolar(&mut self, passos: f32, alt: f32) {
        let fim = (self.itens.len() as f32 * LINHA + TOPO_LISTA + 14.0 - alt).max(0.0);
        self.rola.ir((self.rola.alvo - passos * 108.0).clamp(0.0, fim));
    }

    pub fn quantos(&self) -> usize {
        self.itens.len()
    }

    /// O caminho de uma linha, e se ela é uma pasta.
    pub fn alvo(&self, i: usize) -> Option<(PathBuf, bool)> {
        let x = self.itens.get(i)?;
        Some((self.onde.as_ref()?.join(&x.nome), x.pasta.is_some()))
    }

    /// `r`: o lugar da lista do Windows, em pontos.
    pub(super) fn desenhar(&self, ui: &mut Ui<A>, r: Ret, tinta: impl Fn(f32) -> Color, acento: u32) {
        let (x, dir) = (r.x + 22.0, r.x + r.w - 22.0);
        if self.onde.is_none() {
            ui.texto_meio("Aqui não dá para contar", r.cx(), r.cy() - 14.0, 15.0, FORTE, tinta(0.8), r.w);
            return ui.texto_meio("Escolha uma pasta ou um disco na lateral", r.cx(), r.cy() + 10.0, 13.0, NORMAL, tinta(0.5), r.w);
        }
        // o total, e o disco inteiro quando é a raiz dele
        let t = &self.total;
        let l = ui.texto(&legivel(t.bytes), x, r.y + 30.0, 25.0, FORTE, tinta(0.96), 260.0);
        let n = format!("{} arquivo{}{}", milhares(t.arquivos), if t.arquivos == 1 { "" } else { "s" }, if self.fim { "" } else { ", contando..." });
        ui.texto(&n, x + l + 14.0, r.y + 34.0, 12.5, NORMAL, tinta(0.55), 260.0);
        if let Some((tudo, livre)) = self.disco {
            let usado = tudo.saturating_sub(livre);
            let b = Ret::novo(dir - 240.0, r.y + 40.0, 240.0, 6.0);
            ui.texto_dir(&format!("{} usados de {}", legivel(usado), legivel(tudo)), dir, r.y + 24.0, 12.5, NORMAL, tinta(0.7), 240.0);
            ui.caixa(b, 3.0, tinta(0.12));
            ui.caixa(Ret { w: b.w * (usado as f64 / tudo.max(1) as f64) as f32, ..b }, 3.0, cor(acento, 1.0));
            let fechado = usado.saturating_sub(t.bytes);
            if self.fim && fechado > 1 << 30 {
                ui.texto(&format!("Mais {} que só o Windows pode abrir", legivel(fechado)), x, r.y + 56.0, 12.0, NORMAL, tinta(0.5), 330.0);
            }
        }
        ui.caixa(Ret::novo(x, r.y + TOPO_LISTA - 22.0, dir - x, 1.0 / ui.e), 0.0, tinta(0.10));

        let vista = Ret::novo(r.x, r.y + TOPO_LISTA - 21.0, r.w, r.h - TOPO_LISTA + 21.0);
        let nome = (r.w * 0.34).clamp(170.0, 330.0);
        let (bx, bw) = (x + 30.0 + nome + 16.0, dir - 176.0 - (x + 30.0 + nome + 16.0));
        ui.janelinha(vista, |ui| {
            for (n, i) in self.itens.iter().enumerate() {
                let q = Ret::novo(r.x + 10.0, r.y + TOPO_LISTA - 8.0 + i.y.v * LINHA - self.rola.v, r.w - 20.0, LINHA);
                if q.y + q.h < vista.y || q.y > vista.y + vista.h {
                    continue;
                }
                if ui.zona(q, A::Linha(n)) {
                    ui.caixa(q, 9.0, tinta(0.07));
                }
                let (cy, pasta) = (q.cy(), i.pasta.is_some());
                ui.icone(if pasta { Ico::Pasta } else { Ico::Documento }, x + 9.0, cy, 16.0, if pasta { cor(acento, 1.0) } else { tinta(0.42) });
                ui.texto(&i.nome, x + 30.0, cy, 13.0, MEDIO, tinta(0.92), nome);
                if bw > 40.0 && i.agora.bytes > 0 {
                    let b = Ret::novo(bx, cy - 4.0, (bw * i.barra.v).max(3.0), 8.0);
                    ui.caixa(b, 4.0, if pasta { cor(acento, 0.85) } else { tinta(0.30) });
                }
                ui.texto_dir(&legivel(i.agora.bytes), dir - 92.0, cy, 12.5, MEDIO, tinta(if i.agora.pronto { 0.88 } else { 0.5 }), 90.0);
                if pasta {
                    let n = i.agora.arquivos;
                    ui.texto_dir(&format!("{} arq.", milhares(n)), dir, cy, 11.5, NORMAL, tinta(0.45), 88.0);
                }
            }
        });
        if self.itens.is_empty() {
            ui.texto_meio("Pasta vazia", r.cx(), r.cy(), 14.0, MEDIO, tinta(0.5), r.w);
        }
        let (tudo, cabe) = (self.itens.len() as f32 * LINHA + 14.0, vista.h);
        if tudo > cabe {
            let alt = (cabe * cabe / tudo).max(34.0);
            let v = (self.rola.v / (tudo + TOPO_LISTA - r.h).max(1.0)).clamp(0.0, 1.0);
            ui.caixa(Ret::novo(r.x + r.w - 7.0, vista.y + (cabe - alt) * v, 3.5, alt), 1.75, tinta(0.25));
        }
    }
}
