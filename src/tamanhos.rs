//! Quanto cada pasta ocupa no disco. Quem conta são algumas linhas de execução à parte; a janela só
//! lê os números, que vão subindo até o fim.
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT};
use windows::Win32::System::Threading::*;

#[derive(Default)]
struct Soma {
    bytes: AtomicU64,
    arquivos: AtomicU32,
    /// Pastas que ainda faltam olhar.
    faltam: AtomicU32,
}

struct Obra {
    /// Pastas por olhar, e de quem é a conta de cada uma.
    pilha: Mutex<Vec<(PathBuf, u32)>>,
    chegou: Condvar,
    somas: Vec<Soma>,
    abertas: AtomicU32,
    parar: AtomicBool,
}

/// Uma contagem em andamento. Quando ela sai de cena, as linhas de execução param.
pub struct Conta(Arc<Obra>);

/// O que já se sabe de um dos caminhos pedidos.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Parcial {
    pub bytes: u64,
    pub arquivos: u32,
    pub pronto: bool,
}

/// Atalhos de pasta ficam de fora: contariam duas vezes, ou não acabariam nunca.
fn entra(m: &std::fs::Metadata) -> bool {
    m.file_attributes() & (FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_REPARSE_POINT.0) == FILE_ATTRIBUTE_DIRECTORY.0
}

/// O que está só na nuvem não ocupa o disco.
pub fn peso(m: &std::fs::Metadata) -> u64 {
    if m.file_attributes() & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 != 0 { 0 } else { m.file_size() }
}

impl Obra {
    /// Olha uma pasta: soma os arquivos dela e põe as de dentro na pilha.
    fn olhar(&self, pasta: &Path, i: u32) {
        let s = &self.somas[i as usize];
        let Ok(d) = std::fs::read_dir(pasta) else { return };
        let (mut bytes, mut n, mut dentro) = (0, 0, vec![]);
        for x in d.flatten() {
            let Ok(m) = x.metadata() else { continue };
            if !m.is_dir() {
                bytes += peso(&m);
                n += 1;
            } else if entra(&m) {
                dentro.push((x.path(), i));
            }
        }
        s.bytes.fetch_add(bytes, Relaxed);
        s.arquivos.fetch_add(n, Relaxed);
        if !dentro.is_empty() {
            s.faltam.fetch_add(dentro.len() as u32, Relaxed);
            self.abertas.fetch_add(dentro.len() as u32, Relaxed);
            self.pilha.lock().unwrap().append(&mut dentro);
            self.chegou.notify_all();
        }
    }

    fn trabalhar(&self) {
        loop {
            let mut p = self.pilha.lock().unwrap();
            let (pasta, i) = loop {
                if self.parar.load(Relaxed) || self.abertas.load(Relaxed) == 0 {
                    return;
                }
                match p.pop() {
                    Some(x) => break x,
                    None => p = self.chegou.wait(p).unwrap(),
                }
            };
            drop(p);
            self.olhar(&pasta, i);
            self.somas[i as usize].faltam.fetch_sub(1, Relaxed);
            // a tranca evita que alguém durma entre conferir que acabou e começar a esperar
            let _p = self.pilha.lock().unwrap();
            if self.abertas.fetch_sub(1, Relaxed) == 1 {
                self.chegou.notify_all();
            }
        }
    }
}

impl Conta {
    /// Começa a contar. Com `calma`, só usa o disco quando mais ninguém precisa dele.
    pub fn nova(caminhos: &[PathBuf], calma: bool) -> Conta {
        let o = Obra {
            pilha: Default::default(),
            chegou: Condvar::new(),
            somas: caminhos.iter().map(|_| Soma::default()).collect(),
            abertas: AtomicU32::new(0),
            parar: AtomicBool::new(false),
        };
        {
            let mut p = o.pilha.lock().unwrap();
            for (i, c) in caminhos.iter().enumerate().rev() {
                let Ok(m) = std::fs::symlink_metadata(c) else { continue };
                if !m.is_dir() {
                    o.somas[i].bytes.store(peso(&m), Relaxed);
                    o.somas[i].arquivos.store(1, Relaxed);
                } else if entra(&m) {
                    o.somas[i].faltam.store(1, Relaxed);
                    p.push((c.clone(), i as u32));
                }
            }
            o.abertas.store(p.len() as u32, Relaxed);
        }
        let c = Conta(Arc::new(o));
        let n = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, if calma { 1 } else { 4 });
        for _ in 0..if c.pronta() { 0 } else { n } {
            let o = c.0.clone();
            std::thread::spawn(move || {
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), if calma { THREAD_MODE_BACKGROUND_BEGIN } else { THREAD_PRIORITY_BELOW_NORMAL });
                }
                o.trabalhar();
            });
        }
        c
    }

    pub fn ler(&self, i: usize) -> Parcial {
        let s = &self.0.somas[i];
        // nesta ordem: quem vê "pronto" vê também a soma inteira
        let pronto = s.faltam.load(Relaxed) == 0;
        Parcial { pronto, bytes: s.bytes.load(Relaxed), arquivos: s.arquivos.load(Relaxed) }
    }

    pub fn total(&self) -> Parcial {
        let mut t = Parcial { pronto: self.pronta(), ..Default::default() };
        for i in 0..self.0.somas.len() {
            let p = self.ler(i);
            (t.bytes, t.arquivos) = (t.bytes + p.bytes, t.arquivos + p.arquivos);
        }
        t
    }

    pub fn pronta(&self) -> bool {
        self.0.abertas.load(Relaxed) == 0
    }
}

impl Drop for Conta {
    fn drop(&mut self) {
        self.0.parar.store(true, Relaxed);
        let _p = self.0.pilha.lock();
        self.0.chegou.notify_all();
    }
}

/// O que há dentro de uma pasta: o nome, o número dela na lista de pastas (ou `None`, se é um
/// arquivo) e o tamanho do arquivo.
pub fn listar(p: &Path) -> (Vec<(String, Option<usize>, u64)>, Vec<PathBuf>) {
    let (mut v, mut pastas) = (vec![], vec![]);
    for x in std::fs::read_dir(p).into_iter().flatten().flatten() {
        let Ok(m) = x.metadata() else { continue };
        let pasta = m.is_dir().then(|| {
            pastas.push(x.path());
            pastas.len() - 1
        });
        v.push((x.file_name().to_string_lossy().into(), pasta, if pasta.is_some() { 0 } else { peso(&m) }));
    }
    (v, pastas)
}

/// O que mais ocupa espaço em uma pasta, em texto. Para de contar quando o prazo acaba.
pub fn relatorio(p: &Path, prazo: Duration) -> String {
    let (itens, pastas) = listar(p);
    let (c, ini) = (Conta::nova(&pastas, false), Instant::now());
    while !c.pronta() && ini.elapsed() < prazo {
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut v: Vec<(u64, String)> = itens.into_iter().map(|(n, d, b)| if let Some(d) = d { (c.ler(d).bytes, n + " (pasta)") } else { (b, n) }).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    let total = v.iter().map(|x| x.0).sum();
    let mut s = format!("Total: {}{}\n", legivel(total), if c.pronta() { "" } else { " até agora. A contagem parou antes do fim: os números podem ser maiores" });
    for (b, n) in v.into_iter().take(16) {
        s += &format!("{n}: {}\n", legivel(b));
    }
    s
}

/// "3,4 GB". Conta de 1024 em 1024, como o Windows.
pub fn legivel(b: u64) -> String {
    let (mut v, mut u) = (b as f64, 0);
    while v >= 999.5 && u < 4 {
        v /= 1024.0;
        u += 1;
    }
    let n = if u < 2 || v >= 99.95 { format!("{v:.0}") } else if v >= 9.995 { format!("{v:.1}") } else { format!("{v:.2}") };
    format!("{} {}", n.replace('.', ","), ["bytes", "KB", "MB", "GB", "TB"][u])
}

/// "1.204"
pub fn milhares(n: u32) -> String {
    let s = n.to_string();
    let mut r = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            r.push('.');
        }
        r.push(c);
    }
    r
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn numeros_legiveis() {
        for (b, t) in [(0, "0 bytes"), (999, "999 bytes"), (1000, "1 KB"), (1 << 20, "1,00 MB"), (1536 << 20, "1,50 GB"), (45 << 30, "45,0 GB"), (931 << 30, "931 GB"), (2 << 40, "2,00 TB")] {
            assert_eq!(legivel(b), t);
        }
        assert_eq!([milhares(7), milhares(1204), milhares(1234567)], ["7", "1.204", "1.234.567"]);
    }

    #[test]
    fn soma_as_pastas_de_dentro() {
        let raiz = std::env::temp_dir().join(format!("cais-tamanhos-{}", std::process::id()));
        for (n, t) in [("a/1.txt", 1000), ("a/b/2.txt", 2000), ("a/b/c/3.txt", 3000), ("d/4.txt", 40), ("solto.txt", 5)] {
            let p = raiz.join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, vec![0u8; t]).unwrap();
        }
        let c = Conta::nova(&["a", "d", "solto.txt", "nada"].map(|n| raiz.join(n)), false);
        for _ in 0..200 {
            if c.pronta() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let ler = |i| (c.ler(i).bytes, c.ler(i).arquivos, c.ler(i).pronto);
        assert_eq!([ler(0), ler(1), ler(2), ler(3)], [(6000, 3, true), (40, 1, true), (5, 1, true), (0, 0, true)]);
        assert_eq!(c.total(), Parcial { bytes: 6045, arquivos: 5, pronto: true });
        assert_eq!(relatorio(&raiz, Duration::from_secs(5)), "Total: 6 KB\na (pasta): 6 KB\nd (pasta): 40 bytes\nsolto.txt: 5 bytes\n");
        drop(c);
        std::fs::remove_dir_all(raiz).unwrap();
    }
}
