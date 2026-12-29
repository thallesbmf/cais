//! A dock: apps fixados e abertos, com a onda de zoom que segue o mouse.
use std::sync::Arc;
use std::time::Instant;
use tiny_skia::{Pixmap, Transform};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::anim::*;
use crate::apps::{self, Aviso, Ficha, Fixado, Quem};
use crate::casca::Pedido;
use crate::config::{Config, Lado};
use crate::cristal::{Cristal, Placa};
use crate::grafico::*;
use crate::icones::Ico;
use crate::imagens::Icone;
use crate::janela::{self, Camada, Monitor};
use crate::menu::Para;
use crate::sons::{self, Quando};
use crate::texto::*;
use crate::ui::*;
use crate::vidro;
use crate::{Estado, Servicos};

const VAO: f32 = 5.0;
const BORDA_X: f32 = 9.0;
const EM_CIMA: f32 = 8.0;
const EM_BAIXO: f32 = 10.0;
const CHAO: f32 = 8.0;
const ETIQUETA: f32 = 40.0;
/// Nos lados da tela a etiqueta sai deitada, e precisa de mais espaço.
const ETIQUETA_LADO: f32 = 320.0;
const PULO: f32 = 0.62;

/// Quanto a dock avança para dentro da tela, em pontos.
pub fn grossura(tam: f32) -> f32 {
    tam + EM_CIMA + EM_BAIXO + CHAO
}

/// Toda a conta da dock é feita com ela deitada, com o chão embaixo e o `x` a partir do meio. Nos
/// lados da tela ela gira só na hora de desenhar e de ler o mouse.
#[derive(Clone, Copy)]
struct Giro {
    lado: Lado,
    /// Da beirada de dentro da janela até a beirada da tela.
    alt: f32,
    /// Do começo da janela até o meio da dock.
    meio: f32,
}

impl Giro {
    fn ret(&self, r: Ret) -> Ret {
        match self.lado {
            Lado::Baixo => Ret { x: r.x + self.meio, ..r },
            Lado::Esquerda => Ret::novo(self.alt - r.y - r.h, r.x + self.meio, r.h, r.w),
            Lado::Direita => Ret::novo(r.y, r.x + self.meio, r.h, r.w),
        }
    }
    fn ponto(&self, x: f32, y: f32) -> (f32, f32) {
        let r = self.ret(Ret::novo(x, y, 0.0, 0.0));
        (r.x, r.y)
    }
    /// Da janela de volta para a dock deitada.
    fn volta(&self, (x, y): (f32, f32)) -> (f32, f32) {
        match self.lado {
            Lado::Baixo => (x - self.meio, y),
            Lado::Esquerda => (y - self.meio, self.alt - x),
            Lado::Direita => (y - self.meio, x),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tipo {
    Inicio,
    App,
    Linha,
    Lixeira,
}

pub struct Item {
    pub tipo: Tipo,
    pub quem: Quem,
    pub nome: String,
    pub abrir: String,
    pub fixado: bool,
    pub janelas: Vec<HWND>,
    pub icone: Option<Arc<Icone>>,
    pub chave: u32,
    aparece: Mola,
    saindo: bool,
    pula_desde: Option<Instant>,
    pula_ate: Option<Instant>,
    atencao: bool,
    /// Mensagens não lidas, pelo que o próprio app escreve no título da janela.
    aviso: Option<Aviso>,
    /// Cresce quando o número aparece ou muda.
    salto: Mola,
    desvio: Mola,
    /// centro e tamanho no último quadro
    cx: f32,
    lado: f32,
}

impl Item {
    fn novo(tipo: Tipo, chave: u32) -> Item {
        Item {
            tipo,
            quem: Quem::default(),
            nome: String::new(),
            abrir: String::new(),
            fixado: false,
            janelas: vec![],
            icone: None,
            chave,
            aparece: Mola::nova(0.0, 300.0, 26.0).fina(),
            saindo: false,
            pula_desde: None,
            pula_ate: None,
            atencao: false,
            aviso: None,
            salto: Mola::nova(0.0, 380.0, 17.0).fina(),
            desvio: Mola::nova(0.0, 420.0, 32.0),
            cx: 0.0,
            lado: 0.0,
        }
    }

    /// Altura do pulo agora (0 a 1). `None` quando já pode parar.
    fn altura_pulo(&mut self, agora: Instant) -> Option<f32> {
        let ini = self.pula_desde?;
        let t = agora.duration_since(ini).as_secs_f32() / PULO;
        let acabou = self.pula_ate.is_none_or(|a| agora >= a);
        // para sempre no chão, nunca no meio do salto
        if acabou && t.fract() < 0.06 && t > 0.9 {
            self.pula_desde = None;
            return None;
        }
        let f = t.fract();
        Some(4.0 * f * (1.0 - f))
    }

    fn pular(&mut self, segundos: f32) {
        let agora = Instant::now();
        if self.pula_desde.is_none() {
            self.pula_desde = Some(agora);
        }
        self.pula_ate = Some(agora + std::time::Duration::from_secs_f32(segundos));
    }
}

/// O que um clique na dock pede para quem cuida dela.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gesto {
    Nada,
    /// Abrir o menu do item, a partir deste ponto da tela.
    Menu(Option<u32>, i32, i32, Para),
    /// A ordem ou a lista de fixados mudou.
    Fixados,
    /// O botão Iniciar.
    Inicio,
}

pub struct Dock {
    pub cam: Camada,
    /// Tira invisível na beirada da tela, que chama a dock de volta.
    pub gatilho: Camada,
    pub itens: Vec<Item>,
    proxima_chave: u32,
    mouse: Option<(f32, f32)>,
    mx: f32,
    ativo: Mola,
    desce: Mola,
    pub coberta: bool,
    pub cheia: bool,
    /// O menu está aberto: a dock espera ele fechar para se esconder.
    pub segura: bool,
    /// Fica à vista sem perder o zoom (menu Iniciar aberto).
    pub presa: bool,
    zonas: Vec<Zona<u32>>,
    apertada: Option<(u32, f32, f32)>,
    arrastando: Option<u32>,
    pub vidro: Option<Arc<Pixmap>>,
    /// O vidro que mostra o que está atrás. Sem ele, vale a cópia do papel de parede.
    pub cristal: Option<Cristal>,
    lixeira_cheia: bool,
    /// Volume que a roda do mouse acabou de mudar: de que app, quanto, mudo e até quando mostrar.
    volume: Option<(u32, f32, bool, Instant)>,
    primeira: bool,
    pub sujo: bool,
    e: f32,
    lado: Lado,
    /// O comprimento da janela, em pixels.
    larg_px: i32,
    alt: f32,
    placa: Ret,
    /// O tamanho dos ícones agora: menor que o do ajuste quando não cabem todos.
    tam: f32,
}

impl Dock {
    pub fn nova(cam: Camada, gatilho: Camada) -> Dock {
        Dock {
            cam,
            gatilho,
            itens: vec![],
            proxima_chave: 1,
            mouse: None,
            mx: 0.0,
            ativo: Mola::nova(0.0, 260.0, 27.0).fina(),
            desce: Mola::nova(1.0, 260.0, 27.0).fina(),
            coberta: false,
            cheia: false,
            segura: false,
            presa: false,
            zonas: vec![],
            apertada: None,
            arrastando: None,
            vidro: None,
            cristal: None,
            lixeira_cheia: false,
            volume: None,
            primeira: true,
            sujo: true,
            e: 1.0,
            lado: Lado::Baixo,
            larg_px: 1,
            alt: 1.0,
            placa: Ret::default(),
            tam: 50.0,
        }
    }

    fn criar(&mut self, tipo: Tipo) -> Item {
        self.proxima_chave += 1;
        Item::novo(tipo, self.proxima_chave)
    }

    fn por_chave(&self, c: u32) -> Option<usize> {
        self.itens.iter().position(|i| i.chave == c)
    }

    pub fn item(&self, c: u32) -> Option<&Item> {
        self.itens.iter().find(|i| i.chave == c)
    }

    // ------------------------------------------------------------ lista

    /// Monta a dock com os apps fixados (ao abrir e quando os ajustes mudam).
    pub fn montar(&mut self, cfg: &Config, serv: &Servicos) {
        let mut antigos = std::mem::take(&mut self.itens);
        let mut pega = |s: &mut Dock, tipo: Tipo, q: Option<&Quem>| {
            let i = antigos.iter().position(|i| i.tipo == tipo && q.is_none_or(|q| i.quem == *q));
            i.map(|i| antigos.remove(i)).unwrap_or_else(|| s.criar(tipo))
        };
        let mut v = vec![pega(self, Tipo::Inicio, None)];
        v[0].nome = "Iniciar".into();
        for f in &cfg.fixados {
            let mut i = pega(self, Tipo::App, Some(&f.quem));
            (i.quem, i.nome, i.abrir, i.fixado) = (f.quem.clone(), f.nome.clone(), f.abrir.clone(), true);
            v.push(i);
        }
        antigos.retain(|i| i.tipo == Tipo::App && !i.janelas.is_empty());
        for mut i in antigos {
            i.fixado = false;
            v.push(i);
        }
        if cfg.lixeira {
            let mut l = self.criar(Tipo::Linha);
            l.chave = u32::MAX - 1;
            v.push(l);
            let mut x = self.criar(Tipo::Lixeira);
            (x.nome, x.abrir) = ("Lixeira".into(), "shell:RecycleBinFolder".into());
            v.push(x);
        }
        self.itens = v;
        self.arrumar_linha();
        for i in &mut self.itens {
            i.aparece.ir(1.0);
            if self.primeira {
                i.aparece.saltar(1.0);
            }
        }
        self.pedir_icones(serv);
        self.sujo = true;
    }

    fn pedir_icones(&mut self, serv: &Servicos) {
        for i in &self.itens {
            let q = match i.tipo {
                Tipo::App if i.icone.is_none() => i.quem.clone(),
                Tipo::Lixeira => Quem::default(),
                _ => continue,
            };
            let abrir = if i.tipo == Tipo::Lixeira { apps::LIXEIRA.to_string() } else { i.abrir.clone() };
            let _ = serv.casca.send(Pedido::Detalhe {
                chave: i.chave,
                abrir,
                quem: q,
                janela: i.janelas.first().map(|h| h.0 as isize).unwrap_or(0),
            });
        }
    }

    /// A linha entre fixados e abertos só existe quando há abertos que não estão fixados.
    fn arrumar_linha(&mut self) {
        const MEIO: u32 = u32::MAX;
        let quer = self.itens.iter().any(|i| i.tipo == Tipo::App && !i.fixado && !i.saindo);
        let tem = self.por_chave(MEIO);
        match (quer, tem) {
            (true, None) => {
                let onde = self
                    .itens
                    .iter()
                    .position(|i| i.tipo == Tipo::App && !i.fixado)
                    .unwrap_or(self.itens.len());
                let mut l = Item::novo(Tipo::Linha, MEIO);
                l.aparece.ir(1.0);
                self.itens.insert(onde, l);
            }
            (true, Some(k)) => {
                self.itens[k].saindo = false;
                self.itens[k].aparece.ir(1.0);
                let l = self.itens.remove(k);
                let onde = self.itens.iter().position(|i| i.tipo == Tipo::App && !i.fixado).unwrap_or(k);
                self.itens.insert(onde, l);
            }
            (false, Some(k)) => {
                self.itens[k].saindo = true;
                self.itens[k].aparece.ir(0.0);
            }
            _ => {}
        }
    }

    /// Distribui as janelas abertas pelos apps.
    pub fn atualizar(&mut self, abertas: Vec<(HWND, Quem)>, serv: &Servicos) {
        let antes: Vec<(u32, usize)> = self.itens.iter().map(|i| (i.chave, i.janelas.len())).collect();
        for i in &mut self.itens {
            i.janelas.clear();
        }
        for (h, q) in abertas {
            let achou = self.itens.iter_mut().find(|i| i.tipo == Tipo::App && !i.saindo && apps::mesmo(&i.quem, &q));
            if let Some(i) = achou {
                i.janelas.push(h);
                if i.quem.exe.is_empty() {
                    i.quem.exe = q.exe;
                }
                continue;
            }
            let mut i = self.criar(Tipo::App);
            i.nome = apps::arquivo_de(&q.exe).trim_end_matches(".exe").to_string();
            i.abrir = if q.id.is_empty() { q.exe.clone() } else { format!("shell:AppsFolder\\{}", q.id) };
            (i.quem, i.janelas) = (q, vec![h]);
            i.aparece.ir(1.0);
            if self.primeira {
                i.aparece.saltar(1.0);
            }
            let fim = self.itens.iter().rposition(|x| x.tipo == Tipo::App).map(|p| p + 1).unwrap_or(1);
            let _ = serv.casca.send(Pedido::Detalhe {
                chave: i.chave,
                abrir: String::new(),
                quem: i.quem.clone(),
                janela: h.0 as isize,
            });
            self.itens.insert(fim, i);
        }
        for i in &mut self.itens {
            if i.tipo != Tipo::App {
                continue;
            }
            let eram = antes.iter().find(|a| a.0 == i.chave).map(|a| a.1).unwrap_or(0);
            if i.janelas.len() > eram {
                i.pula_ate = None; // abriu: termina o pulo em que está e para
            }
            if i.janelas.is_empty() {
                i.atencao = false;
                if !i.fixado && i.pula_desde.is_none() {
                    i.saindo = true;
                    i.aparece.ir(0.0);
                }
            }
        }
        self.primeira = false;
        self.arrumar_linha();
        self.sujo = true;
    }

    /// Confere de tempos em tempos, para o caso de um aviso do Windows ter se perdido.
    pub fn atualizar_se_mudou(&mut self, abertas: Vec<(HWND, Quem)>, serv: &Servicos) {
        let tenho: usize = self.itens.iter().map(|i| i.janelas.len()).sum();
        let iguais = tenho == abertas.len() && abertas.iter().all(|(h, _)| self.itens.iter().any(|i| i.janelas.contains(h)));
        if !iguais {
            self.atualizar(abertas, serv);
        }
    }

    pub fn detalhe(&mut self, chave: u32, f: Ficha) {
        if let Some(k) = self.por_chave(chave) {
            let i = &mut self.itens[k];
            if i.tipo == Tipo::App && !i.fixado {
                if let Some(n) = f.nome {
                    i.nome = n;
                }
                if let Some(a) = f.abrir {
                    i.abrir = a;
                }
            }
            if let Some(x) = f.icone {
                i.icone = Some(Arc::new(x));
            }
            self.sujo = true;
        }
    }

    pub fn lixeira(&mut self, cheia: bool, serv: &Servicos) {
        if cheia != self.lixeira_cheia {
            self.lixeira_cheia = cheia;
            self.pedir_icones(serv);
        }
    }

    /// Um app piscou pedindo atenção.
    pub fn chamou(&mut self, h: HWND) {
        if let Some(i) = self.itens.iter_mut().find(|i| i.janelas.contains(&h)) {
            if unsafe { GetForegroundWindow() } != h && !i.atencao {
                i.atencao = true;
                i.pular(PULO * 2.5);
                self.sujo = true;
            }
        }
    }

    pub fn veio_para_frente(&mut self, h: HWND) -> Option<&Quem> {
        let i = self.itens.iter_mut().find(|i| i.janelas.contains(&h))?;
        self.sujo |= i.atencao;
        i.atencao = false;
        Some(&i.quem)
    }

    /// Os números de mensagens de agora.
    pub fn avisos(&mut self, v: &[(Quem, Aviso)]) {
        for i in self.itens.iter_mut().filter(|i| i.tipo == Tipo::App) {
            let novo = v.iter().filter(|a| apps::mesmo(&i.quem, &a.0)).map(|a| a.1).max();
            if novo != i.aviso {
                if novo.is_some() {
                    i.salto.saltar(if i.aviso.is_some() { 0.7 } else { 0.0 });
                }
                i.salto.ir(if novo.is_some() { 1.0 } else { 0.0 });
                (i.aviso, self.sujo) = (novo, true);
            }
        }
    }

    #[cfg(feature = "demo")]
    pub fn fingir(&mut self, icones: Vec<Arc<Icone>>) {
        let avisos = [Some(Aviso::Numero(3)), Some(Aviso::Numero(27)), Some(Aviso::Numero(240)), Some(Aviso::Ponto), None];
        self.itens.retain(|i| i.tipo != Tipo::App);
        for (n, x) in icones.into_iter().enumerate() {
            let mut i = self.criar(Tipo::App);
            (i.nome, i.icone, i.aviso, i.fixado) = (format!("Conversa {n}"), Some(x), avisos.get(n).copied().flatten(), true);
            i.aparece.saltar(1.0);
            i.salto.saltar(1.0);
            if n == 0 {
                self.volume = Some((i.chave, 0.64, false, Instant::now() + std::time::Duration::from_secs(60)));
            }
            self.itens.insert(1 + n, i);
        }
        self.desce.saltar(0.0);
        self.coberta = false;
        self.fingir_mouse();
    }

    #[cfg(feature = "demo")]
    pub fn fingir_mouse(&mut self) {
        self.ativo.saltar(1.0);
        self.mx = -tam_falso() * 2.0;
        self.mouse = Some((self.mx, self.alt - 30.0));
    }

    /// O app sob o mouse, se ele pode estar com o som aberto.
    pub fn app_sob_o_mouse(&self) -> Option<&Item> {
        let c = self.zona_em(self.mouse?)?;
        self.item(c).filter(|i| i.tipo == Tipo::App && !(i.janelas.is_empty() && i.quem.exe.is_empty()))
    }

    pub fn mostrar_volume(&mut self, chave: u32, (v, mudo): (f32, bool)) {
        self.volume = Some((chave, v, mudo, Instant::now() + std::time::Duration::from_millis(1400)));
        self.sujo = true;
    }

    pub fn precisa_batida(&self) -> bool {
        self.volume.is_some()
    }

    pub fn batida(&mut self) {
        if self.volume.is_some_and(|v| v.3 <= Instant::now()) {
            (self.volume, self.sujo) = (None, true);
        }
    }

    pub fn fixados(&self) -> Vec<Fixado> {
        self.itens
            .iter()
            .filter(|i| i.tipo == Tipo::App && i.fixado)
            .map(|i| Fixado { nome: i.nome.clone(), abrir: i.abrir.clone(), quem: i.quem.clone() })
            .collect()
    }

    pub fn fixar(&mut self, c: u32, sim: bool) {
        let Some(k) = self.por_chave(c) else { return };
        let mut i = self.itens.remove(k);
        i.fixado = sim;
        if !sim && i.janelas.is_empty() {
            i.saindo = true;
            i.aparece.ir(0.0);
        }
        let ultimo_fixado = self.itens.iter().rposition(|x| x.fixado).map(|p| p + 1).unwrap_or(1);
        let onde = match (sim, i.saindo) {
            (true, _) => ultimo_fixado,
            (_, true) => k,
            _ => self.itens.iter().rposition(|x| x.tipo == Tipo::App).map(|p| p + 1).unwrap_or(1),
        };
        self.itens.insert(onde.min(self.itens.len()), i);
        self.arrumar_linha();
        self.sujo = true;
    }

    /// Fixa um app escolhido no menu Iniciar.
    pub fn fixar_novo(&mut self, nome: String, abrir: String, id: String, exe: String, serv: &Servicos) {
        let quem = Quem { id, exe };
        if let Some(c) = self.itens.iter().find(|i| i.tipo == Tipo::App && apps::mesmo(&i.quem, &quem)).map(|i| i.chave) {
            return self.fixar(c, true);
        }
        let mut i = self.criar(Tipo::App);
        (i.nome, i.abrir, i.quem, i.fixado) = (nome, abrir, quem, true);
        i.aparece.ir(1.0);
        let onde = self.itens.iter().rposition(|x| x.fixado).map(|p| p + 1).unwrap_or(1);
        self.itens.insert(onde.min(self.itens.len()), i);
        self.pedir_icones(serv);
        self.arrumar_linha();
        self.sujo = true;
    }

    // ------------------------------------------------------------ mouse

    fn giro(&self) -> Giro {
        Giro { lado: self.lado, alt: self.alt, meio: self.larg_px as f32 / 2.0 / self.e }
    }

    fn em_pontos(&self, x: i32, y: i32) -> (f32, f32) {
        self.giro().volta((x as f32 / self.e, y as f32 / self.e))
    }

    fn zona_em(&self, p: (f32, f32)) -> Option<u32> {
        self.zonas.iter().rev().find(|z| z.r.tem(p)).map(|z| z.acao)
    }

    pub fn moveu(&mut self, x: i32, y: i32) {
        let p = self.em_pontos(x, y);
        if self.mouse.is_none() {
            self.mx = p.0;
        }
        self.mouse = Some(p);
        if let Some((c, x0, _)) = self.apertada {
            if self.arrastando.is_none() && (p.0 - x0).abs() > 7.0 && self.item(c).is_some_and(|i| i.tipo == Tipo::App) {
                self.arrastando = Some(c);
            }
        }
        if let Some(c) = self.arrastando {
            self.levar(c, p.0);
        }
        self.sujo = true;
    }

    /// Troca o app arrastado de lugar com o vizinho quando passa do meio dele.
    fn levar(&mut self, c: u32, x: f32) {
        let Some(k) = self.por_chave(c) else { return };
        let grupo = self.itens[k].fixado;
        let troca = [k.checked_sub(1), Some(k + 1)].into_iter().flatten().find(|j| {
            self.itens.get(*j).is_some_and(|v| {
                v.tipo == Tipo::App && v.fixado == grupo && if *j < k { x < v.cx } else { x > v.cx }
            })
        });
        if let Some(j) = troca {
            let d = self.itens[k].cx - self.itens[j].cx;
            self.itens[j].desvio.saltar(-d);
            self.itens[j].desvio.ir(0.0);
            self.itens.swap(k, j);
            self.itens[j].cx -= d;
            self.itens[k].cx += d;
        }
    }

    pub fn saiu(&mut self) {
        if self.apertada.is_none() {
            self.mouse = None;
        }
        self.sujo = true;
    }

    pub fn baixo(&mut self, x: i32, y: i32) {
        let p = self.em_pontos(x, y);
        self.apertada = self.zona_em(p).map(|c| (c, p.0, p.1));
        self.sujo = true;
    }

    /// O que está apertado agora é algo que abre ou troca de janela?
    pub fn apertou_app(&self) -> bool {
        self.apertada.and_then(|a| self.item(a.0)).is_some_and(|i| matches!(i.tipo, Tipo::App | Tipo::Lixeira))
    }

    pub fn cima(&mut self, x: i32, y: i32, serv: &Servicos) -> Gesto {
        let p = self.em_pontos(x, y);
        self.sujo = true;
        let Some((c, ..)) = self.apertada.take() else { return Gesto::Nada };
        if self.arrastando.take().is_some() {
            // soltar bem acima da dock tira o app dela
            if p.1 < self.placa.y - 50.0 && self.item(c).is_some_and(|i| i.fixado) {
                self.fixar(c, false);
            }
            return Gesto::Fixados;
        }
        if self.zona_em(p) == Some(c) {
            if self.item(c).is_some_and(|i| i.tipo == Tipo::Inicio) {
                return Gesto::Inicio;
            }
            self.clicar(c, serv);
        }
        Gesto::Nada
    }

    fn clicar(&mut self, c: u32, serv: &Servicos) {
        let Some(k) = self.por_chave(c) else { return };
        if matches!(self.itens[k].tipo, Tipo::App | Tipo::Lixeira) {
            sons::tocar(Quando::App);
        }
        match self.itens[k].tipo {
            Tipo::Lixeira => {
                let _ = serv.casca.send(Pedido::Abrir(self.itens[k].abrir.clone()));
            }
            Tipo::App => {
                let i = &mut self.itens[k];
                let frente = unsafe { GetForegroundWindow() };
                i.atencao = false;
                match i.janelas.len() {
                    0 => self.lancar(c, serv),
                    1 if i.janelas[0] == frente => apps::minimizar(frente),
                    1 => apps::trazer(i.janelas[0]),
                    // várias janelas: cada clique traz a próxima
                    n => {
                        let j = i.janelas.iter().position(|h| *h == frente).map(|_| n - 1).unwrap_or(0);
                        apps::trazer(i.janelas[j]);
                    }
                }
            }
            Tipo::Linha | Tipo::Inicio => {}
        }
    }

    /// Abre o app (ou mais uma janela dele).
    pub fn lancar(&mut self, c: u32, serv: &Servicos) {
        let Some(k) = self.por_chave(c) else { return };
        let i = &mut self.itens[k];
        i.pular(if i.janelas.is_empty() { 7.0 } else { PULO });
        let _ = serv.casca.send(Pedido::Abrir(i.abrir.clone()));
        self.sujo = true;
    }

    pub fn meio(&mut self, x: i32, y: i32, serv: &Servicos) {
        if let Some(c) = self.zona_em(self.em_pontos(x, y)) {
            if self.item(c).is_some_and(|i| i.tipo == Tipo::App) {
                sons::tocar(Quando::App);
                self.lancar(c, serv);
            }
        }
    }

    pub fn direito(&self, x: i32, y: i32) -> Gesto {
        let p = self.em_pontos(x, y);
        let c = self.zona_em(p);
        let alvo = c.and_then(|c| self.item(c)).filter(|i| i.tipo != Tipo::Linha);
        let cx = alvo.map(|i| i.cx).unwrap_or(p.0);
        let topo = alvo.map(|i| self.placa.y + self.placa.h - EM_BAIXO - i.lado).unwrap_or(self.placa.y);
        let (x, y) = self.giro().ponto(cx, topo.min(self.placa.y));
        let para = match self.lado {
            Lado::Baixo => Para::Cima,
            Lado::Esquerda => Para::Direita,
            Lado::Direita => Para::Esquerda,
        };
        Gesto::Menu(alvo.map(|i| i.chave), self.cam.x + (x * self.e) as i32, self.cam.y + (y * self.e) as i32, para)
    }

    // ------------------------------------------------------------ desenho

    /// O pedaço da tela que a dock ocupa quando está à vista.
    pub fn lugar(&self, mon: &Monitor, cfg: &Config) -> RECT {
        let l = (self.placa.w.max(200.0) / 2.0 * mon.escala) as i32;
        let g = (grossura(self.tam.min(cfg.dock_tam)) * mon.escala) as i32;
        let (t, cx, cy) = (mon.tudo, mon.cx(), mon.cy());
        match cfg.dock_lado {
            Lado::Baixo => RECT { left: cx - l, right: cx + l, top: t.bottom - g, bottom: t.bottom },
            Lado::Esquerda => RECT { left: t.left, right: t.left + g, top: cy - l, bottom: cy + l },
            Lado::Direita => RECT { left: t.right - g, right: t.right, top: cy - l, bottom: cy + l },
        }
    }

    pub fn escondida(&self) -> bool {
        self.desce.v > 0.98 && self.desce.alvo == 1.0
    }

    pub fn quadro(&mut self, est: &Estado, tipos: &Tipos, mon: &Monitor, dt: f32) -> bool {
        use crate::config::Esconder;
        let cfg = &est.cfg;
        self.e = mon.escala;
        let e = self.e;
        let agora = Instant::now();
        let zoom = cfg.dock_zoom;
        let mut mexe = false;
        if self.lado != cfg.dock_lado {
            (self.lado, self.mouse, self.apertada, self.arrastando) = (cfg.dock_lado, None, None, None);
            self.gatilho.mostrar(false);
        }
        let em_pe = self.lado != Lado::Baixo;

        let sobre = self.mouse.is_some() || self.segura || self.presa || self.apertada.is_some();
        let pulando = self.itens.iter().any(|i| i.pula_desde.is_some());
        let esconder = match cfg.dock_modo {
            Esconder::Nunca => false,
            Esconder::SobJanelas => self.coberta,
            Esconder::Sempre => true,
        } && !sobre
            && !pulando;
        self.desce.ir(if esconder || self.cheia { 1.0 } else { 0.0 });
        mexe |= self.desce.passo(dt);
        self.ativo.ir(if self.mouse.is_some() && self.arrastando.is_none() && !self.segura { 1.0 } else { 0.0 });
        mexe |= self.ativo.passo(dt);
        for i in &mut self.itens {
            mexe |= i.aparece.passo(dt) | i.desvio.passo(dt) | i.salto.passo(dt);
        }
        self.itens.retain(|i| !(i.saindo && i.aparece.v < 0.02));

        // muitos apps: os ícones encolhem até caberem todos
        let soma = |linha: bool| self.itens.iter().filter(|i| (i.tipo == Tipo::Linha) == linha).map(|i| i.aparece.v.max(0.0)).sum::<f32>();
        let t = mon.tudo;
        let cabe = if em_pe { (t.bottom - t.top) as f32 / e - 84.0 } else { (t.right - t.left) as f32 / e - 24.0 };
        let tam = cfg.dock_tam.min((cabe - 2.0 * BORDA_X - 15.0 * soma(true)) / soma(false).max(1.0) - VAO).max(20.0);
        self.tam = tam;

        // larguras em repouso, e depois com a onda
        let base: Vec<f32> = self
            .itens
            .iter()
            .map(|i| if i.tipo == Tipo::Linha { 15.0 } else { tam + VAO } * i.aparece.v.max(0.0))
            .collect();
        let total: f32 = base.iter().sum();
        if let Some(m) = self.mouse {
            let alvo = m.0;
            self.mx += (alvo - self.mx) * (1.0 - (-dt * 45.0).exp());
            if (alvo - self.mx).abs() > 0.1 {
                mexe = true;
            } else {
                self.mx = alvo;
            }
        }
        let m = self.mx.clamp(-total / 2.0, total / 2.0);
        let alcance = 2.8 * (tam + VAO);
        let mut x = -total / 2.0;
        let mut escalas = vec![];
        let (mut antes_do_mouse, mut soma) = (None, 0.0);
        for (i, w) in base.iter().enumerate() {
            let c = x + w / 2.0;
            let d = ((m - c).abs() / alcance).min(1.0);
            let onda = (d * std::f32::consts::FRAC_PI_2).cos().powi(2);
            let s = if self.itens[i].tipo == Tipo::Linha { 1.0 } else { 1.0 + (zoom - 1.0) * onda * self.ativo.v };
            if antes_do_mouse.is_none() && m <= x + w {
                antes_do_mouse = Some(soma + if *w > 0.0 { (m - x) / w } else { 0.0 } * w * s);
            }
            soma += w * s;
            escalas.push(s);
            x += w;
        }
        // o ponto sob o mouse fica parado; o resto se abre para os lados
        let ini = m - antes_do_mouse.unwrap_or(soma);

        let alt_placa = tam + EM_CIMA + EM_BAIXO;
        self.alt = tam * zoom.max(1.0) + EM_CIMA + EM_BAIXO + CHAO + if em_pe { ETIQUETA_LADO } else { ETIQUETA } + 6.0;
        let desce = self.desce.v * (alt_placa + CHAO + 14.0);
        let placa = Ret::novo(ini - BORDA_X, self.alt - CHAO - alt_placa + desce, soma + 2.0 * BORDA_X, alt_placa);
        self.placa = placa;
        let sobra = (total * 0.5 * (zoom - 1.0)).clamp(60.0, 260.0) + 40.0;
        let larg_px = ((total + 2.0 * (BORDA_X + sobra)) * e / 2.0).ceil() as i32 * 2;
        let alt_px = (self.alt * e).ceil() as i32;
        self.larg_px = larg_px;
        let (lj, aj) = if em_pe { (alt_px, larg_px) } else { (larg_px, alt_px) };
        let (px, py) = match self.lado {
            Lado::Baixo => (mon.cx() - lj / 2, t.bottom - aj),
            Lado::Esquerda => (t.left, mon.cy() - aj / 2),
            Lado::Direita => (t.right - lj, mon.cy() - aj / 2),
        };
        let g = self.giro();
        let placa_g = g.ret(placa);

        let mut zonas = vec![];
        let mut cam = std::mem::replace(&mut self.cam, Camada::vazia());
        let mouse = self.mouse;
        let sob = mouse.and_then(|p| self.zona_em(p));
        let raio = (alt_placa * 0.30).clamp(12.0, 26.0);
        let atras = cfg.dock_vidro && self.cristal.is_some();
        if let Some(c) = &mut self.cristal {
            // meio pixel para dentro: a borda desenhada por cima fica sempre maior que o vidro
            let p = Placa {
                x: px as f32 + placa_g.x * e + 0.5,
                y: py as f32 + placa_g.y * e + 0.5,
                w: placa_g.w * e - 1.0,
                h: placa_g.h * e - 1.0,
                raio: raio * e,
                alfa: if cfg.dock_vidro { 1.0 } else { 0.0 },
            };
            c.por(RECT { left: px, top: py, right: px + lj, bottom: py + aj }, p, cam.h);
        }
        cam.quadro(px, py, lj, aj, |mut p| {
            let na_tela = Ret::novo(placa_g.x * e, placa_g.y * e, placa_g.w * e, placa_g.h * e);
            // com o fundo à mostra, a sombra não pode escurecer o meio da placa
            match atras {
                true => sombra_oca(&mut p, na_tela, raio * e, 22.0 * e, 5.0 * e, 0.30),
                false => sombra(&mut p, na_tela, raio * e, 22.0 * e, 5.0 * e, 0.30),
            }
            let mut ui: Ui<u32> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
            // do vidro até a borda da tela também conta como dock
            ui.caixa(g.ret(Ret::novo(placa.x, placa.y + placa.h - 4.0, placa.w, CHAO + 4.0)), 0.0, cor(0, 0.005));
            let vidro = self.vidro.as_deref().filter(|_| cfg.dock_vidro);
            match vidro {
                _ if atras => {
                    let (tinta, forca) = tinta_do_vidro(est.escuro);
                    ui.caixa(placa_g, raio, cor(tinta, forca));
                }
                Some(v) => {
                    let k = vidro::PASSO as f32;
                    let t = Transform::from_row(k, 0.0, 0.0, k, (mon.tudo.left - px) as f32, (mon.tudo.top - py) as f32);
                    ui.preencher(placa_g, raio, v, t);
                    let (tinta, forca) = if est.escuro { (0x0C0C12, 0.36) } else { (0xF6F6FA, 0.42) };
                    ui.caixa(placa_g, raio, cor(tinta, forca));
                }
                None if est.escuro => ui.caixa(placa_g, raio, cor(0x1B1B20, 0.92)),
                None => ui.caixa(placa_g, raio, cor(0xEDEDF2, 0.92)),
            }
            ui.contorno(placa_g, raio, 1.0, branco(if est.escuro { 0.16 } else { 0.45 }));

            let chao = placa.y + placa.h - EM_BAIXO;
            let mut x = ini;
            let mut etiqueta = None;
            let mut levado = None;
            for (k, i) in self.itens.iter_mut().enumerate() {
                let w = base[k] * escalas[k];
                let ap = i.aparece.v.clamp(0.0, 1.0);
                let mut cx = x + w / 2.0 + i.desvio.v;
                x += w;
                if i.tipo == Tipo::Linha {
                    let h = tam * 0.62;
                    let c = if est.escuro { branco(0.24 * ap) } else { cor(0x000000, 0.20 * ap) };
                    ui.caixa(g.ret(Ret::novo(cx - 0.5, placa.y + (alt_placa - h) / 2.0, 1.0, h)), 0.0, c);
                    (i.cx, i.lado) = (cx, 0.0);
                    continue;
                }
                let lado = tam * escalas[k] * ap;
                let mut y = chao - lado;
                if let Some(h) = i.altura_pulo(agora) {
                    y -= h * tam * 0.52;
                }
                let r = Ret::novo(x - w, placa.y.min(chao - lado) - 2.0, w, self.alt - placa.y.min(chao - lado) + 2.0);
                if self.desce.alvo == 0.0 {
                    zonas.push(Zona { r, acao: i.chave, arrasta: false });
                }
                if self.arrastando == Some(i.chave) {
                    cx = mouse.map(|m| m.0).unwrap_or(cx);
                    y = mouse.map(|m| (m.1 - lado * 0.6).min(chao - lado)).unwrap_or(y);
                    levado = Some((k, cx, y, lado));
                    i.cx = x - w / 2.0;
                    i.lado = lado;
                    continue;
                }
                (i.cx, i.lado) = (cx, lado);
                let aperto = self.apertada.is_some_and(|a| a.0 == i.chave) && sob == Some(i.chave);
                ui.alfa = ap * if aperto { 0.72 } else { 1.0 };
                let r = g.ret(Ret::novo(cx - lado / 2.0, y, lado, lado));
                pintar(&mut ui, i, est, r);
                if let Some(a) = i.aviso {
                    numero(&mut ui, a, r, i.salto.v);
                }
                ui.alfa = 1.0;
                if !i.janelas.is_empty() {
                    let c = match i.atencao {
                        true => cor(0xFF9F0A, ap),
                        false if est.escuro => branco(0.85 * ap),
                        false => cor(0x000000, 0.60 * ap),
                    };
                    let (x, y) = g.ponto(cx, placa.y + placa.h - 5.0);
                    ui.circulo(x, y, if i.atencao { 2.6 } else { 2.0 }, c);
                }
                if sob == Some(i.chave) && !self.segura {
                    etiqueta = Some((i.nome.clone(), cx, chao - lado));
                }
            }
            if let Some((k, cx, y, lado)) = levado {
                let fora = y + lado * 0.6 < placa.y - 50.0 && self.itens[k].fixado;
                ui.alfa = if fora { 0.6 } else { 1.0 };
                pintar(&mut ui, &self.itens[k], est, g.ret(Ret::novo(cx - lado / 2.0, y, lado, lado)));
                ui.alfa = 1.0;
                if fora {
                    etiqueta = Some(("Soltar tira da dock".into(), cx, y));
                }
            }
            if let Some((nome, cx, topo)) = etiqueta {
                let som = self.volume.filter(|v| sob == Some(v.0));
                let mais = if som.is_some() { 118.0 } else { 0.0 };
                let max = if em_pe { 180.0 } else { 260.0 };
                let l = tipos.linha(&nome, 12.5, MEDIO, max).larg;
                let lr = l + mais + 22.0;
                let (x, y) = g.ponto(cx, topo - 9.0);
                let r = match g.lado {
                    Lado::Baixo => Ret::novo(x - lr / 2.0, (y - 27.0).max(1.0), lr, 27.0),
                    Lado::Esquerda => Ret::novo(x, y - 13.5, lr, 27.0),
                    Lado::Direita => Ret::novo(x - lr, y - 13.5, lr, 27.0),
                };
                ui.alfa = degrau(0.2, 0.8, self.ativo.v.max(if self.arrastando.is_some() { 1.0 } else { 0.0 }));
                ui.caixa(r, 9.0, cor(0x17171B, 0.94));
                ui.contorno(r, 9.0, 1.0, branco(0.14));
                ui.texto(&nome, r.x + 11.0, r.cy(), 12.5, MEDIO, branco(0.96), max);
                if let Some((_, v, mudo, _)) = som {
                    let v = if mudo { 0.0 } else { v };
                    ui.linha_tempo(Ret::novo(r.x + l + 22.0, r.cy() - 3.0, 68.0, 6.0), v, None);
                    ui.texto_dir(&format!("{:.0}%", v * 100.0), r.x + r.w - 11.0, r.cy(), 11.5, MEDIO, branco(0.75), 40.0);
                }
            }
        });
        self.cam = cam;
        self.zonas = zonas;
        self.sujo = false;
        mexe || self.itens.iter().any(|i| i.pula_desde.is_some())
    }

    /// Põe a tira de chamada no lugar certo; ela só aparece com a dock escondida.
    pub fn ajeitar_gatilho(&mut self, mon: &Monitor, sim: bool) {
        if sim && !self.gatilho.visivel() {
            let l = ((self.placa.w + 120.0) * self.e) as i32;
            let (x, y, w, h) = match self.lado {
                Lado::Baixo => (mon.cx() - l / 2, mon.tudo.bottom - 2, l, 2),
                Lado::Esquerda => (mon.tudo.left, mon.cy() - l / 2, 2, l),
                Lado::Direita => (mon.tudo.right - 2, mon.cy() - l / 2, 2, l),
            };
            self.gatilho.quadro(x, y, w, h, |mut p| {
                p.data_mut().chunks_exact_mut(4).for_each(|p| p[3] = 1);
            });
        }
        self.gatilho.mostrar(sim);
    }

    /// O mouse encostou na beirada da tela.
    pub fn chamada(&mut self) {
        let (x, y) = janela::mouse();
        self.mx = self.em_pontos(x - self.cam.x, y - self.cam.y).0;
        self.mouse = Some((self.mx, self.alt - 1.0));
        self.sujo = true;
    }

    /// Confere se o mouse ainda está mesmo em cima (a dock pode ter subido debaixo dele).
    pub fn conferir_mouse(&mut self) {
        if self.mouse.is_none() || self.apertada.is_some() || self.desce.v > 0.02 {
            return;
        }
        let (x, y) = janela::mouse();
        let p = self.em_pontos(x - self.cam.x, y - self.cam.y);
        let r = Ret { h: self.alt - self.placa.y, ..self.placa };
        if !r.folga(6.0).tem(p) && self.zona_em(p).is_none() {
            self.mouse = None;
            self.sujo = true;
        }
    }
}

#[cfg(feature = "demo")]
fn tam_falso() -> f32 {
    55.0
}

/// O número de mensagens, no canto de cima do ícone.
fn numero(ui: &mut Ui<u32>, a: Aviso, r: Ret, salto: f32) {
    let k = salto.max(0.0);
    let (cx, cy) = (r.x + r.w * 0.86, r.y + r.w * 0.13);
    let vermelho = cor(0xFF3B30, 1.0);
    match a {
        Aviso::Ponto => {
            ui.circulo(cx, cy, r.w * 0.135 * k + 1.2, cor(0x000000, 0.18));
            ui.circulo(cx, cy, r.w * 0.135 * k, vermelho);
        }
        Aviso::Numero(n) => {
            let t = if n > 99 { "99+".to_string() } else { n.to_string() };
            let (h, tam) = (r.w * 0.38 * k, r.w * 0.25 * k);
            let l = (ui.tipos.larg(&t, tam, FORTE) + h * 0.56).max(h);
            // cresce para dentro, para um número grande não entrar no ícone do lado
            let q = Ret::novo((cx - h / 2.0).min(r.x + r.w * 1.05 - l), cy - h / 2.0, l, h);
            ui.caixa(q.folga(1.2), h / 2.0 + 1.2, cor(0x000000, 0.18));
            ui.caixa(q, h / 2.0, vermelho);
            ui.texto_meio(&t, q.cx(), q.cy(), tam, FORTE, branco(1.0), l);
        }
    }
}

/// Cor e força do que é pintado por cima do vidro.
pub fn tinta_do_vidro(escuro: bool) -> (u32, f32) {
    if escuro {
        (0x0C0C12, 0.30)
    } else {
        (0xF6F6FA, 0.36)
    }
}

fn pintar(ui: &mut Ui<u32>, i: &Item, est: &Estado, r: Ret) {
    match (i.tipo, &i.icone) {
        (Tipo::Inicio, _) => {
            let m = r.w * 0.05;
            let q = r.folga(-m);
            ui.gradiente(q, q.w * 0.24, entre(est.acento, 0xFFFFFF, 0.22), entre(est.acento, 0x000000, 0.18));
            ui.icone(Ico::Grade, q.cx(), q.cy(), q.w * 0.56, branco(1.0));
        }
        (_, Some(x)) => {
            let img = x.para(r.w * ui.e).clone();
            ui.imagem(&img, r, 0.0);
        }
        // enquanto o ícone não chega: um quadro com a inicial
        _ => {
            let q = r.folga(-r.w * 0.05);
            ui.caixa(q, q.w * 0.24, if est.escuro { branco(0.20) } else { cor(0x5B5B66, 0.85) });
            let l: String = i.nome.chars().take(1).collect::<String>().to_uppercase();
            ui.texto_meio(&l, q.cx(), q.cy(), q.w * 0.44, FORTE, branco(0.95), q.w);
        }
    }
}
