//! O menu do botão direito na janela de Arquivos, com o desenho do Cais. As opções são as mesmas que
//! o Windows e os outros programas colocam ali: elas chegam prontas em um menu do Windows, que nunca
//! aparece; quem aparece é este.
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::anim::*;
use crate::grafico::*;
use crate::icones::Ico;
use crate::janela::{mouse, Camada};
use crate::texto::*;
use crate::ui::*;

const CLASSE: PCWSTR = w!("CaisMenuJanela");
const L: f32 = 29.0;
const R: f32 = 9.0;
const F: f32 = 6.0;
const MARGEM: f32 = 30.0;
const RAIO: f32 = 13.0;
const MAX: f32 = 330.0;
const VERMELHO: u32 = 0xE5382F;

/// O que muda de quem chama.
pub struct Dono<'a> {
    pub janela: HWND,
    pub escuro: bool,
    pub acento: u32,
    /// Quem fez o menu recebe por aqui os avisos: preencher uma lista, medir e desenhar uma opção.
    pub avisar: &'a dyn Fn(u32, WPARAM, LPARAM),
    /// O ícone de uma opção que veio sem nenhum, e se ela apaga alguma coisa.
    pub enfeite: &'a dyn Fn(u32) -> (Option<Ico>, bool),
}

#[derive(Default)]
struct Item {
    texto: String,
    atalho: String,
    /// A letra que escolhe esta opção.
    tecla: Option<char>,
    ico: Option<Ico>,
    icone: Option<Pixmap>,
    /// A opção inteira, desenhada por quem a fez.
    foto: Option<Pixmap>,
    id: u32,
    sub: Option<HMENU>,
    cinza: bool,
    marcado: bool,
    padrao: bool,
    risco: bool,
    perigo: bool,
}

impl Item {
    fn altura(&self) -> f32 {
        if self.risco { R } else { L }
    }
    fn vale(&self) -> bool {
        !self.risco && !self.cinza
    }
}

/// "&Abrir\tCtrl+O" vira o nome, o atalho e a letra.
fn separar(s: &str) -> (String, String, Option<char>) {
    let (nome, atalho) = s.split_once('\t').unwrap_or((s, ""));
    let (mut n, mut tecla, mut v) = (String::new(), None, nome.chars().peekable());
    while let Some(c) = v.next() {
        match (c, v.peek()) {
            ('&', Some('&')) => {
                n.push('&');
                v.next();
            }
            ('&', Some(l)) => tecla = l.to_lowercase().next(),
            ('&', None) => {}
            _ => n.push(c),
        }
    }
    (n, atalho.to_string(), tecla)
}

/// Pede a quem fez a opção que a desenhe, e tira o fundo liso que veio junto.
fn retratar(d: &Dono, menu: HMENU, i: &MENUITEMINFOW, dpi: u32) -> Option<Pixmap> {
    unsafe {
        let mut m = MEASUREITEMSTRUCT { CtlType: ODT_MENU, itemID: i.wID, itemData: i.dwItemData, ..Default::default() };
        (d.avisar)(WM_MEASUREITEM, WPARAM(0), LPARAM(&mut m as *mut _ as isize));
        let (w, h) = (m.itemWidth.clamp(0, 900) as i32, m.itemHeight.clamp(0, 200) as i32);
        if w == 0 || h == 0 {
            return None;
        }
        let mut t = Tela::nova(w, h)?;
        let fundo = if d.escuro { 0x2C } else { 0xF9 };
        t.bytes().chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[fundo, fundo, fundo, 255]));
        let mut n = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        let _ = SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS.0, n.cbSize, Some(&mut n as *mut _ as *mut _), 0, dpi);
        let letra = CreateFontIndirectW(&n.lfMenuFont);
        let antes = SelectObject(t.dc, letra.into());
        SetBkMode(t.dc, TRANSPARENT);
        SetTextColor(t.dc, COLORREF(if d.escuro { 0xFFFFFF } else { 0 }));
        let mut q = DRAWITEMSTRUCT {
            CtlType: ODT_MENU,
            itemID: i.wID,
            itemAction: ODA_DRAWENTIRE,
            hwndItem: HWND(menu.0),
            hDC: t.dc,
            rcItem: RECT { left: 0, top: 0, right: w, bottom: h },
            itemData: i.dwItemData,
            ..Default::default()
        };
        (d.avisar)(WM_DRAWITEM, WPARAM(0), LPARAM(&mut q as *mut _ as isize));
        let _ = GdiFlush();
        SelectObject(t.dc, antes);
        let _ = DeleteObject(letra.into());
        let b = t.bytes();
        let liso = [b[0], b[1], b[2]];
        let mut p = Pixmap::new(w as u32, h as u32)?;
        let mut algo = false;
        for (s, o) in b.chunks_exact(4).zip(p.data_mut().chunks_exact_mut(4)) {
            let longe = (0..3).map(|k| s[k].abs_diff(liso[k])).max().unwrap_or(0) as u32;
            if longe > 6 {
                algo = true;
                // o que está quase na cor do fundo é beirada de letra: fica só um pouco dela
                let a = (longe * 5).min(255);
                for k in 0..3 {
                    o[k] = (s[k] as u32 * a / 255) as u8;
                }
                o[3] = a as u8;
            }
        }
        algo.then_some(p)
    }
}

fn ler(d: &Dono, menu: HMENU, dpi: u32) -> Vec<Item> {
    let mut v: Vec<Item> = vec![];
    for n in 0..unsafe { GetMenuItemCount(Some(menu)) }.max(0) as u32 {
        let mut t = [0u16; 512];
        let mut i = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_STRING | MIIM_BITMAP | MIIM_DATA,
            dwTypeData: PWSTR(t.as_mut_ptr()),
            cch: t.len() as u32,
            ..Default::default()
        };
        if unsafe { GetMenuItemInfoW(menu, n, true, &mut i) }.is_err() {
            continue;
        }
        if i.fType.0 & MFT_SEPARATOR.0 != 0 {
            // nunca dois riscos seguidos, nem um no começo
            if v.last().is_some_and(|u| !u.risco) {
                v.push(Item { risco: true, ..Default::default() });
            }
            continue;
        }
        let (texto, atalho, tecla) = separar(&String::from_utf16_lossy(&t[..(i.cch as usize).min(t.len())]));
        let do_dono = i.fType.0 & MFT_OWNERDRAW.0 != 0;
        let mut q = Item {
            texto,
            atalho,
            tecla,
            id: i.wID,
            sub: (!i.hSubMenu.is_invalid()).then_some(i.hSubMenu),
            cinza: i.fState.0 & MFS_DISABLED.0 != 0,
            marcado: i.fState.0 & MFS_CHECKED.0 != 0,
            padrao: i.fState.0 & MFS_DEFAULT.0 != 0,
            ..Default::default()
        };
        match i.hbmpItem.0 as isize {
            _ if do_dono => q.foto = retratar(d, menu, &i, dpi),
            0 => {}
            // -1: quem fez a opção desenha o ícone na hora. Os números pequenos são sinais do Windows
            -1 => q.icone = retratar(d, menu, &i, dpi),
            1..=16 => {}
            _ => q.icone = crate::imagens::do_bitmap(i.hbmpItem),
        }
        if q.texto.trim().is_empty() && q.foto.is_none() {
            continue;
        }
        if q.sub.is_none() {
            let (ico, perigo) = (d.enfeite)(q.id);
            q.perigo = perigo;
            if q.icone.is_none() {
                q.ico = ico;
            }
        }
        v.push(q);
    }
    if v.last().is_some_and(|u| u.risco) {
        v.pop();
    }
    v
}

struct Painel {
    cam: Camada,
    itens: Vec<Item>,
    /// O canto e o tamanho, na tela, em pixels e em pontos.
    x: i32,
    y: i32,
    w: f32,
    h: f32,
    /// Tudo que há nele, que pode não caber.
    total: f32,
    rola: f32,
    sobre: Option<usize>,
    /// De qual opção saiu o painel seguinte.
    aberta: Option<usize>,
    aparece: Mola,
    sujo: bool,
}

impl Painel {
    fn novo(d: &Dono, menu: HMENU, tipos: &Tipos, e: f32, tela: &RECT, onde: impl Fn(f32, f32) -> (i32, i32)) -> Result<Painel> {
        let itens = ler(d, menu, (e * 96.0) as u32);
        let larg = |i: &Item| {
            let t = i.foto.as_ref().map_or_else(|| tipos.linha(&i.texto, 13.0, if i.padrao { FORTE } else { NORMAL }, MAX).larg, |f| f.width() as f32 / e - 20.0);
            let a = if i.atalho.is_empty() { 0.0 } else { tipos.larg(&i.atalho, 12.0, NORMAL) + 24.0 };
            t + a + if i.sub.is_some() { 74.0 } else { 58.0 }
        };
        let w = itens.iter().filter(|i| !i.risco).map(larg).fold(176.0, f32::max).ceil();
        let total = itens.iter().map(Item::altura).sum::<f32>() + 2.0 * F;
        let h = total.min((tela.bottom - tela.top) as f32 / e - 16.0);
        let (x, y) = onde(w, h);
        let px = |v: f32| (v * e) as i32;
        let x = x.clamp(tela.left + px(6.0), (tela.right - px(w + 6.0)).max(tela.left + px(6.0)));
        let y = y.clamp(tela.top + px(6.0), (tela.bottom - px(h + 6.0)).max(tela.top + px(6.0)));
        let mut aparece = Mola::nova(0.0, 620.0, 44.0).fina();
        aparece.ir(1.0);
        Ok(Painel { cam: Camada::nova(CLASSE, w!("Menu"))?, itens, x, y, w, h, total, rola: 0.0, sobre: None, aberta: None, aparece, sujo: true })
    }

    /// Um ponto da tela, em pontos daqui de dentro.
    fn dentro(&self, (x, y): (i32, i32), e: f32) -> Option<(f32, f32)> {
        let p = ((x - self.x) as f32 / e, (y - self.y) as f32 / e);
        (p.0 >= 0.0 && p.1 >= 0.0 && p.0 < self.w && p.1 < self.h).then_some(p)
    }

    /// Onde cada opção começa, já rolada.
    fn alto_de(&self, n: usize) -> f32 {
        F - self.rola + self.itens[..n].iter().map(Item::altura).sum::<f32>()
    }

    fn em(&self, y: f32) -> Option<usize> {
        (0..self.itens.len()).find(|n| {
            let a = self.alto_de(*n);
            y >= a && y < a + self.itens[*n].altura()
        })
    }

    fn rolar(&mut self, d: f32) {
        let r = (self.rola + d).clamp(0.0, (self.total - self.h).max(0.0));
        if r != self.rola {
            (self.rola, self.sujo) = (r, true);
        }
    }

    fn mostrar(&mut self, n: usize) {
        let a = self.alto_de(n);
        self.rolar((a - F).min(0.0) + (a + L + F - self.h).max(0.0));
    }

    /// A próxima opção que vale, para cima ou para baixo.
    fn andar(&mut self, d: i32) {
        let n = self.itens.len() as i32;
        if n == 0 {
            return;
        }
        let mut k = self.sobre.map_or(if d > 0 { -1 } else { n }, |s| s as i32);
        for _ in 0..n {
            k = (k + d).rem_euclid(n);
            if self.itens[k as usize].vale() {
                (self.sobre, self.sujo) = (Some(k as usize), true);
                self.mostrar(k as usize);
                return;
            }
        }
    }

    fn quadro(&mut self, d: &Dono, tipos: &Tipos, e: f32, dt: f32) -> bool {
        let mexe = self.aparece.passo(dt);
        if !mexe && !self.sujo {
            return false;
        }
        self.sujo = false;
        let t = self.aparece.v.clamp(0.0, 1.0);
        let (w, h) = (self.w, self.h);
        let m = (MARGEM * e) as i32;
        let r = Ret::novo(m as f32 / e, m as f32 / e, w, h);
        let tinta = |a: f32| if d.escuro { branco(a) } else { cor(0x000000, a) };
        let (fundo, aceso) = (if d.escuro { 0x1B1B1F } else { 0xFBFBFD }, self.aberta.or(self.sobre));
        let desce = ((1.0 - self.aparece.v) * -7.0 * e) as i32;
        let (itens, rola, cabe) = (&self.itens, self.rola, self.total <= self.h + 0.5);
        let altos: Vec<f32> = (0..itens.len()).map(|n| self.alto_de(n)).collect();
        self.cam.quadro(self.x - m, self.y - m + desce, (w * e) as i32 + 2 * m, (h * e) as i32 + 2 * m, |mut p| {
            sombra(&mut p, Ret::novo(r.x * e, r.y * e, r.w * e, r.h * e), RAIO * e, 24.0 * e, 7.0 * e, 0.42 * t);
            let mut ui: Ui<usize> = Ui::nova(p, e, 0.0, 0.0, None, tipos);
            ui.alfa = t;
            ui.caixa(r, RAIO, cor(fundo, 0.985));
            ui.contorno(r, RAIO, 1.0, tinta(0.13));
            let linhas = |ui: &mut Ui<usize>| {
                for (n, i) in itens.iter().enumerate() {
                    let y = r.y + altos[n];
                    if y + L < r.y || y > r.y + h {
                        continue;
                    }
                    if i.risco {
                        ui.caixa(Ret::novo(r.x + 13.0, y + R / 2.0 - 0.5, w - 26.0, 1.0), 0.0, tinta(0.11));
                        continue;
                    }
                    let q = Ret::novo(r.x + F, y, w - 2.0 * F, L);
                    let s = aceso == Some(n);
                    let c = match (s && !i.cinza, i.perigo) {
                        (true, true) => 0xFFFFFF,
                        (true, _) if i.foto.is_none() => tinta_sobre(d.acento),
                        (false, true) if d.escuro => 0xFF8A80,
                        (false, true) => 0xC4261D,
                        _ if d.escuro => 0xF2F2F4,
                        _ => 0x1C1C1E,
                    };
                    if s {
                        // o que veio desenhado tem a cor dele: aqui o realce é só um tom
                        ui.caixa(q, 8.0, match (i.cinza || i.foto.is_some(), i.perigo) {
                            (true, _) => tinta(0.10),
                            (_, true) => cor(VERMELHO, 1.0),
                            _ => cor(d.acento, 1.0),
                        });
                    }
                    let forte = if i.cinza { 0.38 } else { 1.0 };
                    if let Some(f) = &i.foto {
                        let (fw, fh) = (f.width() as f32 / e, f.height() as f32 / e);
                        ui.imagem(f, Ret::novo(q.x + 4.0, q.cy() - fh / 2.0, fw, fh), 0.0);
                    } else {
                        let x = q.x + 17.0;
                        if i.marcado {
                            ui.icone(Ico::Certo, x, q.cy(), 13.0, cor(c, forte));
                        } else if let Some(p) = &i.icone {
                            let (a, b) = (p.width() as f32, p.height() as f32);
                            let k = 16.0 / a.max(b);
                            ui.alfa = t * forte;
                            ui.imagem(p, Ret::novo(x - a * k / 2.0, q.cy() - b * k / 2.0, a * k, b * k), 0.0);
                            ui.alfa = t;
                        } else if let Some(p) = i.ico {
                            ui.icone(p, x, q.cy(), 14.5, cor(c, 0.85 * forte));
                        }
                        ui.texto(&i.texto, q.x + 34.0, q.cy(), 13.0, if i.padrao { FORTE } else { NORMAL }, cor(c, forte), MAX);
                    }
                    if !i.atalho.is_empty() {
                        ui.texto_dir(&i.atalho, q.x + q.w - 10.0, q.cy(), 12.0, NORMAL, cor(c, 0.5 * forte), 120.0);
                    }
                    if i.sub.is_some() {
                        ui.icone(Ico::SetaDir, q.x + q.w - 13.0, q.cy(), 10.0, cor(c, 0.6 * forte));
                    }
                }
            };
            if cabe {
                linhas(&mut ui);
            } else {
                ui.janelinha(Ret::novo(r.x, r.y + 3.0, w, h - 6.0), linhas);
                // há mais para cima ou para baixo
                if rola > 0.5 {
                    ui.icone(Ico::SetaCima, r.cx(), r.y + 8.0, 10.0, tinta(0.7));
                }
                if rola < itens.iter().map(Item::altura).sum::<f32>() + 2.0 * F - h - 0.5 {
                    ui.icone(Ico::SetaBaixo, r.cx(), r.y + h - 8.0, 10.0, tinta(0.7));
                }
            }
        });
        self.cam.mostrar(true);
        mexe
    }
}

unsafe extern "system" fn procedimento(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

fn apertado(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}

/// Mostra o menu neste ponto da tela e espera a escolha. Com `da_direita`, ele cresce para a esquerda.
/// Devolve o número da opção escolhida.
pub fn mostrar(d: &Dono, menu: HMENU, (x, y): (i32, i32), da_direita: bool, tipos: &Tipos) -> Option<u32> {
    let (e, tela) = unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        // na segunda vez a classe já existe, e está tudo bem
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedimento),
            hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASSE,
            ..Default::default()
        });
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut i);
        (GetDpiForWindow(d.janela).max(96) as f32 / 96.0, i.rcWork)
    };
    let raiz = Painel::novo(d, menu, tipos, e, &tela, |w, h| {
        // sem espaço embaixo, ele sobe a partir do mouse
        let (w, h) = ((w * e) as i32, (h * e) as i32);
        (if da_direita { x - w } else { x }, if y + h > tela.bottom && y - h > tela.top { y - h } else { y })
    });
    let mut v = vec![raiz.ok()?];
    let r = laco(d, &mut v, tipos, e, &tela);
    v.iter_mut().for_each(|p| p.cam.mostrar(false));
    r
}

/// Abre o que há dentro de uma opção, ao lado dela.
fn abrir_sub(d: &Dono, v: &mut Vec<Painel>, k: usize, n: usize, tipos: &Tipos, e: f32, tela: &RECT) {
    v.truncate(k + 1);
    let Some(sub) = v[k].itens.get(n).filter(|i| i.vale()).and_then(|i| i.sub) else { return };
    // muitos só preenchem a lista quando ela vai abrir
    (d.avisar)(WM_INITMENUPOPUP, WPARAM(sub.0 as usize), LPARAM(n as isize));
    let (px, py, pw, alto) = (v[k].x, v[k].y, v[k].w, v[k].alto_de(n));
    let novo = Painel::novo(d, sub, tipos, e, tela, |w, _| {
        let dir = px + ((pw - 3.0) * e) as i32;
        let cabe = dir + (w * e) as i32 <= tela.right;
        (if cabe { dir } else { px - ((w - 3.0) * e) as i32 }, py + ((alto - F) * e) as i32)
    });
    if let Ok(p) = novo {
        if !p.itens.is_empty() {
            (v[k].aberta, v[k].sujo) = (Some(n), true);
            v.push(p);
        }
    }
}

fn laco(d: &Dono, v: &mut Vec<Painel>, tipos: &Tipos, e: f32, tela: &RECT) -> Option<u32> {
    let frente = unsafe { GetForegroundWindow() };
    let (mut antes, mut parado, mut botoes) = (mouse(), (usize::MAX, 0, Instant::now()), (apertado(VK_LBUTTON), apertado(VK_RBUTTON)));
    let mut quadro = Instant::now();
    // quem está usando o teclado deixou o mouse parado: ele não abre nada até se mexer
    let mut teclado = false;
    loop {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            let ultimo = v.len() - 1;
            teclado |= m.message == WM_KEYDOWN;
            match m.message {
                WM_QUIT => {
                    unsafe { PostQuitMessage(m.wParam.0 as i32) };
                    return None;
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => match VIRTUAL_KEY(m.wParam.0 as u16) {
                    VK_ESCAPE if ultimo == 0 => return None,
                    VK_ESCAPE | VK_LEFT => {
                        if ultimo > 0 {
                            v.pop();
                            let p = v.last_mut()?;
                            (p.sobre, p.aberta, p.sujo) = (p.aberta.or(p.sobre), None, true);
                        }
                    }
                    VK_MENU | VK_F10 => return None,
                    VK_DOWN => v[ultimo].andar(1),
                    VK_UP => v[ultimo].andar(-1),
                    k @ (VK_RIGHT | VK_RETURN | VK_SPACE) => {
                        if let Some(n) = v[ultimo].sobre {
                            let i = &v[ultimo].itens[n];
                            if i.sub.is_some() {
                                abrir_sub(d, v, ultimo, n, tipos, e, tela);
                                if v.len() > ultimo + 1 {
                                    v[ultimo + 1].andar(1);
                                }
                            } else if k != VK_RIGHT && i.vale() {
                                return Some(i.id);
                            }
                        }
                    }
                    // as letras chegam em seguida, já com o teclado da pessoa
                    _ => _ = unsafe { TranslateMessage(&m) },
                },
                WM_CHAR | WM_SYSCHAR => {
                    let c = char::from_u32(m.wParam.0 as u32).and_then(|c| c.to_lowercase().next());
                    let p = &v[ultimo];
                    let primeira = |i: &Item| i.texto.chars().next().and_then(|c| c.to_lowercase().next());
                    let com = |f: &dyn Fn(&Item) -> bool| (0..p.itens.len()).filter(|n| p.itens[*n].vale() && f(&p.itens[*n])).collect::<Vec<_>>();
                    let mut q = com(&|i| c.is_some() && i.tecla == c);
                    if q.is_empty() {
                        q = com(&|i| c.is_some() && i.tecla.is_none() && primeira(i) == c);
                    }
                    match q[..] {
                        [n] if p.itens[n].sub.is_none() => return Some(p.itens[n].id),
                        [n] => abrir_sub(d, v, ultimo, n, tipos, e, tela),
                        [..] => {
                            // várias com a mesma letra: cada toque passa para a próxima
                            if let Some(n) = q.iter().find(|n| p.sobre.is_none_or(|s| **n > s)).or(q.first()).copied() {
                                (v[ultimo].sobre, v[ultimo].sujo) = (Some(n), true);
                                v[ultimo].mostrar(n);
                            }
                        }
                    }
                }
                WM_KEYUP | WM_SYSKEYUP | WM_CONTEXTMENU => {}
                WM_MOUSEWHEEL => v[ultimo].rolar(-(((m.wParam.0 >> 16) & 0xFFFF) as i16 as f32) / 120.0 * L * 2.0),
                // o clique que fecha o menu não faz mais nada
                WM_LBUTTONDOWN..=WM_MBUTTONDBLCLK | WM_NCLBUTTONDOWN..=WM_NCMBUTTONDBLCLK => {}
                _ => unsafe {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                },
            }
        }
        if unsafe { GetForegroundWindow() } != frente || !unsafe { IsWindow(Some(d.janela)) }.as_bool() {
            return None;
        }

        let p = mouse();
        let agora = (apertado(VK_LBUTTON), apertado(VK_RBUTTON));
        let desceu = agora.0 && !botoes.0 || agora.1 && !botoes.1;
        let subiu = !agora.0 && botoes.0 || !agora.1 && botoes.1;
        botoes = agora;
        teclado &= p == antes;
        let onde = (0..v.len()).rev().find_map(|k| v[k].dentro(p, e).map(|q| (k, q)));
        if desceu && onde.is_none() {
            return None;
        }
        if let Some((k, q)) = onde {
            let n = v[k].em(q.1).filter(|n| !v[k].itens[*n].risco);
            if p != antes && v[k].sobre != n {
                (v[k].sobre, v[k].sujo) = (n, true);
            }
            // perto das pontas, uma lista comprida anda sozinha
            if v[k].total > v[k].h {
                let d = if q.1 < 22.0 { -7.0 } else if q.1 > v[k].h - 22.0 { 7.0 } else { 0.0 };
                v[k].rolar(d);
            }
            if let Some(n) = n {
                if (parado.0, parado.1) != (k, n) {
                    parado = (k, n, Instant::now());
                }
                let ha = parado.2.elapsed();
                let tem = v[k].itens[n].sub.is_some();
                // indo na diagonal para dentro do que abriu, as opções do caminho não o fecham
                if !teclado && v[k].aberta != Some(n) && ha > Duration::from_millis(if v[k].aberta.is_some() { 260 } else { 170 }) {
                    if v.len() > k + 1 {
                        v.truncate(k + 1);
                        (v[k].aberta, v[k].sujo) = (None, true);
                    }
                    if tem {
                        abrir_sub(d, v, k, n, tipos, e, tela);
                    }
                }
                if subiu && v[k].itens[n].vale() {
                    match tem {
                        true if v[k].aberta != Some(n) => abrir_sub(d, v, k, n, tipos, e, tela),
                        true => {}
                        false => return Some(v[k].itens[n].id),
                    }
                }
            }
        } else if p != antes {
            let u = v.len() - 1;
            if v[u].sobre.take().is_some() {
                v[u].sujo = true;
            }
        }
        antes = p;

        let dt = quadro.elapsed().as_secs_f32().min(0.05);
        quadro = Instant::now();
        v.iter_mut().for_each(|p| _ = p.quadro(d, tipos, e, dt));
        unsafe {
            let _ = DwmFlush();
        }
        if quadro.elapsed() < Duration::from_millis(3) {
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nome_atalho_e_letra() {
        assert_eq!(separar("&Abrir"), ("Abrir".into(), "".into(), Some('a')));
        assert_eq!(separar("Cop&iar\tCtrl+C"), ("Copiar".into(), "Ctrl+C".into(), Some('i')));
        assert_eq!(separar("Tom && Jerry"), ("Tom & Jerry".into(), "".into(), None));
        assert_eq!(separar("só &"), ("só ".into(), "".into(), None));
    }
}
