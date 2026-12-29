//! Lê imagens (capa da música, papel de parede, ícones) com o leitor do próprio Windows.
//! Os pixels ficam em B,G,R,A, a mesma ordem das telas.
use tiny_skia::{IntSize, Pixmap};
use windows::core::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

fn fabrica() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

fn converter(f: &IWICImagingFactory, quadro: &IWICBitmapSource, max: u32) -> Result<Pixmap> {
    unsafe {
        let (mut w, mut h) = (0u32, 0u32);
        quadro.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 {
            return Err(Error::empty());
        }
        let mut fonte = quadro.clone();
        if w.max(h) > max {
            let k = max as f32 / w.max(h) as f32;
            (w, h) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
            let esc = f.CreateBitmapScaler()?;
            esc.Initialize(quadro, w, h, WICBitmapInterpolationModeFant)?;
            fonte = esc.cast()?;
        }
        let c = f.CreateFormatConverter()?;
        c.Initialize(
            &fonte,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut v = vec![0u8; (w * h * 4) as usize];
        c.CopyPixels(std::ptr::null(), w * 4, &mut v)?;
        // garante cor <= transparência, exigência do formato
        for p in v.chunks_exact_mut(4) {
            let a = p[3];
            p[0] = p[0].min(a);
            p[1] = p[1].min(a);
            p[2] = p[2].min(a);
        }
        IntSize::from_wh(w, h).and_then(|t| Pixmap::from_vec(v, t)).ok_or_else(Error::empty)
    }
}

pub fn da_memoria(b: &[u8], max: u32) -> Result<Pixmap> {
    unsafe {
        let f = fabrica()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(b)?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        converter(&f, &d.GetFrame(0)?.cast()?, max)
    }
}

pub fn do_arquivo(caminho: &str, max: u32) -> Result<Pixmap> {
    unsafe {
        let f = fabrica()?;
        let d = f.CreateDecoderFromFilename(
            &HSTRING::from(caminho),
            None,
            windows::Win32::Foundation::GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        converter(&f, &d.GetFrame(0)?.cast()?, max)
    }
}

/// Um ícone em dois tamanhos: encolher demais de uma vez deixa a imagem serrilhada.
pub struct Icone {
    grande: Pixmap,
    pequeno: Pixmap,
}

impl Icone {
    pub const LADO: u32 = 144;

    pub fn novo(img: Pixmap) -> Option<Icone> {
        let img = enquadrar(img)?;
        Some(Icone {
            pequeno: crate::grafico::reduzir(&img, Self::LADO / 2, Self::LADO / 2)?,
            grande: crate::grafico::reduzir(&img, Self::LADO, Self::LADO)?,
        })
    }

    pub fn para(&self, pixels: f32) -> &Pixmap {
        if pixels <= self.pequeno.width() as f32 {
            &self.pequeno
        } else {
            &self.grande
        }
    }
}

/// Os ícones do Windows vêm com margens muito diferentes. Aqui todos ficam com o mesmo peso visual.
fn enquadrar(img: Pixmap) -> Option<Pixmap> {
    let (w, h) = (img.width(), img.height());
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
    let mut cheios = 0u32;
    for (i, p) in img.data().chunks_exact(4).enumerate() {
        if p[3] > 24 {
            let (x, y) = (i as u32 % w, i as u32 / w);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            cheios += 1;
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let lado = cw.max(ch);
    // quadrados cheios parecem maiores que formas soltas: ganham um respiro
    let quadrado = cheios as f32 / (cw * ch) as f32 > 0.88 && cw.abs_diff(ch) < lado / 10;
    let total = if quadrado { (lado as f32 / 0.90) as u32 } else { (lado as f32 / 0.98) as u32 }.max(1);
    let mut out = Pixmap::new(total, total)?;
    let (dx, dy) = ((total - cw) / 2, (total - ch) / 2);
    let (o, d) = (img.data(), out.data_mut());
    for y in 0..ch {
        let a = (((y0 + y) * w + x0) * 4) as usize;
        let b = (((dy + y) * total + dx) * 4) as usize;
        d[b..b + (cw * 4) as usize].copy_from_slice(&o[a..a + (cw * 4) as usize]);
    }
    if total < Icone::LADO {
        // ícone antigo e pequeno: amplia com suavidade em vez de deixar minúsculo
        let k = Icone::LADO as f32 / total as f32;
        let mut g = Pixmap::new(Icone::LADO, Icone::LADO)?;
        g.draw_pixmap(
            0,
            0,
            out.as_ref(),
            &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() },
            tiny_skia::Transform::from_scale(k, k),
            None,
        );
        return Some(g);
    }
    Some(out)
}

fn de_bits(mut v: Vec<u8>, w: i32, h: i32) -> Option<Pixmap> {
    if v.iter().all(|b| *b == 0) {
        return None; // imagem vazia: quem chamou tenta outra fonte
    }
    if v.chunks_exact(4).all(|p| p[3] == 0) {
        v.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
    // alguns ícones vêm com a cor já multiplicada pela transparência, outros não
    if v.chunks_exact(4).any(|p| p[0].max(p[1]).max(p[2]) > p[3]) {
        for p in v.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
    IntSize::from_wh(w as u32, h as u32).and_then(|t| Pixmap::from_vec(v, t))
}

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL, HICON};

pub fn do_bitmap(b: HBITMAP) -> Option<Pixmap> {
    unsafe {
        let mut i = BITMAP::default();
        if GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut i as *mut _ as *mut _)) == 0 {
            return None;
        }
        let (w, h) = (i.bmWidth, i.bmHeight.abs());
        if w <= 0 || h <= 0 || w > 1024 || h > 1024 {
            return None;
        }
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut v = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(v.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if n == 0 {
            return None;
        }
        de_bits(v, w, h)
    }
}

pub fn do_icone(h: HICON, lado: i32) -> Option<Pixmap> {
    let mut t = crate::grafico::Tela::nova(lado, lado)?;
    t.bytes().fill(0);
    unsafe {
        DrawIconEx(t.dc, 0, 0, h, lado, lado, 0, None, DI_NORMAL).ok()?;
        let _ = GdiFlush();
    }
    de_bits(t.bytes().to_vec(), lado, lado)
}
