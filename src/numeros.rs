//! Os algarismos do relógio da tela de bloqueio. Cada um é um traço só, sempre com o mesmo número
//! de pontos: para um virar o outro, cada ponto anda do lugar antigo até o novo.
use std::sync::OnceLock;

const PONTOS: usize = 72;
/// Espaço entre um algarismo e outro, em alturas.
const VAO: f32 = 0.275;
/// Até onde a distância é medida; mais longe que isso, tanto faz.
pub const ALCANCE: f32 = 60.0;

type P = (f32, f32);

enum Parte {
    Reta(P, P),
    Curva(P, P, P, P),
    /// Centro, raios, ângulos em graus e o quanto é quadrado (2 = redondo).
    Arco(P, P, f32, f32, f32),
}
use Parte::*;

impl Parte {
    fn em(&self, t: f32) -> P {
        match *self {
            Reta(a, b) => (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t),
            Curva(a, b, c, d) => {
                let u = 1.0 - t;
                let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                (k[0] * a.0 + k[1] * b.0 + k[2] * c.0 + k[3] * d.0, k[0] * a.1 + k[1] * b.1 + k[2] * c.1 + k[3] * d.1)
            }
            Arco(c, r, de, ate, quina) => {
                let (s, k) = (de + (ate - de) * t).to_radians().sin_cos();
                let forma = |v: f32| v.signum() * v.abs().powf(2.0 / quina);
                (c.0 + r.0 * forma(k), c.1 + r.1 * forma(s))
            }
        }
    }
}

struct Algarismo {
    larg: f32,
    pontos: [P; PONTOS],
}

/// Reparte o caminho em pontos à mesma distância um do outro.
fn repartir(partes: &[Parte]) -> [P; PONTOS] {
    let fino: Vec<P> = partes.iter().flat_map(|p| (0..=60).map(|i| p.em(i as f32 / 60.0))).collect();
    let mut soma = vec![0.0f32];
    for w in fino.windows(2) {
        soma.push(soma[soma.len() - 1] + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
    }
    let (total, mut j) = (soma[soma.len() - 1], 0);
    std::array::from_fn(|i| {
        let q = total * i as f32 / (PONTOS - 1) as f32;
        while j + 2 < soma.len() && soma[j + 1] < q {
            j += 1;
        }
        let t = ((q - soma[j]) / (soma[j + 1] - soma[j]).max(1e-6)).clamp(0.0, 1.0);
        Reta(fino[j], fino[j + 1]).em(t)
    })
}

fn algarismos() -> &'static [Algarismo; 10] {
    static A: OnceLock<[Algarismo; 10]> = OnceLock::new();
    A.get_or_init(|| {
        let faz = |larg: f32, p: &[Parte]| Algarismo { larg, pontos: repartir(p) };
        let seis = [Curva((0.44, 0.0), (0.21, 0.17), (0.0, 0.42), (0.0, 0.69)), Arco((0.28, 0.69), (0.28, 0.31), 180.0, -180.0, 2.08)];
        let seis = faz(0.56, &seis);
        // o nove é o seis de cabeça para baixo, percorrido ao contrário
        let nove = std::array::from_fn(|i| {
            let p = seis.pontos[PONTOS - 1 - i];
            (0.56 - p.0, 1.0 - p.1)
        });
        [
            faz(0.56, &[Arco((0.28, 0.5), (0.28, 0.5), -90.0, -450.0, 2.35)]),
            faz(0.25, &[Curva((0.0, 0.215), (0.09, 0.16), (0.18, 0.09), (0.25, 0.0)), Reta((0.25, 0.0), (0.25, 1.0))]),
            faz(
                0.56,
                &[
                    Curva((0.015, 0.265), (0.02, 0.10), (0.13, 0.0), (0.28, 0.0)),
                    Curva((0.28, 0.0), (0.44, 0.0), (0.545, 0.105), (0.545, 0.255)),
                    Curva((0.545, 0.255), (0.545, 0.40), (0.46, 0.50), (0.34, 0.625)),
                    Curva((0.34, 0.625), (0.22, 0.75), (0.10, 0.87), (0.0, 1.0)),
                    Reta((0.0, 1.0), (0.57, 1.0)),
                ],
            ),
            faz(
                0.56,
                &[
                    Curva((0.03, 0.175), (0.075, 0.065), (0.16, 0.0), (0.275, 0.0)),
                    Curva((0.275, 0.0), (0.42, 0.0), (0.525, 0.095), (0.525, 0.23)),
                    Curva((0.525, 0.23), (0.525, 0.37), (0.42, 0.455), (0.235, 0.455)),
                    Curva((0.235, 0.455), (0.44, 0.455), (0.56, 0.565), (0.56, 0.725)),
                    Curva((0.56, 0.725), (0.56, 0.89), (0.44, 1.0), (0.27, 1.0)),
                    Curva((0.27, 1.0), (0.13, 1.0), (0.035, 0.92), (0.0, 0.80)),
                ],
            ),
            faz(0.62, &[Reta((0.62, 0.70), (0.0, 0.70)), Reta((0.0, 0.70), (0.44, 0.0)), Reta((0.44, 0.0), (0.44, 1.0))]),
            faz(
                0.56,
                &[
                    Reta((0.51, 0.0), (0.095, 0.0)),
                    Reta((0.095, 0.0), (0.055, 0.455)),
                    Curva((0.055, 0.455), (0.11, 0.395), (0.19, 0.36), (0.285, 0.36)),
                    Curva((0.285, 0.36), (0.45, 0.36), (0.56, 0.49), (0.56, 0.67)),
                    Curva((0.56, 0.67), (0.56, 0.87), (0.445, 1.0), (0.265, 1.0)),
                    Curva((0.265, 1.0), (0.13, 1.0), (0.035, 0.925), (0.0, 0.81)),
                ],
            ),
            seis,
            faz(0.55, &[Reta((0.0, 0.0), (0.55, 0.0)), Curva((0.55, 0.0), (0.40, 0.29), (0.25, 0.62), (0.185, 1.0))]),
            faz(0.55, &[Arco((0.275, 0.235), (0.225, 0.235), 90.0, -270.0, 2.05), Arco((0.275, 0.725), (0.275, 0.275), -90.0, 270.0, 2.05)]),
            Algarismo { larg: 0.56, pontos: nove },
        ]
    })
}

/// Para cada ponto de uma folha, a distância até a borda dos números (negativa dentro deles).
pub struct Mapa {
    pub larg: usize,
    pub alt: usize,
    /// Tamanho da folha e onde ela fica: `x` a partir do meio, `y` a partir do alto dos números.
    pub tam: (f32, f32),
    pub canto: (f32, f32),
    /// De 0 a 65535, valendo de -64 a 64.
    pub v: Vec<u16>,
}

/// Desenha a hora. `antes` é a hora que estava na tela e `k`, o quanto ela já virou (0 a 1).
/// `passo` é quantas unidades cabem em um ponto da folha.
pub fn mapa(hora: &str, antes: Option<&str>, k: f32, altura: f32, raio: f32, passo: f32) -> Mapa {
    let antes: Vec<char> = antes.filter(|a| a.len() == hora.len()).unwrap_or(hora).chars().collect();
    let (mut tracos, mut bolas, mut x) = (vec![], vec![], 0.0);
    let n = hora.chars().count();
    for (i, c) in hora.chars().enumerate() {
        let (Some(novo), Some(velho)) = (c.to_digit(10), antes[i].to_digit(10)) else {
            bolas.extend([(x, 0.30), (x, 0.73)]);
            x += VAO;
            continue;
        };
        let (a, b) = (&algarismos()[velho as usize], &algarismos()[novo as usize]);
        let p: Vec<P> = a.pontos.iter().zip(&b.pontos).map(|(a, b)| Reta(*a, *b).em(if velho == novo { 1.0 } else { k })).collect();
        tracos.extend(p.windows(2).map(|w| [x + w[0].0, w[0].1, x + w[1].0, w[1].1]));
        x += a.larg + (b.larg - a.larg) * k + if i + 1 < n { VAO } else { 0.0 };
    }
    let (total, folga) = (x * altura, raio + ALCANCE);
    let tam = (total + 2.0 * folga, altura + 2.0 * folga);
    let (larg, alt) = ((tam.0 / passo).ceil() as usize + 1, (tam.1 / passo).ceil() as usize + 1);
    // menor distância ao quadrado até o meio de um traço
    let longe = folga * folga;
    let mut q = vec![longe; larg * alt];
    let mut marca = |x0: f32, y0: f32, x1: f32, y1: f32, tira: f32| {
        let [x0, x1] = [x0, x1].map(|v| v * altura + folga);
        let [y0, y1] = [y0, y1].map(|v| v * altura + folga);
        let faixa = |a: f32, b: f32, n: usize| {
            let v = |x: f32| ((x / passo).max(0.0) as usize).min(n);
            v(a.min(b) - folga)..v(a.max(b) + folga + passo)
        };
        let (dx, dy) = (x1 - x0, y1 - y0);
        let comp = 1.0 / (dx * dx + dy * dy).max(1e-6);
        for iy in faixa(y0, y1, alt) {
            let py = (iy as f32 + 0.5) * passo - y0;
            let r = faixa(x0, x1, larg);
            let (ini, linha) = (r.start, &mut q[iy * larg..][r]);
            for (i, d) in linha.iter_mut().enumerate() {
                let px = ((ini + i) as f32 + 0.5) * passo - x0;
                let t = ((px * dx + py * dy) * comp).clamp(0.0, 1.0);
                let (ex, ey) = (px - dx * t, py - dy * t);
                let mut e = ex * ex + ey * ey;
                if tira > 0.0 {
                    // as bolinhas são um pouco mais grossas que o traço
                    let m = (e.sqrt() - tira).max(0.0);
                    e = m * m;
                }
                *d = d.min(e);
            }
        }
    };
    for t in &tracos {
        marca(t[0], t[1], t[2], t[3], 0.0);
    }
    for b in &bolas {
        marca(b.0, b.1, b.0, b.1, raio * 0.14);
    }
    let v = q.iter().map(|d| ((d.sqrt() - raio + 64.0) * (65535.0 / 128.0)).clamp(0.0, 65535.0) as u16).collect();
    Mapa { larg, alt, tam: (larg as f32 * passo, alt as f32 * passo), canto: (-total / 2.0 - folga, -folga), v }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn todos_cabem_na_altura() {
        for (n, a) in algarismos().iter().enumerate() {
            for p in &a.pontos {
                assert!((-0.02..=1.02).contains(&p.1) && (-0.02..=a.larg + 0.02).contains(&p.0), "{n}: {p:?}");
            }
            // pontos à mesma distância uns dos outros; em uma quina, a linha reta entre dois é menor
            let d: Vec<f32> = a.pontos.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).collect();
            let (menor, maior) = d.iter().fold((9.0f32, 0.0f32), |m, v| (m.0.min(*v), m.1.max(*v)));
            assert!(maior < 0.07 && menor > maior * 0.4, "{n}: {menor} {maior}");
        }
    }

    #[test]
    fn dentro_fora_e_no_meio_da_virada() {
        let em = |m: &Mapa, x: f32, y: f32, passo: f32| {
            let (ix, iy) = (((x - m.canto.0) / passo) as usize, ((y - m.canto.1) / passo) as usize);
            m.v[iy * m.larg + ix] as f32 * 128.0 / 65535.0 - 64.0
        };
        let m = mapa("11:11", None, 1.0, 200.0, 18.0, 2.0);
        // a perna do primeiro 1: dentro no meio dela, fora ao lado
        let total = (0.25 * 4.0 + 0.275 * 4.0) * 200.0;
        let x = -total / 2.0 + 0.25 * 200.0;
        assert!((em(&m, x, 100.0, 2.0) + 18.0).abs() < 1.6);
        assert!((em(&m, x + 18.0, 100.0, 2.0)).abs() < 2.0);
        assert!(em(&m, x + 27.0, 100.0, 2.0) > 6.0);
        // longe de tudo, a distância para de crescer
        assert!(em(&m, m.canto.0 + 2.0, m.canto.1 + 2.0, 2.0) >= ALCANCE - 0.1);
        // no começo e no fim da virada, é igual à hora parada
        let iguais = |a: &Mapa, b: &Mapa| a.larg == b.larg && a.v.iter().zip(&b.v).all(|(a, b)| a.abs_diff(*b) < 8);
        let (a, b) = (mapa("09:59", None, 1.0, 200.0, 18.0, 2.0), mapa("10:00", Some("09:59"), 0.0, 200.0, 18.0, 2.0));
        assert!(iguais(&a, &b));
        let (a, b) = (mapa("10:00", None, 1.0, 200.0, 18.0, 2.0), mapa("10:00", Some("09:59"), 1.0, 200.0, 18.0, 2.0));
        assert!(iguais(&a, &b));
        // horas com tamanhos diferentes trocam direto
        assert!(iguais(&mapa("10:00", Some("9:59"), 0.0, 200.0, 18.0, 2.0), &a));
    }
}
