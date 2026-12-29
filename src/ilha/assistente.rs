//! O painel do assistente: a conversa, o campo de pergunta e o que ele fez no computador.
use super::redes::{botao_texto, esperando};
use super::*;
use crate::campo::{Campo, Pedido as Tecla};
use crate::claude::{self, Pedido};
use crate::texto::Tipos;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_UP;

pub const LARG: f32 = 400.0;
const TOPO_FALAS: f32 = 52.0;
const PE: f32 = 58.0;
/// Altura máxima da conversa à vista; o resto rola.
const MAX_FALAS: f32 = 372.0;
const VAZIA: f32 = 150.0;
const LETRA_FALA: f32 = 13.5;
const LINHA: f32 = 18.5;
const LARG_MINHA: f32 = 262.0;
/// À direita sobra o lugar do botão de copiar.
const LARG_DELE: f32 = LARG - 68.0;
const PERGUNTA: f32 = 84.0;

const SUGESTOES: [&str; 3] = ["Abre o Spotify", "Me lembra em 10 minutos de beber água", "Me ajuda com o que está na tela"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Quem {
    Eu,
    Ele,
    /// Algo que ele fez no computador.
    Feito,
    Erro,
}

struct Fala {
    quem: Quem,
    texto: String,
    linhas: Vec<String>,
}

#[derive(Default)]
pub struct Conversa {
    falas: Vec<Fala>,
    pub campo: Campo,
    /// Esperando ou recebendo uma resposta.
    pub ocupado: bool,
    /// A última fala ainda está crescendo.
    crescendo: bool,
    /// O que ele quer fazer e precisa de um sim, e o mesmo texto já em linhas.
    pergunta: Option<(String, Vec<String>)>,
    /// Chegou algo novo: a conversa desce até o fim.
    descer: bool,
    rola: f32,
    alvo_rola: f32,
    copiada: Option<(usize, Instant)>,
    /// Por que a chave colada não serviu.
    recusa: Option<&'static str>,
    /// Algo mudou desde o último desenho.
    pub mudou: bool,
}

impl Fala {
    fn altura(&self) -> f32 {
        let n = self.linhas.len() as f32;
        match self.quem {
            Quem::Eu => n * LINHA + 16.0 + 12.0,
            Quem::Ele | Quem::Erro => n * LINHA + 12.0,
            Quem::Feito => 26.0,
        }
    }
}

impl Conversa {
    fn conteudo(&self) -> f32 {
        self.falas.iter().map(Fala::altura).sum::<f32>() + if self.pensando() { 26.0 } else { 0.0 }
    }

    /// Ocupado e ainda sem texto novo na tela.
    fn pensando(&self) -> bool {
        self.ocupado && !self.crescendo && self.pergunta.is_none()
    }

    fn vista(&self) -> f32 {
        if self.falas.is_empty() {
            return VAZIA;
        }
        self.conteudo().clamp(64.0, MAX_FALAS)
    }

    pub fn altura(&self, est: &Estado) -> f32 {
        if est.ia_chave.is_none() {
            return if self.recusa.is_some() { 212.0 } else { 194.0 };
        }
        TOPO_FALAS + self.vista() + PE + if self.pergunta.is_some() { PERGUNTA } else { 0.0 }
    }

    fn nova(&mut self, quem: Quem, texto: &str) {
        self.falas.push(Fala { quem, texto: texto.into(), linhas: vec![] });
        // a conversa inteira não precisa ficar na memória
        if self.falas.len() > 120 {
            self.falas.drain(..40);
        }
        self.descer = true;
    }

    /// Reparte em linhas o que chegou desde o último desenho.
    pub fn medir(&mut self, tipos: &Tipos) {
        for f in self.falas.iter_mut().filter(|f| f.linhas.is_empty()) {
            f.linhas = match f.quem {
                Quem::Feito => vec![f.texto.clone()],
                q => tipos.quebrar(&limpar(&f.texto), LETRA_FALA, NORMAL, if q == Quem::Eu { LARG_MINHA } else { LARG_DELE }, 400),
            };
        }
        if let Some(p) = self.pergunta.as_mut().filter(|p| p.1.is_empty()) {
            p.1 = tipos.quebrar(&p.0, 13.0, MEDIO, LARG - 60.0, 2);
        }
        if std::mem::take(&mut self.descer) {
            self.alvo_rola = (self.conteudo() - MAX_FALAS).max(0.0);
        }
    }

    pub fn passo(&mut self, dt: f32) -> bool {
        self.rola += (self.alvo_rola - self.rola) * (1.0 - (-dt * 16.0).exp());
        if (self.alvo_rola - self.rola).abs() < 0.3 {
            self.rola = self.alvo_rola;
        }
        self.rola != self.alvo_rola
    }

    /// Precisa ser redesenhada mesmo sem ninguém mexer.
    pub fn viva(&self) -> bool {
        self.pensando() || self.copiada.is_some()
    }

    /// O texto está chegando agora.
    pub fn falando(&self) -> bool {
        self.crescendo
    }

    /// A pergunta esperando um sim.
    pub fn pedindo(&self) -> Option<&str> {
        self.pergunta.as_ref().map(|p| p.0.as_str())
    }

    /// A última coisa que ele disse.
    pub fn ultima(&self) -> Option<(Quem, String)> {
        self.falas.iter().rev().find(|f| matches!(f.quem, Quem::Ele | Quem::Erro)).map(|f| (f.quem, limpar(&f.texto)))
    }

    /// O que passa com o tempo: o "Copiado" some, e os pontinhos andam.
    pub fn batida(&mut self) {
        if self.copiada.is_some_and(|c| c.1.elapsed().as_millis() > 1400) {
            self.copiada = None;
            self.mudou = true;
        }
        self.mudou |= self.pensando();
    }
}

/// Marcas de formatação que às vezes escapam.
fn limpar(s: &str) -> String {
    s.replace("**", "").replace('`', "").lines().map(|l| l.trim_start_matches('#').trim_end()).collect::<Vec<_>>().join("\n")
}

impl Ilha {
    pub fn ia_disse(&mut self, t: &str) {
        let c = &mut self.ia;
        match c.falas.last_mut().filter(|_| c.crescendo) {
            Some(f) => {
                f.texto += t;
                f.linhas.clear();
                c.descer = true;
            }
            None if t.trim().is_empty() => return,
            None => {
                c.nova(Quem::Ele, t.trim_start());
                c.crescendo = true;
            }
        }
        self.ia.mudou = true;
    }

    pub fn ia_fez(&mut self, t: &str) {
        self.ia.crescendo = false;
        self.ia.nova(Quem::Feito, t);
        self.ia.mudou = true;
    }

    /// Algo que ele diz por conta própria, no meio da conversa.
    pub fn ia_lembra(&mut self, t: &str) {
        self.ia.crescendo = false;
        self.ia.nova(Quem::Ele, t);
        self.ia.mudou = true;
    }

    pub fn ia_terminou(&mut self) {
        (self.ia.ocupado, self.ia.crescendo, self.ia.pergunta) = (false, false, None);
        self.ia.mudou = true;
    }

    pub fn ia_erro(&mut self, t: &str) {
        self.ia_terminou();
        self.ia.nova(Quem::Erro, t);
    }

    /// Mostra ou tira a pergunta de permissão. Sem um sim, nada acontece.
    pub fn ia_pede(&mut self, frase: Option<String>) {
        self.ia.pergunta = frase.map(|f| (f, vec![]));
        self.ia.crescendo = false;
        self.ia.mudou = true;
    }

    fn ia_perguntar(&mut self, texto: String, est: &mut Estado, serv: &Servicos) {
        if self.ia.ocupado || texto.trim().is_empty() {
            return;
        }
        self.ia.nova(Quem::Eu, texto.trim());
        self.ia.ocupado = true;
        self.ia.crescendo = false;
        self.ia.campo.limpar();
        serv.perguntar_ao_claude(texto, crate::tarefas::sistema_do_assistente(est));
    }

    pub fn letra_ia(&mut self, l: char) {
        self.ia.campo.letra(l);
        self.ia.mudou = true;
    }

    /// Devolve `true` se o painel deve fechar.
    pub fn tecla_ia(&mut self, k: VIRTUAL_KEY, est: &mut Estado, serv: &Servicos) -> bool {
        self.ia.mudou = true;
        match self.ia.campo.tecla(k) {
            Tecla::Enviar if self.ia.pergunta.is_none() => self.agir_ia(A::IaEnviar, est, serv),
            Tecla::Sair => return true,
            // a seta para cima traz a última pergunta de volta
            Tecla::Outra(VK_UP) if self.ia.campo.letras.is_empty() => {
                if let Some(f) = self.ia.falas.iter().rev().find(|f| f.quem == Quem::Eu) {
                    f.texto.clone().chars().for_each(|l| _ = self.ia.campo.letra(l));
                }
            }
            _ => {}
        }
        false
    }

    pub fn rolar_ia(&mut self, passos: f32) {
        let fim = (self.ia.conteudo() - MAX_FALAS).max(0.0);
        self.ia.alvo_rola = (self.ia.alvo_rola - passos * 60.0).clamp(0.0, fim);
        self.ia.mudou = true;
    }

    pub fn agir_ia(&mut self, a: A, est: &mut Estado, serv: &Servicos) {
        match a {
            A::IaEnviar => self.ia_perguntar(self.ia.campo.texto(), est, serv),
            A::IaSugestao(i) => self.ia_perguntar(SUGESTOES[i].into(), est, serv),
            A::IaParar => {
                serv.parar_claude();
                self.ia_terminou();
            }
            A::IaNova => {
                if self.ia.ocupado {
                    serv.parar_claude();
                }
                serv.claude(Pedido::Esquecer);
                self.ia = Conversa::default();
            }
            A::IaSim | A::IaNao => est.ia_permitiu = Some(a == A::IaSim),
            A::IaCopiar(i) => {
                if let Some(f) = self.ia.falas.get(i) {
                    crate::campo::copiar(&limpar(&f.texto));
                    self.ia.copiada = Some((i, Instant::now()));
                }
            }
            A::IaChaveCriar => {
                sistema::abrir(claude::ONDE_CRIAR, "");
                self.fechar();
            }
            A::IaChaveColar => {
                let s = crate::campo::colar();
                let s = s.trim();
                self.ia.recusa = match claude::parece_chave(s) {
                    false => Some("O que está copiado não parece uma chave. Ela começa com sk-ant-"),
                    true if !claude::guardar_chave(s) => Some("O Windows não deixou guardar a chave"),
                    true => None,
                };
                est.ia_chave = claude::fim_da_chave();
            }
            A::IaChaveApagar => {
                claude::apagar_chave();
                est.ia_chave = None;
            }
            _ => {}
        }
        self.ia.mudou = true;
    }

}

impl Conversa {
    // ------------------------------------------------------------ desenho

    /// Os botões e o estado da chave: no painel vazio e nos ajustes.
    pub(super) fn chave(&self, ui: &mut Ui<A>, est: &Estado, y: f32, w: f32) {
        let mut x = 22.0;
        let mut botao = |ui: &mut Ui<A>, t: &str, destaque: bool, a: A| {
            let l = ui.tipos.larg(t, 12.5, MEDIO) + 30.0;
            let (f, c) = if destaque { (cor(est.acento, 1.0), cor(tinta_sobre(est.acento), 1.0)) } else { (branco(0.13), branco(0.95)) };
            botao_texto(ui, Ret::novo(x, y, l, 30.0), t, f, c, a);
            x += l + 8.0;
        };
        match &est.ia_chave {
            None => {
                botao(ui, "Colar chave", true, A::IaChaveColar);
                botao(ui, "Criar uma chave", false, A::IaChaveCriar);
            }
            Some(_) => {
                botao(ui, "Colar outra", false, A::IaChaveColar);
                botao(ui, "Apagar", false, A::IaChaveApagar);
            }
        }
        if let Some(r) = self.recusa {
            ui.texto(r, 22.0, y + 46.0, 12.0, NORMAL, cor(0xFF6961, 1.0), w - 44.0);
        }
    }

    /// A conversa inteira, em um espaço de `w` por `h`. `pisca`: o cursor aparece agora; `None` sem o
    /// teclado. `t` é um relógio qualquer, em segundos.
    pub fn desenhar(&self, ui: &mut Ui<A>, est: &Estado, (w, h): (f32, f32), pisca: Option<bool>, t: f32) {
        let c = self;
        ui.icone(Ico::Faisca, 28.0, 28.0, 16.0, cor(est.acento, 1.0));
        let l = ui.texto("Faro", 43.0, 28.0, 15.5, FORTE, branco(1.0), 120.0);
        ui.texto("Claude Haiku", 43.0 + l + 8.0, 28.5, 12.0, NORMAL, branco(0.40), 120.0);
        if est.ia_chave.is_none() {
            for (i, t) in ["Para conversar, o Faro usa a sua conta da Anthropic.", "Crie uma chave da API, copie, e clique em Colar chave.", "Ela fica guardada só neste PC, criptografada."].iter().enumerate() {
                ui.texto(t, 22.0, 66.0 + 21.0 * i as f32, 13.0, NORMAL, branco(0.72), w - 44.0);
            }
            return self.chave(ui, est, 142.0, w);
        }
        if !c.falas.is_empty() {
            ui.botao(Ico::Nova, w - 28.0, 28.0, 14.0, 15.0, A::IaNova);
        }
        let vista = Ret::novo(0.0, TOPO_FALAS, w, c.vista());
        match c.falas.is_empty() {
            true => {
                ui.texto("Pergunte algo, ou peça para eu fazer:", 22.0, TOPO_FALAS + 16.0, 13.0, NORMAL, branco(0.60), w - 44.0);
                for (i, t) in SUGESTOES.iter().enumerate() {
                    let r = Ret::novo(18.0, TOPO_FALAS + 36.0 + 36.0 * i as f32, ui.tipos.larg(t, 13.0, MEDIO) + 26.0, 30.0);
                    let s = ui.zona(r, A::IaSugestao(i));
                    ui.caixa(r, 15.0, branco(if s { 0.20 } else { 0.11 }));
                    ui.texto_meio(t, r.cx(), r.cy(), 13.0, MEDIO, branco(0.92), r.w);
                }
            }
            false if c.conteudo() <= MAX_FALAS => self.desenhar_falas(ui, est, TOPO_FALAS, w, t),
            false => {
                ui.janelinha(vista, |ui| self.desenhar_falas(ui, est, TOPO_FALAS - c.rola, w, t));
                let (total, anda) = (c.conteudo(), c.conteudo() - MAX_FALAS);
                let alt = (MAX_FALAS * MAX_FALAS / total).max(30.0);
                ui.caixa(Ret::novo(w - 7.0, TOPO_FALAS + (MAX_FALAS - alt) * (c.rola / anda).clamp(0.0, 1.0), 3.0, alt), 1.5, branco(0.22));
            }
        }
        if let Some((_, p)) = &c.pergunta {
            let r = Ret::novo(14.0, h - PE - PERGUNTA + 2.0, w - 28.0, PERGUNTA - 8.0);
            ui.caixa(r, 16.0, branco(0.10));
            let y = r.y + if p.len() > 1 { 16.0 } else { 22.0 };
            for (i, l) in p.iter().enumerate() {
                ui.texto(l, r.x + 14.0, y + 16.0 * i as f32, 13.0, MEDIO, branco(0.96), r.w - 28.0);
            }
            let b = r.y + r.h - 34.0;
            botao_texto(ui, Ret::novo(r.x + r.w - 98.0, b, 86.0, 26.0), "Permitir", cor(est.acento, 1.0), cor(tinta_sobre(est.acento), 1.0), A::IaSim);
            botao_texto(ui, Ret::novo(r.x + r.w - 98.0 - 70.0, b, 62.0, 26.0), "Não", branco(0.14), branco(0.95), A::IaNao);
        }
        let r = Ret::novo(14.0, h - 50.0, w - 28.0, 36.0);
        ui.caixa(r, 18.0, branco(0.11));
        ui.campo(Ret::novo(r.x + 15.0, r.y, r.w - 60.0, r.h), &c.campo, "Pergunte ou peça algo", 13.5, pisca, est.acento, A::Campo);
        let (bx, by) = (r.x + r.w - 18.0, r.cy());
        let pode = c.ocupado || !c.campo.letras.is_empty();
        ui.circulo(bx, by, 13.0, if pode { cor(est.acento, 1.0) } else { branco(0.12) });
        ui.zona(Ret::novo(bx - 15.0, by - 15.0, 30.0, 30.0), if c.ocupado { A::IaParar } else { A::IaEnviar });
        let tinta = if pode { cor(tinta_sobre(est.acento), 1.0) } else { branco(0.4) };
        ui.icone(if c.ocupado { Ico::Parar } else { Ico::Enviar }, bx, by, 13.5, tinta);
    }

    fn desenhar_falas(&self, ui: &mut Ui<A>, est: &Estado, mut y: f32, w: f32, t: f32) {
        let c = self;
        for (i, f) in c.falas.iter().enumerate() {
            let alt = f.altura();
            // o que está fora da vista nem é desenhado
            if y + alt < TOPO_FALAS || y > TOPO_FALAS + MAX_FALAS {
                y += alt;
                continue;
            }
            match f.quem {
                Quem::Eu => {
                    let l = f.linhas.iter().map(|l| ui.tipos.larg(l, LETRA_FALA, NORMAL)).fold(0.0, f32::max);
                    let r = Ret::novo(w - 18.0 - l - 26.0, y, l + 26.0, alt - 12.0);
                    ui.caixa(r, 16.0, cor(est.acento, 1.0));
                    for (n, t) in f.linhas.iter().enumerate() {
                        ui.texto(t, r.x + 13.0, y + 8.0 + LINHA * (n as f32 + 0.5), LETRA_FALA, NORMAL, cor(tinta_sobre(est.acento), 1.0), l + 6.0);
                    }
                }
                Quem::Feito => {
                    ui.icone(Ico::Certo, 28.0, y + 8.0, 12.0, cor(0x30D158, 1.0));
                    ui.texto(&f.linhas[0], 42.0, y + 8.0, 12.5, MEDIO, branco(0.62), w - 64.0);
                }
                Quem::Ele | Quem::Erro => {
                    let tinta = if f.quem == Quem::Erro { cor(0xFF6961, 1.0) } else { branco(0.95) };
                    for (n, t) in f.linhas.iter().enumerate() {
                        ui.texto(t, 22.0, y + LINHA * (n as f32 + 0.5), LETRA_FALA, NORMAL, tinta, w - 40.0);
                    }
                    let copiou = c.copiada.is_some_and(|x| x.0 == i);
                    let r = Ret::novo(14.0, y - 4.0, w - 28.0, alt);
                    if f.quem == Quem::Ele && (copiou || ui.sobre(r)) && !(c.crescendo && i + 1 == c.falas.len()) {
                        let b = Ret::novo(w - 44.0, y - 5.0, 28.0, 26.0);
                        let s = ui.zona(b, A::IaCopiar(i));
                        ui.caixa(b, 9.0, cor(if s { 0x3A3A3E } else { 0x232326 }, 1.0));
                        ui.icone(if copiou { Ico::Certo } else { Ico::Copiar }, b.cx(), b.cy(), 13.0, branco(0.9));
                    }
                }
            }
            y += alt;
        }
        if c.pensando() {
            esperando(ui, 26.0, y + 9.0, t);
        }
    }
}

#[cfg(feature = "demo")]
impl Ilha {
    pub fn fingir_ia(&mut self, tipos: &Tipos, n: u32) {
        self.ia = Conversa::default();
        if n == 0 {
            return;
        }
        let c = &mut self.ia;
        c.nova(Quem::Eu, "abaixa o som pra 30 e abre o Spotify");
        c.nova(Quem::Feito, "Volume em 30%");
        c.nova(Quem::Feito, "Abriu Spotify");
        c.nova(Quem::Ele, "Pronto! O som está em 30% e o Spotify já abriu.");
        c.nova(Quem::Eu, "como faço pra projetar o slide só no telão, sem aparecer minhas anotações?");
        if n == 1 {
            c.ocupado = true;
            return;
        }
        c.nova(Quem::Ele, "1. Aperte Windows+P e escolha Estender.\n2. No PowerPoint, abra a aba Apresentação de Slides.\n3. Em Monitor, escolha o do telão e marque Usar Modo de Exibição do Apresentador.\n4. Aperte F5. O telão mostra o slide e o seu monitor mostra as anotações.");
        if n == 3 {
            c.nova(Quem::Eu, "fecha o Chrome");
            c.ocupado = true;
            self.ia_pede(Some("Fechar “Culto de Natal - Google Chrome”?".into()));
        }
        self.ia.medir(tipos);
        self.ia.rola = self.ia.alvo_rola;
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn sem_marcas_de_formatacao() {
        assert_eq!(super::limpar("## Oi\n**um** `dois` "), " Oi\num dois");
    }
}
