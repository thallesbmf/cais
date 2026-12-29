//! Letras: o Windows (DirectWrite) escolhe a fonte, monta a linha e entrega o contorno
//! de cada letra; o preenchimento é nosso. Funciona com acento, emoji e outros alfabetos.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use tiny_skia::{Path, PathBuilder};
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::Vector2;

pub const NORMAL: u16 = 400;
pub const MEDIO: u16 = 500;
pub const FORTE: u16 = 600;

/// Uma linha pronta: camadas de contorno (com cor própria no caso de emoji).
/// O ponto 0,0 fica no começo da linha de base.
pub struct Linha {
    pub camadas: Vec<(Path, Option<u32>)>,
    pub larg: f32,
}

type Camadas = Rc<RefCell<Vec<(Path, Option<u32>)>>>;

#[implement(ID2D1SimplifiedGeometrySink)]
struct Coletor {
    b: Rc<RefCell<PathBuilder>>,
    x: f32,
    y: f32,
}

impl ID2D1SimplifiedGeometrySink_Impl for Coletor_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, p: &Vector2, _: D2D1_FIGURE_BEGIN) {
        self.b.borrow_mut().move_to(p.X + self.x, p.Y + self.y);
    }
    fn AddLines(&self, p: *const Vector2, n: u32) {
        if p.is_null() {
            return;
        }
        let mut b = self.b.borrow_mut();
        for q in unsafe { std::slice::from_raw_parts(p, n as usize) } {
            b.line_to(q.X + self.x, q.Y + self.y);
        }
    }
    fn AddBeziers(&self, p: *const D2D1_BEZIER_SEGMENT, n: u32) {
        if p.is_null() {
            return;
        }
        let mut b = self.b.borrow_mut();
        let (x, y) = (self.x, self.y);
        for q in unsafe { std::slice::from_raw_parts(p, n as usize) } {
            b.cubic_to(
                q.point1.X + x, q.point1.Y + y, q.point2.X + x, q.point2.Y + y, q.point3.X + x, q.point3.Y + y,
            );
        }
    }
    fn EndFigure(&self, _: D2D1_FIGURE_END) {
        self.b.borrow_mut().close();
    }
    fn Close(&self) -> Result<()> {
        Ok(())
    }
}

fn contorno(run: &DWRITE_GLYPH_RUN, x: f32, y: f32) -> Option<Path> {
    let face = run.fontFace.as_ref()?;
    if run.glyphCount == 0 {
        return None;
    }
    let b = Rc::new(RefCell::new(PathBuilder::new()));
    let sink: ID2D1SimplifiedGeometrySink = Coletor { b: b.clone(), x, y }.into();
    unsafe {
        face.GetGlyphRunOutline(
            run.fontEmSize,
            run.glyphIndices,
            Some(run.glyphAdvances),
            Some(run.glyphOffsets),
            run.glyphCount,
            run.isSideways.as_bool(),
            run.bidiLevel & 1 == 1,
            &sink,
        )
        .ok()?;
    }
    drop(sink);
    let b = std::mem::replace(&mut *b.borrow_mut(), PathBuilder::new());
    b.finish()
}

#[implement(IDWriteTextRenderer)]
struct Pintor {
    saida: Camadas,
    colorido: Option<IDWriteFactory2>,
}

impl IDWritePixelSnapping_Impl for Pintor_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const core::ffi::c_void) -> Result<BOOL> {
        Ok(true.into())
    }
    fn GetCurrentTransform(&self, _: *const core::ffi::c_void, t: *mut DWRITE_MATRIX) -> Result<()> {
        unsafe { *t = DWRITE_MATRIX { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, dx: 0.0, dy: 0.0 } };
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const core::ffi::c_void) -> Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for Pintor_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const core::ffi::c_void,
        x: f32,
        y: f32,
        modo: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        desc: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<'_, IUnknown>,
    ) -> Result<()> {
        if run.is_null() {
            return Ok(());
        }
        if let Some(f) = &self.colorido {
            let en = unsafe { f.TranslateColorGlyphRun(x, y, run, Some(desc), modo, None, 0) };
            if let Ok(en) = en {
                unsafe {
                    while en.MoveNext().map(|b| b.as_bool()).unwrap_or(false) {
                        let Ok(c) = en.GetCurrentRun() else { break };
                        if c.is_null() {
                            break;
                        }
                        let c = &*c;
                        let k = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u32;
                        let tinta = (c.paletteIndex != 0xFFFF)
                            .then(|| (k(c.runColor.r) << 16) | (k(c.runColor.g) << 8) | k(c.runColor.b));
                        if let Some(p) = contorno(&c.glyphRun, c.baselineOriginX, c.baselineOriginY) {
                            self.saida.borrow_mut().push((p, tinta));
                        }
                    }
                }
                return Ok(());
            }
        }
        if let Some(p) = contorno(unsafe { &*run }, x, y) {
            self.saida.borrow_mut().push((p, None));
        }
        Ok(())
    }
    fn DrawUnderline(
        &self,
        _: *const core::ffi::c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: Ref<'_, IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
    fn DrawStrikethrough(
        &self,
        _: *const core::ffi::c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<'_, IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
    fn DrawInlineObject(
        &self,
        _: *const core::ffi::c_void,
        _: f32,
        _: f32,
        _: Ref<'_, IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<'_, IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
}

type Chave = (String, u32, u16, u32);

pub struct Tipos {
    fab: IDWriteFactory,
    familia: HSTRING,
    formatos: RefCell<HashMap<(u32, u16), IDWriteTextFormat>>,
    prontas: RefCell<HashMap<Chave, Rc<Linha>>>,
    pintor: IDWriteTextRenderer,
    saida: Camadas,
}

impl Tipos {
    pub fn novo() -> Result<Tipos> {
        unsafe {
            let fab: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // A fonte do Windows 11. As outras são só para quando ela falta.
            let mut familia = HSTRING::from("Segoe UI");
            let mut col = None;
            let _ = fab.GetSystemFontCollection(&mut col, false);
            if let Some(col) = &col {
                for n in ["Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI", "Inter", "Open Sans", "Tahoma"] {
                    let (mut i, mut tem) = (0u32, BOOL(0));
                    if col.FindFamilyName(&HSTRING::from(n), &mut i, &mut tem).is_ok() && tem.as_bool() {
                        familia = HSTRING::from(n);
                        break;
                    }
                }
            }
            crate::log!("fonte: {familia}");
            let saida: Camadas = Default::default();
            let pintor = Pintor { saida: saida.clone(), colorido: fab.cast().ok() }.into();
            Ok(Tipos { fab, familia, formatos: Default::default(), prontas: Default::default(), pintor, saida })
        }
    }

    fn formato(&self, tam: f32, peso: u16) -> Result<IDWriteTextFormat> {
        let k = (tam.to_bits(), peso);
        if let Some(f) = self.formatos.borrow().get(&k) {
            return Ok(f.clone());
        }
        let f = unsafe {
            let f = self.fab.CreateTextFormat(
                &self.familia,
                None,
                DWRITE_FONT_WEIGHT(peso as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                tam,
                w!("pt-BR"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f
        };
        self.formatos.borrow_mut().insert(k, f.clone());
        Ok(f)
    }

    fn montar(&self, s: &str, tam: f32, peso: u16) -> Result<Linha> {
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let l = self.fab.CreateTextLayout(&u, &self.formato(tam, peso)?, 100_000.0, 1000.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m)?;
            let mut linhas = [DWRITE_LINE_METRICS::default(); 4];
            let mut n = 0;
            let _ = l.GetLineMetrics(Some(&mut linhas), &mut n);
            self.saida.borrow_mut().clear();
            l.Draw(None, &self.pintor, 0.0, -linhas[0].baseline)?;
            Ok(Linha { camadas: std::mem::take(&mut *self.saida.borrow_mut()), larg: m.widthIncludingTrailingWhitespace })
        }
    }

    /// Prepara uma linha de texto. Se passar de `max`, corta e põe reticências.
    pub fn linha(&self, s: &str, tam: f32, peso: u16, max: f32) -> Rc<Linha> {
        let k = (s.to_string(), tam.to_bits(), peso, max.to_bits());
        if let Some(l) = self.prontas.borrow().get(&k) {
            return l.clone();
        }
        let vazia = || Linha { camadas: vec![], larg: 0.0 };
        let limpo: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(400).collect();
        let mut l = self.montar(&limpo, tam, peso).unwrap_or_else(|_| vazia());
        if l.larg > max {
            let letras: Vec<char> = limpo.chars().collect();
            let (mut a, mut b) = (0usize, letras.len());
            while a < b {
                let m = (a + b + 1) / 2;
                let t: String = letras[..m].iter().collect::<String>().trim_end().to_string() + "…";
                if self.montar(&t, tam, peso).map(|x| x.larg).unwrap_or(0.0) <= max {
                    a = m;
                } else {
                    b = m - 1;
                }
            }
            let t: String = letras[..a].iter().collect::<String>().trim_end().to_string() + "…";
            l = self.montar(&t, tam, peso).unwrap_or_else(|_| vazia());
        }
        let l = Rc::new(l);
        let mut p = self.prontas.borrow_mut();
        if p.len() > 500 {
            p.clear();
        }
        p.insert(k, l.clone());
        l
    }

    pub fn larg(&self, s: &str, tam: f32, peso: u16) -> f32 {
        self.linha(s, tam, peso, f32::MAX).larg
    }

    /// Reparte um texto em linhas que cabem em `larg`. O que passar de `max` linhas fica na última,
    /// que quem desenha corta com reticências.
    pub fn quebrar(&self, s: &str, tam: f32, peso: u16, larg: f32, max: usize) -> Vec<String> {
        // linhas em branco só ocupariam espaço
        let limpo = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        let u: Vec<u16> = limpo.encode_utf16().take(2000).collect();
        let medir = || -> Result<Vec<usize>> {
            unsafe {
                let l = self.fab.CreateTextLayout(&u, &self.formato(tam, peso)?, larg, 100_000.0)?;
                // quebra também uma palavra que sozinha não cabe
                l.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK).or_else(|_| l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP))?;
                let mut n = 0;
                let _ = l.GetLineMetrics(None, &mut n);
                let mut m = vec![DWRITE_LINE_METRICS::default(); n as usize];
                l.GetLineMetrics(Some(&mut m), &mut n)?;
                Ok(m.iter().map(|m| m.length as usize).collect())
            }
        };
        let Ok(partes) = medir() else { return vec![limpo] };
        let (mut v, mut ini) = (vec![], 0);
        for (i, n) in partes.iter().enumerate().take(max) {
            let fim = if i + 1 == max { u.len() } else { (ini + n).min(u.len()) };
            let l = String::from_utf16_lossy(&u[ini..fim]).replace('\n', " ");
            if !l.trim().is_empty() {
                v.push(l.trim().to_string());
            }
            ini = fim;
        }
        v
    }
}
