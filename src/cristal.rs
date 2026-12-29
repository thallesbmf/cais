//! Vidro de verdade: mostra, desfocado, o que estiver atrás da janela. Quem desfoca é o próprio
//! Windows, na placa de vídeo, então acompanha vídeos e janelas em movimento sem custo aqui.
//!
//! Cada vidro é uma janela separada, logo abaixo da janela desenhada por nós. Há dois jeitos de
//! pedir o desfoque, e nem todo computador aceita os dois; `Olho` confere se funcionou.
use windows::core::*;
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub const CLASSE: PCWSTR = w!("CaisVidro");

/// O compositor do Windows; um só para todos os vidros.
pub struct Oficina {
    c: Compositor,
    _fila: DispatcherQueueController,
}

impl Oficina {
    pub fn nova() -> Result<Oficina> {
        let o = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // carregada na hora: onde ela falta, o Cais abre sem o vidro
        type Criar = unsafe extern "system" fn(DispatcherQueueOptions, *mut *mut core::ffi::c_void) -> HRESULT;
        let fila = unsafe {
            let d = LoadLibraryExW(w!("coremessaging.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let f = GetProcAddress(d, s!("CreateDispatcherQueueController")).ok_or_else(Error::from_win32)?;
            let criar: Criar = std::mem::transmute(f);
            let mut p = std::ptr::null_mut();
            criar(o, &mut p).ok()?;
            DispatcherQueueController::from_raw(p)
        };
        Ok(Oficina { c: Compositor::new()?, _fila: fila })
    }
}

/// Onde o vidro fica, em pixels da tela.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placa {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub raio: f32,
    pub alfa: f32,
}

/// Como pedir o desfoque ao Windows, do melhor para o mais simples.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Modo {
    /// O compositor: bordas lisas em qualquer formato.
    Compositor,
    /// O efeito antigo das janelas, recortado no formato da placa.
    Acento,
    /// Nenhum dos dois funciona aqui.
    Nenhum,
}

impl Modo {
    pub fn seguinte(self) -> Modo {
        match self {
            Modo::Compositor => Modo::Acento,
            _ => Modo::Nenhum,
        }
    }
}

enum Fundo {
    Compositor { _alvo: DesktopWindowTarget, visual: SpriteVisual, corte: RectangleClip },
    Acento,
}

pub struct Cristal {
    h: HWND,
    fundo: Fundo,
    janela: RECT,
    placa: Option<Placa>,
    visivel: bool,
}

/// Liga o desfoque antigo. A chamada não é documentada, mas é a mesma desde o Windows 10.
unsafe fn acentuar(h: HWND) -> Result<()> {
    #[repr(C)]
    struct Politica {
        estado: i32,
        opcoes: u32,
        cor: u32,
        animacao: u32,
    }
    #[repr(C)]
    struct Dado {
        qual: u32,
        valor: *mut core::ffi::c_void,
        tam: usize,
    }
    type Definir = unsafe extern "system" fn(HWND, *mut Dado) -> BOOL;
    unsafe {
        let d = GetModuleHandleW(w!("user32.dll"))?;
        let f = GetProcAddress(d, s!("SetWindowCompositionAttribute")).ok_or_else(Error::from_win32)?;
        let definir: Definir = std::mem::transmute(f);
        // 4 = acrílico, com uma tinta quase transparente
        let mut p = Politica { estado: 4, opcoes: 0, cor: 0x01000000, animacao: 0 };
        let mut v = Dado { qual: 19, valor: &mut p as *mut _ as *mut _, tam: size_of::<Politica>() };
        definir(h, &mut v).ok()
    }
}

impl Cristal {
    pub fn novo(o: &Oficina, titulo: PCWSTR, modo: Modo) -> Result<Cristal> {
        unsafe {
            let inst = GetModuleHandleW(None)?;
            let ex = if modo == Modo::Compositor { WS_EX_NOREDIRECTIONBITMAP } else { WINDOW_EX_STYLE(0) };
            let h = CreateWindowExW(
                ex | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                CLASSE,
                titulo,
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(inst.into()),
                None,
            )?;
            let montar = || -> Result<Fundo> {
                let sim = BOOL(1);
                let p = &sim as *const BOOL as *const _;
                let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, p, 4);
                if modo != Modo::Compositor {
                    acentuar(h)?;
                    return Ok(Fundo::Acento);
                }
                // sem isto o Windows entrega um fundo preto em vez do que está atrás
                DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, p, 4)?;
                let alvo = o.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
                let visual = o.c.CreateSpriteVisual()?;
                visual.SetBrush(&o.c.CreateHostBackdropBrush()?)?;
                let corte = o.c.CreateRectangleClip()?;
                visual.SetClip(&corte)?;
                alvo.SetRoot(&visual)?;
                Ok(Fundo::Compositor { _alvo: alvo, visual, corte })
            };
            match montar() {
                Ok(fundo) => Ok(Cristal { h, fundo, janela: RECT::default(), placa: None, visivel: false }),
                Err(e) => {
                    let _ = DestroyWindow(h);
                    Err(e)
                }
            }
        }
    }

    /// Põe o vidro no lugar. `espaco` é a área reservada, que muda pouco; `p` é a placa em si.
    pub fn por(&mut self, espaco: RECT, p: Placa, abaixo_de: HWND) {
        let antes = self.placa.replace(p);
        let janela = match self.fundo {
            Fundo::Compositor { .. } => espaco,
            Fundo::Acento => {
                let (x, y) = (p.x.round() as i32, p.y.round() as i32);
                RECT { left: x, top: y, right: x + p.w.round().max(1.0) as i32, bottom: y + p.h.round().max(1.0) as i32 }
            }
        };
        if self.janela != janela {
            let (w, h) = (janela.right - janela.left, janela.bottom - janela.top);
            let mudou = (w, h) != (self.janela.right - self.janela.left, self.janela.bottom - self.janela.top);
            self.janela = janela;
            unsafe {
                let _ = SetWindowPos(self.h, Some(abaixo_de), janela.left, janela.top, w, h, SWP_NOACTIVATE);
                if mudou && matches!(self.fundo, Fundo::Acento) {
                    let d = (p.raio * 2.0) as i32;
                    SetWindowRgn(self.h, Some(CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d)), true);
                }
            }
        }
        if let (true, Fundo::Compositor { visual, corte, .. }) = (antes != Some(p), &self.fundo) {
            let r = Vector2 { X: p.raio, Y: p.raio };
            let _ = visual.SetSize(Vector2 { X: p.w.max(0.0), Y: p.h.max(0.0) });
            let _ = visual.SetOffset(Vector3 { X: p.x - janela.left as f32, Y: p.y - janela.top as f32, Z: 0.0 });
            let _ = visual.SetOpacity(p.alfa.clamp(0.0, 1.0));
            let _ = corte.SetRight(p.w.max(0.0)).and_then(|_| corte.SetBottom(p.h.max(0.0)));
            for f in [
                RectangleClip::SetTopLeftRadius,
                RectangleClip::SetTopRightRadius,
                RectangleClip::SetBottomLeftRadius,
                RectangleClip::SetBottomRightRadius,
            ] {
                let _ = f(corte, r);
            }
        }
        self.mostrar(p.alfa > 0.02, abaixo_de);
    }

    pub fn mostrar(&mut self, sim: bool, abaixo_de: HWND) {
        if self.visivel == sim {
            return;
        }
        self.visivel = sim;
        unsafe {
            let _ = ShowWindow(self.h, if sim { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        self.para_baixo_de(abaixo_de);
    }

    /// Olha a tela para saber se o Windows entregou mesmo o que está atrás. Onde ele não consegue
    /// (sem placa de vídeo, por exemplo) o vidro sai preto. `tinta` é o brilho do que foi pintado
    /// por cima. `None`: ainda não dá para dizer.
    pub fn funciona(&self, tinta: u32) -> Option<bool> {
        let p = self.placa.filter(|p| self.visivel && p.alfa > 0.99)?;
        let claro = |x: f32, y: f32| unsafe {
            let dc = GetDC(None);
            let c = GetPixel(dc, x as i32, y as i32).0;
            ReleaseDC(None, dc);
            (c & 255).max((c >> 8) & 255).max((c >> 16) & 255)
        };
        // a beirada da placa, antes do primeiro ícone, contra o que está logo do lado de fora
        let olhar = |d: f32| {
            [0.35, 0.5, 0.65].map(|f| match p.h > p.w {
                true => claro(p.x + p.w * f, p.y + d),
                false => claro(p.x + d, p.y + p.h * f),
            })
        };
        let dentro = olhar(4.0).into_iter().max()?;
        let fora = olhar(-26.0).into_iter().min()?;
        match (dentro, fora) {
            (d, _) if d > tinta + 22 => Some(true),
            (_, f) if f > 60 => Some(false),
            _ => None,
        }
    }

    /// Mantém o vidro colado por baixo da janela dona dele.
    pub fn para_baixo_de(&self, dona: HWND) {
        if self.visivel {
            unsafe {
                let _ = SetWindowPos(self.h, Some(dona), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

impl Drop for Cristal {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.h);
        }
    }
}
