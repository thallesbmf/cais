//! Painéis de Wi-Fi e de Bluetooth, no lugar das listas do Windows.
use super::*;
use crate::bluetooth::{Aparelho, Tipo};
use crate::campo::{Campo, Pedido};
use crate::wifi::{Lista, Rede};
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

const LINHA: f32 = 46.0;
const TOPO_LISTA: f32 = 58.0;
/// Altura máxima da lista à vista; o resto rola.
const MAX_LISTA: f32 = 330.0;
const RODAPE: f32 = 46.0;

#[derive(Default)]
pub struct Redes {
    pub wifi: Lista,
    pub aparelhos: Option<Vec<Aparelho>>,
    /// Rede aberta na lista, mostrando os botões ou a senha dela.
    aberta: Option<String>,
    /// Conectando agora, com a hora em que começou.
    ligando: Option<(String, Instant)>,
    recusa: Option<(String, String)>,
    pub senha: Campo,
    /// Aparelho que está conectando ou soltando, e até quando esperar.
    mudando: Option<(String, bool, Instant)>,
    rola: f32,
    alvo_rola: f32,
}

impl Redes {
    fn lista(&self) -> &[Rede] {
        match &self.wifi {
            Lista::Redes(v) => v,
            _ => &[],
        }
    }

    /// A rede aberta está pedindo senha?
    fn pede_senha(&self, r: &Rede) -> bool {
        let recusada = self.recusa.as_ref().is_some_and(|x| x.0 == r.nome);
        self.aberta.as_ref() == Some(&r.nome) && !r.conectada && r.segura && !r.empresa && (!r.conhecida || recusada)
    }

    fn altura_rede(&self, r: &Rede) -> f32 {
        if self.aberta.as_ref() != Some(&r.nome) || self.ligando.as_ref().is_some_and(|l| l.0 == r.nome) {
            LINHA
        } else if self.pede_senha(r) {
            LINHA + if self.recusa.as_ref().is_some_and(|x| x.0 == r.nome) { 72.0 } else { 50.0 }
        } else {
            LINHA + 44.0
        }
    }

    fn conteudo_wifi(&self) -> f32 {
        self.lista().iter().map(|r| self.altura_rede(r)).sum()
    }

    pub fn altura_wifi(&self, est: &Estado) -> f32 {
        let c = match (&self.wifi, est.wifi) {
            (_, Some(false)) => 60.0,
            (Lista::Redes(v), _) if !v.is_empty() => self.conteudo_wifi().min(MAX_LISTA),
            (Lista::Negado, _) => 96.0,
            _ => 60.0,
        };
        TOPO_LISTA + c + RODAPE
    }

    pub fn altura_bluetooth(&self, est: &Estado) -> f32 {
        let c = match &self.aparelhos {
            Some(v) if !v.is_empty() && est.bluetooth != Some(false) => (v.len() as f32 * LINHA).min(MAX_LISTA),
            _ => 60.0,
        };
        TOPO_LISTA + c + RODAPE
    }

    pub fn abrir(&mut self) {
        (self.aberta, self.recusa) = (None, None);
        self.senha.limpar();
        self.senha.oculto = true;
        (self.rola, self.alvo_rola) = (0.0, 0.0);
    }

    pub fn rolar(&mut self, passos: f32, wifi: bool) {
        let c = if wifi { self.conteudo_wifi() } else { self.aparelhos.as_ref().map_or(0.0, |v| v.len() as f32 * LINHA) };
        self.alvo_rola = (self.alvo_rola - passos * 60.0).clamp(0.0, (c - MAX_LISTA).max(0.0));
    }

    /// Anda a rolagem. Devolve `true` enquanto se mexe.
    pub fn passo(&mut self, dt: f32) -> bool {
        self.rola += (self.alvo_rola - self.rola) * (1.0 - (-dt * 18.0).exp());
        if (self.alvo_rola - self.rola).abs() < 0.3 {
            self.rola = self.alvo_rola;
        }
        self.rola != self.alvo_rola
    }

    pub fn chegou_wifi(&mut self, l: Lista) {
        self.wifi = l;
        // a rede que estava aberta pode ter saído do ar
        if self.aberta.as_ref().is_some_and(|a| !self.lista().iter().any(|r| r.nome == *a)) {
            self.aberta = None;
        }
        self.rolar(0.0, true);
    }

    pub fn terminou(&mut self, rede: String, erro: Option<String>) {
        self.ligando = None;
        match erro {
            None => {
                (self.aberta, self.recusa) = (None, None);
                self.senha.limpar();
            }
            Some(e) => {
                self.aberta = Some(rede.clone());
                self.recusa = Some((rede, e));
            }
        }
    }

    pub fn chegaram_aparelhos(&mut self, v: Vec<Aparelho>) {
        if let Some((n, sim, ate)) = &self.mudando {
            let pronto = v.iter().any(|a| a.nome == *n && a.conectado == *sim);
            if pronto || Instant::now() > *ate {
                self.mudando = None;
            }
        }
        self.aparelhos = Some(v);
    }

    /// Algo muda sozinho: um aviso de "conectando" na tela.
    pub fn esperando(&self) -> bool {
        self.ligando.is_some() || self.mudando.is_some()
    }

    /// O campo de senha está na tela e quer o teclado.
    pub fn quer_teclado(&self) -> bool {
        self.ligando.is_none() && self.lista().iter().any(|r| self.pede_senha(r))
    }

    pub fn clicou_rede(&mut self, i: usize) {
        let Some(r) = self.lista().get(i).cloned() else { return };
        if self.ligando.is_some() {
            return;
        }
        if self.aberta.as_ref() == Some(&r.nome) {
            self.aberta = None;
            return;
        }
        self.senha.limpar();
        self.senha.oculto = true;
        self.recusa = None;
        self.aberta = Some(r.nome.clone());
        if r.empresa && !r.conhecida && !r.conectada {
            // redes de empresa pedem usuário, certificado...: isso só o Windows sabe fazer
            sistema::abrir("ms-availablenetworks:", "");
        }
    }

    pub fn conectar(&mut self, serv: &Servicos) {
        let Some(r) = self.lista().iter().find(|r| Some(&r.nome) == self.aberta.as_ref()).cloned() else { return };
        if self.ligando.is_some() {
            return;
        }
        let senha = match self.pede_senha(&r) {
            true if self.senha.letras.len() < 8 => {
                self.recusa = Some((r.nome, "A senha tem pelo menos 8 letras ou números".into()));
                return;
            }
            true => Some(self.senha.texto()),
            false => None,
        };
        self.recusa = None;
        self.ligando = Some((r.nome.clone(), Instant::now()));
        let _ = serv.trabalho.send(Tarefa::Conectar(r, senha));
    }

    pub fn desconectar(&mut self, serv: &Servicos) {
        self.aberta = None;
        let _ = serv.trabalho.send(Tarefa::Desconectar);
        let _ = serv.trabalho.send(Tarefa::Redes(false));
    }

    pub fn clicou_aparelho(&mut self, i: usize, serv: &Servicos) {
        let Some(a) = self.aparelhos.as_ref().and_then(|v| v.get(i)).cloned() else { return };
        if a.liga && self.mudando.is_none() {
            let sim = !a.conectado;
            self.mudando = Some((a.nome.clone(), sim, Instant::now() + Duration::from_secs(10)));
            let _ = serv.trabalho.send(Tarefa::Aparelho(a, sim));
        }
    }

    pub fn letra(&mut self, c: char) {
        self.senha.letra(c);
    }

    /// Devolve `true` se o painel deve fechar.
    pub fn tecla(&mut self, k: VIRTUAL_KEY, serv: &Servicos) -> bool {
        match self.senha.tecla(k) {
            Pedido::Enviar => self.conectar(serv),
            Pedido::Sair => return true,
            _ => {}
        }
        false
    }
}

/// Três pontos que se acendem em sequência.
pub(super) fn esperando(ui: &mut Ui<A>, x: f32, cy: f32, t: f32) {
    for i in 0..3 {
        let f = ((t * 5.0 - i as f32 * 0.9).sin() * 0.5 + 0.5) * 0.65 + 0.25;
        ui.circulo(x + i as f32 * 8.0, cy, 2.3, branco(f));
    }
}

pub(super) fn botao_texto(ui: &mut Ui<A>, r: Ret, t: &str, fundo: Color, tinta: Color, a: A) {
    let s = ui.zona(r, a);
    ui.caixa(r, r.h / 2.0, fundo);
    if s {
        ui.caixa(r, r.h / 2.0, branco(0.10));
    }
    ui.texto_meio(t, r.cx(), r.cy(), 12.5, MEDIO, tinta, r.w - 12.0);
}

impl Ilha {
    fn cabeca(&self, ui: &mut Ui<A>, est: &Estado, nome: &str, ligado: Option<bool>, liga: A) {
        let w = self.pw.alvo;
        ui.botao(Ico::SetaEsq, 28.0, 30.0, 15.0, 15.0, A::Abrir(Painel::Controle));
        ui.texto(nome, 50.0, 30.0, 16.0, FORTE, branco(1.0), 180.0);
        if let Some(l) = ligado {
            let r = Ret::novo(w - 62.0, 14.0, 48.0, 32.0);
            ui.zona(r, liga);
            ui.chave(w - 18.0, 30.0, if l { 1.0 } else { 0.0 }, est.acento);
        }
    }

    fn rodape(&self, ui: &mut Ui<A>, t: &str, a: A) {
        let (w, h) = (self.pw.alvo, self.ph.alvo);
        ui.caixa(Ret::novo(18.0, h - RODAPE + 4.0, w - 36.0, 1.0), 0.0, branco(0.09));
        let r = Ret::novo(8.0, h - RODAPE + 9.0, w - 16.0, 30.0);
        if ui.zona(r, a) {
            ui.caixa(r, 11.0, branco(0.08));
        }
        ui.texto(t, 22.0, r.cy(), 12.5, NORMAL, branco(0.66), w - 60.0);
        ui.icone(Ico::AbrirFora, w - 26.0, r.cy(), 13.0, branco(0.45));
    }

    pub(super) fn wifi(&self, ui: &mut Ui<A>, est: &Estado, pisca: bool) {
        let (w, s) = (self.pw.alvo, &self.redes);
        self.cabeca(ui, est, "Wi-Fi", est.wifi, A::Wifi);
        self.rodape(ui, "Mais ajustes de rede", A::MaisRede);
        let aviso = |ui: &mut Ui<A>, t: &str| {
            ui.texto(t, 22.0, TOPO_LISTA + 26.0, 13.0, NORMAL, branco(CINZA), w - 44.0);
        };
        let lista = match (&s.wifi, est.wifi) {
            (_, Some(false)) => return aviso(ui, "O Wi-Fi está desligado."),
            (Lista::Lendo, _) => return aviso(ui, "Procurando redes…"),
            (Lista::SemPlaca, _) => return aviso(ui, "Este computador não tem Wi-Fi."),
            (Lista::Negado, _) => {
                aviso(ui, "O Windows só mostra as redes com a");
                ui.texto("localização ligada para os aplicativos.", 22.0, TOPO_LISTA + 44.0, 13.0, NORMAL, branco(CINZA), w - 44.0);
                let r = Ret::novo(20.0, TOPO_LISTA + 60.0, 150.0, 28.0);
                botao_texto(ui, r, "Abrir a permissão", branco(0.16), branco(0.95), A::Localizacao);
                return;
            }
            (Lista::Redes(v), _) if v.is_empty() => return aviso(ui, "Nenhuma rede por perto."),
            (Lista::Redes(v), _) => v,
        };
        let alt = s.conteudo_wifi().min(MAX_LISTA);
        ui.janelinha(Ret::novo(0.0, TOPO_LISTA, w, alt), |ui| {
            let mut y = TOPO_LISTA - s.rola;
            for (i, r) in lista.iter().enumerate() {
                let h = s.altura_rede(r);
                if y + h > TOPO_LISTA && y < TOPO_LISTA + alt {
                    self.uma_rede(ui, est, i, r, y, h, pisca);
                }
                y += h;
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn uma_rede(&self, ui: &mut Ui<A>, est: &Estado, i: usize, r: &Rede, y: f32, h: f32, pisca: bool) {
        let (w, s) = (self.pw.alvo, &self.redes);
        let caixa = Ret::novo(8.0, y + 1.0, w - 16.0, h - 2.0);
        let topo = Ret { h: LINHA - 2.0, ..caixa };
        let sobre = ui.zona(topo, A::RedeWifi(i));
        if h > LINHA || sobre {
            ui.caixa(caixa, 14.0, branco(if h > LINHA { 0.09 } else { 0.07 }));
        }
        let cy = topo.cy();
        let ico = match r.sinal {
            60.. => Ico::WifiCheio,
            30.. => Ico::WifiMedio,
            _ => Ico::WifiFraco,
        };
        ui.circulo(32.0, cy, 14.0, if r.conectada { cor(est.acento, 1.0) } else { branco(0.14) });
        ui.icone(ico, 32.0, cy - 0.5, 16.0, if r.conectada { cor(tinta_sobre(est.acento), 1.0) } else { branco(0.92) });
        let ligando = s.ligando.as_ref().filter(|l| l.0 == r.nome);
        let baixo = match (r.conectada, r.conhecida) {
            _ if ligando.is_some() => "Conectando",
            (true, _) => "Conectado",
            (_, true) => "Senha guardada",
            _ => "",
        };
        let sobe = if baixo.is_empty() { 0.0 } else { 7.5 };
        ui.texto(&r.nome, 56.0, cy - sobe, 13.5, if r.conectada { FORTE } else { NORMAL }, branco(0.97), w - 120.0);
        if !baixo.is_empty() {
            let l = ui.texto(baixo, 56.0, cy + 8.5, 11.0, NORMAL, branco(0.5), w - 120.0);
            if let Some((_, desde)) = ligando {
                esperando(ui, 56.0 + l + 9.0, cy + 9.5, desde.elapsed().as_secs_f32());
            }
        }
        if r.segura {
            ui.icone(Ico::Cadeado, w - 30.0, cy, 14.0, branco(0.42));
        }
        if h <= LINHA {
            return;
        }
        let by = y + LINHA;
        let azul = (cor(est.acento, 1.0), cor(tinta_sobre(est.acento), 1.0));
        if r.conectada {
            let b = Ret::novo(w - 130.0, by + 4.0, 112.0, 30.0);
            botao_texto(ui, b, "Desconectar", branco(0.18), branco(0.97), A::SoltarWifi);
        } else if s.pede_senha(r) {
            let q = Ret::novo(18.0, by + 2.0, w - 132.0, 32.0);
            ui.caixa(q, 10.0, branco(0.12));
            ui.contorno(q, 10.0, 1.0, cor(est.acento, 0.75));
            let dentro = Ret::novo(q.x + 11.0, q.y, q.w - 42.0, q.h);
            ui.campo(dentro, &s.senha, "Senha", 13.0, Some(pisca), est.acento, A::Campo);
            let olho = if s.senha.oculto { Ico::Olho } else { Ico::OlhoNao };
            ui.botao(olho, q.x + q.w - 16.0, q.cy(), 12.0, 14.0, A::VerSenha);
            botao_texto(ui, Ret::novo(w - 106.0, by + 2.0, 88.0, 32.0), "Conectar", azul.0, azul.1, A::ConectarWifi);
            if let Some((_, e)) = s.recusa.as_ref().filter(|x| x.0 == r.nome) {
                ui.texto(e, 20.0, by + 50.0, 11.5, NORMAL, cor(0xFF8A80, 1.0), w - 40.0);
            }
        } else {
            if let Some((_, e)) = s.recusa.as_ref().filter(|x| x.0 == r.nome) {
                ui.texto(e, 20.0, by + 19.0, 11.5, NORMAL, cor(0xFF8A80, 1.0), w - 140.0);
            }
            botao_texto(ui, Ret::novo(w - 106.0, by + 4.0, 88.0, 30.0), "Conectar", azul.0, azul.1, A::ConectarWifi);
        }
    }

    pub(super) fn bluetooth(&self, ui: &mut Ui<A>, est: &Estado) {
        let (w, s) = (self.pw.alvo, &self.redes);
        self.cabeca(ui, est, "Bluetooth", est.bluetooth, A::Bluetooth);
        self.rodape(ui, "Adicionar um aparelho", A::MaisBluetooth);
        let aviso = |ui: &mut Ui<A>, t: &str| {
            ui.texto(t, 22.0, TOPO_LISTA + 26.0, 13.0, NORMAL, branco(CINZA), w - 44.0);
        };
        let lista = match (&s.aparelhos, est.bluetooth) {
            (_, Some(false)) => return aviso(ui, "O Bluetooth está desligado."),
            (_, None) => return aviso(ui, "Este computador não tem Bluetooth."),
            (None, _) => return aviso(ui, "Procurando aparelhos…"),
            (Some(v), _) if v.is_empty() => return aviso(ui, "Nenhum aparelho pareado ainda."),
            (Some(v), _) => v,
        };
        let alt = (lista.len() as f32 * LINHA).min(MAX_LISTA);
        ui.janelinha(Ret::novo(0.0, TOPO_LISTA, w, alt), |ui| {
            for (i, a) in lista.iter().enumerate() {
                let y = TOPO_LISTA - s.rola + i as f32 * LINHA;
                if y + LINHA <= TOPO_LISTA || y >= TOPO_LISTA + alt {
                    continue;
                }
                let r = Ret::novo(8.0, y + 1.0, w - 16.0, LINHA - 2.0);
                if a.liga && ui.zona(r, A::Aparelho(i)) {
                    ui.caixa(r, 14.0, branco(0.08));
                }
                let ico = match a.tipo {
                    Tipo::Som => Ico::Fone,
                    Tipo::Celular => Ico::Celular,
                    Tipo::Computador => Ico::Monitor,
                    Tipo::Mouse => Ico::Mouse,
                    Tipo::Teclado => Ico::Teclado,
                    Tipo::Joystick => Ico::Joystick,
                    Tipo::Relogio => Ico::Relogio,
                    Tipo::Outro => Ico::Bluetooth,
                };
                let cy = r.cy();
                ui.circulo(32.0, cy, 14.0, if a.conectado { cor(est.acento, 1.0) } else { branco(0.14) });
                ui.icone(ico, 32.0, cy, 15.0, if a.conectado { cor(tinta_sobre(est.acento), 1.0) } else { branco(0.92) });
                ui.texto(&a.nome, 56.0, cy - 7.5, 13.5, if a.conectado { FORTE } else { NORMAL }, branco(0.97), w - 80.0);
                let muda = s.mudando.as_ref().filter(|m| m.0 == a.nome);
                let baixo = match muda {
                    Some((_, true, _)) => "Conectando",
                    Some(_) => "Desconectando",
                    None if a.conectado && a.liga => "Conectado. Clique para soltar",
                    None if a.conectado => "Conectado",
                    None if a.liga => "Clique para conectar",
                    None => "Desconectado",
                };
                let l = ui.texto(baixo, 56.0, cy + 8.5, 11.0, NORMAL, branco(0.5), w - 80.0);
                if let Some((_, _, ate)) = muda {
                    let t = 10.0 - ate.saturating_duration_since(Instant::now()).as_secs_f32();
                    esperando(ui, 56.0 + l + 9.0, cy + 9.5, t);
                }
            }
        });
    }
}

#[cfg(feature = "demo")]
impl Redes {
    pub fn fingir(&mut self, passo: u8) {
        let r = |nome: &str, sinal, segura, conectada, conhecida| {
            let mut r = Rede::default();
            (r.nome, r.sinal, r.segura, r.conectada, r.conhecida) = (nome.into(), sinal, segura, conectada, conhecida);
            r
        };
        self.wifi = Lista::Redes(vec![
            r("Casa 5G", 90, true, true, true),
            r("Casa", 70, true, false, true),
            r("Vizinho do 302", 48, true, false, false),
            r("Café da Esquina", 35, false, false, false),
            r("TP-Link_8A21", 12, true, false, false),
        ]);
        self.aberta = Some(if passo == 0 { "Casa 5G" } else { "Vizinho do 302" }.into());
        if passo == 1 {
            "segredo123".chars().for_each(|c| _ = self.senha.letra(c));
            self.recusa = Some(("Vizinho do 302".into(), "Não conectou. Confira a senha.".into()));
        }
        let a = |nome: &str, conectado, tipo, liga| {
            let mut a = Aparelho::default();
            (a.nome, a.conectado, a.tipo, a.liga) = (nome.into(), conectado, tipo, liga);
            a
        };
        self.aparelhos = Some(vec![
            a("Fone Bluetooth", true, Tipo::Som, true),
            a("Caixa da sala", false, Tipo::Som, true),
            a("Controle sem fio", false, Tipo::Joystick, false),
            a("Mouse", true, Tipo::Mouse, false),
        ]);
    }
}
