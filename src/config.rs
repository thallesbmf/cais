//! Ajustes, guardados em um texto simples: %LOCALAPPDATA%\Cais\ajustes.txt
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Titulo {
    AoTrocar,
    Sempre,
    Nunca,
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
}

impl Default for Config {
    fn default() -> Self {
        Config { recolher: true, segundos: false, data: true, barrinhas: true, titulo: Titulo::AoTrocar, tamanho: 1.0 }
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
        let s = format!(
            "recolher = {}\nsegundos = {}\ndata = {}\nbarrinhas = {}\ntitulo = {}\ntamanho = {:.2}\n",
            b(self.recolher),
            b(self.segundos),
            b(self.data),
            b(self.barrinhas),
            t,
            self.tamanho,
        );
        if let Err(e) = std::fs::write(arquivo(), s) {
            crate::log!("não salvou os ajustes: {e}");
        }
    }
}
