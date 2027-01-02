//! Notificações na ilha: a que acabou de chegar, que sai da própria pílula, e a lista das guardadas.
use super::*;
use crate::notas::{self, Nota, Pedido};
use crate::texto::Tipos;

pub(super) const LARG_NOTA: f32 = 380.0;
const LARG_LISTA: f32 = 380.0;
const TOPO_LISTA: f32 = 54.0;
/// Altura máxima da lista à vista; o resto rola.
const MAX_LISTA: f32 = 448.0;
const VAZIA: f32 = 108.0;

/// O que a ilha sabe das notificações, além da lista em si.
pub struct Mural {
    atual: Option<Nota>,
    /// Até quando ela fica na tela.
    ate: Option<Instant>,
    linhas: Vec<String>,
    codigo: Option<String>,
    copiado: bool,
    pub(super) aberta: Mola,
    pub(super) alt: Mola,
    /// O conteúdo entra aos poucos quando uma toma o lugar da outra.
    pub(super) troca: Suave,
    rola: f32,
    alvo_rola: f32,
}

impl Default for Mural {
    fn default() -> Self {
        Mural {
            atual: None,
            ate: None,
            linhas: vec![],
            codigo: None,
            copiado: false,
            aberta: Mola::nova(0.0, 330.0, 26.0).fina(),
            alt: mola_forma(68.0),
            troca: Suave::nova(1.0, 14.0),
            rola: 0.0,
            alvo_rola: 0.0,
        }
    }
}

/// "agora", "5 min", "14:02", "ontem" ou o dia.
fn ha_quanto(quando: i64, agora: i64) -> String {
    let s = (agora - quando) / 10_000_000;
    if s < 60 {
        return "agora".into();
    }
    if s < 3600 {
        return format!("{} min", s / 60);
    }
    let local = |t: i64| {
        use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
        let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        unsafe {
            let _ = FileTimeToSystemTime(&f, &mut u);
            let _ = SystemTimeToTzSpecificLocalTime(None, &u, &mut l);
        }
        l
    };
    let dia = |t: &windows::Win32::Foundation::SYSTEMTIME| (t.wYear, t.wMonth, t.wDay);
    let (q, h, o) = (local(quando), local(agora), local(agora - 864_000_000_000));
    if dia(&q) == dia(&h) {
        format!("{:02}:{:02}", q.wHour, q.wMinute)
    } else if dia(&q) == dia(&o) {
        "ontem".into()
    } else {
        format!("{:02}/{:02}", q.wDay, q.wMonth)
    }
}

impl Mural {
    fn altura_nota(&self) -> f32 {
        let texto = 45.0 + 16.5 * self.linhas.len() as f32;
        texto.max(68.0) + if self.codigo.is_some() { 38.0 } else { 0.0 }
    }

    /// O que falta para fechar, ou o conteúdo ainda entrando.
    pub(super) fn passo(&mut self, dt: f32) -> bool {
        self.aberta.ir(if self.ate.is_some() { 1.0 } else { 0.0 });
        self.alt.ir(self.altura_nota());
        self.rola += (self.alvo_rola - self.rola) * (1.0 - (-dt * 18.0).exp());
        if (self.alvo_rola - self.rola).abs() < 0.3 {
            self.rola = self.alvo_rola;
        }
        let mexe = self.aberta.passo(dt) | self.alt.passo(dt) | self.troca.passo(dt) | (self.rola != self.alvo_rola);
        if self.ate.is_none() && self.aberta.v < 0.01 {
            self.atual = None;
        }
        mexe
    }

    pub(super) fn na_tela(&self) -> bool {
        self.ate.is_some()
    }
}

/// A altura de uma notificação na lista, e a da lista inteira.
fn altura_de(n: &Nota) -> f32 {
    match n.linhas.as_ref().map_or(0, |l| l.len()) {
        0 => 48.0,
        l => 40.0 + 15.5 * l as f32,
    }
}

fn altura_de_todas(est: &Estado) -> f32 {
    est.notas.iter().map(altura_de).sum()
}

impl Ilha {
    pub(super) fn altura_notas(&self, est: &Estado) -> f32 {
        TOPO_LISTA + if est.notas.is_empty() { VAZIA } else { altura_de_todas(est).min(MAX_LISTA) + 10.0 }
    }

    /// A ilha pode mostrar uma notificação agora?
    pub fn pode_notificar(&self, est: &Estado) -> bool {
        est.cfg.notas && self.cam.visivel() && self.painel.is_none()
    }

    /// Uma notificação acabou de chegar: ela sai da pílula.
    pub fn notificar(&mut self, n: Nota, est: &Estado, tipos: &Tipos) {
        let m = &mut self.mural;
        let mostra = est.cfg.notas_texto;
        m.codigo = n.codigo().filter(|_| mostra);
        m.copiado = false;
        m.linhas = if mostra { tipos.quebrar(&n.texto, 12.5, NORMAL, LARG_NOTA - 68.0 - 20.0, 3) } else { vec!["Nova notificação".into()] };
        if m.ate.is_some() {
            m.troca.saltar(0.0);
        } else {
            m.alt.saltar(m.altura_nota());
            m.troca.saltar(1.0);
        }
        m.troca.ir(1.0);
        m.ate = Some(Instant::now() + Duration::from_secs_f32(est.cfg.notas_tempo));
        m.atual = Some(n);
        self.aviso_ate = None;
        self.sujo = true;
    }

    /// Congela a animação de uma notificação, para as cenas de teste.
    #[cfg(feature = "demo")]
    pub fn parar_nota(&mut self) {
        self.mural.ate = Some(Instant::now() + Duration::from_secs(600));
    }

    /// Qual está na tela agora.
    pub fn nota_atual(&self) -> Option<i64> {
        self.mural.ate.and(self.mural.atual.as_ref()).map(|n| n.id)
    }

    pub fn recolher_nota(&mut self) {
        self.mural.ate = None;
        self.sujo = true;
    }

    /// Reparte em linhas o texto das que chegaram na lista. `todas`: refaz também as que já estavam.
    pub fn medir_notas(&mut self, est: &mut Estado, tipos: &Tipos, todas: bool) {
        let mostra = est.cfg.notas_texto;
        for n in est.notas.iter_mut().filter(|n| todas || n.linhas.is_none()) {
            n.linhas = Some(if mostra { tipos.quebrar(&n.texto, 12.0, NORMAL, LARG_LISTA - 60.0 - 24.0, 2) } else { vec!["Nova notificação".into()] });
        }
        self.rolar_notas(0.0, est);
        self.sujo = true;
    }

    pub(super) fn rolar_notas(&mut self, passos: f32, est: &Estado) {
        let sobra = (altura_de_todas(est) - MAX_LISTA).max(0.0);
        self.mural.alvo_rola = (self.mural.alvo_rola - passos * 70.0).clamp(0.0, sobra);
        self.sujo = true;
    }

    pub(super) fn abrir_notas(&mut self, est: &mut Estado) {
        (self.mural.rola, self.mural.alvo_rola) = (0.0, 0.0);
        self.mural.ate = None;
        est.quieto = notas::quieto();
        est.notas.iter_mut().for_each(|n| n.lida = true);
    }

    pub(super) fn batida_da_nota(&mut self, agora: Instant) {
        let Some(t) = self.mural.ate else { return };
        // com o mouse em cima ela espera; quando ele sai, ainda fica um pouco
        if self.mouse.is_some() && !self.mural.copiado {
            self.mural.ate = Some(t.max(agora + Duration::from_millis(1800)));
        } else if t <= agora {
            self.recolher_nota();
        }
    }

    /// Há uma na tela, para a câmera saber se precisa olhar.
    pub fn nota_na_tela(&self) -> bool {
        self.mural.na_tela()
    }

    /// A câmera demora a ligar: a pessoa ainda precisa ter tempo de fazer o gesto.
    pub fn nota_espera(&mut self) {
        if let Some(t) = self.mural.ate.filter(|_| !self.mural.copiado) {
            self.mural.ate = Some(t.max(Instant::now() + Duration::from_millis(3000)));
        }
        self.sujo = true;
    }

    /// O gesto só recolhe: se foi engano, ela continua na lista.
    pub fn nota_jogada(&mut self) {
        if self.mural.na_tela() {
            self.recolher_nota();
        }
    }

    pub(super) fn agir_nota(&mut self, a: A, est: &mut Estado, serv: &Servicos) {
        // a da tela também está na lista
        let da_tela = || self.mural.atual.as_ref().and_then(|n| est.notas.iter().position(|x| x.id == n.id));
        match a {
            A::NotaAbrir | A::NotaDaLista(_) => {
                let n = match a {
                    A::NotaDaLista(i) => (i < est.notas.len()).then(|| est.notas.remove(i)),
                    _ => da_tela().map(|i| est.notas.remove(i)).or_else(|| self.mural.atual.clone()),
                };
                if let Some(q) = n.as_ref().and_then(crate::zap::de_qual) {
                    (est.zap.clicou, est.zap.abrir) = (Some(q), true);
                    self.recolher_nota();
                    return self.fechar();
                }
                if n.as_ref().is_some_and(|n| n.e_nossa()) {
                    self.recolher_nota();
                    if n.is_some_and(|n| n.titulo == "Faro") {
                        self.abrir(Painel::Assistente, est, serv);
                    }
                    return;
                }
                if let Some(n) = n {
                    serv.notas(Pedido::Abrir(Box::new(n.clone())));
                    serv.notas(Pedido::Tirar(Box::new(n)));
                }
                self.recolher_nota();
                self.fechar();
            }
            A::NotaFechar | A::NotaTirar(_) => {
                let i = if let A::NotaTirar(i) = a { Some(i).filter(|i| *i < est.notas.len()) } else { da_tela() };
                if let Some(i) = i {
                    serv.notas(Pedido::Tirar(Box::new(est.notas.remove(i))));
                }
                if a == A::NotaFechar {
                    self.recolher_nota();
                }
                self.rolar_notas(0.0, est);
            }
            A::NotaCodigo => {
                if let Some(c) = &self.mural.codigo {
                    crate::campo::copiar(c);
                    self.mural.copiado = true;
                    self.mural.ate = Some(Instant::now() + Duration::from_millis(1300));
                }
            }
            A::NotasLimpar => {
                let mut apps: Vec<String> = est.notas.drain(..).map(|n| n.app).collect();
                apps.sort();
                apps.dedup();
                serv.notas(Pedido::Limpar(apps));
                self.rolar_notas(0.0, est);
            }
            A::NotasQuieto => {
                est.quieto = !est.quieto;
                serv.notas(Pedido::Quieto(est.quieto));
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ desenho

    /// A foto de quem mandou com o ícone do app no canto, ou só o ícone.
    fn rosto(&self, ui: &mut Ui<A>, n: &Nota, r: Ret, com_foto: bool) {
        let icone = |ui: &mut Ui<A>, r: Ret| match &n.icone {
            Some(i) => ui.imagem(i.para(r.w * ui.e), r, 0.0),
            None => {
                ui.caixa(r, r.h * 0.26, branco(0.16));
                ui.icone(Ico::Sino, r.cx(), r.cy(), r.h * 0.55, branco(0.9));
            }
        };
        match n.foto.as_ref().filter(|_| com_foto) {
            Some(f) => {
                ui.imagem(f, r, if n.redonda { r.h / 2.0 } else { r.h * 0.26 });
                let l = r.h * 0.42;
                let c = Ret::novo(r.x + r.w - l * 0.78, r.y + r.h - l * 0.78, l, l);
                ui.caixa(c.folga(1.8), l * 0.30 + 1.8, cor(0x000000, 1.0));
                icone(ui, c);
            }
            None => icone(ui, r),
        }
    }

    pub(super) fn nota(&self, ui: &mut Ui<A>, est: &Estado) {
        let Some(n) = &self.mural.atual else { return };
        let (w, h) = (LARG_NOTA, self.mural.alt.alvo);
        let mostra = est.cfg.notas_texto;
        let sobre = ui.zona(Ret::novo(0.0, 0.0, w, h), A::NotaAbrir);
        self.rosto(ui, n, Ret::novo(14.0, 13.0, 42.0, 42.0), mostra);
        // o bloco de texto fica no meio da altura da foto quando é curto
        let y = if self.mural.linhas.len() < 2 { 25.0 } else { 22.5 };
        let quanto = ha_quanto(n.quando, notas::agora());
        match sobre {
            true => ui.botao(Ico::Fechar, w - 23.0, y, 11.0, 11.0, A::NotaFechar),
            false => ui.texto_dir(&quanto, w - 17.0, y, 11.0, NORMAL, branco(0.42), 60.0),
        }
        // a pessoa sempre sabe quando a câmera está olhando
        if est.gesto.ligada {
            ui.icone(Ico::Camera, w - 23.0, y + 21.0, 13.0, cor(0x5BE37D, 0.95));
        }
        ui.texto(if mostra { &n.titulo } else { &n.nome }, 68.0, y, 13.5, FORTE, branco(1.0), w - 68.0 - 66.0);
        for (i, l) in self.mural.linhas.iter().enumerate() {
            ui.texto(l, 68.0, y + 18.5 + 16.5 * i as f32, 12.5, NORMAL, branco(0.76), w - 68.0 - 18.0);
        }
        if let Some(c) = &self.mural.codigo {
            let t = if self.mural.copiado { "Copiado".to_string() } else { format!("Copiar {c}") };
            let r = Ret::novo(68.0, h - 42.0, ui.tipos.larg(&t, 12.5, FORTE) + 28.0, 28.0);
            let s = ui.zona(r, A::NotaCodigo);
            ui.caixa(r, 14.0, if self.mural.copiado { cor(est.acento, 1.0) } else { branco(if s { 0.24 } else { 0.15 }) });
            let tinta = if self.mural.copiado { cor(tinta_sobre(est.acento), 1.0) } else { branco(1.0) };
            ui.texto_meio(&t, r.cx(), r.cy(), 12.5, FORTE, tinta, r.w);
        }
    }

    pub(super) fn lista_de_notas(&self, ui: &mut Ui<A>, est: &Estado) {
        let w = self.pw.alvo;
        ui.texto("Notificações", 20.0, 29.0, 15.0, FORTE, branco(1.0), 160.0);
        let q = est.quieto;
        ui.circulo(w - 32.0, 29.0, 15.0, if q { cor(est.acento, 1.0) } else { branco(0.13) });
        if ui.zona(Ret::novo(w - 47.0, 14.0, 30.0, 30.0), A::NotasQuieto) {
            ui.circulo(w - 32.0, 29.0, 15.0, branco(0.10));
        }
        ui.icone(Ico::Lua, w - 32.0, 29.0, 15.0, if q { cor(tinta_sobre(est.acento), 1.0) } else { branco(0.92) });
        if est.notas.is_empty() {
            let cy = TOPO_LISTA + 34.0;
            ui.icone(if q { Ico::SinoMudo } else { Ico::Sino }, w / 2.0, cy, 24.0, branco(0.36));
            let t = if q { "Não incomodar está ligado" } else { "Nenhuma notificação" };
            ui.texto_meio(t, w / 2.0, cy + 30.0, 13.0, MEDIO, branco(0.62), w - 40.0);
            return;
        }
        let r = Ret::novo(w - 122.0, 16.0, 66.0, 26.0);
        let s = ui.zona(r, A::NotasLimpar);
        ui.caixa(r, 13.0, branco(if s { 0.22 } else { 0.13 }));
        ui.texto_meio("Limpar", r.cx(), r.cy(), 12.0, MEDIO, branco(0.95), 66.0);
        let conteudo = altura_de_todas(est);
        if conteudo <= MAX_LISTA {
            return self.linhas_das_notas(ui, est, TOPO_LISTA);
        }
        ui.janelinha(Ret::novo(0.0, TOPO_LISTA, w, MAX_LISTA), |ui| self.linhas_das_notas(ui, est, TOPO_LISTA - self.mural.rola));
        let h = MAX_LISTA * MAX_LISTA / conteudo;
        let y = TOPO_LISTA + (MAX_LISTA - h) * (self.mural.rola / (conteudo - MAX_LISTA)).clamp(0.0, 1.0);
        ui.caixa(Ret::novo(w - 6.0, y, 3.0, h), 1.5, branco(0.25));
    }

    fn linhas_das_notas(&self, ui: &mut Ui<A>, est: &Estado, mut y: f32) {
        let (w, agora, mostra) = (self.pw.alvo, notas::agora(), est.cfg.notas_texto);
        for (i, n) in est.notas.iter().enumerate() {
            let t = n.linhas.as_deref().unwrap_or_default();
            let r = Ret::novo(8.0, y, w - 16.0, altura_de(n));
            y += r.h;
            if r.y + r.h < TOPO_LISTA || r.y > TOPO_LISTA + MAX_LISTA {
                continue;
            }
            let sobre = ui.zona(r, A::NotaDaLista(i));
            if sobre {
                ui.caixa(r, 15.0, branco(0.09));
            }
            self.rosto(ui, n, Ret::novo(18.0, r.y + 8.0, 32.0, 32.0), mostra);
            let cy = if t.is_empty() { r.cy() } else { r.y + 16.0 };
            match sobre {
                true => ui.botao(Ico::Fechar, w - 26.0, cy + 1.0, 10.5, 10.5, A::NotaTirar(i)),
                false => ui.texto_dir(&ha_quanto(n.quando, agora), w - 20.0, cy, 11.0, NORMAL, branco(0.42), 60.0),
            }
            ui.texto(if mostra { &n.titulo } else { &n.nome }, 60.0, cy, 13.0, FORTE, branco(0.97), w - 60.0 - 70.0);
            for (j, l) in t.iter().enumerate() {
                ui.texto(l, 60.0, cy + 17.0 + 15.5 * j as f32, 12.0, NORMAL, branco(0.62), w - 60.0 - 22.0);
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn diz_ha_quanto_tempo() {
        let agora = notas::agora();
        let s = |s: i64| ha_quanto(agora - s * 10_000_000, agora);
        assert_eq!((s(0).as_str(), s(59).as_str(), s(61).as_str(), s(3540).as_str()), ("agora", "agora", "1 min", "59 min"));
        // relógio atrasado do app não vira número negativo
        assert_eq!(s(-30), "agora");
        assert!(s(86400 * 5).contains('/'));
    }
}
