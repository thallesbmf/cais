//! Os desenhos do ponteiro do mouse, em pontos. O ponteiro comum tem uns 19 de altura.
use tiny_skia::*;

use crate::grafico::cor;

/// Uma imagem de ponteiro, em pontos. O ponteiro comum tem uns 19 de altura.
pub struct Forma {
    pub partes: Vec<Path>,
    /// Riscos por dentro, na cor da borda.
    riscos: Vec<Path>,
    /// O ponto que clica.
    pub ponta: (f32, f32),
    grossura: f32,
}

pub const BORDA: f32 = 1.15;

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

pub fn inteira(partes: Vec<Option<Path>>, ponta: (f32, f32), grossura: f32) -> Forma {
    Forma { partes: partes.into_iter().flatten().collect(), riscos: vec![], ponta, grossura }
}

pub fn seta() -> Forma {
    inteira(
        vec![poligono(&[(0.0, 0.0), (0.0, 16.4), (3.75, 12.9), (6.2, 18.7), (8.85, 17.55), (6.4, 11.85), (11.6, 11.6)])],
        (0.0, 0.0),
        0.5,
    )
}

pub fn mao() -> Forma {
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

pub fn texto() -> Forma {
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
pub fn esticar(graus: f32, c: f32, l: f32) -> Option<Path> {
    let (p, g) = (9.6, 1.2);
    let b = p - c;
    let v = [(-p, 0.0), (-b, -l), (-b, -g), (b, -g), (b, -l), (p, 0.0), (b, l), (b, g), (-b, g), (-b, l)];
    poligono(&v)?.transform(Transform::from_rotate(graus))
}

pub fn proibido() -> Forma {
    let s = Stroke { width: 2.5, ..Default::default() };
    let aro = PathBuilder::from_circle(0.0, 0.0, 7.2).and_then(|p| p.stroke(&s, 4.0));
    inteira(vec![aro, linha((-4.9, -4.9), (4.9, 4.9)).and_then(|p| p.stroke(&s, 4.0))], (0.0, 0.0), 0.0)
}

/// Pinta a forma: sombra leve, borda, miolo e os riscos de dentro. `e` é a escala da sombra.
pub fn pintar(pix: &mut PixmapMut, f: &Forma, miolo: u32, borda: u32, t: Transform, e: f32, alfa: f32) {
    let tinta = |c: u32, a: f32| {
        let mut p = Paint { anti_alias: true, ..Default::default() };
        p.set_color(cor(c, a * alfa));
        p
    };
    let traco = |g: f32| Stroke { width: g, line_join: LineJoin::Round, line_cap: LineCap::Round, ..Default::default() };
    let desce = t.post_translate(0.0, 0.9 * e);
    for (g, a) in [(4.2, 0.07), (2.9, 0.12)] {
        f.partes.iter().for_each(|p| pix.stroke_path(p, &tinta(0x000000, a), &traco(g), desce, None));
    }
    for p in &f.partes {
        pix.stroke_path(p, &tinta(borda, 1.0), &traco(2.0 * BORDA + f.grossura), t, None);
        pix.fill_path(p, &tinta(borda, 1.0), FillRule::Winding, t, None);
    }
    for p in &f.partes {
        pix.fill_path(p, &tinta(miolo, 1.0), FillRule::Winding, t, None);
        if f.grossura > 0.0 {
            // cantos um pouco redondos
            pix.stroke_path(p, &tinta(miolo, 1.0), &traco(f.grossura), t, None);
        }
    }
    for p in &f.riscos {
        pix.stroke_path(p, &tinta(borda, 0.9), &traco(0.75), t, None);
    }
}
