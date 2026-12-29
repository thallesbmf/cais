//! O ponteiro do mouse do Cais: desenhado aqui, balança com o movimento, encolhe no clique,
//! amassa na beirada da tela e cresce quando é sacudido.
//!
//! Não é uma janela correndo atrás do mouse: o próprio ponteiro do Windows troca de imagem, e por
//! isso ele não atrasa nada. Só quando fica sozinho ele vira desenho em uma janelinha, para sair
//! do lugar e brincar; basta mexer no mouse para voltar.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tiny_skia::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::anim::Mola;
use crate::formas::{self, *};
use crate::janela::{self, Camada};
use crate::travessuras::{self, Cena, Pose, Sorteio, MEIO, NUMEROS, PALCO};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ajustes {
    pub miolo: u32,
    pub borda: u32,
    /// Pixels por ponto do desenho.
    pub escala: f32,
    /// Quanto ele balança: 0 é parado, 1 é o normal.
    pub balanco: f32,
    pub clique: bool,
    pub beirada: bool,
    pub sacudir: bool,
    /// Segundos parado até começar a brincar; `None` não brinca.
    pub brincar: Option<f32>,
}

/// Desenha a forma girada e achatada em volta da ponta. Devolve a imagem e onde a ponta caiu.
fn desenhar(f: &Forma, a: &Ajustes, graus: f32, sx: f32, sy: f32) -> Option<(Pixmap, i32, i32)> {
    let e = a.escala;
    let m = Transform::from_translate(-f.ponta.0, -f.ponta.1).post_scale(e * sx, e * sy).post_rotate(graus);
    let (mut x0, mut y0, mut x1, mut y1) = (0f32, 0f32, 0f32, 0f32);
    for p in &f.partes {
        let b = p.clone().transform(m)?.bounds();
        (x0, y0, x1, y1) = (x0.min(b.left()), y0.min(b.top()), x1.max(b.right()), y1.max(b.bottom()));
    }
    let folga = (BORDA + 1.4) * e * sx.max(sy) + 1.0;
    let (ox, oy) = ((folga - x0).ceil(), (folga - y0).ceil());
    let (w, h) = ((x1 + folga + ox).ceil() as u32, (y1 + folga + oy).ceil() as u32);
    let mut pix = Pixmap::new(w.clamp(1, 256), h.clamp(1, 256))?;
    let t = m.post_translate(ox, oy);
    formas::pintar(&mut pix.as_mut(), f, a.miolo, a.borda, t, e, 1.0);
    Some((pix, ox as i32, oy as i32))
}

// ------------------------------------------------------------------ entregar ao Windows

fn para_windows(p: &Pixmap, hx: i32, hy: i32) -> Option<HCURSOR> {
    let (w, h) = (p.width() as i32, p.height() as i32);
    let cab = BITMAPV5HEADER {
        bV5Size: size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: w,
        bV5Height: -h,
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5RedMask: 0x00FF_0000,
        bV5GreenMask: 0x0000_FF00,
        bV5BlueMask: 0x0000_00FF,
        bV5AlphaMask: 0xFF00_0000,
        ..Default::default()
    };
    unsafe {
        let mut bits = std::ptr::null_mut();
        let cores = CreateDIBSection(None, &cab as *const _ as *const BITMAPINFO, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if !bits.is_null() {
            // ponteiros usam a cor cheia, sem o desconto da transparência
            let d = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            for (d, s) in d.chunks_exact_mut(4).zip(p.data().chunks_exact(4)) {
                let a = s[3] as u32;
                for i in 0..3 {
                    d[i] = (s[i] as u32 * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) as u8;
                }
                d[3] = a as u8;
            }
        }
        let vazia = vec![0u8; (((w + 15) / 16) * 2 * h) as usize];
        let mascara = CreateBitmap(w, h, 1, 1, Some(vazia.as_ptr() as *const _));
        let i = ICONINFO { fIcon: false.into(), xHotspot: hx as u32, yHotspot: hy as u32, hbmMask: mascara, hbmColor: cores };
        let c = CreateIconIndirect(&i).ok();
        let _ = DeleteObject(cores.into());
        let _ = DeleteObject(mascara.into());
        c.map(|c| HCURSOR(c.0))
    }
}

fn vestir(id: SYSTEM_CURSOR_ID, d: Option<(Pixmap, i32, i32)>) {
    if let Some(h) = d.and_then(|(p, x, y)| para_windows(&p, x, y)) {
        unsafe {
            // daqui em diante a imagem é do Windows
            let _ = SetSystemCursor(h, id);
        }
    }
}

/// Os que não se mexem.
fn vestir_parados(a: &Ajustes) {
    let quieto = |f: Forma| desenhar(&f, a, 0.0, 1.0, 1.0);
    vestir(OCR_IBEAM, quieto(texto()));
    vestir(OCR_NO, quieto(proibido()));
    for (id, g) in [(OCR_SIZEWE, 0.0), (OCR_SIZENS, 90.0), (OCR_SIZENWSE, 45.0), (OCR_SIZENESW, -45.0)] {
        vestir(id, quieto(inteira(vec![esticar(g, 4.4, 4.3)], (0.0, 0.0), 0.4)));
    }
    vestir(OCR_SIZEALL, quieto(inteira(vec![esticar(0.0, 3.5, 3.1), esticar(90.0, 3.5, 3.1)], (0.0, 0.0), 0.4)));
}

/// Volta aos ponteiros que a pessoa usa no Windows.
pub fn restaurar() {
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    let _ = std::fs::remove_file(lembrete());
}

/// Existe enquanto os ponteiros estão trocados, com o número do processo que trocou.
fn lembrete() -> std::path::PathBuf {
    crate::registro::pasta().join("cursor.txt")
}

/// O processo `pid` acabou sem devolver os ponteiros?
pub fn ficou_trocado(pid: u32) -> bool {
    std::fs::read_to_string(lembrete()).is_ok_and(|s| s.trim() == pid.to_string())
}

/// Tamanho do ponteiro do Windows: a escala da tela e o que a pessoa escolheu na acessibilidade.
pub fn tamanho_do_windows(dpi: f32) -> f32 {
    crate::sistema::ponteiro() as f32 / 32.0 * dpi
}

// ------------------------------------------------------------------ movimento

struct Controle {
    ajustes: Mutex<Ajustes>,
    versao: AtomicU32,
    pausa: AtomicBool,
    fim: AtomicBool,
}

pub struct Cursor {
    c: Arc<Controle>,
    fio: Option<JoinHandle<()>>,
}

impl Cursor {
    pub fn novo(a: Ajustes) -> Cursor {
        let c = Arc::new(Controle { ajustes: Mutex::new(a), versao: AtomicU32::new(1), pausa: AtomicBool::new(false), fim: AtomicBool::new(false) });
        let _ = std::fs::write(lembrete(), std::process::id().to_string());
        let d = c.clone();
        let fio = std::thread::Builder::new().name("cursor".into()).stack_size(256 * 1024).spawn(move || correr(&d)).ok();
        Cursor { c, fio }
    }

    pub fn ajustar(&self, a: Ajustes) {
        let mut g = self.c.ajustes.lock().unwrap_or_else(|e| e.into_inner());
        if *g != a {
            *g = a;
            self.c.versao.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// O Windows recarregou os ponteiros dele: veste tudo de novo.
    pub fn revestir(&self) {
        self.c.versao.fetch_add(1, Ordering::SeqCst);
    }

    /// Com um jogo ou vídeo em tela cheia, nada se mexe.
    pub fn pausar(&self, sim: bool) {
        self.c.pausa.store(sim, Ordering::SeqCst);
    }
}

impl Drop for Cursor {
    fn drop(&mut self) {
        self.c.fim.store(true, Ordering::SeqCst);
        if let Some(f) = self.fio.take() {
            let _ = f.join();
        }
        restaurar();
    }
}

/// Percebe quando o mouse é sacudido: várias viradas rápidas para os lados.
#[derive(Default)]
struct Sacudida {
    lado: f32,
    andou: f32,
    viradas: VecDeque<Instant>,
}

impl Sacudida {
    fn andar(&mut self, dx: f32, agora: Instant) -> bool {
        if dx * self.lado < 0.0 {
            // virar um pouquinho não conta
            if self.andou > 40.0 {
                self.viradas.push_back(agora);
            }
            self.andou = 0.0;
        }
        if dx != 0.0 {
            self.lado = dx.signum();
            self.andou += dx.abs();
        }
        while self.viradas.front().is_some_and(|t| agora.duration_since(*t) > Duration::from_millis(850)) {
            self.viradas.pop_front();
        }
        self.viradas.len() >= 5
    }
}

/// Percebe quando o mouse é girado em círculos, sempre para o mesmo lado.
#[derive(Default)]
struct Circulos {
    /// Quanto já virou, em voltas; o sinal é o lado.
    soma: f32,
    de: (f32, f32),
    ultimo: Option<f32>,
}

impl Circulos {
    fn andar(&mut self, dx: f32, dy: f32, dt: f32) -> bool {
        // o esquecimento faz só os giros seguidos contarem
        self.soma *= (-dt * 0.55).exp();
        (self.de.0, self.de.1) = (self.de.0 + dx, self.de.1 + dy);
        if self.de.0.hypot(self.de.1) > 12.0 {
            let a = self.de.1.atan2(self.de.0) / std::f32::consts::TAU;
            if let Some(b) = self.ultimo {
                let d = (a - b + 0.5).rem_euclid(1.0) - 0.5;
                // uma virada seca é troca de direção, não círculo
                self.soma = if d.abs() > 0.3 { 0.0 } else { self.soma + d };
            }
            (self.ultimo, self.de) = (Some(a), (0.0, 0.0));
        }
        if self.soma.abs() > 2.6 {
            *self = Circulos::default();
            return true;
        }
        false
    }
}

/// Estrelinhas que acompanham o ponteiro de quem ficou tonto.
struct Tontura {
    cam: Camada,
    desde: Instant,
}

impl Tontura {
    const DURA: f32 = 2.3;

    fn nova() -> Option<Tontura> {
        janela::registrar_classe(CLASSE);
        let cam = Camada::nova(CLASSE, windows::core::w!("Cais - tontura")).ok()?;
        cam.deixar_passar();
        Some(Tontura { cam, desde: Instant::now() })
    }

    /// Quanto da tontura ainda resta, de 0 a 1.
    fn forca(&self) -> f32 {
        let t = self.desde.elapsed().as_secs_f32();
        (t * 6.0).min(1.0) * ((Self::DURA - t) * 3.0).clamp(0.0, 1.0)
    }

    fn quadro(&mut self, p: (i32, i32), a: &Ajustes) {
        let e = a.escala * 1.15;
        let (w, h) = ((56.0 * e) as i32, (32.0 * e) as i32);
        let (cx, cy) = (w / 2, (22.0 * e) as i32);
        let c = travessuras::tontura(self.desde.elapsed().as_secs_f32(), self.forca());
        let base = Transform::from_scale(e, e).post_translate(cx as f32 - 3.0 * e, cy as f32);
        self.cam.quadro(p.0 - cx + (3.0 * e) as i32, p.1 - cy, w, h, |mut pix| {
            travessuras::pintar(&mut pix, &c.atras, base, 1.0);
            travessuras::pintar(&mut pix, &c.frente, base, 1.0);
        });
        self.cam.mostrar(true);
    }
}

// ------------------------------------------------------------------ brincadeiras

pub const CLASSE: windows::core::PCWSTR = windows::core::w!("CaisMouse");
/// No palco a seta fica um pouco maior.
const CRESCE: f32 = 0.35;
/// Depois disso ele sossega, até o mouse ser usado de novo.
const LIMITE: Duration = Duration::from_secs(150);

/// Um ponteiro que não aparece.
fn apagar_seta() {
    let (e, x) = ([0xFFu8; 128], [0u8; 128]);
    unsafe {
        if let Ok(c) = CreateCursor(None, 0, 0, 32, 32, e.as_ptr() as *const _, x.as_ptr() as *const _) {
            let _ = SetSystemCursor(c, OCR_NORMAL);
        }
    }
}

struct Brincadeira {
    cam: Camada,
    sorte: Sorteio,
    desde: Instant,
    /// Número em cena, desde quando e para que lado.
    numero: Option<(usize, Instant, f32)>,
    /// Descansando até aqui.
    ate: Instant,
    /// 0 fora do palco, 1 dentro.
    entrou: f32,
    /// Perto da beirada da tela a brincadeira vai um pouco para dentro.
    desvio: (f32, f32),
    pose: Pose,
    /// Mexeram no mouse: de onde a seta saiu, na tela, e quando.
    volta: Option<(Instant, f32, f32, Pose)>,
    parada: bool,
}

impl Brincadeira {
    fn nova(p: (i32, i32), a: &Ajustes) -> Option<Brincadeira> {
        janela::registrar_classe(CLASSE);
        let cam = Camada::nova(CLASSE, windows::core::w!("Cais - mouse")).ok()?;
        cam.deixar_passar();
        let agora = Instant::now();
        let semente = p.0 as u32 ^ (p.1 as u32) << 11 ^ unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
        let mut b = Brincadeira {
            cam,
            sorte: Sorteio::novo(semente),
            desde: agora,
            numero: None,
            ate: agora,
            entrou: 0.0,
            desvio: (0.0, 0.0),
            pose: Pose::default(),
            volta: None,
            parada: false,
        };
        b.ajeitar(p, a);
        Some(b)
    }

    /// Quanto a brincadeira precisa se afastar para caber no monitor.
    fn ajeitar(&mut self, p: (i32, i32), a: &Ajustes) {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x: p.0, y: p.1 }, MONITOR_DEFAULTTONEAREST), &mut i);
        }
        let (r, e) = (i.rcMonitor, a.escala * (1.0 + CRESCE));
        let cabe = |v: i32, ini: i32, fim: i32, antes: f32, depois: f32| {
            let (v, ini, fim) = (v as f32, ini as f32, fim as f32);
            v.max(ini + antes * e).min(fim - depois * e) - v
        };
        self.desvio = (cabe(p.0, r.left, r.right, 86.0, 96.0), cabe(p.1, r.top, r.bottom, 92.0, 44.0));
    }

    /// Mais um quadro. `p` é onde o mouse está. Devolve `false` quando a seta já voltou para ele.
    fn quadro(&mut self, p: (i32, i32), a: &Ajustes, f: &Forma, dt: f32) -> bool {
        let agora = Instant::now();
        let mut cena = Cena::default();
        let acabou = agora.duration_since(self.desde) > LIMITE;
        let quer = if self.volta.is_some() || (acabou && self.numero.is_none()) { 0.0 } else { 1.0 };
        self.entrou += (quer - self.entrou) * (1.0 - (-dt * 9.0).exp());
        if (quer - self.entrou).abs() < 0.004 {
            self.entrou = quer;
        }
        if let Some((t0, x0, y0, de)) = self.volta {
            // volta correndo para onde o mouse está agora
            let u = (agora.duration_since(t0).as_secs_f32() / 0.13).min(1.0);
            let k = 1.0 - (1.0 - u).powi(3);
            self.pose = de.ate(&Pose::default(), k);
            let e = a.escala;
            (self.pose.x, self.pose.y) = ((x0 - p.0 as f32) / e * (1.0 - k), (y0 - p.1 as f32) / e * (1.0 - k));
            self.entrou = 0.0;
            if u >= 1.0 {
                return false;
            }
        } else {
            if let Some((n, t0, lado)) = self.numero {
                let t = agora.duration_since(t0).as_secs_f32();
                if t >= NUMEROS[n].dura {
                    self.numero = None;
                    self.ate = agora + Duration::from_secs_f32(self.sorte.descanso());
                } else {
                    cena = travessuras::cena(n, t, lado);
                }
            } else if acabou {
                if self.entrou == 0.0 {
                    return false;
                }
            } else if agora >= self.ate {
                let (n, lado) = self.sorte.proximo();
                self.numero = Some((n, agora, lado));
                crate::registro::detalhar(|| format!("ponteiro: {}", NUMEROS[n].nome));
            }
            let parada = self.numero.is_none() && self.entrou == quer;
            if parada && self.parada {
                return true;
            }
            self.parada = parada;
            self.pose = cena.pose;
        }
        cena.pose = self.pose;
        self.desenhar(p, a, f, &cena);
        true
    }

    fn desenhar(&mut self, p: (i32, i32), a: &Ajustes, f: &Forma, c: &Cena) {
        // a casa fica um pouco abaixo do meio: quase tudo acontece no alto
        let (lado, cx, cy) = {
            let e = a.escala * (1.0 + CRESCE);
            ((2.0 * PALCO * e).ceil() as i32, (PALCO * e).round() as i32, ((PALCO + 14.0) * e).round() as i32)
        };
        let e = a.escala * (1.0 + CRESCE * self.entrou);
        let (dx, dy) = ((self.desvio.0 * self.entrou).round() as i32, (self.desvio.1 * self.entrou).round() as i32);
        let base = Transform::from_scale(e, e).post_translate(cx as f32, cy as f32);
        let o = c.pose;
        let seta = Transform::from_translate(-MEIO.0, -MEIO.1)
            .post_scale(o.sx, o.sy)
            .post_rotate(o.giro)
            .post_translate(o.x + MEIO.0, o.y + MEIO.1)
            .post_concat(base);
        self.cam.quadro(p.0 - cx + dx, p.1 - cy + dy, lado, lado, |mut pix| {
            travessuras::pintar(&mut pix, &c.atras, base, 1.0);
            formas::pintar(&mut pix, f, a.miolo, a.borda, seta, a.escala, 1.0);
            travessuras::pintar(&mut pix, &c.frente, base, 1.0);
        });
    }

    /// Mexeram no mouse. `p` é onde ele estava.
    fn voltar(&mut self, p: (i32, i32), a: &Ajustes) {
        if self.volta.is_none() {
            let e = a.escala * (1.0 + CRESCE * self.entrou);
            let (x, y) = (p.0 as f32 + self.desvio.0 * self.entrou + self.pose.x * e, p.1 as f32 + self.desvio.1 * self.entrou + self.pose.y * e);
            let k = 1.0 + CRESCE * self.entrou;
            let de = Pose { sx: self.pose.sx * k, sy: self.pose.sy * k, ..self.pose };
            self.volta = Some((Instant::now(), x, y, de));
        }
    }
}

/// Fora de todos os monitores?
fn fora(x: i32, y: i32) -> bool {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL).is_invalid() }
}

fn correr(c: &Controle) {
    // as máquinas de teste não têm mouse, e lá o Windows deixa o ponteiro escondido
    let teste = std::env::var_os("CAIS_SEM_MOUSE").is_some();
    let (seta_h, mao_h) = unsafe { (LoadCursorW(None, IDC_ARROW).unwrap_or_default(), LoadCursorW(None, IDC_HAND).unwrap_or_default()) };
    let formas = [(OCR_NORMAL, seta()), (OCR_HAND, mao())];
    let mut a = *c.ajustes.lock().unwrap_or_else(|e| e.into_inner());
    let mut versao = 0;
    // giro em graus; tamanhos em volta de 1
    let mut giro = Mola::nova(0.0, 250.0, 10.5);
    let mut aperto = Mola::nova(1.0, 950.0, 24.0).fina();
    let mut amassa = [Mola::nova(1.0, 760.0, 19.0).fina(); 2];
    let mut grande = Mola::nova(1.0, 190.0, 19.0).fina();
    let (mut pos, mut vel) = (crate::janela::mouse(), 0f32);
    let (mut sacudida, mut grande_ate) = (Sacudida::default(), Instant::now());
    let (mut antes, mut mexeu) = (Instant::now(), Instant::now());
    let mut baixo = false;
    let mut brinca: Option<Brincadeira> = None;
    let (mut circulos, mut tonto): (Circulos, Option<Tontura>) = (Circulos::default(), None);
    // três cliques seguidos no mesmo lugar: uma pirueta
    let mut cliques: VecDeque<(Instant, (i32, i32))> = VecDeque::new();
    let mut pirueta = Mola::nova(0.0, 58.0, 9.5);
    // já brincou bastante: só recomeça depois que o mouse for usado
    let mut cansado = false;
    // o que cada um dos dois está mostrando agora
    const QUIETO: (i32, i32, i32) = (0, 100, 100);
    let mut mostra = [(i32::MIN, 0, 0); 2];
    while !c.fim.load(Ordering::SeqCst) {
        let v = c.versao.load(Ordering::SeqCst);
        if v != versao {
            versao = v;
            a = *c.ajustes.lock().unwrap_or_else(|e| e.into_inner());
            vestir_parados(&a);
            mostra = [(i32::MIN, 0, 0); 2];
            if brinca.is_some() {
                apagar_seta();
            }
        }
        let pausa = c.pausa.load(Ordering::SeqCst);
        let agora = Instant::now();
        let dt = agora.duration_since(antes).as_secs_f32().clamp(0.001, 0.05);
        antes = agora;

        let p = crate::janela::mouse();
        let (dx, dy) = ((p.0 - pos.0) as f32, (p.1 - pos.1) as f32);
        let (de_onde, estava_baixo) = (pos, baixo);
        if pausa {
            giro.saltar(0.0);
            amassa.iter_mut().chain([&mut aperto, &mut grande]).for_each(|m| m.saltar(1.0));
            vel = 0.0;
        } else {
            vel += (dx / dt - vel) * (1.0 - (-dt * 24.0).exp());
            // o corpo fica para trás da ponta, como um pêndulo
            giro.ir((vel / a.escala.max(0.5) * 0.017 * a.balanco).clamp(-36.0, 36.0));
            if dx != 0.0 || dy != 0.0 {
                mexeu = agora;
                if a.beirada {
                    // bateu na beirada: amassa no sentido da batida
                    let bate = [(dx, fora(p.0 + dx.signum() as i32, p.1)), (dy, fora(p.0, p.1 + dy.signum() as i32))];
                    for (i, (d, parede)) in bate.into_iter().enumerate() {
                        let forca = (d.abs() / dt / 330.0).min(15.0);
                        if parede && d != 0.0 && forca > 2.0 {
                            amassa[i].empurrar(-forca);
                            amassa[1 - i].empurrar(forca * 0.45);
                        }
                    }
                }
            }
            if a.sacudir && sacudida.andar(dx, agora) {
                grande_ate = agora + Duration::from_millis(480);
            }
            grande.ir(if agora < grande_ate { 2.7 } else { 1.0 });
            let apertado = unsafe { [VK_LBUTTON, VK_RBUTTON].iter().fold(0u16, |v, k| v | GetAsyncKeyState(k.0 as i32) as u16) };
            // o último bit lembra de um clique rápido demais para ser visto apertado
            let desceu = apertado & 0x8000 != 0;
            if a.clique {
                let clicou = (desceu && !baixo) || (apertado & 1 != 0 && !desceu && !baixo);
                if clicou {
                    aperto.empurrar(-5.5);
                }
                aperto.ir(if desceu { 0.86 } else { 1.0 });
                if clicou && a.brincar.is_some() {
                    cliques.push_back((agora, p));
                    cliques.retain(|(t, q)| agora.duration_since(*t) < Duration::from_millis(700) && (q.0 - p.0).abs() + (q.1 - p.1).abs() < 8);
                    if cliques.len() >= 3 {
                        cliques.clear();
                        pirueta.saltar(-360.0);
                        pirueta.ir(0.0);
                    }
                }
            }
            if a.brincar.is_some() && tonto.is_none() && circulos.andar(dx, dy, dt) {
                tonto = Tontura::nova();
            }
            baixo = desceu;
        }
        pos = p;
        let usou = dx != 0.0 || dy != 0.0 || baixo || estava_baixo;
        if usou {
            (mexeu, cansado) = (agora, false);
        }
        let mexe = pirueta.passo(dt) | giro.passo(dt) | aperto.passo(dt) | amassa[0].passo(dt) | amassa[1].passo(dt) | grande.passo(dt);

        // só troca a imagem do ponteiro que está na tela agora
        let mut i = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        let visivel = unsafe { GetCursorInfo(&mut i) }.is_ok() && (i.flags == CURSOR_SHOWING || teste);
        let qual = if teste { Some(0) } else { [seta_h, mao_h].iter().position(|h| visivel && *h == i.hCursor) };
        let g = (aperto.v * grande.v).clamp(0.3, 3.4);
        let (sx, sy) = (g * amassa[0].v.clamp(0.45, 1.5), g * amassa[1].v.clamp(0.45, 1.5));
        // meio grau e dois centésimos: menos que isso não se vê
        let zonzo = tonto.as_ref().map_or(0.0, |t| t.forca() * 15.0 * (t.desde.elapsed().as_secs_f32() * 9.5).sin());
        let agora_mostra = (((giro.v + pirueta.v + zonzo) * 1.5).round() as i32, (sx * 50.0).round() as i32 * 2, (sy * 50.0).round() as i32 * 2);
        if let Some(t) = &mut tonto {
            if qual != Some(0) || pausa || t.desde.elapsed().as_secs_f32() > Tontura::DURA {
                tonto = None;
            } else {
                t.quadro(p, &a);
            }
        }
        // sozinho há um tempo, com a seta na tela: vai brincar
        let pode = !pausa && qual == Some(0) && a.brincar.is_some();
        if let Some(b) = &mut brinca {
            if usou {
                b.voltar(de_onde, &a);
            }
            if !pode || !b.quadro(p, &a, &formas[0].1, dt) {
                cansado = pode && !usou && b.volta.is_none();
                vestir(OCR_NORMAL, desenhar(&formas[0].1, &a, 0.0, 1.0, 1.0));
                mostra[0] = QUIETO;
                brinca = None;
            }
        } else if pode && !cansado && !mexe && a.brincar.is_some_and(|s| agora.duration_since(mexeu).as_secs_f32() >= s) {
            brinca = Brincadeira::nova(p, &a);
            if let Some(b) = &mut brinca {
                // primeiro o desenho, no mesmo lugar; só depois a seta de verdade some
                b.quadro(p, &a, &formas[0].1, 0.0);
                b.cam.mostrar(true);
                apagar_seta();
            }
        }
        for (n, (id, f)) in formas.iter().enumerate() {
            if n == 0 && brinca.is_some() {
                continue;
            }
            let quer = if qual == Some(n) { agora_mostra } else { QUIETO };
            if mostra[n] != quer {
                mostra[n] = quer;
                vestir(*id, desenhar(f, &a, quer.0 as f32 / 1.5, quer.1 as f32 / 100.0, quer.2 as f32 / 100.0));
            }
        }

        if brinca.is_some() || tonto.is_some() {
            // a janelinha tem recados do Windows para receber, e nenhum interessa
            let mut m = MSG::default();
            unsafe {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            while janela::proximo().is_some() {}
            if brinca.as_ref().is_some_and(|b| b.parada && b.volta.is_none()) {
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
        }
        if pausa {
            std::thread::sleep(Duration::from_millis(400));
        } else if brinca.is_some() || tonto.is_some() || mexe || agora.duration_since(mexeu) < Duration::from_millis(120) || baixo {
            unsafe {
                let _ = DwmFlush();
            }
            if agora.elapsed() < Duration::from_millis(3) {
                std::thread::sleep(Duration::from_millis(7));
            }
        } else {
            // parado: espia o mouse de vez em quando, e ainda menos se ele está quieto há tempo
            vel = 0.0;
            let faz = agora.duration_since(mexeu).as_secs();
            std::thread::sleep(Duration::from_millis(if faz < 4 { 30 } else if faz < 60 { 50 } else { 120 }));
        }
    }
}

#[cfg(feature = "demo")]
pub fn cenas(pasta: &std::path::Path) {
    let a = Ajustes { miolo: 0x000000, borda: 0xFFFFFF, escala: 6.0, balanco: 1.0, clique: true, beirada: true, sacudir: true, brincar: None };
    let b = Ajustes { miolo: 0xFFFFFF, borda: 0x111111, escala: 1.0, ..a };
    let salvar = |n: &str, d: Option<(Pixmap, i32, i32)>| {
        if let Some((p, x, y)) = d {
            let mut v: Vec<u8> = [p.width() as i32, p.height() as i32, 150 - x, 150 - y].iter().flat_map(|n| n.to_le_bytes()).collect();
            v.extend_from_slice(p.data());
            let _ = std::fs::write(pasta.join(format!("{n}.bgra")), v);
        }
    };
    let q = |f: Forma| desenhar(&f, &a, 0.0, 1.0, 1.0);
    salvar("30_seta", q(seta()));
    salvar("31_mao", q(mao()));
    salvar("32_texto", q(texto()));
    salvar("33_esticar", q(inteira(vec![esticar(45.0, 4.4, 4.3)], (0.0, 0.0), 0.4)));
    salvar("34_mover", q(inteira(vec![esticar(0.0, 3.5, 3.1), esticar(90.0, 3.5, 3.1)], (0.0, 0.0), 0.4)));
    salvar("35_proibido", q(proibido()));
    salvar("36_girada", desenhar(&seta(), &a, 32.0, 1.0, 1.0));
    salvar("37_amassada", desenhar(&seta(), &a, -20.0, 0.6, 1.2));
    salvar("38_pequena", desenhar(&seta(), &b, 0.0, 1.0, 1.0));
    salvar("39_mao_pequena", desenhar(&mao(), &b, 0.0, 1.0, 1.0));
    let t = Instant::now();
    for i in 0..500 {
        let c = Ajustes { escala: 1.0, ..a };
        if let Some(h) = desenhar(&seta(), &c, i as f32 % 30.0, 1.0, 1.0).and_then(|(p, x, y)| para_windows(&p, x, y)) {
            unsafe {
                let _ = DestroyCursor(h);
            }
        }
    }
    crate::log!("ponteiro: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 2.0);
}

#[cfg(test)]
mod testes {
    use super::*;

    const A: Ajustes = Ajustes { miolo: 0, borda: 0xFFFFFF, escala: 1.0, balanco: 1.0, clique: true, beirada: true, sacudir: true, brincar: None };

    #[test]
    fn a_ponta_fica_no_lugar() {
        for g in [-36.0, 0.0, 20.0, 36.0] {
            for (sx, sy) in [(1.0, 1.0), (0.5, 1.3), (2.7, 2.7)] {
                let (p, x, y) = desenhar(&seta(), &A, g, sx, sy).unwrap();
                // encostado no ponto que clica já é desenho; bem acima dele não é mais
                let a = |x: i32, y: i32| p.pixel(x as u32, y as u32).map_or(0, |p| p.alpha());
                let perto = (-1..=1).flat_map(|i| (0..=1).map(move |j| (i, j))).map(|(i, j)| a(x + i, y + j)).max();
                assert!(perto > Some(170), "giro {g}, {sx}x{sy}: {perto:?}");
                assert!(a(x, y - (3.0 * sy) as i32 - 2) < 60, "giro {g}, {sx}x{sy}");
                assert!(p.width() < 128 && p.height() < 128, "{}x{}", p.width(), p.height());
            }
        }
        for f in [mao(), texto(), proibido()] {
            assert!(desenhar(&f, &A, 0.0, 1.0, 1.0).is_some());
        }
    }

    #[test]
    fn girar_da_tontura_e_andar_nao() {
        let voltas = |n: f32, raio: f32, por_volta: i32| {
            let mut c = Circulos::default();
            let ponto = |i: i32| {
                let a = std::f32::consts::TAU * i as f32 / por_volta as f32;
                (raio * a.cos(), raio * a.sin())
            };
            (0..(n * por_volta as f32) as i32).any(|i| {
                let (a, b) = (ponto(i), ponto(i + 1));
                c.andar(b.0 - a.0, b.1 - a.1, 0.008)
            })
        };
        assert!(voltas(4.0, 60.0, 40), "quatro voltas seguidas");
        assert!(!voltas(1.5, 60.0, 40), "uma volta e meia");
        // de um lado para o outro
        let mut c = Circulos::default();
        assert!(!(0..600).any(|i| c.andar(if i / 20 % 2 == 0 { 9.0 } else { -9.0 }, 1.0, 0.008)));
        // andar em zigue-zague suave
        let mut c = Circulos::default();
        assert!(!(0..600).any(|i| c.andar(6.0, 5.0 * (i as f32 * 0.1).sin(), 0.008)));
    }

    #[test]
    fn sacudir_nao_e_andar() {
        let t = Instant::now();
        let mut s = Sacudida::default();
        assert!(!(0..200).any(|i| s.andar(12.0, t + Duration::from_millis(i * 8))), "andar reto");
        let mut s = Sacudida::default();
        // vai e volta de 100 pontos a cada 90 ms
        assert!((0..100).any(|i| s.andar(if i / 9 % 2 == 0 { 12.0 } else { -12.0 }, t + Duration::from_millis(i * 10))));
        let mut s = Sacudida::default();
        // tremidinhas
        assert!(!(0..100).any(|i| s.andar(if i % 2 == 0 { 3.0 } else { -3.0 }, t + Duration::from_millis(i * 10))));
    }
}
