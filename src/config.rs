//! Ajustes, guardados em um texto simples: %LOCALAPPDATA%\Cais\ajustes.txt
use crate::apps::Fixado;
use crate::bicho::Especie;
use std::path::PathBuf;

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
    /// Bichinho na ilha enquanto o Claude ou o ChatGPT está em uso.
    pub bicho: bool,
    pub bicho_claude: Especie,
    pub bicho_gpt: Especie,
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
            lixeira: true,
            inicio: true,
            sem_barra: true,
            botoes: true,
            botoes_mac: false,
            botoes_cinza: false,
            botoes_tam: 13.0,
            bicho: true,
            bicho_claude: Especie::Capivara,
            bicho_gpt: Especie::Pinguim,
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
                "lixeira" => c.lixeira = sim,
                "inicio" => c.inicio = sim,
                "sem_barra" => c.sem_barra = sim,
                "botoes" => c.botoes = sim,
                "botoes_ordem" => c.botoes_mac = v == "mac",
                "botoes_cinza" => c.botoes_cinza = sim,
                "botoes_tamanho" => c.botoes_tam = v.parse::<f32>().unwrap_or(13.0).clamp(9.0, 20.0),
                "bicho" => c.bicho = sim,
                "bicho_claude" => c.bicho_claude = Especie::ler(v).unwrap_or(c.bicho_claude),
                "bicho_chatgpt" => c.bicho_gpt = Especie::ler(v).unwrap_or(c.bicho_gpt),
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
            "bicho = {}\nbicho_claude = {}\nbicho_chatgpt = {}\n",
            b(self.bicho),
            self.bicho_claude.nome().to_lowercase(),
            self.bicho_gpt.nome().to_lowercase(),
        );
        for f in &self.fixados {
            s += &format!("fixado = {}\n", f.texto());
        }
        if let Err(e) = std::fs::write(arquivo(), s) {
            crate::log!("não salvou os ajustes: {e}");
        }
    }
}
