//! O pouco de JSON que a conversa com o Claude precisa: ler, montar e escrever.
use std::fmt::{Display, Formatter, Write};

#[derive(Clone, Debug, PartialEq)]
pub enum J {
    Nulo,
    Bool(bool),
    Num(f64),
    Texto(String),
    Lista(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl From<&str> for J {
    fn from(s: &str) -> J {
        J::Texto(s.into())
    }
}
impl From<String> for J {
    fn from(s: String) -> J {
        J::Texto(s)
    }
}
impl From<bool> for J {
    fn from(b: bool) -> J {
        J::Bool(b)
    }
}
impl From<i32> for J {
    fn from(n: i32) -> J {
        J::Num(n as f64)
    }
}
impl From<Vec<J>> for J {
    fn from(v: Vec<J>) -> J {
        J::Lista(v)
    }
}

/// Monta um objeto: `obj([("nome", "x".into())])`.
pub fn obj<const N: usize>(v: [(&str, J); N]) -> J {
    J::Obj(v.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

impl J {
    pub fn em(&self, chave: &str) -> &J {
        match self {
            J::Obj(v) => v.iter().find(|(k, _)| k == chave).map_or(&J::Nulo, |x| &x.1),
            _ => &J::Nulo,
        }
    }
    pub fn por(&mut self, chave: &str, valor: J) {
        if let J::Obj(v) = self {
            match v.iter_mut().find(|(k, _)| k == chave) {
                Some(x) => x.1 = valor,
                None => v.push((chave.into(), valor)),
            }
        }
    }
    /// O texto, ou nada quando não é um texto.
    pub fn t(&self) -> &str {
        match self {
            J::Texto(s) => s,
            _ => "",
        }
    }
    pub fn n(&self) -> Option<f64> {
        match self {
            J::Num(n) => Some(*n),
            // às vezes o número vem entre aspas
            J::Texto(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn b(&self) -> Option<bool> {
        match self {
            J::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn ler(s: &str) -> Option<J> {
        let mut l = Leitor { s: s.as_bytes(), i: 0 };
        let v = l.valor(0)?;
        l.branco();
        (l.i == l.s.len()).then_some(v)
    }
}

struct Leitor<'a> {
    s: &'a [u8],
    i: usize,
}

impl Leitor<'_> {
    fn branco(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }
    fn come(&mut self, c: u8) -> Option<()> {
        self.branco();
        (self.s.get(self.i) == Some(&c)).then(|| self.i += 1)
    }
    fn palavra(&mut self, p: &str, v: J) -> Option<J> {
        self.s[self.i..].starts_with(p.as_bytes()).then(|| {
            self.i += p.len();
            v
        })
    }
    fn valor(&mut self, fundo: u32) -> Option<J> {
        if fundo > 60 {
            return None;
        }
        self.branco();
        match *self.s.get(self.i)? {
            b'n' => self.palavra("null", J::Nulo),
            b't' => self.palavra("true", J::Bool(true)),
            b'f' => self.palavra("false", J::Bool(false)),
            b'"' => self.texto().map(J::Texto),
            b'[' => {
                self.i += 1;
                let mut v = vec![];
                if self.come(b']').is_some() {
                    return Some(J::Lista(v));
                }
                loop {
                    v.push(self.valor(fundo + 1)?);
                    if self.come(b',').is_none() {
                        self.come(b']')?;
                        return Some(J::Lista(v));
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut v = vec![];
                if self.come(b'}').is_some() {
                    return Some(J::Obj(v));
                }
                loop {
                    self.branco();
                    let k = self.texto()?;
                    self.come(b':')?;
                    v.push((k, self.valor(fundo + 1)?));
                    if self.come(b',').is_none() {
                        self.come(b'}')?;
                        return Some(J::Obj(v));
                    }
                }
            }
            _ => {
                let ini = self.i;
                while self.s.get(self.i).is_some_and(|c| matches!(c, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')) {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[ini..self.i]).ok()?.parse().ok().map(J::Num)
            }
        }
    }
    fn quatro(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }
    fn texto(&mut self) -> Option<String> {
        self.come(b'"')?;
        let mut v: Vec<u8> = vec![];
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(v).ok(),
                b'\\' => {
                    let c = *self.s.get(self.i)?;
                    self.i += 1;
                    let l = match c {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let a = self.quatro()?;
                            // emojis vêm em duas partes
                            if (0xD800..0xDC00).contains(&a) && self.s[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                let b = self.quatro()?;
                                char::from_u32(0x10000 + ((a - 0xD800) << 10) + b.wrapping_sub(0xDC00)).unwrap_or('\u{FFFD}')
                            } else {
                                char::from_u32(a).unwrap_or('\u{FFFD}')
                            }
                        }
                        c => c as char,
                    };
                    v.extend(l.encode_utf8(&mut [0; 4]).as_bytes());
                }
                c => v.push(c),
            }
        }
    }
}

fn entre_aspas(f: &mut Formatter, s: &str) -> std::fmt::Result {
    f.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            c if (c as u32) < 0x20 => write!(f, "\\u{:04x}", c as u32)?,
            c => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

impl Display for J {
    fn fmt(&self, f: &mut Formatter) -> std::fmt::Result {
        match self {
            J::Nulo => f.write_str("null"),
            J::Bool(b) => write!(f, "{b}"),
            J::Num(n) if n.is_finite() => write!(f, "{n}"),
            J::Num(_) => f.write_str("null"),
            J::Texto(s) => entre_aspas(f, s),
            J::Lista(v) => {
                f.write_char('[')?;
                for (i, x) in v.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    write!(f, "{x}")?;
                }
                f.write_char(']')
            }
            J::Obj(v) => {
                f.write_char('{')?;
                for (i, (k, x)) in v.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    entre_aspas(f, k)?;
                    write!(f, ":{x}")?;
                }
                f.write_char('}')
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn vai_e_volta() {
        let s = r#"{"a":[1,-2.5,true,null],"b":{"c":"olá \"mundo\"\n"},"d":{},"e":[]}"#;
        let j = J::ler(s).unwrap();
        assert_eq!(j.to_string(), s);
        assert_eq!(j.em("b").em("c").t(), "olá \"mundo\"\n");
        assert_eq!(j.em("a").em("nada"), &J::Nulo);
        assert_eq!(J::ler(r#"  "\ud83d\ude04 \u00e9\/"  "#), Some(J::Texto("😄 é/".into())));
    }

    #[test]
    fn quebrado_nao_passa() {
        for s in ["", "{", "[1,", "{\"a\"}", "\"abc", "[1] x", "tru", "{\"a\":1,}"] {
            assert_eq!(J::ler(s), None, "{s}");
        }
        assert_eq!(J::ler(&"[".repeat(500)), None);
    }

    #[test]
    fn numero_entre_aspas_e_troca_de_valor() {
        assert_eq!(J::ler("\"30\"").unwrap().n(), Some(30.0));
        let mut o = obj([("x", 1.into())]);
        o.por("x", "y".into());
        o.por("z", true.into());
        assert_eq!(o.to_string(), r#"{"x":"y","z":true}"#);
    }
}
