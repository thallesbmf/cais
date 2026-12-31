//! Peças de interface usadas pela ilha e pela dock. Medidas em pontos (a escala da tela é
//! aplicada aqui). Cada quadro redesenha e anota onde dá para clicar.
use crate::grafico::*;
use crate::icones::{self, Ico};
use crate::texto::*;
use tiny_skia::*;

#[derive(Clone, Copy, Debug)]
pub struct Zona<A> {
    pub r: Ret,
    pub acao: A,
    /// Segue o mouse enquanto o botão está apertado (barras de volume, linha da música).
    pub arrasta: bool,
}

pub struct Ui<'a, A> {
    pub p: PixmapMut<'a>,
    pub e: f32,
    ox: f32,
    oy: f32,
    /// Deslocamento do trecho que está sendo desenhado (o canto de um painel).
    pub dx: f32,
    pub dy: f32,
    pub alfa: f32,
    pub mouse: Option<(f32, f32)>,
    pub tipos: &'a Tipos,
    pub zonas: Vec<Zona<A>>,
    pub recorte: Option<Mask>,
    /// Texto dos campos em preto, para fundos claros.
    pub claro: bool,
    /// Zonas só valem quando o conteúdo já está à vista.
    pub clicavel: bool,
    /// Pedaço à vista de uma lista que rola: fora dele nada recebe clique.
    limite: Option<Ret>,
}

impl<'a, A: Copy + PartialEq> Ui<'a, A> {
    pub fn nova(p: PixmapMut<'a>, e: f32, ox: f32, oy: f32, mouse: Option<(f32, f32)>, tipos: &'a Tipos) -> Self {
        Ui { p, e, ox, oy, dx: 0.0, dy: 0.0, alfa: 1.0, mouse, tipos, zonas: vec![], recorte: None, claro: false, clicavel: true, limite: None }
    }

    fn px(&self, x: f32) -> f32 {
        (x + self.dx) * self.e + self.ox
    }

    fn py(&self, y: f32) -> f32 {
        (y + self.dy) * self.e + self.oy
    }

    fn t(&self) -> Transform {
        Transform::from_row(self.e, 0.0, 0.0, self.e, self.px(0.0), self.py(0.0))
    }

    fn tinta(&self, c: Color) -> Paint<'static> {
        let mut c = c;
        c.apply_opacity(self.alfa.clamp(0.0, 1.0));
        let mut p = Paint::default();
        p.set_color(c);
        p.anti_alias = true;
        p
    }

    pub fn em_tela(&self, r: Ret) -> Ret {
        Ret::novo(self.px(r.x), self.py(r.y), r.w * self.e, r.h * self.e)
    }

    pub fn forma(&mut self, f: &Path, t: Transform, c: Color) {
        if self.alfa <= 0.003 || c.alpha() <= 0.0 {
            return;
        }
        let tinta = self.tinta(c);
        self.p.fill_path(f, &tinta, FillRule::Winding, t, self.recorte.as_ref());
    }

    pub fn caixa(&mut self, r: Ret, raio: f32, c: Color) {
        if let Some(f) = arredondado(self.em_tela(r), raio * self.e) {
            self.forma(&f, Transform::identity(), c);
        }
    }

    /// Só o contorno, por dentro da forma.
    pub fn contorno(&mut self, r: Ret, raio: f32, grossura: f32, c: Color) {
        let r = self.em_tela(r).folga(-grossura / 2.0);
        if let Some(f) = arredondado(r, raio * self.e - grossura / 2.0) {
            let tinta = self.tinta(c);
            let s = Stroke { width: grossura, ..Default::default() };
            self.p.stroke_path(&f, &tinta, &s, Transform::identity(), self.recorte.as_ref());
        }
    }

    /// A curva que liga o alto da tela à lateral de uma forma encostada nele. `x` é a lateral;
    /// `lado`, -1 para a esquerda e 1 para a direita.
    pub fn orelha(&mut self, x: f32, lado: f32, tam: f32, c: Color, risco: Color) {
        if tam * self.e < 0.5 {
            return;
        }
        let (x, t, y) = (self.px(x), tam * self.e, self.py(0.0));
        let mut b = PathBuilder::new();
        // entra um pouco na forma, para cobrir o contorno dela
        b.move_to(x - lado * 1.5, y);
        b.line_to(x + lado * t, y);
        b.quad_to(x, y, x, y + t);
        b.line_to(x - lado * 1.5, y + t);
        b.close();
        if let Some(f) = b.finish() {
            self.forma(&f, Transform::identity(), c);
        }
        let mut b = PathBuilder::new();
        b.move_to(x + lado * t, y - 0.5);
        b.quad_to(x - lado * 0.5, y, x - lado * 0.5, y + t);
        if let Some(f) = b.finish() {
            let tinta = self.tinta(risco);
            self.p.stroke_path(&f, &tinta, &Stroke { width: 1.0, ..Default::default() }, Transform::identity(), self.recorte.as_ref());
        }
    }

    /// Troca o que havia em um pedaço por uma cor lisa, até a beirada dos pixels.
    pub fn apagar(&mut self, r: Ret, c: Color) {
        let q = self.em_tela(r);
        if let Some(q) = Rect::from_ltrb(q.x.floor(), q.y.floor(), (q.x + q.w).ceil(), (q.y + q.h).ceil()) {
            let mut p = Paint { blend_mode: BlendMode::Source, anti_alias: false, ..Default::default() };
            p.set_color(c);
            self.p.fill_rect(q, &p, Transform::identity(), None);
        }
    }

    pub fn circulo(&mut self, cx: f32, cy: f32, raio: f32, c: Color) {
        if let Some(f) = PathBuilder::from_circle(cx, cy, raio) {
            let t = self.t();
            self.forma(&f, t, c);
        }
    }

    /// Um pedaço de anel de pontas redondas, de `de` até `ate` (0 e 1 são o alto; anda como o relógio).
    #[allow(clippy::too_many_arguments)]
    pub fn arco(&mut self, cx: f32, cy: f32, raio: f32, de: f32, ate: f32, grossura: f32, c: Color) {
        if ate - de >= 0.9995 {
            if let Some(f) = PathBuilder::from_circle(cx, cy, raio) {
                let (tinta, t) = (self.tinta(c), self.t());
                self.p.stroke_path(&f, &tinta, &Stroke { width: grossura, ..Default::default() }, t, self.recorte.as_ref());
            }
            return;
        }
        let mut b = PathBuilder::new();
        let n = ((ate - de) * 72.0).ceil().max(1.0) as i32;
        for i in 0..=n {
            let (s, k) = ((de + (ate - de) * i as f32 / n as f32) * std::f32::consts::TAU).sin_cos();
            let (x, y) = (cx + raio * s, cy - raio * k);
            if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
        }
        if let Some(f) = b.finish() {
            let (tinta, t) = (self.tinta(c), self.t());
            let s = Stroke { width: grossura, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.p.stroke_path(&f, &tinta, &s, t, self.recorte.as_ref());
        }
    }

    /// Uma linha de ponta redonda.
    #[allow(clippy::too_many_arguments)]
    pub fn traco(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, grossura: f32, c: Color) {
        let mut b = PathBuilder::new();
        b.move_to(x0, y0);
        b.line_to(x1, y1);
        if let Some(f) = b.finish() {
            let (tinta, t) = (self.tinta(c), self.t());
            let s = Stroke { width: grossura, line_cap: LineCap::Round, ..Default::default() };
            self.p.stroke_path(&f, &tinta, &s, t, self.recorte.as_ref());
        }
    }

    pub fn icone(&mut self, i: Ico, cx: f32, cy: f32, tam: f32, c: Color) {
        if let Some(f) = icones::forma(i) {
            let k = tam / 256.0 * self.e;
            let t = Transform::from_row(
                k,
                0.0,
                0.0,
                k,
                self.px(cx - tam / 2.0),
                self.py(cy - tam / 2.0),
            );
            self.forma(&f, t, c);
        }
    }

    fn linha(&mut self, l: &Linha, x: f32, base: f32, c: Color) {
        // a linha de base cai em um pixel inteiro, para as letras ficarem nítidas
        let t = Transform::from_row(self.e, 0.0, 0.0, self.e, self.px(x), self.py(base).round());
        for (f, propria) in &l.camadas {
            let c = propria.map(|h| cor(h, c.alpha())).unwrap_or(c);
            self.forma(f, t, c);
        }
    }

    /// Texto a partir de `x`, com o meio das letras em `cy`. Devolve a largura.
    pub fn texto(&mut self, s: &str, x: f32, cy: f32, tam: f32, peso: u16, c: Color, max: f32) -> f32 {
        let l = self.tipos.linha(s, tam, peso, max);
        self.linha(&l, x, cy + tam * 0.355, c);
        l.larg
    }

    pub fn texto_meio(&mut self, s: &str, cx: f32, cy: f32, tam: f32, peso: u16, c: Color, max: f32) {
        let l = self.tipos.linha(s, tam, peso, max);
        self.linha(&l, cx - l.larg / 2.0, cy + tam * 0.355, c);
    }

    pub fn texto_dir(&mut self, s: &str, x: f32, cy: f32, tam: f32, peso: u16, c: Color, max: f32) {
        let l = self.tipos.linha(s, tam, peso, max);
        self.linha(&l, x - l.larg, cy + tam * 0.355, c);
    }

    pub fn imagem(&mut self, img: &Pixmap, r: Ret, raio: f32) {
        if self.alfa <= 0.003 {
            return;
        }
        let d = self.em_tela(r);
        let Some(f) = arredondado(d, raio * self.e) else { return };
        let (kx, ky) = (d.w / img.width() as f32, d.h / img.height() as f32);
        // enquadra pelo lado menor, sem esticar
        let k = kx.max(ky);
        let t = Transform::from_row(
            k,
            0.0,
            0.0,
            k,
            d.x + (d.w - img.width() as f32 * k) / 2.0,
            d.y + (d.h - img.height() as f32 * k) / 2.0,
        );
        let tinta = Paint {
            shader: Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, self.alfa.clamp(0.0, 1.0), t),
            anti_alias: true,
            ..Default::default()
        };
        self.p.fill_path(&f, &tinta, FillRule::Winding, Transform::identity(), self.recorte.as_ref());
    }

    /// Preenche uma forma com uma imagem posicionada em pixels da janela (o vidro).
    pub fn preencher(&mut self, r: Ret, raio: f32, img: &Pixmap, t: Transform) {
        let Some(f) = arredondado(self.em_tela(r), raio * self.e) else { return };
        let tinta = Paint {
            shader: Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, self.alfa.clamp(0.0, 1.0), t),
            anti_alias: true,
            ..Default::default()
        };
        self.p.fill_path(&f, &tinta, FillRule::Winding, Transform::identity(), self.recorte.as_ref());
    }

    /// Caixa com a cor mudando de cima para baixo.
    pub fn gradiente(&mut self, r: Ret, raio: f32, de: u32, ate: u32) {
        let q = self.em_tela(r);
        let Some(f) = arredondado(q, raio * self.e) else { return };
        let a = self.alfa.clamp(0.0, 1.0);
        let pontos = vec![GradientStop::new(0.0, cor(de, a)), GradientStop::new(1.0, cor(ate, a))];
        let (p0, p1) = (Point::from_xy(q.x, q.y), Point::from_xy(q.x, q.y + q.h));
        if let Some(shader) = LinearGradient::new(p0, p1, pontos, SpreadMode::Pad, Transform::identity()) {
            let tinta = Paint { shader, anti_alias: true, ..Default::default() };
            self.p.fill_path(&f, &tinta, FillRule::Winding, Transform::identity(), self.recorte.as_ref());
        }
    }

    /// Uma luz redonda e macia, presa dentro de uma forma.
    #[allow(clippy::too_many_arguments)]
    pub fn brilho(&mut self, r: Ret, canto: f32, cx: f32, cy: f32, raio: f32, c: u32, alfa: f32) {
        let Some(f) = arredondado(self.em_tela(r), canto * self.e) else { return };
        let a = alfa * self.alfa.clamp(0.0, 1.0);
        let pontos = [(0.0, 1.0), (0.35, 0.62), (0.7, 0.18), (1.0, 0.0)].map(|(p, k)| GradientStop::new(p, cor(c, a * k))).to_vec();
        let m = Point::from_xy(self.px(cx), self.py(cy));
        if let Some(shader) = RadialGradient::new(m, m, raio * self.e, pontos, SpreadMode::Pad, Transform::identity()) {
            let tinta = Paint { shader, anti_alias: true, ..Default::default() };
            self.p.fill_path(&f, &tinta, FillRule::Winding, Transform::identity(), self.recorte.as_ref());
        }
    }

    /// Uma imagem em um círculo, girada tantos graus.
    pub fn redonda(&mut self, img: &Pixmap, cx: f32, cy: f32, raio: f32, graus: f32) {
        let (x, y) = (self.px(cx), self.py(cy));
        let Some(f) = PathBuilder::from_circle(x, y, raio * self.e) else { return };
        let (w, h) = (img.width() as f32, img.height() as f32);
        let k = 2.0 * raio * self.e / w.min(h);
        let t = Transform::from_translate(-w / 2.0, -h / 2.0).post_scale(k, k).post_rotate(graus).post_translate(x, y);
        let tinta = Paint {
            shader: Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, self.alfa.clamp(0.0, 1.0), t),
            anti_alias: true,
            ..Default::default()
        };
        self.p.fill_path(&f, &tinta, FillRule::Winding, Transform::identity(), self.recorte.as_ref());
    }

    /// Diz de novo qual pedaço da lista está à vista, contando do canto dela.
    pub fn prender(&mut self, r: Ret) {
        self.limite = Some(r);
    }

    pub fn sobre(&self, r: Ret) -> bool {
        self.clicavel && self.mouse.is_some_and(|m| self.a_vista(r).tem((m.0 - self.dx, m.1 - self.dy)))
    }

    /// A parte de `r` que cabe na lista que está rolando.
    fn a_vista(&self, r: Ret) -> Ret {
        let Some(l) = self.limite else { return r };
        let (y0, y1) = (r.y.max(l.y), (r.y + r.h).min(l.y + l.h));
        Ret::novo(r.x, y0, r.w, (y1 - y0).max(0.0))
    }

    fn anotar(&mut self, r: Ret, acao: A, arrasta: bool) {
        let r = self.a_vista(r);
        if self.clicavel && r.h > 1.0 {
            self.zonas.push(Zona { r: Ret { x: r.x + self.dx, y: r.y + self.dy, ..r }, acao, arrasta });
        }
    }

    /// Desenha uma lista que rola: o que passa de `r` some, com as pontas esmaecendo.
    pub fn janelinha(&mut self, r: Ret, desenha: impl FnOnce(&mut Self)) {
        let q = self.em_tela(r);
        let (w, h) = (self.p.width(), self.p.height());
        let mut pb = PathBuilder::new();
        if let Some(x) = Rect::from_xywh(q.x, q.y, q.w.max(1.0), q.h.max(1.0)) {
            pb.push_rect(x);
        }
        let antes = self.recorte.take();
        self.recorte = match (&antes, pb.finish()) {
            (Some(m), Some(f)) => {
                let mut m = m.clone();
                m.intersect_path(&f, FillRule::Winding, true, Transform::identity());
                Some(m)
            }
            (None, Some(f)) => mascara(w, h, &f),
            _ => None,
        };
        self.limite = Some(r);
        desenha(self);
        self.limite = None;
        self.recorte = antes;
    }

    /// Campo de texto. `pisca` diz se o cursor aparece neste instante; sem foco, nem isso.
    #[allow(clippy::too_many_arguments)]
    pub fn campo(&mut self, r: Ret, c: &crate::campo::Campo, dica: &str, tam: f32, pisca: Option<bool>, acento: u32, acao: A) {
        self.zona(r, acao);
        let total = c.letras.len();
        let claro = self.claro;
        let tinta = |a: f32| if claro { cor(0x000000, a) } else { branco(a) };
        if total == 0 {
            self.texto(dica, r.x, r.cy(), tam, NORMAL, tinta(0.42), r.w);
        }
        let ate = |s: &Self, n: usize| s.tipos.larg(&c.visto(n), tam, NORMAL);
        // texto comprido desliza para o cursor ficar sempre à vista
        let xc = ate(self, c.cursor);
        let puxa = (xc - r.w + 2.0).max(0.0);
        let (a, b) = c.selecao();
        let desenho = |s: &mut Self| {
            if a != b && pisca.is_some() {
                let (x0, x1) = (ate(s, a) - puxa, ate(s, b) - puxa);
                s.caixa(Ret::novo(r.x + x0, r.cy() - tam * 0.78, x1 - x0, tam * 1.56), 3.0, cor(acento, 0.45));
            }
            if total > 0 {
                s.texto(&c.visto(total), r.x - puxa, r.cy(), tam, NORMAL, tinta(0.98), f32::MAX);
            }
            if pisca == Some(true) && a == b {
                s.caixa(Ret::novo(r.x + xc - puxa - 0.7, r.cy() - tam * 0.68, 1.5, tam * 1.36), 0.7, cor(acento, 1.0));
            }
        };
        if puxa > 0.0 || ate(self, total) > r.w {
            self.janelinha(Ret::novo(r.x - 1.0, r.y, r.w + 2.0, r.h), desenho);
        } else {
            desenho(self);
        }
    }

    pub fn zona(&mut self, r: Ret, acao: A) -> bool {
        self.anotar(r, acao, false);
        self.sobre(r)
    }

    pub fn zona_arrasta(&mut self, r: Ret, acao: A) -> bool {
        self.anotar(r, acao, true);
        self.sobre(r)
    }

    /// Botão redondo só com ícone.
    pub fn botao(&mut self, i: Ico, cx: f32, cy: f32, raio: f32, tam: f32, acao: A) {
        let r = Ret::novo(cx - raio, cy - raio, raio * 2.0, raio * 2.0);
        let s = self.zona(r, acao);
        if s {
            self.circulo(cx, cy, raio, branco(0.14));
        }
        self.icone(i, cx, cy, tam, branco(if s { 1.0 } else { 0.9 }));
    }

    /// Barra grossa com ícone dentro, como a de volume da central de controle.
    pub fn barra(&mut self, r: Ret, valor: f32, i: Ico, acao: A) {
        let sobre = self.zona_arrasta(r, acao);
        let raio = r.h / 2.0;
        self.caixa(r, raio, branco(if sobre { 0.20 } else { 0.15 }));
        let cheia = r.h + (r.w - r.h) * valor.clamp(0.0, 1.0);
        self.caixa(Ret { w: cheia, ..r }, raio, branco(0.96));
        self.icone(i, r.x + raio, r.cy(), r.h * 0.56, cor(0x1C1C1E, 0.85));
    }

    /// Linha fina que engrossa sob o mouse (tempo da música).
    pub fn linha_tempo(&mut self, r: Ret, valor: f32, acao: Option<A>) {
        let sobre = match acao {
            Some(a) => self.zona_arrasta(r.folga(7.0), a),
            None => false,
        };
        let h = if sobre { 7.0 } else { 4.5 };
        let b = Ret::novo(r.x, r.cy() - h / 2.0, r.w, h);
        self.caixa(b, h / 2.0, branco(0.22));
        let v = valor.clamp(0.0, 1.0);
        if v > 0.0 {
            self.caixa(Ret { w: (r.w * v).max(h), ..b }, h / 2.0, branco(if sobre { 1.0 } else { 0.85 }));
        }
    }

    /// Chave liga/desliga.
    pub fn chave(&mut self, x_dir: f32, cy: f32, ligada: f32, acento: u32) {
        let r = Ret::novo(x_dir - 38.0, cy - 11.0, 38.0, 22.0);
        self.caixa(r, 11.0, branco(0.20 * (1.0 - ligada)));
        self.caixa(r, 11.0, cor(acento, ligada));
        self.circulo(r.x + 11.0 + 16.0 * ligada, cy, 9.0, branco(1.0));
    }
}
