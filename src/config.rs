//! Ajustes, guardados em um texto simples: %LOCALAPPDATA%\Cais\ajustes.txt
use crate::apps::Fixado;
use crate::sons::{self, Som};
use crate::widget::TIPOS;
use std::path::PathBuf;

/// Cor do ponteiro do mouse.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CorCursor {
    Preto,
    Branco,
    /// A cor de destaque do Windows.
    Destaque,
}

impl CorCursor {
    fn nome(self) -> &'static str {
        match self {
            CorCursor::Preto => "preto",
            CorCursor::Branco => "branco",
            CorCursor::Destaque => "destaque",
        }
    }
    fn ler(s: &str) -> CorCursor {
        [CorCursor::Branco, CorCursor::Destaque].into_iter().find(|c| c.nome() == s).unwrap_or(CorCursor::Preto)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Titulo {
    AoTrocar,
    Sempre,
    Nunca,
}

/// Quando a dock sai de vista.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Esconder {
    Nunca,
    SobJanelas,
    Sempre,
}

/// Em que beirada da tela a dock fica.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lado {
    Baixo,
    Esquerda,
    Direita,
}

impl Lado {
    fn nome(self) -> &'static str {
        match self {
            Lado::Baixo => "baixo",
            Lado::Esquerda => "esquerda",
            Lado::Direita => "direita",
        }
    }
    fn ler(s: &str) -> Lado {
        [Lado::Esquerda, Lado::Direita].into_iter().find(|l| l.nome() == s).unwrap_or(Lado::Baixo)
    }
}

/// O que o Alt+Tab mostra.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Jeito {
    Miniaturas,
    Icones,
    /// Em pé sobre um piso, viradas para a escolhida.
    Palco,
}

impl Jeito {
    fn nome(self) -> &'static str {
        match self {
            Jeito::Miniaturas => "miniaturas",
            Jeito::Icones => "icones",
            Jeito::Palco => "3d",
        }
    }
    fn ler(s: &str) -> Jeito {
        [Jeito::Icones, Jeito::Palco].into_iter().find(|j| j.nome() == s).unwrap_or(Jeito::Miniaturas)
    }
}

/// Um widget da área de trabalho: se está à vista e a distância até as beiradas mais próximas.
/// Contar da beirada mais perto deixa cada um no seu canto quando a tela ou o tamanho muda.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lugar {
    pub ligado: bool,
    /// Contado da esquerda; se não, da direita.
    pub esquerda: bool,
    pub x: f32,
    /// Contado de baixo; se não, do alto.
    pub baixo: bool,
    pub y: f32,
}

const NOMES: [&str; TIPOS] = ["bateria", "relogio", "calendario", "musica"];

impl Lugar {
    const fn novo(ligado: bool, x: f32, y: f32) -> Lugar {
        Lugar { ligado, esquerda: false, x, baixo: false, y }
    }
    /// "sim direita 28 alto 64"
    fn texto(&self) -> String {
        let (l, x, y) = (if self.ligado { "sim" } else { "nao" }, if self.esquerda { "esquerda" } else { "direita" }, if self.baixo { "baixo" } else { "alto" });
        format!("{l} {x} {:.1} {y} {:.1}", self.x, self.y)
    }
    fn ler(s: &str) -> Option<Lugar> {
        let v: Vec<&str> = s.split_whitespace().collect();
        let [l, x, dx, y, dy] = v[..] else { return None };
        Some(Lugar { ligado: l == "sim", esquerda: x == "esquerda", x: dx.parse().ok()?, baixo: y == "baixo", y: dy.parse().ok()? })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Vira uma linha fina quando uma janela ocupa o lugar da ilha.
    pub recolher: bool,
    /// Encostada no alto da tela, sem vão, como o recorte da tela do MacBook.
    pub grudada: bool,
    pub segundos: bool,
    pub data: bool,
    pub barrinhas: bool,
    pub titulo: Titulo,
    pub tamanho: f32,
    /// Ícones da bandeja do Windows dentro da ilha.
    pub bandeja: bool,
    /// As teclas de volume mostram a barra da ilha em vez do aviso do Windows.
    pub teclas_som: bool,
    pub dock: bool,
    pub dock_lado: Lado,
    pub dock_modo: Esconder,
    pub dock_tam: f32,
    pub dock_zoom: f32,
    pub dock_vidro: bool,
    /// A roda do mouse em cima de um app muda o volume dele.
    pub dock_volume: bool,
    /// Número de mensagens não lidas em cima do ícone.
    pub dock_avisos: bool,
    pub lixeira: bool,
    /// O menu Iniciar do Cais no lugar do menu do Windows.
    pub inicio: bool,
    /// Esconde a barra de tarefas do Windows enquanto a dock está ligada.
    pub sem_barra: bool,
    /// Bolinhas no lugar dos botões das janelas.
    pub botoes: bool,
    /// A ordem do Mac (vermelha primeiro) ou a do Windows (vermelha no canto).
    pub botoes_mac: bool,
    /// Cinza até o mouse chegar perto.
    pub botoes_cinza: bool,
    pub botoes_tam: f32,
    /// Ponteiro do mouse próprio, com movimento.
    pub cursor: bool,
    pub cursor_cor: CorCursor,
    /// 1 é o tamanho do ponteiro do Windows.
    pub cursor_tam: f32,
    /// 0 não balança; 1 é o normal.
    pub cursor_balanco: f32,
    pub cursor_clique: bool,
    pub cursor_beirada: bool,
    pub cursor_sacudir: bool,
    /// Parado, ele dança, pesca, dorme...
    pub cursor_brincar: bool,
    /// Segundos parado até começar.
    pub cursor_espera: f32,
    /// A janela de Arquivos do Cais no lugar do Explorador.
    pub arquivos: bool,
    /// Nela, o menu do botão direito também é o do Cais.
    pub arquivos_menu: bool,
    /// Ela também fica no lugar das janelas de Abrir e Salvar dos programas.
    pub escolher: bool,
    /// O Alt+Tab do Cais no lugar do Windows.
    pub troca: bool,
    pub troca_jeito: Jeito,
    /// O Windows+Tab do Cais, com todas as janelas espalhadas na tela.
    pub visao: bool,
    /// Enquanto o Claude trabalha neste PC: a luz em volta da tela, e o ícone dele na ilha.
    pub claude_luz: bool,
    pub claude_ilha: bool,
    /// As notificações saem da ilha, no lugar do aviso do Windows.
    pub notas: bool,
    /// Mostra o texto delas, e não só o app.
    pub notas_texto: bool,
    /// Segundos na tela.
    pub notas_tempo: f32,
    /// Jogar a mão para cima na frente da câmera recolhe a notificação.
    pub gesto: bool,
    /// O WhatsApp em uma janela do Cais, e se os avisos chegam com ela fechada.
    pub zap: bool,
    pub zap_fundo: bool,
    pub gesto_sensivel: f32,
    /// O nome da câmera; vazio, a primeira.
    pub gesto_camera: String,
    /// Os da área de trabalho, na ordem de `widget::TODOS`.
    pub widgets: [Lugar; TIPOS],
    pub widgets_tam: f32,
    /// O de bateria em fila, com a porcentagem embaixo; se não, o quadrado pequeno.
    pub bateria_medio: bool,
    /// O ponteiro dos segundos no relógio.
    pub ponteiro: bool,
    /// O assistente na ilha, com o Claude.
    pub ia: bool,
    /// O painel dos anéis: de que lado fica, a altura (0 a 1) e se sai da frente das janelas.
    /// A barra de música na lateral: aberta ou só com os desenhos, em que lado e altura.
    pub musica: bool,
    pub musica_aberta: bool,
    pub musica_direita: bool,
    pub musica_y: f32,
    pub musica_noite: bool,
    pub musica_recolhe: bool,
    pub medidores: bool,
    pub medidores_direita: bool,
    pub medidores_y: f32,
    pub medidores_recolhe: bool,
    /// Embaixo do anel, quanto foi gasto; se não, a porcentagem.
    pub medidores_valor: bool,
    /// O farolzinho na tela.
    pub faro: bool,
    /// Onde ele fica: a distância do meio dele até o lado e dos pés até o chão.
    pub faro_lugar: Lugar,
    pub faro_tam: f32,
    /// Dança, acena e olha em volta de vez em quando.
    pub faro_gracas: bool,
    /// Desce e só espia quando uma janela cobre o lugar dele.
    pub faro_abaixa: bool,
    /// Quem bloqueia é a tela do Cais, a maré. A do Windows continua no Windows+L.
    pub mare: bool,
    /// Para voltar, o Windows pede o PIN; se não, qualquer tecla serve.
    pub mare_pin: bool,
    /// Minutos sem ninguém mexer até ela vir sozinha. 0: nunca.
    pub mare_espera: u32,
    pub mare_musica: bool,
    /// O tamanho do relógio e a grossura dele, contando do normal.
    pub mare_tam: f32,
    pub mare_traco: f32,
    /// Do relógio até a água, em uma tela de 819 de altura.
    pub mare_vao: f32,
    pub mare_ondas: f32,
    /// A tela de bloqueio do Windows fica com uma foto da maré.
    pub mare_foto: bool,
    pub sons: bool,
    pub sons_volume: f32,
    /// O som de cada coisa, na ordem de `sons::QUANDO`. Nenhum: fica em silêncio.
    pub som: [Option<Som>; sons::QUANTOS],
    pub fixados: Vec<Fixado>,
    /// Os apps presos na barra do Windows já foram trazidos uma vez.
    pub importou: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            recolher: true,
            grudada: true,
            segundos: false,
            data: true,
            barrinhas: true,
            titulo: Titulo::AoTrocar,
            tamanho: 1.0,
            bandeja: true,
            teclas_som: true,
            dock: true,
            dock_lado: Lado::Baixo,
            dock_modo: Esconder::SobJanelas,
            dock_tam: 50.0,
            dock_zoom: 1.5,
            dock_vidro: true,
            dock_volume: true,
            dock_avisos: true,
            lixeira: true,
            inicio: true,
            sem_barra: true,
            botoes: true,
            botoes_mac: false,
            botoes_cinza: false,
            botoes_tam: 13.0,
            cursor: true,
            cursor_cor: CorCursor::Preto,
            cursor_tam: 1.0,
            cursor_balanco: 1.0,
            cursor_clique: true,
            cursor_beirada: true,
            cursor_sacudir: true,
            cursor_brincar: true,
            cursor_espera: 4.0,
            arquivos: true,
            arquivos_menu: true,
            escolher: true,
            troca: true,
            troca_jeito: Jeito::Miniaturas,
            visao: true,
            claude_luz: true,
            claude_ilha: true,
            notas: true,
            notas_texto: true,
            notas_tempo: 6.0,
            gesto: false,
            zap: false,
            zap_fundo: true,
            gesto_sensivel: 0.5,
            gesto_camera: String::new(),
            widgets: [Lugar::novo(true, 28.0, 236.0), Lugar::novo(true, 200.0, 64.0), Lugar::novo(true, 28.0, 64.0), Lugar::novo(false, 28.0, 408.0)],
            widgets_tam: 1.0,
            bateria_medio: true,
            ponteiro: true,
            ia: true,
            musica: true,
            musica_aberta: true,
            musica_direita: false,
            musica_y: 0.5,
            musica_noite: false,
            musica_recolhe: true,
            medidores: false,
            medidores_direita: true,
            medidores_y: 0.42,
            medidores_recolhe: true,
            medidores_valor: true,
            faro: false,
            faro_lugar: Lugar { ligado: true, esquerda: false, x: 74.0, baixo: true, y: 0.0 },
            faro_tam: 1.0,
            faro_gracas: true,
            faro_abaixa: true,
            mare: false,
            mare_pin: true,
            mare_espera: 0,
            mare_musica: true,
            mare_tam: 1.0,
            mare_traco: 1.0,
            mare_vao: 56.0,
            mare_ondas: 1.0,
            mare_foto: false,
            sons: true,
            sons_volume: 0.5,
            som: sons::QUANDO.map(|q| Some(q.3)),
            fixados: vec![],
            importou: false,
        }
    }
}

fn arquivo() -> PathBuf {
    crate::registro::pasta().join("ajustes.txt")
}

impl Config {
    pub fn ler() -> Config {
        let mut c = Config::default();
        let Ok(s) = std::fs::read_to_string(arquivo()) else { return c };
        for l in s.lines() {
            let Some((k, v)) = l.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let sim = v == "sim";
            match k {
                "recolher" => c.recolher = sim,
                "grudada" => c.grudada = sim,
                "segundos" => c.segundos = sim,
                "data" => c.data = sim,
                "barrinhas" => c.barrinhas = sim,
                "titulo" => {
                    c.titulo = match v {
                        "sempre" => Titulo::Sempre,
                        "nunca" => Titulo::Nunca,
                        _ => Titulo::AoTrocar,
                    }
                }
                "tamanho" => c.tamanho = v.parse::<f32>().unwrap_or(1.0).clamp(0.8, 1.6),
                "bandeja" => c.bandeja = sim,
                "teclas_som" => c.teclas_som = sim,
                "dock" => c.dock = sim,
                "dock_lado" => c.dock_lado = Lado::ler(v),
                "dock_esconder" => {
                    c.dock_modo = match v {
                        "nunca" => Esconder::Nunca,
                        "sempre" => Esconder::Sempre,
                        _ => Esconder::SobJanelas,
                    }
                }
                "dock_tamanho" => c.dock_tam = v.parse::<f32>().unwrap_or(50.0).clamp(32.0, 80.0),
                "dock_zoom" => c.dock_zoom = v.parse::<f32>().unwrap_or(1.5).clamp(1.0, 2.2),
                "dock_vidro" => c.dock_vidro = sim,
                "dock_volume" => c.dock_volume = sim,
                "dock_avisos" => c.dock_avisos = sim,
                "lixeira" => c.lixeira = sim,
                "inicio" => c.inicio = sim,
                "sem_barra" => c.sem_barra = sim,
                "botoes" => c.botoes = sim,
                "botoes_ordem" => c.botoes_mac = v == "mac",
                "botoes_cinza" => c.botoes_cinza = sim,
                "botoes_tamanho" => c.botoes_tam = v.parse::<f32>().unwrap_or(13.0).clamp(9.0, 20.0),
                "cursor" => c.cursor = sim,
                "cursor_cor" => c.cursor_cor = CorCursor::ler(v),
                "cursor_tamanho" => c.cursor_tam = v.parse::<f32>().unwrap_or(1.0).clamp(0.8, 2.4),
                "cursor_balanco" => c.cursor_balanco = v.parse::<f32>().unwrap_or(1.0).clamp(0.0, 1.6),
                "cursor_clique" => c.cursor_clique = sim,
                "cursor_beirada" => c.cursor_beirada = sim,
                "cursor_sacudir" => c.cursor_sacudir = sim,
                "cursor_brincar" => c.cursor_brincar = sim,
                "cursor_espera" => c.cursor_espera = v.parse::<f32>().unwrap_or(4.0).clamp(1.0, 600.0),
                "arquivos" => c.arquivos = sim,
                "arquivos_menu" => c.arquivos_menu = sim,
                "abrir_e_salvar" => c.escolher = sim,
                "troca" => c.troca = sim,
                "troca_jeito" => c.troca_jeito = Jeito::ler(v),
                "visao" => c.visao = sim,
                "claude_luz" => c.claude_luz = sim,
                "claude_ilha" => c.claude_ilha = sim,
                // como era até a 0.10
                "troca_icones" if sim => c.troca_jeito = Jeito::Icones,
                "notas" => c.notas = sim,
                "notas_texto" => c.notas_texto = sim,
                "whatsapp" => c.zap = sim,
                "whatsapp_fechado" => c.zap_fundo = sim,
                "gesto_na_camera" => c.gesto = sim,
                "gesto_sensibilidade" => c.gesto_sensivel = v.parse::<f32>().unwrap_or(0.5).clamp(0.0, 1.0),
                "gesto_camera" => c.gesto_camera = v.into(),
                "notas_tempo" => c.notas_tempo = v.parse::<f32>().unwrap_or(6.0).clamp(3.0, 15.0),
                "widgets_tamanho" => c.widgets_tam = v.parse::<f32>().unwrap_or(1.0).clamp(0.8, 1.6),
                "bateria_formato" => c.bateria_medio = v != "pequeno",
                "relogio_segundos" => c.ponteiro = sim,
                "ia" => c.ia = sim,
                "barra_de_musica" => c.musica = sim,
                "barra_de_musica_aberta" => c.musica_aberta = sim,
                "barra_de_musica_lado" => c.musica_direita = v == "direita",
                "barra_de_musica_altura" => c.musica_y = v.parse::<f32>().unwrap_or(0.5).clamp(0.0, 1.0),
                "barra_de_musica_noite" => c.musica_noite = sim,
                "barra_de_musica_recolhe" => c.musica_recolhe = sim,
                "medidores" => c.medidores = sim,
                "medidores_lado" => c.medidores_direita = v != "esquerda",
                "medidores_altura" => c.medidores_y = v.parse::<f32>().unwrap_or(0.42).clamp(0.0, 1.0),
                "medidores_recolhe" => c.medidores_recolhe = sim,
                "medidores_mostra" => c.medidores_valor = v != "porcento",
                "faro" => c.faro = sim,
                "faro_lugar" => c.faro_lugar = Lugar::ler(v).unwrap_or(c.faro_lugar),
                "faro_tamanho" => c.faro_tam = v.parse::<f32>().unwrap_or(1.0).clamp(0.7, 1.7),
                "faro_gracas" => c.faro_gracas = sim,
                "faro_abaixa" => c.faro_abaixa = sim,
                "mare" => c.mare = sim,
                "mare_pin" => c.mare_pin = sim,
                "mare_espera" => c.mare_espera = v.parse().unwrap_or(0).min(240),
                "mare_musica" => c.mare_musica = sim,
                "mare_tamanho" => c.mare_tam = v.parse::<f32>().unwrap_or(1.0).clamp(0.6, 1.35),
                "mare_traco" => c.mare_traco = v.parse::<f32>().unwrap_or(1.0).clamp(0.6, 1.5),
                "mare_vao" => c.mare_vao = v.parse::<f32>().unwrap_or(56.0).clamp(10.0, 120.0),
                "mare_ondas" => c.mare_ondas = v.parse::<f32>().unwrap_or(1.0).clamp(0.0, 1.8),
                "mare_foto" => c.mare_foto = sim,
                "sons" => c.sons = sim,
                "sons_volume" => c.sons_volume = v.parse::<f32>().unwrap_or(0.5).clamp(0.0, 1.0),
                "importou" => c.importou = sim,
                "fixado" => c.fixados.extend(Fixado::ler(v)),
                _ => {
                    if let Some(i) = NOMES.iter().position(|n| k.strip_prefix("widget_") == Some(n)) {
                        c.widgets[i] = Lugar::ler(v).unwrap_or(c.widgets[i]);
                    } else if let Some(i) = sons::QUANDO.iter().position(|q| k.strip_prefix("som_") == Some(q.1)) {
                        c.som[i] = if v == "nenhum" { None } else { Som::ler(v).or(c.som[i]) };
                    }
                }
            }
        }
        c
    }

    pub fn salvar(&self) {
        let b = |x: bool| if x { "sim" } else { "nao" };
        let t = match self.titulo {
            Titulo::AoTrocar => "ao trocar",
            Titulo::Sempre => "sempre",
            Titulo::Nunca => "nunca",
        };
        let d = match self.dock_modo {
            Esconder::Nunca => "nunca",
            Esconder::SobJanelas => "sob janelas",
            Esconder::Sempre => "sempre",
        };
        let mut s = format!(
            "recolher = {}\ngrudada = {}\nsegundos = {}\ndata = {}\nbarrinhas = {}\ntitulo = {}\ntamanho = {:.2}\n",
            b(self.recolher),
            b(self.grudada),
            b(self.segundos),
            b(self.data),
            b(self.barrinhas),
            t,
            self.tamanho,
        );
        s += &format!(
            "bandeja = {}\nteclas_som = {}\ndock = {}\ndock_lado = {}\ndock_esconder = {}\ndock_tamanho = {:.0}\ndock_zoom = {:.2}\ndock_vidro = {}\nlixeira = {}\ninicio = {}\nsem_barra = {}\nimportou = {}\n",
            b(self.bandeja),
            b(self.teclas_som),
            b(self.dock),
            self.dock_lado.nome(),
            d,
            self.dock_tam,
            self.dock_zoom,
            b(self.dock_vidro),
            b(self.lixeira),
            b(self.inicio),
            b(self.sem_barra),
            b(self.importou),
        );
        s += &format!(
            "botoes = {}\nbotoes_ordem = {}\nbotoes_cinza = {}\nbotoes_tamanho = {:.0}\n",
            b(self.botoes),
            if self.botoes_mac { "mac" } else { "windows" },
            b(self.botoes_cinza),
            self.botoes_tam,
        );
        s += &format!(
            "cursor = {}\ncursor_cor = {}\ncursor_tamanho = {:.2}\ncursor_balanco = {:.2}\ncursor_clique = {}\ncursor_beirada = {}\ncursor_sacudir = {}\n",
            b(self.cursor),
            self.cursor_cor.nome(),
            self.cursor_tam,
            self.cursor_balanco,
            b(self.cursor_clique),
            b(self.cursor_beirada),
            b(self.cursor_sacudir),
        );
        s += &format!("dock_volume = {}\ndock_avisos = {}\narquivos = {}\n", b(self.dock_volume), b(self.dock_avisos), b(self.arquivos));
        s += &format!("arquivos_menu = {}\nabrir_e_salvar = {}\n", b(self.arquivos_menu), b(self.escolher));
        s += &format!("cursor_brincar = {}\ncursor_espera = {:.0}\n", b(self.cursor_brincar), self.cursor_espera);
        s += &format!("troca = {}\ntroca_jeito = {}\nvisao = {}\n", b(self.troca), self.troca_jeito.nome(), b(self.visao));
        s += &format!("claude_luz = {}\nclaude_ilha = {}\n", b(self.claude_luz), b(self.claude_ilha));
        s += &format!("whatsapp = {}\nwhatsapp_fechado = {}\n", b(self.zap), b(self.zap_fundo));
        s += &format!("gesto_na_camera = {}\ngesto_sensibilidade = {:.2}\ngesto_camera = {}\n", b(self.gesto), self.gesto_sensivel, self.gesto_camera);
        s += &format!("notas = {}\nnotas_texto = {}\nnotas_tempo = {:.0}\n", b(self.notas), b(self.notas_texto), self.notas_tempo);
        for (n, l) in NOMES.iter().zip(self.widgets) {
            s += &format!("widget_{n} = {}\n", l.texto());
        }
        let formato = if self.bateria_medio { "medio" } else { "pequeno" };
        s += &format!("widgets_tamanho = {:.2}\nbateria_formato = {formato}\nrelogio_segundos = {}\n", self.widgets_tam, b(self.ponteiro));
        s += &format!("ia = {}\nfaro = {}\nfaro_lugar = {}\nfaro_tamanho = {:.2}\n", b(self.ia), b(self.faro), self.faro_lugar.texto(), self.faro_tam);
        let lado = if self.musica_direita { "direita" } else { "esquerda" };
        s += &format!("barra_de_musica = {}\nbarra_de_musica_aberta = {}\nbarra_de_musica_lado = {lado}\nbarra_de_musica_altura = {:.3}\n", b(self.musica), b(self.musica_aberta), self.musica_y);
        s += &format!("barra_de_musica_noite = {}\nbarra_de_musica_recolhe = {}\n", b(self.musica_noite), b(self.musica_recolhe));
        let lado = if self.medidores_direita { "direita" } else { "esquerda" };
        s += &format!("medidores = {}\nmedidores_lado = {lado}\nmedidores_altura = {:.3}\nmedidores_recolhe = {}\nmedidores_mostra = {}\n", b(self.medidores), self.medidores_y, b(self.medidores_recolhe), if self.medidores_valor { "gasto" } else { "porcento" });
        s += &format!("faro_gracas = {}\nfaro_abaixa = {}\n", b(self.faro_gracas), b(self.faro_abaixa));
        s += &format!("mare = {}\nmare_pin = {}\nmare_espera = {}\nmare_musica = {}\n", b(self.mare), b(self.mare_pin), self.mare_espera, b(self.mare_musica));
        s += &format!("mare_tamanho = {:.2}\nmare_traco = {:.2}\nmare_vao = {:.0}\nmare_ondas = {:.2}\n", self.mare_tam, self.mare_traco, self.mare_vao, self.mare_ondas);
        s += &format!("mare_foto = {}\n", b(self.mare_foto));
        s += &format!("sons = {}\nsons_volume = {:.2}\n", b(self.sons), self.sons_volume);
        for (q, x) in sons::QUANDO.iter().zip(self.som) {
            s += &format!("som_{} = {}\n", q.1, x.map_or("nenhum", Som::nome));
        }
        for f in &self.fixados {
            s += &format!("fixado = {}\n", f.texto());
        }
        if let Err(e) = std::fs::write(arquivo(), s) {
            crate::log!("não salvou os ajustes: {e}");
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn lugar_vai_e_volta() {
        let l = Lugar { ligado: true, esquerda: true, x: 12.5, baixo: true, y: 40.0 };
        assert_eq!(l.texto(), "sim esquerda 12.5 baixo 40.0");
        assert_eq!(Lugar::ler(&l.texto()), Some(l));
        assert_eq!(Lugar::ler("sim 28 64"), None);
    }
}
