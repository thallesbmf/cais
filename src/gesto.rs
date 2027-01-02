//! Jogar a mão para cima, na frente da câmera, recolhe a notificação da ilha.
//!
//! A câmera só liga com um aviso na tela, e desliga junto com ele. Cada imagem vira um quadradinho
//! cinza de 64 por 48 pontos, serve para ver o que se mexeu e é esquecida: nada é gravado, nada sai
//! do computador, e ninguém é reconhecido.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;

use crate::trabalho::{Avisa, Nova};

const L: usize = 64;
const A: usize = 48;

// ------------------------------------------------------------------ o movimento

struct Ponto {
    t: f32,
    x: f32,
    y: f32,
    area: f32,
}

/// Procura um movimento rápido para cima em uma sequência de imagens pequenas.
pub struct Olhar {
    antes: Vec<f32>,
    desde: Option<f32>,
    pontos: VecDeque<Ponto>,
    /// Até quando não vale outro, para um gesto só não contar duas vezes.
    espera: f32,
    /// Quanto da altura da imagem o movimento precisa andar.
    alcance: f32,
}

impl Olhar {
    /// `sensivel` vai de 0 a 1.
    pub fn novo(sensivel: f32) -> Olhar {
        Olhar { antes: vec![], desde: None, pontos: VecDeque::new(), espera: 0.0, alcance: 0.46 - 0.28 * sensivel.clamp(0.0, 1.0) }
    }

    /// `cinza` tem 64 por 48 pontos, de cima para baixo; `t` é a hora dela, em segundos.
    pub fn ver(&mut self, cinza: &[f32], t: f32) -> bool {
        let n = (L * A) as f32;
        let media = cinza.iter().sum::<f32>() / n;
        // sem a média, a câmera se ajustando à luz não parece movimento
        let agora: Vec<f32> = cinza.iter().map(|v| v - media).collect();
        let antes = std::mem::replace(&mut self.antes, agora);
        let desde = *self.desde.get_or_insert(t);
        // as primeiras imagens de uma câmera ainda estão clareando
        if antes.len() != cinza.len() || t - desde < 0.35 {
            return false;
        }
        let dif: Vec<f32> = self.antes.iter().zip(&antes).map(|(a, b)| (a - b).abs()).collect();
        // o chiado da imagem muda com a luz do quarto: o limite se acerta por ele
        let mut o = dif.clone();
        let (_, meio, _) = o.select_nth_unstable_by(L * A / 2, f32::total_cmp);
        let limite = (*meio * 5.0).clamp(9.0, 40.0);
        let (mut peso, mut sx, mut area) = (0.0, 0.0, 0);
        let mut linhas = [0.0f32; A];
        for (i, d) in dif.iter().enumerate().filter(|(_, d)| **d > limite) {
            let d = d.min(70.0);
            (peso, sx, area) = (peso + d, sx + d * (i % L) as f32, area + 1);
            linhas[i / L] += d;
        }
        let area = area as f32 / n;
        // tudo mudou de uma vez: acenderam a luz, ou mexeram na câmera
        if area > 0.6 {
            self.pontos.clear();
            return false;
        }
        if area < 0.005 {
            if self.pontos.back().is_some_and(|p| t - p.t > 0.16) {
                self.pontos.clear();
            }
            return false;
        }
        // entre o meio do que se mexe e a parte mais alta: o braço vem atrás da mão e puxa para baixo
        let centro = linhas.iter().enumerate().map(|(y, p)| y as f32 * p).sum::<f32>() / peso;
        let mut soma = 0.0;
        let alto = linhas.iter().position(|p| {
            soma += p;
            soma > peso * 0.15
        });
        let y = (centro + alto.unwrap_or(0) as f32) / 2.0;
        self.pontos.push_back(Ponto { t, x: sx / peso, y, area });
        while self.pontos.front().is_some_and(|p| t - p.t > 0.6) {
            self.pontos.pop_front();
        }
        if t < self.espera || !self.subiu() {
            return false;
        }
        self.espera = t + 1.2;
        self.pontos.clear();
        true
    }

    fn subiu(&self) -> bool {
        let p = &self.pontos;
        let Some(fim) = p.back() else { return false };
        (0..p.len().saturating_sub(2)).any(|i| {
            let (dy, dx) = (p[i].y - fim.y, (p[i].x - fim.x).abs() * A as f32 / L as f32);
            if dy < self.alcance * A as f32 || dx > dy * 0.8 {
                return false;
            }
            let passos = p.len() - 1 - i;
            let subindo = (i..p.len() - 1).filter(|k| p[*k].y > p[*k + 1].y).count();
            let area = p.iter().skip(i).map(|q| q.area).sum::<f32>() / (passos + 1) as f32;
            // a pessoa inteira se levantando é grande demais para ser uma mão
            subindo as f32 >= passos as f32 * 0.7 && (0.012..0.42).contains(&area)
        })
    }
}

/// Encolhe a imagem para 64 por 48, cada ponto com a média do pedaço dele.
fn encolher(b: &[u8], larg: usize, alt: usize, passo: usize, pula: usize) -> Option<Vec<f32>> {
    if larg < L || alt < A || b.len() < passo * (alt - 1) + larg * pula {
        return None;
    }
    let mut v = Vec::with_capacity(L * A);
    for y in 0..A {
        let (y0, y1) = (y * alt / A, (y + 1) * alt / A);
        for x in 0..L {
            let (x0, x1) = (x * larg / L, (x + 1) * larg / L);
            let (mut s, mut n) = (0u32, 0u32);
            // em uma imagem grande, um ponto sim e outro não já basta
            for j in (y0..y1).step_by(1 + (y1 - y0) / 6) {
                for i in (x0..x1).step_by(1 + (x1 - x0) / 6) {
                    (s, n) = (s + b[j * passo + i * pula] as u32, n + 1);
                }
            }
            v.push(s as f32 / n.max(1) as f32);
        }
    }
    Some(v)
}

// ------------------------------------------------------------------ a câmera

pub enum Viu {
    /// As câmeras que há no computador.
    Cameras(Vec<String>),
    Ligou,
    Jogou,
    Falhou(String),
}

/// A câmera ligada. Ao sair de cena, ela desliga.
pub struct Camera {
    para: Arc<AtomicBool>,
    /// O recado de uma que já foi desligada não vale.
    pub vez: u32,
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.para.store(true, Ordering::Relaxed);
    }
}

fn nome(a: &IMFActivate) -> String {
    unsafe {
        let (mut p, mut n) = (PWSTR::null(), 0);
        if a.GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut p, &mut n).is_err() {
            return String::new();
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn achar() -> Result<Vec<IMFActivate>> {
    unsafe {
        let mut a = None;
        MFCreateAttributes(&mut a, 1)?;
        let a = a.ok_or_else(Error::empty)?;
        a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&a, &mut p, &mut n)?;
        let v = (0..n as usize).filter_map(|i| (*p.add(i)).take()).collect();
        CoTaskMemFree(Some(p as *const _));
        Ok(v)
    }
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Largura e altura, ou a fração de imagens por segundo: dois números guardados em um.
fn par(t: &IMFMediaType, k: &GUID) -> (u32, u32) {
    let v = unsafe { t.GetUINT64(k) }.unwrap_or(0);
    ((v >> 32) as u32, v as u32)
}

/// Pede a menor imagem que ainda serve: gasta menos, e o gesto é grande.
fn escolher_tamanho(r: &IMFSourceReader) -> Result<()> {
    unsafe {
        let mut melhor: Option<(u32, IMFMediaType)> = None;
        for i in 0..400 {
            let Ok(t) = r.GetNativeMediaType(VIDEO, i) else { break };
            let ((l, a), (n, d)) = (par(&t, &MF_MT_FRAME_SIZE), par(&t, &MF_MT_FRAME_RATE));
            let por_segundo = n as f32 / d.max(1) as f32;
            if l < 160 || a < 120 {
                continue;
            }
            // poucas imagens por segundo perdem um gesto rápido
            let nota = l * a + if por_segundo < 24.0 { 50_000_000 } else { 0 } + if por_segundo > 61.0 { 1_000_000 } else { 0 };
            if melhor.as_ref().is_none_or(|m| nota < m.0) {
                melhor = Some((nota, t));
            }
        }
        if let Some((_, t)) = melhor {
            r.SetCurrentMediaType(VIDEO, None, &t)?;
        }
        Ok(())
    }
}

fn leitor(nome_dela: &str, conta: &dyn Fn(Viu)) -> Result<IMFSourceReader> {
    unsafe {
        let mut at = None;
        MFCreateAttributes(&mut at, 2)?;
        let at = at.ok_or_else(Error::empty)?;
        at.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        #[cfg(feature = "demo")]
        if let Some(f) = std::env::var_os("CAIS_CAMERA") {
            return MFCreateSourceReaderFromURL(&HSTRING::from(f.as_os_str()), &at);
        }
        let v = achar()?;
        let nomes: Vec<String> = v.iter().map(nome).collect();
        let i = nomes.iter().position(|n| n == nome_dela).unwrap_or(0);
        conta(Viu::Cameras(nomes));
        let a = v.get(i).ok_or_else(|| Error::new(MF_E_NO_CAPTURE_DEVICES_AVAILABLE, ""))?;
        let fonte: IMFMediaSource = a.ActivateObject()?;
        let r = MFCreateSourceReaderFromMediaSource(&fonte, &at)?;
        escolher_tamanho(&r)?;
        Ok(r)
    }
}

/// O formato em que as imagens vão chegar: a luz de cada ponto em separado, ou alternada com a cor.
fn formato(r: &IMFSourceReader) -> Result<(usize, usize, i32, usize)> {
    unsafe {
        let mut erro = Error::empty();
        for (f, pula) in [(MFVideoFormat_NV12, 1), (MFVideoFormat_YUY2, 2)] {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, &f)?;
            match r.SetCurrentMediaType(VIDEO, None, &t) {
                Ok(()) => {
                    let t = r.GetCurrentMediaType(VIDEO)?;
                    let (l, a) = par(&t, &MF_MT_FRAME_SIZE);
                    let passo = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(l as i32 * pula as i32, |v| v as i32);
                    return Ok((l as usize, a as usize, passo, pula));
                }
                Err(e) => erro = e,
            }
        }
        Err(erro)
    }
}

fn olhar(nome_dela: &str, sensivel: f32, para: &AtomicBool, conta: &dyn Fn(Viu)) -> Result<()> {
    unsafe {
        let r = leitor(nome_dela, conta)?;
        let (larg, alt, passo, pula) = formato(&r)?;
        let mut o = Olhar::novo(sensivel);
        let (mut ligou, mut vistas, comeco) = (false, 0u32, Instant::now());
        while !para.load(Ordering::Relaxed) {
            let (mut marcas, mut hora, mut s) = (0u32, 0i64, None);
            r.ReadSample(VIDEO, 0, None, Some(&mut marcas), Some(&mut hora), Some(&mut s))?;
            if marcas & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(s) = s else { continue };
            let b = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            b.Lock(&mut p, None, Some(&mut n))?;
            // estes formatos vêm sempre de cima para baixo
            let c = encolher(std::slice::from_raw_parts(p, n as usize), larg, alt, passo.unsigned_abs() as usize, pula);
            b.Unlock()?;
            let Some(c) = c else { return Err(Error::new(MF_E_INVALIDMEDIATYPE, "")) };
            vistas += 1;
            if !std::mem::replace(&mut ligou, true) {
                crate::log!("câmera: {larg}x{alt} em {} ms", comeco.elapsed().as_millis());
                conta(Viu::Ligou);
            }
            #[cfg(feature = "demo")]
            if std::env::var_os("CAIS_CAMERA").is_some() {
                // um vídeo é lido de uma vez: aqui ele anda no tempo dele
                let falta = hora as f32 / 1e7 - comeco.elapsed().as_secs_f32();
                std::thread::sleep(std::time::Duration::from_secs_f32(falta.max(0.0)));
            }
            if o.ver(&c, hora as f32 / 1e7) {
                conta(Viu::Jogou);
            }
        }
        crate::registro::detalhar(|| format!("câmera: {vistas} imagens em {:.1} s", comeco.elapsed().as_secs_f32()));
        Ok(())
    }
}

/// O que dizer à pessoa quando a câmera não liga.
fn explicar(e: &Error) -> String {
    match e.code() {
        c if c == windows::Win32::Foundation::E_ACCESSDENIED => "O Windows não deixou usar a câmera. Veja em Configurações, Privacidade, Câmera",
        MF_E_NO_CAPTURE_DEVICES_AVAILABLE => "Não achei nenhuma câmera neste PC",
        MF_E_HW_MFT_FAILED_START_STREAMING | MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED | MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED => "A câmera está sendo usada por outro programa",
        _ => "A câmera não ligou",
    }
    .into()
}

/// Liga a câmera em um fio próprio. Ela fica ligada até o que volta daqui ser largado.
pub fn ligar(nome: String, sensivel: f32, vez: u32, avisa: Avisa) -> Camera {
    let para = Arc::new(AtomicBool::new(false));
    let p = para.clone();
    let r = std::thread::Builder::new().name("camera".into()).spawn(move || {
        crate::casca::com_casca(|| unsafe {
            let conta = |v| avisa.mandar(Nova::Gesto(vez, v));
            let r = MFStartup(MF_VERSION, MFSTARTUP_LITE).and_then(|_| {
                let r = olhar(&nome, sensivel, &p, &conta);
                let _ = MFShutdown();
                r
            });
            if let Err(e) = r.as_ref() {
                crate::log!("câmera: {e}");
                conta(Viu::Falhou(explicar(e)));
            }
        })
    });
    if let Err(e) = r {
        crate::log!("sem a câmera: {e}");
    }
    Camera { para, vez }
}

// ------------------------------------------------------------------ quando ligar

/// O que os ajustes mostram, e o que a pessoa pediu neles.
#[derive(Default)]
pub struct Estado {
    pub ligada: bool,
    pub cameras: Vec<String>,
    /// Até quando vale o teste que a pessoa pediu.
    pub teste: Option<Instant>,
    pub recado: String,
    /// Não deu certo há pouco: não tenta de novo a cada aviso.
    pub descansa: Option<Instant>,
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Um quarto com alguém sentado, o chiado da câmera, e o que mais o teste puser na frente.
    struct Cena {
        acaso: u32,
    }

    impl Cena {
        fn chiado(&mut self) -> f32 {
            self.acaso ^= self.acaso << 13;
            self.acaso ^= self.acaso >> 17;
            self.acaso ^= self.acaso << 5;
            (self.acaso % 1000) as f32 / 500.0 - 1.0
        }

        /// A mão em (x, y), de 0 a 1, com o braço embaixo; `corpo` é quanto a pessoa saiu do lugar.
        fn imagem(&mut self, mao: Option<(f32, f32)>, corpo: (f32, f32), luz: f32) -> Vec<f32> {
            let mut v = vec![0.0; L * A];
            for y in 0..A {
                for x in 0..L {
                    let (px, py) = (x as f32 / L as f32, y as f32 / A as f32);
                    let mut c = 90.0 + 30.0 * (px * 9.0).sin() * (py * 7.0).cos();
                    let (cx, cy) = (px - 0.5 - corpo.0, py - corpo.1);
                    if (cx / 0.13).powi(2) + ((cy - 0.38) / 0.2).powi(2) < 1.0 {
                        c = 165.0 - 40.0 * (cx * 30.0).cos().abs();
                    } else if cy > 0.62 && cx.abs() < 0.3 {
                        c = 55.0 + 12.0 * (cx * 40.0).sin();
                    }
                    if let Some((mx, my)) = mao {
                        let (dx, dy) = (px - mx, py - my);
                        if (dx / 0.08).powi(2) + (dy / 0.12).powi(2) < 1.0 || dy > 0.0 && dx.abs() < 0.045 {
                            c = 190.0 - 25.0 * (dy * 25.0).sin();
                        }
                    }
                    v[y * L + x] = (c * luz + self.chiado() * 3.0).clamp(0.0, 255.0);
                }
            }
            v
        }
    }

    /// Passa três segundos de cena e conta quantos gestos foram vistos.
    fn contar(fps: f32, sensivel: f32, mut f: impl FnMut(f32) -> (Option<(f32, f32)>, (f32, f32), f32)) -> usize {
        let (mut c, mut o) = (Cena { acaso: 77 }, Olhar::novo(sensivel));
        (0..(fps * 3.0) as usize)
            .filter(|i| {
                let t = *i as f32 / fps;
                let (mao, corpo, luz) = f(t);
                let g = c.imagem(mao, corpo, luz);
                o.ver(&g, t)
            })
            .count()
    }

    /// De `a` até `b` entre os segundos `de` e `ate`; antes e depois, parado.
    fn vai(t: f32, de: f32, ate: f32, a: f32, b: f32) -> f32 {
        let k = ((t - de) / (ate - de)).clamp(0.0, 1.0);
        a + (b - a) * k * k * (3.0 - 2.0 * k)
    }

    #[test]
    fn jogar_para_cima_conta_uma_vez() {
        for fps in [15.0, 30.0, 60.0] {
            for dura in [0.2, 0.3, 0.45] {
                for x in [0.2, 0.5, 0.8] {
                    let n = contar(fps, 0.5, |t| (Some((x, vai(t, 1.0, 1.0 + dura, 0.95, 0.1))), (0.0, 0.0), 1.0));
                    assert_eq!(n, 1, "{fps} por segundo, {dura} s, x {x}");
                }
            }
        }
    }

    #[test]
    fn outros_movimentos_nao_contam() {
        let mao = |x: f32, y: f32| (Some((x, y)), (0.0, 0.0), 1.0);
        assert_eq!(contar(30.0, 0.5, |_| mao(0.5, 0.5)), 0, "parada");
        assert_eq!(contar(30.0, 0.5, |t| mao(0.3, vai(t, 1.0, 1.3, 0.1, 0.95))), 0, "para baixo");
        assert_eq!(contar(30.0, 0.5, |t| mao(vai(t, 1.0, 1.3, 0.1, 0.9), 0.5)), 0, "para o lado");
        assert_eq!(contar(30.0, 0.5, |t| mao(0.3, vai(t, 0.5, 2.8, 0.95, 0.15))), 0, "devagar");
        assert_eq!(contar(30.0, 0.5, |t| mao(0.5 + 0.15 * (t * 12.0).sin(), 0.35)), 0, "tchau");
        assert_eq!(contar(30.0, 0.5, |t| (None, (0.03 * (t * 3.0).sin(), 0.02 * (t * 5.0).sin()), 1.0)), 0, "balançando na cadeira");
        assert_eq!(contar(30.0, 0.5, |t| (None, (0.0, 0.0), if t > 1.5 { 1.5 } else { 1.0 })), 0, "acendeu a luz");
        assert_eq!(contar(30.0, 0.5, |t| (None, (0.0, 0.0), 0.3 + 0.7 * (t * 2.0).min(1.0))), 0, "câmera clareando");
        assert_eq!(contar(30.0, 0.5, |t| (None, (0.0, 0.05 * (t * 9.0).sin()), 1.0)), 0, "acenando com a cabeça");
    }

    #[test]
    fn a_sensibilidade_muda_o_tamanho_do_gesto() {
        let pequeno = |s| contar(30.0, s, |t| (Some((0.3, vai(t, 1.0, 1.3, 0.8, 0.42))), (0.0, 0.0), 1.0));
        assert_eq!((pequeno(0.0), pequeno(1.0)), (0, 1));
    }

    #[test]
    fn encolhe_de_cima_para_baixo() {
        // a metade de cima clara, com sobra no fim de cada linha
        let (l, a, passo) = (160, 120, 192);
        let b: Vec<u8> = (0..passo * a * 3 / 2).map(|i| if i / passo < a / 2 { 200 } else { 20 }).collect();
        let v = encolher(&b, l, a, passo, 1).unwrap();
        assert_eq!((v[0], v[L * A - 1]), (200.0, 20.0));
        assert!(encolher(&b[..100], l, a, passo, 1).is_none());
    }
}
