//! Coloca o ícone e o manifesto dentro do .exe, e deixa pronto o desenho da tela de bloqueio.
fn main() {
    println!("cargo:rerun-if-changed=recursos/cais.ico");
    println!("cargo:rerun-if-changed=recursos/cais.manifest");
    println!("cargo:rerun-if-changed=src/mare.hlsl");
    println!("cargo:rustc-check-cfg=cfg(mare_pronta)");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("recursos/cais.ico", "1")
        .set_manifest_file("recursos/cais.manifest")
        .set("ProductName", "Cais")
        .set("FileDescription", "Cais")
        .set("OriginalFilename", "Cais.exe")
        .set("LegalCopyright", "Thalles Barros")
        .set_language(0x0416);
    if cfg!(target_os = "linux") {
        r.set_windres_path("x86_64-w64-mingw32-windres").set_ar_path("x86_64-w64-mingw32-ar");
    }
    if let Err(e) = r.compile() {
        println!("cargo:warning=sem ícone no .exe: {e}");
    }
    // Compilar o desenho leva um tempo que se sente ao bloquear. Quem sabe fazer isso é o Windows: em
    // outro sistema, o próprio Cais compila quando a tela abre.
    #[cfg(windows)]
    {
        let pasta = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let fonte = std::fs::read("src/mare.hlsl").unwrap();
        for (entrada, alvo) in [("vertice", "vs_4_0"), ("ponto", "ps_4_0")] {
            std::fs::write(pasta.join(format!("{entrada}.cso")), d3d::compilar(&fonte, entrada, alvo)).unwrap();
        }
        println!("cargo:rustc-cfg=mare_pronta");
    }
}

#[cfg(windows)]
mod d3d {
    use std::ffi::{c_char, c_void, CString};
    use std::ptr::{null, null_mut};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(nome: *const c_char) -> *mut c_void;
        fn GetProcAddress(dll: *mut c_void, nome: *const c_char) -> *mut c_void;
    }

    /// ID3DBlob: um pedaço de memória com dono.
    #[repr(C)]
    struct Blob {
        tabela: *const Tabela,
    }

    #[repr(C)]
    struct Tabela {
        _unknown: [usize; 3],
        ponteiro: unsafe extern "system" fn(*mut Blob) -> *const u8,
        tamanho: unsafe extern "system" fn(*mut Blob) -> usize,
    }

    type Compilar = unsafe extern "system" fn(
        *const u8,
        usize,
        *const c_char,
        *const c_void,
        *const c_void,
        *const c_char,
        *const c_char,
        u32,
        u32,
        *mut *mut Blob,
        *mut *mut Blob,
    ) -> i32;

    pub fn compilar(fonte: &[u8], entrada: &str, alvo: &str) -> Vec<u8> {
        let c = |s: &str| CString::new(s).unwrap();
        unsafe {
            let f = GetProcAddress(LoadLibraryA(c("d3dcompiler_47.dll").as_ptr()), c("D3DCompile").as_ptr());
            assert!(!f.is_null(), "sem d3dcompiler_47.dll");
            let f: Compilar = std::mem::transmute(f);
            let (mut pronto, mut erros) = (null_mut::<Blob>(), null_mut::<Blob>());
            let bytes = |b: *mut Blob| std::slice::from_raw_parts(((*(*b).tabela).ponteiro)(b), ((*(*b).tabela).tamanho)(b)).to_vec();
            let maximo = 1 << 15;
            let (nome, e, a) = (c("mare.hlsl"), c(entrada), c(alvo));
            let r = f(fonte.as_ptr(), fonte.len(), nome.as_ptr(), null(), null(), e.as_ptr(), a.as_ptr(), maximo, 0, &mut pronto, &mut erros);
            if r < 0 {
                panic!("mare.hlsl: {}", if erros.is_null() { format!("{r:#x}") } else { String::from_utf8_lossy(&bytes(erros)).into() });
            }
            bytes(pronto)
        }
    }
}
