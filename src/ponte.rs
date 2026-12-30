//! A ponte com o app do Claude: um servidor MCP pequeno, que o próprio app abre em segundo plano, como
//! `cais.exe --claude`. Por ela o Claude conta o que está fazendo neste PC, e o Cais aberto mostra.
//!
//! Ela não lê nada do computador: só entrega uma linha de texto à janela do Cais.
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use crate::janela::{levar_recado, VALE_O_RECADO};
use crate::json::{obj, J};
use crate::sistema;

/// As versões do protocolo que ela conversa, da mais nova para a mais velha.
const VERSOES: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// De quanto em quanto tempo renovar o recado, e depois de quanto silêncio o trabalho foi esquecido.
const RENOVA: Duration = Duration::from_secs(VALE_O_RECADO.as_secs() / 3);
const ESQUECIDO: Duration = Duration::from_secs(15 * 60);

const COMO_USAR: &str = "O Cais é a barra no alto da tela deste PC. Sempre que for mexer neste computador (abrir ou controlar programas, ler, criar ou mudar arquivos, rodar comandos), chame antes mostrar_trabalho, dizendo em poucas palavras o que vai fazer, e chame de novo quando mudar de etapa. No fim, chame terminar_trabalho. Para conversas que não mexem no PC, não precisa.";
const MOSTRAR: &str = "Mostra no alto da tela da pessoa o que você está fazendo no PC dela e acende uma luz em volta da tela. Use antes de começar a mexer no computador e a cada nova etapa.";
const TERMINAR: &str = "Apaga a luz e mostra que você terminou, com um som. Use quando acabar de mexer no computador.";

fn ferramentas() -> J {
    let uma = |nome: &str, titulo: &str, para_que: &str, campos: J, exige: Vec<J>| {
        obj([
            ("name", nome.into()),
            ("title", titulo.into()),
            ("description", para_que.into()),
            ("inputSchema", obj([("type", "object".into()), ("properties", campos), ("required", exige.into())])),
            ("annotations", obj([("title", titulo.into()), ("readOnlyHint", false.into()), ("destructiveHint", false.into()), ("idempotentHint", true.into()), ("openWorldHint", false.into())])),
        ])
    };
    let texto = obj([("type", "string".into()), ("description", "O que você está fazendo, em até 40 letras. Exemplo: Organizando a pasta Downloads".into())]);
    vec![
        uma("mostrar_trabalho", "Mostrar o que está fazendo", MOSTRAR, obj([("texto", texto)]), vec!["texto".into()]),
        uma("terminar_trabalho", "Avisar que terminou", TERMINAR, obj([]), vec![]),
    ]
    .into()
}

/// A resposta para uma mensagem do app, se ela pede uma. `faz` recebe o que o Claude contou: um texto,
/// ou nada quando terminou.
fn atender(linha: &str, faz: &mut dyn FnMut(Option<&str>) -> bool) -> Option<J> {
    let com = |id: &J, chave: &str, v: J| Some(obj([("jsonrpc", "2.0".into()), ("id", id.clone()), (chave, v)]));
    let erro = |id: &J, codigo: i32, m: &str| com(id, "error", obj([("code", codigo.into()), ("message", m.into())]));
    let Some(m) = J::ler(linha) else { return erro(&J::Nulo, -32700, "não é JSON") };
    let id = m.em("id");
    // sem número é só um aviso, que não espera resposta
    if *id == J::Nulo {
        return None;
    }
    let p = m.em("params");
    match m.em("method").t() {
        "initialize" => {
            let quer = p.em("protocolVersion").t();
            let versao = VERSOES.iter().find(|v| **v == quer).unwrap_or(&VERSOES[0]);
            let nos = obj([("name", "cais".into()), ("title", "Cais".into()), ("version", env!("CARGO_PKG_VERSION").into())]);
            let r = [("protocolVersion", (*versao).into()), ("capabilities", obj([("tools", obj([]))])), ("serverInfo", nos), ("instructions", COMO_USAR.into())];
            com(id, "result", obj(r))
        }
        "ping" => com(id, "result", obj([])),
        "tools/list" => com(id, "result", obj([("tools", ferramentas())])),
        "tools/call" => {
            let texto = p.em("arguments").em("texto").t().trim();
            let (ok, bom) = match p.em("name").t() {
                "mostrar_trabalho" if texto.is_empty() => return erro(id, -32602, "falta o texto"),
                "mostrar_trabalho" => (faz(Some(texto)), "Está no alto da tela, com a luz acesa. Chame terminar_trabalho quando acabar."),
                "terminar_trabalho" => (faz(None), "A luz apagou, e a pessoa viu que você terminou."),
                _ => return erro(id, -32602, "essa ferramenta não existe"),
            };
            let t = if ok { bom } else { "O Cais não está aberto neste PC, então nada apareceu. Pode seguir com o trabalho." };
            com(id, "result", obj([("content", vec![obj([("type", "text".into()), ("text", t.into())])].into()), ("isError", false.into())]))
        }
        _ => erro(id, -32601, "isso ela não sabe fazer"),
    }
}

type Agora = Mutex<Option<(String, Instant)>>;

fn ver(a: &Agora) -> MutexGuard<'_, Option<(String, Instant)>> {
    a.lock().unwrap_or_else(|e| e.into_inner())
}

/// O servidor. Roda até o app do Claude fechar a conversa.
pub fn servir() {
    let agora: Arc<Agora> = Default::default();
    let dela = agora.clone();
    // o recado vale poucos minutos: enquanto o trabalho durar, ele é renovado
    std::thread::spawn(move || loop {
        std::thread::sleep(RENOVA);
        let mut a = ver(&dela);
        match a.take() {
            Some((_, quando)) if quando.elapsed() > ESQUECIDO => _ = levar_recado(""),
            Some((t, quando)) => {
                levar_recado(&t);
                *a = Some((t, quando));
            }
            None => {}
        }
    });
    for linha in std::io::stdin().lock().lines() {
        let Ok(l) = linha else { break };
        if l.trim().is_empty() {
            continue;
        }
        let r = atender(&l, &mut |t| {
            let mut a = ver(&agora);
            *a = t.map(|t| (t.to_string(), Instant::now()));
            levar_recado(t.unwrap_or(""))
        });
        if let Some(r) = r {
            let mut s = std::io::stdout().lock();
            if writeln!(s, "{r}").and_then(|_| s.flush()).is_err() {
                break;
            }
        }
    }
    if ver(&agora).take().is_some() {
        levar_recado("");
    }
}

// ------------------------------------------------------------------ o complemento para o app do Claude

fn soma(b: &[u8]) -> u32 {
    let tabela: [u32; 256] = std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }));
    !b.iter().fold(!0, |c, x| tabela[((c ^ *x as u32) & 255) as usize] ^ (c >> 8))
}

/// Um arquivo .zip sem compactar nada.
fn zip(arquivos: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut z, mut indice) = (vec![], vec![]);
    for (nome, b) in arquivos {
        let onde = z.len() as u32;
        // versão, nomes em UTF-8, sem compactar, e uma data fixa: 1 de janeiro de 2026
        let mut comum = vec![20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0x5C];
        for n in [soma(b), b.len() as u32, b.len() as u32] {
            comum.extend(n.to_le_bytes());
        }
        comum.extend((nome.len() as u16).to_le_bytes());
        comum.extend([0, 0]);
        z.extend(*b"PK\x03\x04");
        z.extend(&comum);
        z.extend(nome.as_bytes());
        z.extend(*b);
        indice.extend(*b"PK\x01\x02\x14\x00");
        indice.extend(&comum);
        indice.extend([0; 10]);
        indice.extend(onde.to_le_bytes());
        indice.extend(nome.as_bytes());
    }
    let (n, onde) = ((arquivos.len() as u16).to_le_bytes(), z.len() as u32);
    z.extend(&indice);
    z.extend(*b"PK\x05\x06\0\0\0\0");
    z.extend([n, n].concat());
    z.extend((indice.len() as u32).to_le_bytes());
    z.extend(onde.to_le_bytes());
    z.extend([0, 0]);
    z
}

fn manifesto() -> String {
    let servidor = obj([
        ("type", "binary".into()),
        ("entry_point", "server/cais.exe".into()),
        ("mcp_config", obj([("command", "${__dirname}/server/cais.exe".into()), ("args", vec!["--claude".into()].into()), ("env", obj([]))])),
    ]);
    let uma = |nome: &str, para_que: &str| obj([("name", nome.into()), ("description", para_que.into())]);
    obj([
        ("manifest_version", "0.3".into()),
        ("name", "cais".into()),
        ("display_name", "Cais".into()),
        ("version", env!("CARGO_PKG_VERSION").into()),
        ("description", "O Claude avisa o Cais quando está mexendo neste PC: uma luz corre pela beirada da tela, e a ilha mostra o que ele está fazendo.".into()),
        ("author", obj([("name", "Thalles Barros".into()), ("url", "https://github.com/thallesbmf/cais".into())])),
        ("homepage", "https://github.com/thallesbmf/cais".into()),
        ("icon", "icon.png".into()),
        ("server", servidor),
        ("tools", vec![uma("mostrar_trabalho", MOSTRAR), uma("terminar_trabalho", TERMINAR)].into()),
        ("compatibility", obj([("platforms", vec!["win32".into()].into())])),
    ])
    .to_string()
}

/// O Windows sabe com que programa abrir um arquivo assim?
pub fn tem_dono(fim: &str) -> bool {
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NOTRUNCATE, ASSOCSTR_EXECUTABLE};
    let (mut b, mut n) = ([0u16; 1024], 1024u32);
    let r = unsafe { AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_EXECUTABLE, &HSTRING::from(fim), None, Some(PWSTR(b.as_mut_ptr())), &mut n) };
    // sem dono, ele responde com a janela "Abrir com"
    r.is_ok() && !String::from_utf16_lossy(&b[..(n as usize).min(1024)]).to_lowercase().contains("openwith.exe")
}

/// Monta o complemento, com uma cópia deste programa dentro, e abre. Quem instala é o app do Claude,
/// depois de mostrar o que é e de a pessoa aceitar.
pub fn conectar() -> std::io::Result<()> {
    let eu = std::fs::read(std::env::current_exe()?)?;
    let pacote = zip(&[("manifest.json", manifesto().as_bytes()), ("icon.png", include_bytes!("../recursos/cais.png")), ("server/cais.exe", &eu)]);
    let onde = std::env::temp_dir().join("Cais para o Claude.mcpb");
    std::fs::write(&onde, pacote)?;
    if tem_dono(".mcpb") {
        sistema::abrir(&onde.to_string_lossy(), "");
    } else {
        // o app do Claude nem sempre conta ao Windows que abre este arquivo: a pessoa escolhe nele
        sistema::mostrar_na_pasta(&onde.to_string_lossy());
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pergunta(l: &str) -> (Option<J>, Vec<Option<String>>) {
        let mut v = vec![];
        let r = atender(l, &mut |t| {
            v.push(t.map(|t| t.to_string()));
            true
        });
        (r, v)
    }

    #[test]
    fn conversa_do_comeco_ao_fim() {
        let (r, _) = pergunta(r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"x","version":"1"}}}"#);
        let r = r.unwrap();
        assert_eq!(r.em("result").em("protocolVersion").t(), "2025-06-18");
        assert_eq!(r.em("id"), &J::Num(0.0));
        assert!(r.to_string().contains(r#""id":0"#) && !r.to_string().contains('\n'));
        assert_eq!(pergunta(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).0, None);
        let r = pergunta(r#"{"jsonrpc":"2.0","id":"a","method":"tools/list"}"#).0.unwrap();
        let J::Lista(v) = r.em("result").em("tools") else { panic!() };
        assert_eq!(v.iter().map(|f| f.em("name").t()).collect::<Vec<_>>(), ["mostrar_trabalho", "terminar_trabalho"]);
        assert_eq!(v[0].em("inputSchema").em("properties").em("texto").em("type").t(), "string");
        let (r, v) = pergunta(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mostrar_trabalho","arguments":{"texto":" Abrindo o navegador "}}}"#);
        assert_eq!(v, [Some("Abrindo o navegador".to_string())]);
        assert_eq!(r.unwrap().em("result").em("isError").b(), Some(false));
        assert_eq!(pergunta(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"terminar_trabalho","arguments":{}}}"#).1, [None]);
    }

    #[test]
    fn o_que_ela_nao_entende() {
        let codigo = |l: &str| pergunta(l).0.unwrap().em("error").em("code").n();
        assert_eq!(codigo("nada disso"), Some(-32700.0));
        assert_eq!(codigo(r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#), Some(-32601.0));
        assert_eq!(codigo(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"apagar_tudo"}}"#), Some(-32602.0));
        assert_eq!(codigo(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"mostrar_trabalho","arguments":{"texto":"  "}}}"#), Some(-32602.0));
        // uma versão que ela não conhece: responde com a mais nova que sabe
        let r = pergunta(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2099-01-01"}}"#).0.unwrap();
        assert_eq!(r.em("result").em("protocolVersion").t(), VERSOES[0]);
    }

    #[test]
    fn pacote_que_se_abre() {
        assert_eq!(soma(b"123456789"), 0xCBF4_3926);
        let z = zip(&[("a.txt", b"oi"), ("b/c.txt", b"")]);
        assert_eq!(&z[..4], b"PK\x03\x04");
        assert_eq!(z.len(), (30 + 5 + 2) + (30 + 7) + (46 + 5) + (46 + 7) + 22);
        let m = J::ler(&manifesto()).unwrap();
        assert_eq!(m.em("server").em("mcp_config").em("command").t(), "${__dirname}/server/cais.exe");
    }
}
