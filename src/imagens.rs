//! Lê imagens (capa da música, papel de parede, ícones) com o leitor do próprio Windows.
//! Os pixels ficam em B,G,R,A, a mesma ordem das telas.
use tiny_skia::{IntSize, Pixmap};
use windows::core::*;
use windows::Win32::Foundation::{HGLOBAL, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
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

/// Um ícone em um tamanho só, já no tamanho em que vai aparecer.
pub fn ajustado(img: Pixmap, lado: u32) -> Option<Pixmap> {
    crate::grafico::reduzir(&enquadrar(img)?, lado, lado)
}

/// Onde o desenho começa e acaba dentro de um pedaço da imagem, e quantos pontos ele tem.
fn area_do_desenho(img: &Pixmap, (l, t, r, b): (u32, u32, u32, u32)) -> (u32, u32, u32, u32, u32) {
    let w = img.width();
    let (mut x0, mut y0, mut x1, mut y1, mut cheios) = (r, b, 0u32, 0u32, 0u32);
    for y in t..b {
        for x in l..r {
            if img.data()[((y * w + x) * 4 + 3) as usize] > 24 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                cheios += 1;
            }
        }
    }
    (x0, y0, x1, y1, cheios)
}

/// Os ícones do Windows vêm com margens muito diferentes. Aqui todos ficam com o mesmo peso visual.
fn enquadrar(img: Pixmap) -> Option<Pixmap> {
    let (w, h) = (img.width(), img.height());
    let (mut x0, mut y0, mut x1, mut y1, mut cheios) = area_do_desenho(&img, (0, 0, w, h));
    let lado = x1.saturating_sub(x0);
    if lado >= 96 && y1.saturating_sub(y0).abs_diff(lado) < 8 {
        // Programas só com ícone pequeno: o Windows põe ele no meio de um quadro grande e vazio,
        // com um risco fino em volta. Só o miolo interessa.
        let m = lado / 12;
        let d = area_do_desenho(&img, (x0 + m, y0 + m, x1 - m, y1 - m));
        // o quadro do Windows é bem apagado; a beirada de um ícone de verdade tem cor cheia
        let fortes = (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|(x, y)| *x < x0 + m || *x >= x1 - m || *y < y0 + m || *y >= y1 - m)
            .filter(|(x, y)| img.data()[((y * w + x) * 4 + 3) as usize] > 170)
            .count() as u32;
        if d.4 > 0 && (d.2 - d.0).max(d.3 - d.1) < lado * 2 / 5 && fortes < lado / 2 {
            (x0, y0, x1, y1, cheios) = d;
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

#[cfg(test)]
mod testes {
    use super::*;

    fn bloco(p: &mut Pixmap, x0: u32, y0: u32, x1: u32, y1: u32, a: u8) {
        let w = p.width();
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * w + x) * 4) as usize;
                p.data_mut()[i..i + 4].copy_from_slice(&[a, a, a, a]);
            }
        }
    }

    /// Largura do desenho, em partes do ícone todo.
    fn ocupa(p: &Pixmap) -> f32 {
        let a = area_do_desenho(p, (0, 0, p.width(), p.height()));
        (a.2 - a.0) as f32 / p.width() as f32
    }

    #[test]
    fn icone_perdido_no_quadro_cresce() {
        let mut p = Pixmap::new(256, 256).unwrap();
        bloco(&mut p, 0, 0, 256, 2, 60);
        bloco(&mut p, 0, 254, 256, 256, 60);
        bloco(&mut p, 0, 0, 2, 256, 60);
        bloco(&mut p, 254, 0, 256, 256, 60);
        bloco(&mut p, 100, 105, 157, 150, 255);
        assert!(ocupa(&enquadrar(p).unwrap()) > 0.85);
        // a moldura nem sempre encosta na beirada da imagem
        let mut p = Pixmap::new(256, 256).unwrap();
        for (a, b, c, d) in [(20, 20, 236, 30), (20, 226, 236, 236), (20, 20, 30, 236), (226, 20, 236, 236)] {
            bloco(&mut p, a, b, c, d, 90);
        }
        bloco(&mut p, 112, 112, 144, 144, 255);
        assert!(ocupa(&enquadrar(p).unwrap()) > 0.85);
        // um anel de verdade com um ponto no meio continua inteiro
        let mut p = Pixmap::new(256, 256).unwrap();
        bloco(&mut p, 0, 0, 256, 20, 255);
        bloco(&mut p, 0, 236, 256, 256, 255);
        bloco(&mut p, 0, 0, 20, 256, 255);
        bloco(&mut p, 236, 0, 256, 256, 255);
        bloco(&mut p, 110, 110, 146, 146, 255);
        assert!(enquadrar(p).unwrap().width() >= 256);
    }
}

/// Uma foto de um pedaço da tela, em JPEG, com no máximo `max` pixels de largura.
pub fn foto_da_tela(r: RECT, max: i32) -> Option<Vec<u8>> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    let (l, a) = if w > max { (max, h * max / w) } else { (w, h) };
    let mut b = vec![0u8; (l * a * 4) as usize];
    unsafe {
        let tela = GetDC(None);
        let dc = CreateCompatibleDC(Some(tela));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: l, biHeight: -a, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut p = std::ptr::null_mut();
        let foto = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut p, None, 0);
        if let Ok(f) = &foto {
            let antes = SelectObject(dc, (*f).into());
            SetStretchBltMode(dc, HALFTONE);
            let _ = StretchBlt(dc, 0, 0, l, a, Some(tela), r.left, r.top, w, h, ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0));
            let _ = GdiFlush();
            std::ptr::copy_nonoverlapping(p as *const u8, b.as_mut_ptr(), b.len());
            SelectObject(dc, antes);
            let _ = DeleteObject((*f).into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, tela);
        foto.ok()?;
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let r = em_jpeg(&b, l as u32, a as u32).inspect_err(|e| crate::log!("foto da tela: {e}")).ok();
        CoUninitialize();
        r
    }
}

pub fn em_jpeg(b: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    unsafe {
        let f = fabrica()?;
        let img = f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, b)?;
        let s = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let c = f.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        c.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut q = None;
        c.CreateNewFrame(&mut q, std::ptr::null_mut())?;
        let q = q.ok_or_else(Error::empty)?;
        q.Initialize(None)?;
        q.SetSize(w, h)?;
        let mut forma = GUID_WICPixelFormat24bppBGR;
        q.SetPixelFormat(&mut forma)?;
        let certo = WICConvertBitmapSource(&forma, &img)?;
        q.WriteSource(&certo, std::ptr::null())?;
        q.Commit()?;
        c.Commit()?;
        let mut fim = 0u64;
        s.Seek(0, STREAM_SEEK_CUR, Some(&mut fim))?;
        s.Seek(0, STREAM_SEEK_SET, None)?;
        let mut v = vec![0u8; fim as usize];
        let mut n = 0;
        s.Read(v.as_mut_ptr() as *mut _, v.len() as u32, Some(&mut n)).ok()?;
        v.truncate(n as usize);
        Ok(v)
    }
}

#[cfg(test)]
mod testes_da_foto {
    #[test]
    fn jpeg_de_verdade() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let v = super::em_jpeg(&[120u8; 64 * 48 * 4], 64, 48).unwrap();
        assert!(v.len() > 100 && v[..3] == [0xFF, 0xD8, 0xFF]);
    }
}
