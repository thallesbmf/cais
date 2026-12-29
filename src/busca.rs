//! A busca do menu Iniciar: compara nomes, conhece as telas de configuração e faz contas.
use crate::icones::Ico;

/// Minúsculas, sem acentos, só com letras, números e espaços simples.
pub fn simples(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        };
        if c.is_alphanumeric() {
            r.push(c);
        } else if !r.is_empty() && !r.ends_with(' ') {
            r.push(' ');
        }
    }
    r.trim_end().to_string()
}

/// Quanto um nome combina com a busca (os dois já simplificados). Zero: não combina.
pub fn nota(nome: &str, busca: &str) -> f32 {
    if busca.is_empty() || nome.is_empty() {
        return 0.0;
    }
    let curto = 6.0 * busca.len() as f32 / nome.len() as f32;
    if nome == busca {
        return 120.0;
    }
    if nome.starts_with(busca) {
        return 100.0 + curto;
    }
    if nome.split(' ').any(|p| p.starts_with(busca)) {
        return 82.0 + curto;
    }
    // todas as palavras digitadas, em qualquer ordem
    let palavras: Vec<&str> = nome.split(' ').collect();
    if busca.contains(' ') && busca.split(' ').all(|b| palavras.iter().any(|p| p.starts_with(b))) {
        return 78.0 + curto;
    }
    let iniciais: String = palavras.iter().filter_map(|p| p.chars().next()).collect();
    if busca.len() > 1 && iniciais.starts_with(busca) {
        return 66.0 + curto;
    }
    if busca.len() > 1 && nome.replace(' ', "").contains(&busca.replace(' ', "")) {
        return 50.0 + curto;
    }
    // letras na ordem, com falhas no meio ("vscd")
    let mut l = nome.chars();
    if busca.len() > 2 && nome.starts_with(&busca[..busca.chars().next().map_or(0, |c| c.len_utf8())]) && busca.chars().all(|b| l.any(|n| n == b)) {
        return 18.0 + curto;
    }
    0.0
}

pub struct Tela {
    pub nome: &'static str,
    pub outras: &'static str,
    pub abrir: &'static str,
    pub icone: Ico,
}

const fn t(nome: &'static str, outras: &'static str, abrir: &'static str, icone: Ico) -> Tela {
    Tela { nome, outras, abrir, icone }
}

/// Telas das configurações do Windows, com os nomes que as pessoas usam para procurar.
pub static TELAS: &[Tela] = &[
    t("Tela e resolução", "monitor brilho escala hz taxa de atualizacao hdr video", "ms-settings:display", Ico::Monitor),
    t("Som", "audio volume microfone caixa alto falante", "ms-settings:sound", Ico::SomAlto),
    t("Notificações", "avisos nao perturbe foco", "ms-settings:notifications", Ico::Sino),
    t("Energia e bateria", "suspender hibernar tela apagar economia", "ms-settings:powersleep", Ico::Raio),
    t("Armazenamento", "disco espaco limpar temporarios hd ssd", "ms-settings:storagesense", Ico::Disco),
    t("Bluetooth e dispositivos", "parear fone controle", "ms-settings:bluetooth", Ico::Bluetooth),
    t("Impressoras e scanners", "imprimir scanner", "ms-settings:printers", Ico::Documento),
    t("Mouse", "ponteiro velocidade cursor botao", "ms-settings:mousetouchpad", Ico::Mouse),
    t("Rede e internet", "ethernet cabo ip dns proxy", "ms-settings:network", Ico::Globo),
    t("Wi-Fi", "rede sem fio internet", "ms-settings:network-wifi", Ico::WifiCheio),
    t("VPN", "rede privada", "ms-settings:network-vpn", Ico::Cadeado),
    t("Plano de fundo", "papel de parede wallpaper personalizar imagem", "ms-settings:personalization-background", Ico::Imagem),
    t("Cores", "tema escuro claro destaque transparencia", "ms-settings:colors", Ico::Sol),
    t("Tela de bloqueio", "bloqueio imagem", "ms-settings:lockscreen", Ico::Cadeado),
    t("Temas", "personalizar cursor sons", "ms-settings:themes", Ico::Imagem),
    t("Fontes", "letras tipografia instalar", "ms-settings:fonts", Ico::Documento),
    t("Aplicativos instalados", "desinstalar programas remover app", "ms-settings:appsfeatures", Ico::Grade),
    t("Aplicativos padrão", "navegador padrao abrir com", "ms-settings:defaultapps", Ico::Certo),
    t("Inicialização", "abrir com o windows inicializar iniciar junto startup", "ms-settings:startupapps", Ico::Energia),
    t("Contas", "usuario senha pin login microsoft", "ms-settings:yourinfo", Ico::Pessoa),
    t("Opções de entrada", "senha pin digital rosto windows hello", "ms-settings:signinoptions", Ico::Cadeado),
    t("Data e hora", "relogio fuso horario", "ms-settings:dateandtime", Ico::Tempo),
    t("Idioma e região", "teclado lingua portugues", "ms-settings:regionlanguage", Ico::Globo),
    t("Jogos", "modo de jogo game bar", "ms-settings:gaming-gamemode", Ico::Joystick),
    t("Acessibilidade", "tamanho do texto contraste lupa narrador", "ms-settings:easeofaccess", Ico::Olho),
    t("Privacidade e segurança", "permissoes localizacao camera microfone", "ms-settings:privacy", Ico::Cadeado),
    t("Windows Update", "atualizar atualizacao atualizacoes", "ms-settings:windowsupdate", Ico::Reiniciar),
    t("Restaurar o computador", "recuperacao formatar resetar", "ms-settings:recovery", Ico::Reiniciar),
    t("Sobre este computador", "sistema processador memoria ram versao nome do pc especificacoes", "ms-settings:about", Ico::Info),
    t("Gerenciador de Tarefas", "processos cpu travou encerrar", "taskmgr.exe", Ico::Linhas),
    t("Painel de Controle", "controle programas e recursos", "control.exe", Ico::Engrenagem),
    t("Gerenciador de Dispositivos", "driver hardware placa", "devmgmt.msc", Ico::Controle),
];

/// Resolve uma conta simples. `None` se o texto não for uma conta.
pub fn conta(s: &str) -> Option<f64> {
    struct L<'a>(std::iter::Peekable<std::str::Chars<'a>>);
    impl L<'_> {
        fn soma(&mut self, fundo: u8) -> Option<f64> {
            let mut v = self.vezes(fundo)?;
            while let Some(c @ ('+' | '-')) = self.0.peek().copied() {
                self.0.next();
                let d = self.vezes(fundo)?;
                v = if c == '+' { v + d } else { v - d };
            }
            Some(v)
        }
        fn vezes(&mut self, fundo: u8) -> Option<f64> {
            let mut v = self.elevado(fundo)?;
            while let Some(c @ ('*' | '/')) = self.0.peek().copied() {
                self.0.next();
                let d = self.elevado(fundo)?;
                v = if c == '*' { v * d } else { v / d };
            }
            Some(v)
        }
        fn elevado(&mut self, fundo: u8) -> Option<f64> {
            let v = self.um(fundo)?;
            if self.0.next_if_eq(&'^').is_some() {
                return Some(v.powf(self.elevado(fundo)?));
            }
            Some(v)
        }
        fn um(&mut self, fundo: u8) -> Option<f64> {
            if fundo > 40 {
                return None;
            }
            let mut v = match self.0.peek().copied()? {
                '-' => {
                    self.0.next();
                    return self.um(fundo + 1).map(|v| -v);
                }
                '(' => {
                    self.0.next();
                    let v = self.soma(fundo + 1)?;
                    self.0.next_if_eq(&')')?;
                    v
                }
                _ => {
                    let mut n = String::new();
                    while let Some(c) = self.0.next_if(|c| c.is_ascii_digit() || *c == '.') {
                        n.push(c);
                    }
                    n.parse().ok()?
                }
            };
            while self.0.next_if_eq(&'%').is_some() {
                v /= 100.0;
            }
            Some(v)
        }
    }
    let limpo: String = s
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            ',' => '.',
            'x' | 'X' | '×' => '*',
            '÷' | ':' => '/',
            c => c,
        })
        .collect();
    let tem_conta = limpo.char_indices().any(|(i, c)| i > 0 && "+-*/^%".contains(c));
    if !tem_conta || !limpo.chars().any(|c| c.is_ascii_digit()) || limpo.len() > 120 {
        return None;
    }
    let mut l = L(limpo.chars().peekable());
    let v = l.soma(0)?;
    (l.0.next().is_none() && v.is_finite()).then_some(v)
}

/// Número com vírgula e pontos de milhar, como se escreve aqui.
pub fn numero(v: f64) -> String {
    let t = format!("{:.8}", v.abs());
    let (i, f) = t.split_once('.').unwrap_or((&t, ""));
    let mut inteiro = String::new();
    for (n, c) in i.chars().enumerate() {
        if n > 0 && (i.len() - n) % 3 == 0 {
            inteiro.push('.');
        }
        inteiro.push(c);
    }
    let f = f.trim_end_matches('0');
    let sinal = if v < 0.0 && (inteiro != "0" || !f.is_empty()) { "-" } else { "" };
    if f.is_empty() {
        format!("{sinal}{inteiro}")
    } else {
        format!("{sinal}{inteiro},{f}")
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_e_buscas() {
        assert_eq!(simples("  Configurações - Áudio & Vídeo "), "configuracoes audio video");
        let n = |a: &str, b: &str| nota(&simples(a), &simples(b));
        assert!(n("Visual Studio Code", "vis") > n("Microsoft Visual Studio", "vis"));
        assert!(n("Visual Studio Code", "vsc") > 60.0);
        assert!(n("Calculadora", "calc") > n("Microsoft Excel", "calc"));
        assert!(n("Área de Trabalho Remota", "remota area") > 70.0);
        assert_eq!(n("Discord", "xyz"), 0.0);
        assert!(n("Voicemeeter Potato", "potato") > 80.0);
    }

    #[test]
    fn contas() {
        let c = |s: &str| conta(s).map(numero);
        assert_eq!(c("2+2*3").as_deref(), Some("8"));
        assert_eq!(c("(1,5+0,5)/4").as_deref(), Some("0,5"));
        assert_eq!(c("10 % * 250").as_deref(), Some("25"));
        assert_eq!(c("2^10").as_deref(), Some("1.024"));
        assert_eq!(c("7 / 2").as_deref(), Some("3,5"));
        assert_eq!(c("-3 - -5").as_deref(), Some("2"));
        assert_eq!(c("1/0"), None);
        assert_eq!(c("2026"), None);
        assert_eq!(c("wi-fi"), None);
        assert_eq!(c("3+"), None);
    }
}
