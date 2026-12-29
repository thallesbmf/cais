//! Desenho no processador (sem placa de vídeo): telas do Windows, formas e sombras.
use tiny_skia::{Color, Mask, Path, PathBuilder, Pixmap, PixmapMut};
use windows::Win32::Graphics::Gdi::*;

use crate::anim::mistura;

/// O Windows guarda os pixels como B,G,R,A e o tiny-skia escreve R,G,B,A.
/// Em vez de converter a tela inteira a cada quadro, a troca é feita aqui, na cor.
pub fn cor(hex: u32, alfa: f32) -> Color {
    let c = |d: u32| ((hex >> d) & 255) as f32 / 255.0;
    Color::from_rgba(c(0), c(8), c(16), alfa.clamp(0.0, 1.0)).unwrap_or(Color::TRANSPARENT)
}

pub fn branco(alfa: f32) -> Color {
    cor(0xFFFFFF, alfa)
}

/// Mistura duas cores 0xRRGGBB.
pub fn entre(a: u32, b: u32, t: f32) -> u32 {
    let m = |d: u32| mistura(((a >> d) & 255) as f32, ((b >> d) & 255) as f32, t.clamp(0.0, 1.0)).round() as u32;
    (m(16) << 16) | (m(8) << 8) | m(0)
}

/// Preto ou branco, o que ler melhor em cima da cor.
pub fn tinta_sobre(c: u32) -> u32 {
    let l = 0.30 * ((c >> 16) & 255) as f32 + 0.59 * ((c >> 8) & 255) as f32 + 0.11 * (c & 255) as f32;
    if l > 165.0 {
        0x101012
    } else {
        0xFFFFFF
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Ret {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Ret {
    pub fn novo(x: f32, y: f32, w: f32, h: f32) -> Self {
        Ret { x, y, w, h }
    }
    pub fn tem(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    pub fn folga(&self, d: f32) -> Ret {
        Ret { x: self.x - d, y: self.y - d, w: self.w + 2.0 * d, h: self.h + 2.0 * d }
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// Um bitmap do Windows que também é uma tela de desenho.
pub struct Tela {
    pub dc: HDC,
    bmp: HBITMAP,
    antigo: HGDIOBJ,
    bits: *mut u8,
    pub larg: i32,
    pub alt: i32,
}

impl Tela {
    pub fn nova(larg: i32, alt: i32) -> Option<Tela> {
        let (larg, alt) = (larg.max(1), alt.max(1));
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: larg,
                    biHeight: -alt,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !bits.is_null() => b,
                _ => {
                    let _ = DeleteDC(dc);
                    return None;
                }
            };
            let antigo = SelectObject(dc, bmp.into());
            Some(Tela { dc, bmp, antigo, bits: bits as *mut u8, larg, alt })
        }
    }
    pub fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.larg * self.alt * 4) as usize) }
    }
    pub fn pix(&mut self) -> PixmapMut<'_> {
        let (l, a) = (self.larg as u32, self.alt as u32);
        PixmapMut::from_bytes(self.bytes(), l, a).expect("tamanho da tela")
    }
}

impl Drop for Tela {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.antigo);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

// Canto contínuo (o "squircle" usado em interfaces da Apple), em unidades do raio:
// distância ao lado de saída e ao lado de chegada. Entre ele e o canto redondo comum
// há uma mistura, para a pílula virar painel sem saltos.
const CONTINUO: [(f32, f32); 10] = [
    (1.528_665, 0.0),
    (1.088_493, 0.0),
    (0.868_407, 0.0),
    (0.669_934, 0.065_496),
    (0.631_494, 0.074_911),
    (0.372_824, 0.169_059),
    (0.169_059, 0.372_824),
    (0.074_911, 0.631_494),
    (0.065_496, 0.669_934),
    (0.0, 0.868_407),
];

fn canto(s: f32) -> [(f32, f32); 12] {
    // O mesmo caminho para um quarto de círculo, dividido em 20 / 50 / 20 graus.
    let ponto = |g: f32| {
        let a = g.to_radians();
        (1.0 - a.sin(), 1.0 - a.cos())
    };
    let tang = |g: f32, d: f32| {
        // manivela da curva para um arco que começa em g e anda d graus
        let k = 4.0 / 3.0 * (d.to_radians() / 4.0).tan();
        let a = g.to_radians();
        let b = (g + d).to_radians();
        let p = ponto(g);
        let q = ponto(g + d);
        ((p.0 - k * a.cos(), p.1 + k * a.sin()), (q.0 + k * b.cos(), q.1 - k * b.sin()))
    };
    let (a1, a2) = tang(0.0, 20.0);
    let (b1, b2) = tang(20.0, 50.0);
    let (c1, c2) = tang(70.0, 20.0);
    let p20 = ponto(20.0);
    let p70 = ponto(70.0);
    let redondo = [(1.0, 0.0), a1, a2, p20, p20, b1, b2, p70, p70, c1, c2, (0.0, 1.0)];
    let cont = [
        CONTINUO[0], CONTINUO[1], CONTINUO[2], CONTINUO[3], CONTINUO[4], CONTINUO[5], CONTINUO[6], CONTINUO[7],
        CONTINUO[8], CONTINUO[9], (0.0, 1.088_493), (0.0, 1.528_665),
    ];
    let mut r = [(0.0, 0.0); 12];
    for i in 0..12 {
        r[i] = (mistura(redondo[i].0, cont[i].0, s), mistura(redondo[i].1, cont[i].1, s));
    }
    r
}

/// Retângulo arredondado. Quando sobra espaço, os cantos ficam contínuos.
pub fn arredondado(r: Ret, raio: f32) -> Option<Path> {
    if r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let meio = r.w.min(r.h) / 2.0;
    let raio = raio.clamp(0.0, meio);
    let mut b = PathBuilder::new();
    if raio < 0.05 {
        b.push_rect(tiny_skia::Rect::from_xywh(r.x, r.y, r.w, r.h)?);
        return b.finish();
    }
    let s = ((meio / raio - 1.0) / 0.528_665).clamp(0.0, 1.0);
    let c = canto(s);
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    // Cada canto recebe (ao longo do lado de saída, ao longo do lado de chegada).
    let cantos: [Box<dyn Fn((f32, f32)) -> (f32, f32)>; 4] = [
        Box::new(move |p| (x1 - p.0 * raio, y0 + p.1 * raio)),
        Box::new(move |p| (x1 - p.1 * raio, y1 - p.0 * raio)),
        Box::new(move |p| (x0 + p.0 * raio, y1 - p.1 * raio)),
        Box::new(move |p| (x0 + p.1 * raio, y0 + p.0 * raio)),
    ];
    for (i, f) in cantos.iter().enumerate() {
        let q: Vec<(f32, f32)> = c.iter().map(|p| f(*p)).collect();
        if i == 0 {
            b.move_to(q[0].0, q[0].1);
        } else {
            b.line_to(q[0].0, q[0].1);
        }
        b.cubic_to(q[1].0, q[1].1, q[2].0, q[2].1, q[3].0, q[3].1);
        b.line_to(q[4].0, q[4].1);
        b.cubic_to(q[5].0, q[5].1, q[6].0, q[6].1, q[7].0, q[7].1);
        b.line_to(q[8].0, q[8].1);
        b.cubic_to(q[9].0, q[9].1, q[10].0, q[10].1, q[11].0, q[11].1);
    }
    b.close();
    b.finish()
}

/// Sombra preta e macia em volta de um retângulo arredondado, em uma tela ainda limpa.
/// Conta que a forma, opaca, será desenhada por cima.
pub fn sombra(p: &mut PixmapMut, r: Ret, raio: f32, desfoque: f32, desce: f32, alfa: f32) {
    sombrear(p, r, raio, desfoque, desce, alfa, false);
}

/// A mesma sombra com o lugar da forma vazio, para formas transparentes.
pub fn sombra_oca(p: &mut PixmapMut, r: Ret, raio: f32, desfoque: f32, desce: f32, alfa: f32) {
    sombrear(p, r, raio, desfoque, desce, alfa, true);
}

fn sombrear(p: &mut PixmapMut, r: Ret, raio: f32, desfoque: f32, desce: f32, alfa: f32, oca: bool) {
    if alfa <= 0.003 || desfoque < 1.0 {
        return;
    }
    let (larg, alt) = (p.width() as i32, p.height() as i32);
    let x0 = ((r.x - desfoque).floor() as i32).max(0);
    let x1 = ((r.x + r.w + desfoque).ceil() as i32).min(larg);
    let y0 = ((r.y + desce - desfoque).floor() as i32).max(0);
    let y1 = ((r.y + r.h + desce + desfoque).ceil() as i32).min(alt);
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0 + desce);
    let raio = raio.min(r.w.min(r.h) / 2.0);
    let (mx, my) = (r.w / 2.0 - raio, r.h / 2.0 - raio);
    let dentro_x0 = (r.x + raio) as i32;
    let dentro_x1 = (r.x + r.w - raio) as i32;
    let dentro_y0 = (r.y + 1.0) as i32;
    let dentro_y1 = (r.y + r.h - 1.0) as i32;
    let d = p.data_mut();
    for y in y0..y1 {
        let qy = ((y as f32 + 0.5 - cy).abs() - my).max(0.0);
        let miolo = y > dentro_y0 && y < dentro_y1;
        let mut x = x0;
        while x < x1 {
            if miolo && x == dentro_x0 && dentro_x1 > dentro_x0 {
                x = dentro_x1; // essa parte fica embaixo da forma opaca
                continue;
            }
            let qx = ((x as f32 + 0.5 - cx).abs() - mx).max(0.0);
            let dist = (qx * qx + qy * qy).sqrt() - raio;
            let t = (1.0 - (dist + desfoque * 0.25) / (desfoque * 1.25)).clamp(0.0, 1.0);
            let mut a = t * t * alfa * 255.0;
            if oca {
                let py = ((y as f32 + 0.5 - cy + desce).abs() - my).max(0.0);
                let borda = (qx * qx + py * py).sqrt() - raio;
                a *= (borda + 0.5).clamp(0.0, 1.0);
            }
            let a = a as u8;
            let i = ((y * larg + x) * 4 + 3) as usize;
            if a > d[i] {
                d[i] = a;
            }
            x += 1;
        }
    }
}

/// Máscara com a forma dada, para recortar o conteúdo enquanto a ilha muda de tamanho.
pub fn mascara(larg: u32, alt: u32, forma: &Path) -> Option<Mask> {
    let mut m = Mask::new(larg, alt)?;
    m.fill_path(forma, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
    Some(m)
}

/// Reduz uma imagem pela média dos pixels, que é o jeito de encolher sem serrilhar.
pub fn reduzir(img: &Pixmap, larg: u32, alt: u32) -> Option<Pixmap> {
    let (iw, ih) = (img.width(), img.height());
    if larg == 0 || alt == 0 {
        return None;
    }
    if larg >= iw && alt >= ih {
        return Some(img.clone());
    }
    let mut out = Pixmap::new(larg, alt)?;
    let src = img.data();
    let (fx, fy) = (iw as f32 / larg as f32, ih as f32 / alt as f32);
    let dst = out.data_mut();
    for y in 0..alt {
        let (ya, yb) = (y as f32 * fy, ((y + 1) as f32 * fy).min(ih as f32));
        for x in 0..larg {
            let (xa, xb) = (x as f32 * fx, ((x + 1) as f32 * fx).min(iw as f32));
            let mut s = [0f32; 4];
            let mut peso = 0f32;
            let mut yy = ya.floor() as u32;
            while (yy as f32) < yb && yy < ih {
                let py = (yb.min(yy as f32 + 1.0) - ya.max(yy as f32)).max(0.0);
                let mut xx = xa.floor() as u32;
                while (xx as f32) < xb && xx < iw {
                    let px = (xb.min(xx as f32 + 1.0) - xa.max(xx as f32)).max(0.0);
                    let i = ((yy * iw + xx) * 4) as usize;
                    let w = px * py;
                    for k in 0..4 {
                        s[k] += src[i + k] as f32 * w;
                    }
                    peso += w;
                    xx += 1;
                }
                yy += 1;
            }
            let i = ((y * larg + x) * 4) as usize;
            for k in 0..4 {
                dst[i + k] = (s[k] / peso.max(1e-6) + 0.5) as u8;
            }
            // cor nunca maior que a transparência (exigência do formato pré-multiplicado)
            let a = dst[i + 3];
            for k in 0..3 {
                dst[i + k] = dst[i + k].min(a);
            }
        }
    }
    Some(out)
}
