//! Vidro de verdade: mostra, desfocado, o que estiver atrás da janela. Quem desfoca é o próprio
//! Windows, na placa de vídeo, então acompanha vídeos e janelas em movimento sem custo aqui.
//!
//! Cada vidro é uma janela separada, logo abaixo da janela desenhada por nós.
use windows::core::*;
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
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

pub struct Cristal {
    h: HWND,
    _alvo: DesktopWindowTarget,
    visual: SpriteVisual,
    corte: RectangleClip,
    janela: RECT,
    placa: Option<Placa>,
    visivel: bool,
}

impl Cristal {
    pub fn novo(o: &Oficina, titulo: PCWSTR) -> Result<Cristal> {
        unsafe {
            let inst = GetModuleHandleW(None)?;
            let h = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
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
            let montar = || -> Result<Cristal> {
                let sim = BOOL(1);
                let p = &sim as *const BOOL as *const _;
                // sem isto o Windows entrega um fundo preto em vez do que está atrás
                DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, p, 4)?;
                let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, p, 4);
                let alvo = o.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
                let visual = o.c.CreateSpriteVisual()?;
                visual.SetBrush(&o.c.CreateHostBackdropBrush()?)?;
                let corte = o.c.CreateRectangleClip()?;
                visual.SetClip(&corte)?;
                alvo.SetRoot(&visual)?;
                Ok(Cristal { h, _alvo: alvo, visual, corte, janela: RECT::default(), placa: None, visivel: false })
            };
            montar().inspect_err(|_| _ = DestroyWindow(h))
        }
    }

    /// Põe o vidro no lugar. `janela` é o espaço reservado, que muda pouco; `p` é a placa em si.
    pub fn por(&mut self, janela: RECT, p: Placa, abaixo_de: HWND) {
        if self.janela != janela {
            self.janela = janela;
            self.placa = None;
            unsafe {
                let (w, h) = (janela.right - janela.left, janela.bottom - janela.top);
                let _ = SetWindowPos(self.h, Some(abaixo_de), janela.left, janela.top, w, h, SWP_NOACTIVATE);
            }
        }
        if self.placa != Some(p) {
            self.placa = Some(p);
            let r = Vector2 { X: p.raio, Y: p.raio };
            let _ = self.visual.SetSize(Vector2 { X: p.w.max(0.0), Y: p.h.max(0.0) });
            let _ = self.visual.SetOffset(Vector3 { X: p.x - janela.left as f32, Y: p.y - janela.top as f32, Z: 0.0 });
            let _ = self.visual.SetOpacity(p.alfa.clamp(0.0, 1.0));
            let c = &self.corte;
            let _ = c.SetRight(p.w.max(0.0)).and_then(|_| c.SetBottom(p.h.max(0.0)));
            for f in [
                RectangleClip::SetTopLeftRadius,
                RectangleClip::SetTopRightRadius,
                RectangleClip::SetBottomLeftRadius,
                RectangleClip::SetBottomRightRadius,
            ] {
                let _ = f(c, r);
            }
        }
        self.mostrar(p.alfa > 0.0, abaixo_de);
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
