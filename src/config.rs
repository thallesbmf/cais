//! Ajustes, guardados em um texto simples: %LOCALAPPDATA%\Cais\ajustes.txt
use crate::apps::Fixado;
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

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Vira uma linha fina quando uma janela ocupa o lugar da ilha.
    pub recolher: bool,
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
    /// O Alt+Tab do Cais no lugar do Windows.
    pub troca: bool,
    /// No Alt+Tab, só os ícones, sem as miniaturas.
    pub troca_icones: bool,
    /// As notificações saem da ilha, no lugar do aviso do Windows.
    pub notas: bool,
    /// Mostra o texto delas, e não só o app.
    pub notas_texto: bool,
    /// Segundos na tela.
    pub notas_tempo: f32,
    /// O widget de bateria na área de trabalho.
    pub bateria: bool,
    /// Em fila, com a porcentagem embaixo; se não, o quadrado pequeno.
    pub bateria_medio: bool,
    pub bateria_tam: f32,
    /// Distância da beirada direita e do alto da tela.
    pub bateria_lugar: (f32, f32),
    pub fixados: Vec<Fixado>,
    /// Os apps presos na barra do Windows já foram trazidos uma vez.
    pub importou: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            recolher: true,
            segundos: false,
            data: true,
            barrinhas: true,
            titulo: Titulo::AoTrocar,
            tamanho: 1.0,
            bandeja: true,
            teclas_som: true,
            dock: true,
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
            troca: true,
            troca_icones: false,
            notas: true,
            notas_texto: true,
            notas_tempo: 6.0,
            bateria: true,
            bateria_medio: true,
            bateria_tam: 1.0,
            bateria_lugar: (28.0, 64.0),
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
                "troca" => c.troca = sim,
                "troca_icones" => c.troca_icones = sim,
                "notas" => c.notas = sim,
                "notas_texto" => c.notas_texto = sim,
                "notas_tempo" => c.notas_tempo = v.parse::<f32>().unwrap_or(6.0).clamp(3.0, 15.0),
                "bateria" => c.bateria = sim,
                "bateria_formato" => c.bateria_medio = v != "pequeno",
                "bateria_tamanho" => c.bateria_tam = v.parse::<f32>().unwrap_or(1.0).clamp(0.8, 1.6),
                "bateria_lugar" => {
                    if let Some((Ok(d), Ok(a))) = v.split_once(' ').map(|(d, a)| (d.parse(), a.parse())) {
                        c.bateria_lugar = (d, a);
                    }
                }
                "importou" => c.importou = sim,
                "fixado" => c.fixados.extend(Fixado::ler(v)),
                _ => {}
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
            "recolher = {}\nsegundos = {}\ndata = {}\nbarrinhas = {}\ntitulo = {}\ntamanho = {:.2}\n",
            b(self.recolher),
            b(self.segundos),
            b(self.data),
            b(self.barrinhas),
            t,
            self.tamanho,
        );
        s += &format!(
            "bandeja = {}\nteclas_som = {}\ndock = {}\ndock_esconder = {}\ndock_tamanho = {:.0}\ndock_zoom = {:.2}\ndock_vidro = {}\nlixeira = {}\ninicio = {}\nsem_barra = {}\nimportou = {}\n",
            b(self.bandeja),
            b(self.teclas_som),
            b(self.dock),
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
        s += &format!("cursor_brincar = {}\ncursor_espera = {:.0}\n", b(self.cursor_brincar), self.cursor_espera);
        s += &format!("troca = {}\ntroca_icones = {}\n", b(self.troca), b(self.troca_icones));
        s += &format!("notas = {}\nnotas_texto = {}\nnotas_tempo = {:.0}\n", b(self.notas), b(self.notas_texto), self.notas_tempo);
        s += &format!(
            "bateria = {}\nbateria_formato = {}\nbateria_tamanho = {:.2}\nbateria_lugar = {:.0} {:.0}\n",
            b(self.bateria),
            if self.bateria_medio { "medio" } else { "pequeno" },
            self.bateria_tam,
            self.bateria_lugar.0,
            self.bateria_lugar.1,
        );
        for f in &self.fixados {
            s += &format!("fixado = {}\n", f.texto());
        }
        if let Err(e) = std::fs::write(arquivo(), s) {
            crate::log!("não salvou os ajustes: {e}");
        }
    }
}
