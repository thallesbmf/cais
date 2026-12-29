//! Animações: molas (com balanço) e aproximações suaves.

/// Uma mola: puxa `v` até `alvo` com um pouco de balanço no fim.
#[derive(Clone, Copy, Debug)]
pub struct Mola {
    pub v: f32,
    pub alvo: f32,
    vel: f32,
    rigidez: f32,
    amortecimento: f32,
    folga: f32,
}

impl Mola {
    pub fn nova(v: f32, rigidez: f32, amortecimento: f32) -> Self {
        Mola { v, alvo: v, vel: 0.0, rigidez, amortecimento, folga: 0.05 }
    }
    /// Para valores de 0 a 1, que precisam de uma folga menor.
    pub fn fina(mut self) -> Self {
        self.folga = 0.002;
        self
    }
    pub fn ir(&mut self, alvo: f32) {
        self.alvo = alvo;
    }
    pub fn saltar(&mut self, v: f32) {
        self.v = v;
        self.alvo = v;
        self.vel = 0.0;
    }
    /// Dá um tranco: soma na velocidade, por segundo.
    pub fn empurrar(&mut self, v: f32) {
        self.vel += v;
    }
    pub fn parada(&self) -> bool {
        self.v == self.alvo && self.vel == 0.0
    }
    /// Avança `dt` segundos. Devolve `true` enquanto ainda se mexe.
    pub fn passo(&mut self, dt: f32) -> bool {
        if self.parada() {
            return false;
        }
        let n = (dt / 0.004).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as i32 {
            let a = -self.rigidez * (self.v - self.alvo) - self.amortecimento * self.vel;
            self.vel += a * h;
            self.v += self.vel * h;
        }
        if (self.v - self.alvo).abs() < self.folga && self.vel.abs() < self.folga * 10.0 {
            self.v = self.alvo;
            self.vel = 0.0;
        }
        true
    }
}

/// Aproximação sem balanço, boa para transparência e realces.
#[derive(Clone, Copy, Debug)]
pub struct Suave {
    pub v: f32,
    pub alvo: f32,
    rapidez: f32,
}

impl Suave {
    pub fn nova(v: f32, rapidez: f32) -> Self {
        Suave { v, alvo: v, rapidez }
    }
    pub fn ir(&mut self, alvo: f32) {
        self.alvo = alvo;
    }
    pub fn saltar(&mut self, v: f32) {
        self.v = v;
        self.alvo = v;
    }
    pub fn passo(&mut self, dt: f32) -> bool {
        if self.v == self.alvo {
            return false;
        }
        self.v += (self.alvo - self.v) * (1.0 - (-dt * self.rapidez).exp());
        if (self.v - self.alvo).abs() < 0.004 {
            self.v = self.alvo;
        }
        true
    }
}

pub fn mistura(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// 0 antes de `a`, 1 depois de `b`, curva suave no meio.
pub fn degrau(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
