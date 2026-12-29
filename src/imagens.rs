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
