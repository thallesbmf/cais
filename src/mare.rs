//! Desenha a tela de bloqueio na placa de vídeo. O desenho em si está em `mare.hlsl`; aqui ficam a
//! conversa com o Direct3D, as imagens que o desenho usa e o movimento da água.
//!
//! As bibliotecas do Direct3D são carregadas na hora: o resto do Cais nem fica sabendo delas.
use core::ffi::c_void;
use tiny_skia::{IntSize, Pixmap};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::*;

/// Altura da tela imaginária em que tudo é medido.
pub const ALTURA: f32 = 819.0;
/// Onde a água descansa.
pub const PISO: f32 = 574.0;

/// O que o desenho precisa saber a cada quadro. Na mesma ordem do `cbuffer`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Dados {
    pub tela: [f32; 4],
    pub agua: [f32; 4],
    pub caixa: [f32; 4],
    pub numero: [f32; 4],
    pub onde_data: [f32; 4],
    pub onde_cartao: [f32; 4],
    pub geral: [f32; 4],
    pub pingos: [[f32; 4]; 6],
}

/// Uma imagem que já está na placa de vídeo.
pub struct Imagem {
    t: ID3D11Texture2D,
    v: ID3D11ShaderResourceView,
    tam: (u32, u32),
}

pub struct Placa {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
}

pub struct Pintor {
    pub placa: Placa,
    vertice: ID3D11VertexShader,
    ponto: ID3D11PixelShader,
    dados: ID3D11Buffer,
    liso: ID3D11SamplerState,
    pub numeros: Option<Imagem>,
    pub data: Option<Imagem>,
    pub cartao: Option<Imagem>,
}

impl Placa {
    fn por(&self, vaga: &mut Option<Imagem>, mips: bool, tam: (u32, u32), formato: DXGI_FORMAT, passo: u32, bytes: *const c_void) -> Result<()> {
        unsafe {
            if vaga.as_ref().is_none_or(|i| i.tam != tam) {
                *vaga = None;
                let alvo = if mips { D3D11_BIND_RENDER_TARGET.0 } else { 0 };
                let d = D3D11_TEXTURE2D_DESC {
                    Width: tam.0,
                    Height: tam.1,
                    MipLevels: if mips { 0 } else { 1 },
                    ArraySize: 1,
                    Format: formato,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | alvo) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: if mips { D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32 } else { 0 },
                };
                let (mut t, mut v) = (None, None);
                self.dev.CreateTexture2D(&d, None, Some(&mut t))?;
                let t = t.ok_or_else(Error::empty)?;
                self.dev.CreateShaderResourceView(&t, None, Some(&mut v))?;
                *vaga = Some(Imagem { t, v: v.ok_or_else(Error::empty)?, tam });
            }
            let i = vaga.as_ref().ok_or_else(Error::empty)?;
            self.ctx.UpdateSubresource(&i.t, 0, None, bytes, passo, 0);
            if mips {
                self.ctx.GenerateMips(&i.v);
            }
        }
        Ok(())
    }

    /// Põe uma imagem na placa. Ela guarda também versões menores de si mesma, que são as desfocadas.
    pub fn imagem(&self, vaga: &mut Option<Imagem>, p: &Pixmap) -> Result<()> {
        self.por(vaga, true, (p.width(), p.height()), DXGI_FORMAT_B8G8R8A8_UNORM, p.width() * 4, p.data().as_ptr() as *const _)
    }

    pub fn mapa(&self, vaga: &mut Option<Imagem>, m: &crate::numeros::Mapa) -> Result<()> {
        self.por(vaga, false, (m.larg as u32, m.alt as u32), DXGI_FORMAT_R16_UNORM, m.larg as u32 * 2, m.v.as_ptr() as *const _)
    }
}

/// Uma função de uma biblioteca do Windows. Quem chama diz o formato dela.
unsafe fn da_dll<F: Copy>(dll: PCWSTR, nome: PCSTR) -> Result<F> {
    unsafe {
        let d = LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).or_else(|_| LoadLibraryW(dll))?;
        let f = GetProcAddress(d, nome).ok_or_else(Error::from_win32)?;
        Ok(std::mem::transmute_copy(&f))
    }
}

/// O desenho pronto para a placa de vídeo. No programa publicado ele já vem compilado.
#[cfg(mare_pronta)]
fn desenhos() -> Result<[Vec<u8>; 2]> {
    Ok([include_bytes!(concat!(env!("OUT_DIR"), "/vertice.cso")).to_vec(), include_bytes!(concat!(env!("OUT_DIR"), "/ponto.cso")).to_vec()])
}

#[cfg(not(mare_pronta))]
fn desenhos() -> Result<[Vec<u8>; 2]> {
    Ok([compilar(s!("vertice"), s!("vs_4_0"))?, compilar(s!("ponto"), s!("ps_4_0"))?])
}

#[cfg(not(mare_pronta))]
fn compilar(entrada: PCSTR, alvo: PCSTR) -> Result<Vec<u8>> {
    type Compilar = unsafe extern "system" fn(
        *const c_void,
        usize,
        PCSTR,
        *const c_void,
        *const c_void,
        PCSTR,
        PCSTR,
        u32,
        u32,
        *mut Option<ID3DBlob>,
        *mut Option<ID3DBlob>,
    ) -> HRESULT;
    let fonte = include_str!("mare.hlsl");
    let (mut pronto, mut erros) = (None, None);
    let bytes = |b: &ID3DBlob| unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }.to_vec();
    unsafe {
        let f: Compilar = da_dll(w!("d3dcompiler_47.dll"), s!("D3DCompile"))?;
        let n = std::ptr::null();
        let r = f(fonte.as_ptr() as *const _, fonte.len(), s!("mare"), n, n, entrada, alvo, 0, 0, &mut pronto, &mut erros);
        if let (Err(_), Some(e)) = (r.ok(), &erros) {
            crate::log!("desenho da maré: {}", String::from_utf8_lossy(&bytes(e)));
        }
        r.ok()?;
    }
    pronto.map(|p| bytes(&p)).ok_or_else(Error::empty)
}

impl Pintor {
    pub fn novo() -> Result<Pintor> {
        type Criar = unsafe extern "system" fn(
            *mut c_void,
            D3D_DRIVER_TYPE,
            HMODULE,
            D3D11_CREATE_DEVICE_FLAG,
            *const D3D_FEATURE_LEVEL,
            u32,
            u32,
            *mut Option<ID3D11Device>,
            *mut D3D_FEATURE_LEVEL,
            *mut Option<ID3D11DeviceContext>,
        ) -> HRESULT;
        unsafe {
            let criar: Criar = da_dll(w!("d3d11.dll"), s!("D3D11CreateDevice"))?;
            let niveis = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
            let (mut dev, mut ctx, mut nivel) = (None, None, D3D_FEATURE_LEVEL::default());
            let mut r = Err(Error::empty());
            // sem placa de vídeo, o próprio Windows sabe desenhar no processador
            for tipo in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                r = criar(std::ptr::null_mut(), tipo, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, niveis.as_ptr(), 3, D3D11_SDK_VERSION, &mut dev, &mut nivel, &mut ctx).ok();
                if r.is_ok() {
                    crate::log!("maré: placa {} nível {:x}", if tipo == D3D_DRIVER_TYPE_WARP { "imitada" } else { "de vídeo" }, nivel.0);
                    break;
                }
            }
            r?;
            let (dev, ctx) = (dev.ok_or_else(Error::empty)?, ctx.ok_or_else(Error::empty)?);
            let [v, p] = desenhos()?;
            let (mut vertice, mut ponto, mut dados, mut liso) = (None, None, None, None);
            dev.CreateVertexShader(&v, None, Some(&mut vertice))?;
            dev.CreatePixelShader(&p, None, Some(&mut ponto))?;
            let d = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Dados>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            dev.CreateBuffer(&d, None, Some(&mut dados))?;
            let borda = D3D11_TEXTURE_ADDRESS_CLAMP;
            let s = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: borda,
                AddressV: borda,
                AddressW: borda,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: D3D11_FLOAT32_MAX,
                ..Default::default()
            };
            dev.CreateSamplerState(&s, Some(&mut liso))?;
            let falta = Error::empty;
            Ok(Pintor {
                vertice: vertice.ok_or_else(falta)?,
                ponto: ponto.ok_or_else(falta)?,
                dados: dados.ok_or_else(falta)?,
                liso: liso.ok_or_else(falta)?,
                numeros: None,
                data: None,
                cartao: None,
                placa: Placa { dev, ctx },
            })
        }
    }

    fn desenhar(&self, alvo: &ID3D11RenderTargetView, tam: (u32, u32), papel: Option<&Imagem>, d: &Dados) {
        let c = &self.placa.ctx;
        unsafe {
            c.UpdateSubresource(&self.dados, 0, None, d as *const Dados as *const _, 0, 0);
            c.OMSetRenderTargets(Some(&[Some(alvo.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: tam.0 as f32, Height: tam.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vertice, None);
            c.PSSetShader(&self.ponto, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.dados.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.liso.clone())]));
            let v = [papel, self.numeros.as_ref(), self.data.as_ref(), self.cartao.as_ref()].map(|i| i.map(|i| i.v.clone()));
            c.PSSetShaderResources(0, Some(&v));
            c.Draw(3, 0);
        }
    }

    /// Desenha um quadro na janela. Volta quando o monitor estiver pronto para o próximo.
    pub fn quadro(&self, j: &Janela, d: &Dados, espera: u32) -> Result<()> {
        self.desenhar(&j.alvo, j.tam, j.papel.as_ref(), d);
        unsafe { j.cadeia.Present(espera, DXGI_PRESENT(0)).ok() }
    }

    /// Desenha em uma imagem, fora da tela.
    pub fn retrato(&self, tam: (u32, u32), papel: Option<&Imagem>, d: &Dados) -> Result<Pixmap> {
        let (dev, ctx) = (&self.placa.dev, &self.placa.ctx);
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC {
                Width: tam.0,
                Height: tam.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let (mut t, mut v, mut copia) = (None, None, None);
            dev.CreateTexture2D(&desc, None, Some(&mut t))?;
            let t = t.ok_or_else(Error::empty)?;
            dev.CreateRenderTargetView(&t, None, Some(&mut v))?;
            self.desenhar(&v.ok_or_else(Error::empty)?, tam, papel, d);
            (desc.Usage, desc.BindFlags, desc.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
            dev.CreateTexture2D(&desc, None, Some(&mut copia))?;
            let copia = copia.ok_or_else(Error::empty)?;
            ctx.CopyResource(&copia, &t);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&copia, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut b = Vec::with_capacity((tam.0 * tam.1 * 4) as usize);
            for y in 0..tam.1 as usize {
                let l = (m.pData as *const u8).add(y * m.RowPitch as usize);
                b.extend_from_slice(std::slice::from_raw_parts(l, tam.0 as usize * 4));
            }
            ctx.Unmap(&copia, 0);
            IntSize::from_wh(tam.0, tam.1).and_then(|t| Pixmap::from_vec(b, t)).ok_or_else(Error::empty)
        }
    }
}

/// O lado da placa de vídeo de uma janela.
pub struct Janela {
    cadeia: IDXGISwapChain1,
    alvo: ID3D11RenderTargetView,
    pub tam: (u32, u32),
    pub papel: Option<Imagem>,
    /// Quem mistura a janela com o que está atrás dela. Sem isso, ela é toda opaca.
    mistura: Option<(IDCompositionDevice, IDCompositionTarget, IDCompositionVisual)>,
}

impl Janela {
    pub fn nova(p: &Pintor, h: HWND, tam: (u32, u32)) -> Result<Janela> {
        unsafe {
            let dev = &p.placa.dev;
            let dx: IDXGIDevice1 = dev.cast()?;
            let _ = dx.SetMaximumFrameLatency(1);
            let fab: IDXGIFactory2 = dx.GetAdapter()?.GetParent()?;
            let d = DXGI_SWAP_CHAIN_DESC1 {
                Width: tam.0,
                Height: tam.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let transparente = || -> Result<_> {
                type Criar = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
                let criar: Criar = da_dll(w!("dcomp.dll"), s!("DCompositionCreateDevice"))?;
                let c = fab.CreateSwapChainForComposition(dev, &d, None)?;
                let mut q = std::ptr::null_mut();
                criar(dx.as_raw(), &IDCompositionDevice::IID, &mut q).ok()?;
                let dc = IDCompositionDevice::from_raw(q);
                let alvo = dc.CreateTargetForHwnd(h, true)?;
                let v = dc.CreateVisual()?;
                v.SetContent(&c)?;
                alvo.SetRoot(&v)?;
                dc.Commit()?;
                Ok((c, (dc, alvo, v)))
            };
            let (cadeia, mistura) = match transparente() {
                Ok((c, m)) => (c, Some(m)),
                Err(e) => {
                    crate::log!("maré sem transparência: {e}");
                    let d = DXGI_SWAP_CHAIN_DESC1 { AlphaMode: DXGI_ALPHA_MODE_UNSPECIFIED, ..d };
                    (fab.CreateSwapChainForHwnd(dev, h, &d, None, None)?, None)
                }
            };
            let b: ID3D11Texture2D = cadeia.GetBuffer(0)?;
            let mut alvo = None;
            dev.CreateRenderTargetView(&b, None, Some(&mut alvo))?;
            Ok(Janela { cadeia, alvo: alvo.ok_or_else(Error::empty)?, tam, papel: None, mistura })
        }
    }

    pub fn transparente(&self) -> bool {
        self.mistura.is_some()
    }
}

/// Como a água está em um instante.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agua {
    pub linha: f32,
    /// Quanto a borda dela balança.
    pub balanco: f32,
    /// Acima dela já é a tela de bloqueio, e não mais a área de trabalho.
    pub cena: bool,
}

/// Tempo da maré subindo até cobrir tudo, na entrada e na saída.
pub const ENCHE: f32 = 0.85;
pub const ENCHE_SAIDA: f32 = 0.5;
/// Tempo até a tela ficar livre depois que a saída começou.
pub const SAIDA: f32 = ENCHE_SAIDA + 0.95;

fn vaivem(x: f32) -> f32 {
    0.5 - 0.5 * (std::f32::consts::PI * x.clamp(0.0, 1.0)).cos()
}

/// A maré sobe por cima de tudo e, quando baixa até o lugar dela, deixa o relógio.
pub fn chegando(t: f32) -> Agua {
    if t < ENCHE {
        let k = vaivem(t / ENCHE);
        return Agua { linha: ALTURA + 24.0 - (ALTURA + 70.0) * k, balanco: 15.0, cena: false };
    }
    // baixa com um pouco de embalo, e a água ainda oscila antes de parar
    let (u, a, b) = (t - ENCHE, 4.0f32, 4.4f32);
    let resto = (-a * u).exp() * ((b * u).cos() + a / b * (b * u).sin());
    Agua { linha: PISO - (PISO + 46.0) * resto, balanco: 1.1 + 13.0 * (-u * 1.7).exp(), cena: true }
}

/// Sobe de novo e vai embora, deixando a área de trabalho.
pub fn saindo(t: f32, de: f32) -> Agua {
    if t < ENCHE_SAIDA {
        let k = vaivem(t / ENCHE_SAIDA);
        return Agua { linha: de - (de + 46.0) * k, balanco: 1.1 + 12.0 * k, cena: true };
    }
    let u = (t - ENCHE_SAIDA) / (SAIDA - ENCHE_SAIDA);
    Agua { linha: -46.0 + (ALTURA + 80.0) * u.powf(1.7), balanco: 14.0, cena: false }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_mare_vai_e_volta_sem_pulos() {
        let anda = |f: &dyn Fn(f32) -> Agua, ate: f32| {
            let mut antes = f(0.0);
            let mut t = 0.0;
            while t < ate {
                t += 1.0 / 240.0;
                let a = f(t);
                assert!((a.linha - antes.linha).abs() < 16.0, "{t}: {antes:?} {a:?}");
                if a.cena != antes.cena {
                    // só troca o que há atrás com a tela toda coberta
                    assert!(a.linha + a.balanco < 0.0 && antes.linha + antes.balanco < 0.0, "{t}: {antes:?} {a:?}");
                }
                antes = a;
            }
            antes
        };
        assert!(chegando(0.0).linha > ALTURA);
        let fim = anda(&chegando, 6.0);
        assert!((fim.linha - PISO).abs() < 0.5 && fim.balanco < 1.2);
        let fim = anda(&|t| saindo(t, PISO), SAIDA);
        assert!(fim.linha - fim.balanco > ALTURA);
        // sair logo na chegada também não dá pulo
        assert_eq!(saindo(0.0, chegando(1.3).linha).linha, chegando(1.3).linha);
    }

    #[test]
    fn os_dados_tem_o_tamanho_do_cbuffer() {
        assert_eq!(size_of::<Dados>(), 16 * 13);
    }
}
