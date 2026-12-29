//! O ponteiro do mouse do Cais: desenhado aqui, balança com o movimento, encolhe no clique,
//! amassa na beirada da tela e cresce quando é sacudido.
//!
//! Não é uma janela correndo atrás do mouse: o próprio ponteiro do Windows troca de imagem, e por
//! isso ele não atrasa nada.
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
use crate::grafico::cor;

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
}

// ------------------------------------------------------------------ formas

/// Uma imagem de ponteiro, em pontos. O ponteiro comum tem uns 19 de altura.
struct Forma {
    partes: Vec<Path>,
    /// Riscos por dentro, na cor da borda.
    riscos: Vec<Path>,
    /// O ponto que clica.
    ponta: (f32, f32),
    grossura: f32,
}

const BORDA: f32 = 1.15;

fn poligono(v: &[(f32, f32)]) -> Option<Path> {
    let mut b = PathBuilder::new();
    b.move_to(v[0].0, v[0].1);
    v[1..].iter().for_each(|p| b.line_to(p.0, p.1));
    b.close();
    b.finish()
}

fn linha(a: (f32, f32), b: (f32, f32)) -> Option<Path> {
    let mut p = PathBuilder::new();
    p.move_to(a.0, a.1);
    p.line_to(b.0, b.1);
    p.finish()
}

/// Um traço grosso de pontas redondas, como um dedo.
fn dedo(a: (f32, f32), b: (f32, f32), raio: f32) -> Option<Path> {
    let s = Stroke { width: raio * 2.0, line_cap: LineCap::Round, ..Default::default() };
    linha(a, b)?.stroke(&s, 4.0)
}

fn inteira(partes: Vec<Option<Path>>, ponta: (f32, f32), grossura: f32) -> Forma {
    Forma { partes: partes.into_iter().flatten().collect(), riscos: vec![], ponta, grossura }
}

fn seta() -> Forma {
    inteira(
        vec![poligono(&[(0.0, 0.0), (0.0, 16.4), (3.75, 12.9), (6.2, 18.7), (8.85, 17.55), (6.4, 11.85), (11.6, 11.6)])],
        (0.0, 0.0),
        0.5,
    )
}

fn mao() -> Forma {
    let mut f = inteira(
        vec![
            dedo((6.4, 2.2), (6.4, 13.0), 1.75),
            dedo((9.9, 9.0), (9.9, 14.0), 1.75),
            dedo((13.3, 9.7), (13.3, 14.5), 1.7),
            dedo((16.4, 11.0), (16.4, 15.0), 1.6),
            dedo((1.9, 11.9), (6.0, 16.6), 1.7),
            crate::grafico::arredondado(crate::grafico::Ret::novo(4.65, 11.4, 13.35, 10.2), 4.6),
        ],
        (6.4, 0.6),
        0.0,
    );
    f.riscos = [linha((8.15, 11.4), (8.15, 14.6)), linha((11.6, 11.8), (11.6, 14.8)), linha((14.9, 12.4), (14.9, 15.2))].into_iter().flatten().collect();
    f
}

fn texto() -> Forma {
    let mut b = PathBuilder::new();
    for (y, s) in [(0.0, 1.0f32), (17.0, -1.0)] {
        b.move_to(0.2, y);
        b.quad_to(3.6, y + 0.2 * s, 3.9, y + 2.6 * s);
        b.quad_to(4.2, y + 0.2 * s, 7.6, y);
    }
    b.move_to(3.9, 2.0);
    b.line_to(3.9, 15.0);
    let s = Stroke { width: 1.35, line_cap: LineCap::Round, ..Default::default() };
    inteira(vec![b.finish().and_then(|p| p.stroke(&s, 4.0))], (3.9, 8.5), 0.0)
}

/// Seta de duas pontas. `c` e `l` são o comprimento e a meia largura de cada ponta.
fn esticar(graus: f32, c: f32, l: f32) -> Option<Path> {
    let (p, g) = (9.6, 1.2);
    let b = p - c;
    let v = [(-p, 0.0), (-b, -l), (-b, -g), (b, -g), (b, -l), (p, 0.0), (b, l), (b, g), (-b, g), (-b, l)];
    poligono(&v)?.transform(Transform::from_rotate(graus))
}

fn proibido() -> Forma {
    let s = Stroke { width: 2.5, ..Default::default() };
    let aro = PathBuilder::from_circle(0.0, 0.0, 7.2).and_then(|p| p.stroke(&s, 4.0));
    inteira(vec![aro, linha((-4.9, -4.9), (4.9, 4.9)).and_then(|p| p.stroke(&s, 4.0))], (0.0, 0.0), 0.0)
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
    let tinta = |c: u32, alfa: f32| {
        let mut p = Paint::default();
        p.set_color(cor(c, alfa));
        p
    };
    let traco = |g: f32| Stroke { width: g, line_join: LineJoin::Round, line_cap: LineCap::Round, ..Default::default() };
    // sombra leve, borda, miolo e os riscos de dentro
    let desce = t.post_translate(0.0, 0.9 * e);
    for (g, alfa) in [(4.2, 0.07), (2.9, 0.12)] {
        f.partes.iter().for_each(|p| pix.stroke_path(p, &tinta(0x000000, alfa), &traco(g), desce, None));
    }
    for p in &f.partes {
        pix.stroke_path(p, &tinta(a.borda, 1.0), &traco(2.0 * BORDA + f.grossura), t, None);
        pix.fill_path(p, &tinta(a.borda, 1.0), FillRule::Winding, t, None);
    }
    for p in &f.partes {
        pix.fill_path(p, &tinta(a.miolo, 1.0), FillRule::Winding, t, None);
        if f.grossura > 0.0 {
            // cantos um pouco redondos
            pix.stroke_path(p, &tinta(a.miolo, 1.0), &traco(f.grossura), t, None);
        }
    }
    for p in &f.riscos {
        pix.stroke_path(p, &tinta(a.borda, 0.9), &traco(0.75), t, None);
    }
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
        }
        let pausa = c.pausa.load(Ordering::SeqCst);
        let agora = Instant::now();
        let dt = agora.duration_since(antes).as_secs_f32().clamp(0.001, 0.05);
        antes = agora;

        let p = crate::janela::mouse();
        let (dx, dy) = ((p.0 - pos.0) as f32, (p.1 - pos.1) as f32);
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
                if (desceu && !baixo) || (apertado & 1 != 0 && !desceu && !baixo) {
                    aperto.empurrar(-5.5);
                }
                aperto.ir(if desceu { 0.86 } else { 1.0 });
            }
            baixo = desceu;
        }
        pos = p;
        let mexe = giro.passo(dt) | aperto.passo(dt) | amassa[0].passo(dt) | amassa[1].passo(dt) | grande.passo(dt);

        // só troca a imagem do ponteiro que está na tela agora
        let mut i = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        let visivel = unsafe { GetCursorInfo(&mut i) }.is_ok() && (i.flags == CURSOR_SHOWING || teste);
        let qual = if teste { Some(0) } else { [seta_h, mao_h].iter().position(|h| visivel && *h == i.hCursor) };
        let g = (aperto.v * grande.v).clamp(0.3, 3.4);
        let (sx, sy) = (g * amassa[0].v.clamp(0.45, 1.5), g * amassa[1].v.clamp(0.45, 1.5));
        // meio grau e dois centésimos: menos que isso não se vê
        let agora_mostra = ((giro.v * 1.5).round() as i32, (sx * 50.0).round() as i32 * 2, (sy * 50.0).round() as i32 * 2);
        for (n, (id, f)) in formas.iter().enumerate() {
            let quer = if qual == Some(n) { agora_mostra } else { QUIETO };
            if mostra[n] != quer {
                mostra[n] = quer;
                vestir(*id, desenhar(f, &a, quer.0 as f32 / 1.5, quer.1 as f32 / 100.0, quer.2 as f32 / 100.0));
            }
        }

        if pausa {
            std::thread::sleep(Duration::from_millis(400));
        } else if mexe || agora.duration_since(mexeu) < Duration::from_millis(120) || baixo {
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
    let a = Ajustes { miolo: 0x000000, borda: 0xFFFFFF, escala: 6.0, balanco: 1.0, clique: true, beirada: true, sacudir: true };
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

    const A: Ajustes = Ajustes { miolo: 0, borda: 0xFFFFFF, escala: 1.0, balanco: 1.0, clique: true, beirada: true, sacudir: true };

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
