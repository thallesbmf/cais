//! Painel de som: o volume geral, o de cada programa e a saída.
use super::*;
use crate::apps::{self, Ficha, Quem};
use crate::casca::Pedido;
use crate::dock::{Dock, Tipo};
use crate::imagens::Icone;
use crate::mesa::{self, Programa};
use std::sync::Arc;

/// Marca, na chave do pedido, que o ícone é para a ilha e não para a dock.
pub const DA_ILHA: u32 = 1 << 30;
const TOPO_SOM: f32 = 64.0;
const TITULO: f32 = 24.0;
const LINHA_APP: f32 = 46.0;
const LINHA_SAIDA: f32 = 40.0;
/// Altura máxima à vista; o resto rola.
const MAX_SOM: f32 = 520.0;

pub struct NaMesa {
    p: Programa,
    nome: String,
    icone: Option<Arc<Icone>>,
    chave: u32,
}

#[derive(Default)]
pub struct Mesa {
    lista: Vec<NaMesa>,
    proxima: u32,
    /// Programa mexido agora há pouco: o que o Windows contar dele ainda pode ser o valor antigo.
    mexido: Option<(String, Instant)>,
    rola: f32,
    alvo_rola: f32,
}

impl Mesa {
    pub fn abrir(&mut self) {
        (self.rola, self.alvo_rola) = (0.0, 0.0);
    }

    /// Anda a rolagem. Devolve `true` enquanto se mexe.
    pub fn passo(&mut self, dt: f32) -> bool {
        self.rola += (self.alvo_rola - self.rola) * (1.0 - (-dt * 18.0).exp());
        if (self.alvo_rola - self.rola).abs() < 0.3 {
            self.rola = self.alvo_rola;
        }
        self.rola != self.alvo_rola
    }

    fn altura(&self) -> f32 {
        if self.lista.is_empty() { 0.0 } else { TITULO + LINHA_APP * self.lista.len() as f32 + 8.0 }
    }
}

/// O nome do arquivo, enquanto o nome de verdade não chega.
fn nome_provisorio(exe: &str) -> String {
    if exe.is_empty() {
        return "Sons do Windows".into();
    }
    let n = apps::arquivo_de(exe);
    n.strip_suffix(".exe").unwrap_or(n).to_string()
}

impl Ilha {
    fn conteudo_som(&self) -> f32 {
        self.mesa.altura() + TITULO + LINHA_SAIDA * self.saidas.len().max(1) as f32
    }

    pub(super) fn altura_som(&self) -> f32 {
        TOPO_SOM + self.conteudo_som().min(MAX_SOM) + 14.0
    }

    /// Chegou a lista de quem está com o som aberto. A ordem de quem já estava na tela não muda:
    /// nada pula de lugar debaixo do mouse.
    pub fn chegou_mesa(&mut self, nova: Vec<Programa>, dock: &Dock, serv: &Servicos) {
        let m = &mut self.mesa;
        if self.painel != Some(Painel::Som) {
            m.lista.clear();
        }
        if m.mexido.as_ref().is_some_and(|x| x.1.elapsed() > Duration::from_millis(1500)) {
            m.mexido = None;
        }
        let mexido = m.mexido.as_ref().map(|x| x.0.clone());
        m.lista.retain(|x| nova.iter().any(|p| p.exe.eq_ignore_ascii_case(&x.p.exe)));
        for p in nova {
            if let Some(x) = m.lista.iter_mut().find(|x| x.p.exe.eq_ignore_ascii_case(&p.exe)) {
                let (volume, mudo) = (x.p.volume, x.p.mudo);
                x.p = p;
                if mexido.as_ref() == Some(&x.p.exe) {
                    (x.p.volume, x.p.mudo) = (volume, mudo);
                }
                continue;
            }
            m.proxima = (m.proxima + 1) % DA_ILHA;
            let chave = DA_ILHA | m.proxima;
            let mut x = NaMesa { nome: nome_provisorio(&p.exe), icone: None, chave, p };
            if !x.p.exe.is_empty() {
                let quem = Quem { id: String::new(), exe: x.p.exe.clone() };
                // se o app está na dock, o nome e o ícone já estão prontos
                let achou = dock.itens.iter().find(|i| i.tipo == Tipo::App && i.icone.is_some() && apps::mesmo(&i.quem, &quem));
                match achou {
                    Some(i) => (x.nome, x.icone) = (i.nome.clone(), i.icone.clone()),
                    None => _ = serv.casca.send(Pedido::Detalhe { chave, abrir: String::new(), quem, janela: 0 }),
                }
            }
            m.lista.push(x);
        }
        self.rolar_som(0.0);
    }

    pub fn ficha_do_som(&mut self, chave: u32, f: Ficha) {
        if let Some(x) = self.mesa.lista.iter_mut().find(|x| x.chave == chave) {
            x.nome = f.nome.unwrap_or(std::mem::take(&mut x.nome));
            x.icone = f.icone.map(Arc::new);
        }
    }

    #[cfg(feature = "demo")]
    pub fn fingir_mesa(&mut self, v: Vec<(Programa, &str)>, icones: &[Arc<Icone>]) {
        self.mesa.lista = v
            .into_iter()
            .enumerate()
            .map(|(n, (p, nome))| NaMesa { icone: (!p.exe.is_empty()).then(|| icones.get(n).cloned()).flatten(), p, nome: nome.into(), chave: n as u32 })
            .collect();
    }

    fn rolar_som(&mut self, passos: f32) {
        let sobra = (self.conteudo_som() - MAX_SOM).max(0.0);
        self.mesa.alvo_rola = (self.mesa.alvo_rola - passos * 60.0).clamp(0.0, sobra);
    }

    /// A roda do mouse no painel de som: muda o programa sob o mouse; fora deles, rola a lista.
    /// Devolve `false` se é para mudar o volume geral.
    pub(super) fn roda_som(&mut self, passos: f32, serv: &Servicos) -> bool {
        let z = self.mouse.and_then(|p| self.zona_em(p)).map(|z| z.acao);
        if let Some(A::Programa(i) | A::VolumeDe(i) | A::MudoDe(i)) = z {
            let v = self.mesa.lista.get(i).map_or(0.0, |x| x.p.volume);
            self.volume_do_programa(i, ((v + passos * 0.02) * 100.0).round() / 100.0, serv);
            return true;
        }
        let abaixo = self.mouse.is_some_and(|p| p.1 > self.topo + TOPO_SOM);
        if abaixo && self.conteudo_som() > MAX_SOM {
            self.rolar_som(passos);
            self.sujo = true;
            return true;
        }
        false
    }

    pub(super) fn volume_do_programa(&mut self, i: usize, v: f32, serv: &Servicos) {
        if let Some(x) = self.mesa.lista.get_mut(i) {
            x.p.volume = v.clamp(0.0, 1.0);
            x.p.mudo &= x.p.volume == 0.0;
            self.mesa.mexido = Some((x.p.exe.clone(), Instant::now()));
            serv.mesa(mesa::Pedido::Volume(x.p.exe.clone(), x.p.volume));
            self.sujo = true;
        }
    }

    pub(super) fn calar_programa(&mut self, i: usize, serv: &Servicos) {
        if let Some(x) = self.mesa.lista.get_mut(i) {
            x.p.mudo ^= true;
            self.mesa.mexido = Some((x.p.exe.clone(), Instant::now()));
            serv.mesa(mesa::Pedido::Mudo(x.p.exe.clone(), x.p.mudo));
        }
    }

    pub(super) fn som(&self, ui: &mut Ui<A>, est: &Estado) {
        let w = self.pw.alvo;
        let (v, m) = est.som.unwrap_or((0.0, true));
        ui.barra(Ret::novo(14.0, 16.0, w - 74.0, 36.0), if m { 0.0 } else { v }, icone_volume(v, m), A::Volume);
        ui.circulo(w - 32.0, 34.0, 18.0, if m { cor(est.acento, 1.0) } else { branco(0.13) });
        ui.botao(Ico::SomMudo, w - 32.0, 34.0, 18.0, 17.0, A::Mudo);
        let conteudo = self.conteudo_som();
        if conteudo <= MAX_SOM {
            return self.listas_do_som(ui, est, TOPO_SOM);
        }
        ui.janelinha(Ret::novo(0.0, TOPO_SOM, w, MAX_SOM), |ui| self.listas_do_som(ui, est, TOPO_SOM - self.mesa.rola));
        let (h, anda) = (MAX_SOM * MAX_SOM / conteudo, conteudo - MAX_SOM);
        let y = TOPO_SOM + (MAX_SOM - h) * (self.mesa.rola / anda).clamp(0.0, 1.0);
        ui.caixa(Ret::novo(w - 6.0, y, 3.0, h), 1.5, branco(0.25));
    }

    fn listas_do_som(&self, ui: &mut Ui<A>, est: &Estado, mut y: f32) {
        let w = self.pw.alvo;
        if !self.mesa.lista.is_empty() {
            ui.texto("Programas", 20.0, y + 10.0, 12.0, MEDIO, branco(0.45), 200.0);
            for (n, x) in self.mesa.lista.iter().enumerate() {
                self.linha_do_programa(ui, est, n, x, Ret::novo(8.0, y + TITULO + LINHA_APP * n as f32, w - 16.0, LINHA_APP));
            }
            y += self.mesa.altura();
        }
        ui.texto("Saída", 20.0, y + 10.0, 12.0, MEDIO, branco(0.45), 200.0);
        y += TITULO;
        if self.saidas.is_empty() {
            ui.texto("Nenhuma saída de som encontrada", 20.0, y + 16.0, 13.0, NORMAL, branco(CINZA), w - 40.0);
        }
        for (n, s) in self.saidas.iter().enumerate() {
            let r = Ret::novo(8.0, y + LINHA_SAIDA * n as f32, w - 16.0, LINHA_SAIDA);
            if ui.zona(r, A::Saida(n)) {
                ui.caixa(r, 13.0, branco(0.10));
            }
            let nome = format!("{} {}", s.nome, s.detalhe).to_lowercase();
            let fone = ["fone", "head", "buds", "ear", "hands"].iter().any(|p| nome.contains(p));
            ui.circulo(r.x + 24.0, r.cy(), 13.0, if s.atual { cor(est.acento, 1.0) } else { branco(0.16) });
            let tinta = if s.atual { cor(tinta_sobre(est.acento), 1.0) } else { branco(0.9) };
            ui.icone(if fone { Ico::Fone } else { Ico::Caixa }, r.x + 24.0, r.cy(), 15.0, tinta);
            let sobe = if s.detalhe.is_empty() { 0.0 } else { 7.5 };
            ui.texto(&s.nome, r.x + 46.0, r.cy() - sobe, 13.0, if s.atual { FORTE } else { NORMAL }, branco(0.95), w - 104.0);
            if !s.detalhe.is_empty() {
                ui.texto(&s.detalhe, r.x + 46.0, r.cy() + 8.5, 10.5, NORMAL, branco(0.5), w - 104.0);
            }
            if s.atual {
                ui.icone(Ico::Certo, r.x + r.w - 20.0, r.cy(), 14.0, branco(0.9));
            }
        }
    }

    fn linha_do_programa(&self, ui: &mut Ui<A>, est: &Estado, n: usize, x: &NaMesa, r: Ret) {
        let (w, cy) = (self.pw.alvo, r.cy());
        if ui.zona(r, A::Programa(n)) {
            ui.caixa(r, 13.0, branco(0.06));
        }
        // quem está em silêncio agora fica mais apagado
        let forca = if x.p.toca { 1.0 } else { 0.55 };
        let q = Ret::novo(18.0, cy - 14.0, 28.0, 28.0);
        match &x.icone {
            Some(i) => {
                let alfa = ui.alfa;
                ui.alfa *= if x.p.toca { 1.0 } else { 0.7 };
                ui.imagem(i.para(q.w * ui.e), q, 0.0);
                ui.alfa = alfa;
            }
            None => {
                ui.caixa(q.folga(-1.0), 7.0, branco(0.16));
                ui.icone(if x.p.exe.is_empty() { Ico::Sino } else { Ico::Notas }, q.cx(), q.cy(), 15.0, branco(0.9 * forca));
            }
        }
        let v = if x.p.mudo { 0.0 } else { x.p.volume };
        ui.texto(&x.nome, 58.0, cy - 8.5, 12.5, MEDIO, branco(0.95 * forca), w - 58.0 - 104.0);
        ui.texto_dir(&porcento(v), w - 58.0, cy - 8.5, 11.0, NORMAL, branco(0.5), 50.0);
        ui.linha_tempo(Ret::novo(58.0, cy + 7.0, w - 116.0, 6.0), v, Some(A::VolumeDe(n)));
        if x.p.mudo {
            ui.circulo(w - 32.0, cy, 14.0, cor(est.acento, 1.0));
        }
        ui.botao(icone_volume(x.p.volume, x.p.mudo), w - 32.0, cy, 14.0, 15.0, A::MudoDe(n));
    }
}
