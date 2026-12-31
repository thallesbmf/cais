//! Cenas de mentira para conferir o desenho sem um computador de verdade por trás.
use super::*;
use crate::config::Jeito;
use crate::grafico::{arredondado, cor, Ret};
use crate::trabalho::TipoRede;
use std::sync::Arc;

/// Um quadrado de canto redondo, no lugar de um ícone de verdade.
fn icone_falso(c: u32) -> Option<Arc<crate::imagens::Icone>> {
    let mut p = tiny_skia::Pixmap::new(256, 256)?;
    let f = arredondado(Ret::novo(16.0, 16.0, 224.0, 224.0), 52.0)?;
    let mut t = tiny_skia::Paint::default();
    t.set_color(cor(c, 1.0));
    t.anti_alias = true;
    p.fill_path(&f, &t, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    crate::imagens::Icone::novo(p).map(Arc::new)
}

pub fn cenas(c: &mut Cais) {
    let Cais { ilha, est, tipos, mon, serv, .. } = c;
    let (tipos, mon, serv) = (&*tipos, &*mon, &*serv);
    let assentar = |ilha: &mut Ilha, est: &Estado, nome: &str, max: i32| {
        for _ in 0..max {
            if !ilha.quadro(est, tipos, mon, 1.0 / 60.0) {
                break;
            }
        }
        ilha.cam.salvar(&format!("{nome}.bgra"));
    };
    est.som = Some((0.64, false));
    est.rede = Rede { tipo: TipoRede::Wifi, nome: "Casa 5G".into(), barras: 4 };
    est.wifi = Some(true);
    est.bluetooth = Some(true);
    est.brilho = Some(0.7);
    est.acento = 0x4C6FFF;
    est.escuro = true;
    est.hora = "22:41".into();
    est.data = "seg 28 dez".into();
    est.data_longa = "segunda-feira, 28 de dezembro".into();
    assentar(ilha, est, "01_pilula", 400);
    est.claude_icone = icone_falso(0xFF8A5C);
    est.claude = Some(crate::expediente::Obra { texto: "Instalando o Cais 0.15.0".into(), fim: None });
    assentar(ilha, est, "59_claude", 400);
    est.claude.as_mut().unwrap().fim = Some(Instant::now());
    assentar(ilha, est, "59_claude_pronto", 400);
    est.claude = None;
    assentar(ilha, est, "59_claude_saiu", 400);
    let mut capa = tiny_skia::Pixmap::new(128, 128).unwrap();
    for (i, p) in capa.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % 128) as f32 / 128.0, (i / 128) as f32 / 128.0);
        let d = ((x - 0.5).powi(2) + (y - 0.62).powi(2)).sqrt();
        let c = if d < 0.24 { 0xFFD28A } else { crate::grafico::entre(0x2B1B6B, 0xE2557A, y) };
        (p[2], p[1], p[0], p[3]) = ((c >> 16) as u8, (c >> 8) as u8, c as u8, 255);
    }
    est.midia = Midia {
        ativa: true,
        titulo: "Maré Mansa".into(),
        artista: "Trio do Porto".into(),
        tocando: true,
        pos: 74.0,
        dur: 212.0,
        taxa: 1.0,
        medido: Some(Instant::now()),
        capa: Some(Arc::new(capa)),
    };
    ilha.trocou_musica();
    assentar(ilha, est, "02_musica_nova", 400);
    ilha.avisar_volume();
    assentar(ilha, est, "03_volume", 400);
    for (p, n) in [
        (Painel::Calendario, "04_calendario"),
        (Painel::Musica, "05_musica"),
        (Painel::Controle, "06_controle"),
        (Painel::Som, "07_som"),
        (Painel::Wifi, "13_wifi"),
        (Painel::Wifi, "14_wifi_senha"),
        (Painel::Bluetooth, "15_bluetooth"),
        (Painel::Ajustes, "08_ajustes"),
    ] {
        if ilha.painel == Some(p) {
            ilha.fechar();
        }
        ilha.abrir(p, est, serv);
        if matches!(p, Painel::Wifi | Painel::Bluetooth) {
            ilha.redes.fingir(if n == "13_wifi" { 0 } else { 1 });
        }
        if p == Painel::Som {
            let s = |nome: &str, detalhe: &str, atual| crate::audio::Saida { id: String::new(), nome: nome.into(), detalhe: detalhe.into(), atual };
            ilha.fingir_saidas(vec![
                s("VB-Audio Voicemeeter VAIO 1", "Alto-falantes", true),
                s("VB-Audio Voicemeeter VAIO 2", "Alto-falantes", false),
                s("24G2W1G4", "AMD High Definition Audio Device", false),
                s("Wireless Controller", "Fone de ouvido do headset", false),
                s("GS512 usb speaker", "", false),
            ]);
            let p = |exe: &str, volume, mudo, toca| crate::mesa::Programa { exe: exe.into(), volume, mudo, toca };
            let icones: Vec<_> = [0xE2557A, 0x2BB673, 0x4C6FFF, 0xFFB020, 0x9B59B6].into_iter().filter_map(icone_falso).collect();
            ilha.fingir_mesa(
                vec![
                    (p("a.exe", 0.72, false, true), "Tocador de músicas"),
                    (p("b.exe", 1.0, false, true), "Navegador"),
                    (p("c.exe", 0.35, true, false), "Conversa por voz"),
                    (p("", 0.5, false, false), "Sons do Windows"),
                ],
                &icones,
            );
        }
        assentar(ilha, est, n, 400);
    }
    ilha.fechar();
    assentar(ilha, est, "09_meio_do_caminho", 9);
    assentar(ilha, est, "10_fechada", 400);
    let t = Instant::now();
    for _ in 0..500 {
        ilha.sujo = true;
        ilha.quadro(est, tipos, mon, 0.0);
    }
    log!("pílula com música: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 2.0);
    ilha.fingir_som(0.8);
    let t = Instant::now();
    for _ in 0..500 {
        ilha.retoque = true;
        ilha.quadro(est, tipos, mon, 0.0);
    }
    log!("só as barrinhas: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 2.0);
    ilha.cam.salvar("20_barrinhas.bgra");
    ilha.coberta = true;
    assentar(ilha, est, "11_linha", 400);
    ilha.coberta = false;
    ilha.aba = crate::ilha::Aba::Dock;
    ilha.abrir(Painel::Ajustes, est, serv);
    assentar(ilha, est, "12_ajustes_dock", 400);
    ilha.aba = crate::ilha::Aba::Janelas;
    assentar(ilha, est, "19_ajustes_janelas", 400);
    ilha.aba = crate::ilha::Aba::Mouse;
    assentar(ilha, est, "21_ajustes_mouse", 400);
    ilha.aba = crate::ilha::Aba::Bloqueio;
    assentar(ilha, est, "54_ajustes_bloqueio", 400);
    ilha.aba = crate::ilha::Aba::Sons;
    est.cfg.som[3] = None;
    assentar(ilha, est, "58_ajustes_sons", 400);
    ilha.aba = crate::ilha::Aba::Notas;
    assentar(ilha, est, "26_ajustes_avisos", 400);
    ilha.aba = crate::ilha::Aba::Widgets;
    est.baterias = 3;
    assentar(ilha, est, "39_ajustes_widgets", 400);
    ilha.aba = crate::ilha::Aba::Ia;
    est.ia_chave = Some("k9Qz".into());
    assentar(ilha, est, "42_ajustes_ia", 400);
    est.cfg.faro = true;
    assentar(ilha, est, "42_ajustes_faro", 400);
    est.cfg.faro = false;
    ilha.fechar();
    est.ia_chave = None;
    ilha.abrir(Painel::Assistente, est, serv);
    assentar(ilha, est, "43_ia_sem_chave", 400);
    est.ia_chave = Some("k9Qz".into());
    for n in 0..4 {
        ilha.fingir_ia(tipos, n);
        assentar(ilha, est, &format!("{}_ia", 44 + n), 400);
    }
    ilha.fechar();
    assentar(ilha, est, "10_fechada", 400);
    // uma foto de mentira: um rosto feito de duas bolas
    let rosto = |a: u32, b: u32| {
        let mut p = tiny_skia::Pixmap::new(96, 96)?;
        p.fill(cor(a, 1.0));
        let mut t = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        t.set_color(cor(b, 1.0));
        for (x, y, r) in [(48.0, 38.0, 17.0), (48.0, 98.0, 36.0)] {
            p.fill_path(&tiny_skia::PathBuilder::from_circle(x, y, r)?, &t, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
        Some(Arc::new(p))
    };
    let n = crate::notas::Nota::fingir;
    let (roxo, verde, azul, rosa) = (icone_falso(0x5865F2), icone_falso(0x25D366), icone_falso(0x2AABEE), icone_falso(0xE2557A));
    est.notas = vec![
        n("Marina", "Chegou! Tá na portaria, desce aqui", verde.clone(), rosto(0x2B5B84, 0xF2C9A1), 0),
        n("Pedro (#geral)", "bora uma partida? o Lucas e a Bia já entraram, só falta você pra fechar o time, e hoje não vale sair no meio", roxo.clone(), rosto(0x3A2B52, 0xB98CFF), 4),
        n("Banco", "Seu código de confirmação é 482913. Não passe para ninguém.", azul.clone(), None, 38),
        n("Atualização pronta", "Reinicie o computador quando puder.", None, None, 190),
        n("Loja de jogos", "Um jogo da sua lista está com 70% de desconto.", rosa.clone(), None, 1700),
        n("Ana", "", verde, rosto(0x6B3A3A, 0xFFD9B8), 9000),
    ];
    ilha.medir_notas(est, tipos, false);
    assentar(ilha, est, "27_sino", 400);
    for (i, nome) in [(0, "28_nota"), (1, "29_nota_longa"), (2, "30_nota_codigo")] {
        let x = est.notas[i].clone();
        ilha.notificar(x, est, tipos);
        ilha.parar_nota();
        assentar(ilha, est, nome, 400);
    }
    ilha.recolher_nota();
    assentar(ilha, est, "31_nota_saindo", 9);
    assentar(ilha, est, "10_fechada", 400);
    ilha.abrir(Painel::Notas, est, serv);
    assentar(ilha, est, "32_notas", 400);
    est.notas.clear();
    ilha.medir_notas(est, tipos, false);
    assentar(ilha, est, "33_notas_vazia", 400);
    crate::cursor::cenas(&crate::registro::pasta());
    let t = Instant::now();
    for _ in 0..200 {
        ilha.quadro(est, tipos, mon, 0.0);
    }
    log!("painel grande: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 5.0);
    let d = &mut c.dock;
    d.montar(&c.est.cfg, &c.serv);
    d.atualizar(c.janelas.abertas(), &c.serv);
    let t = Instant::now();
    for _ in 0..200 {
        d.quadro(&c.est, &c.tipos, &c.mon, 0.016);
    }
    log!("dock: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 5.0);
    d.fingir([0x5865F2, 0x25D366, 0x2AABEE, 0xE2557A, 0xFFB020].into_iter().filter_map(icone_falso).collect());
    for _ in 0..200 {
        d.quadro(&c.est, &c.tipos, &c.mon, 0.016);
    }
    d.cam.salvar("22_dock_numeros.bgra");
    for (lado, nome) in [(Lado::Esquerda, "53_dock_esquerda"), (Lado::Direita, "54_dock_direita")] {
        c.est.cfg.dock_lado = lado;
        d.quadro(&c.est, &c.tipos, &c.mon, 0.016);
        d.fingir_mouse();
        for _ in 0..200 {
            d.quadro(&c.est, &c.tipos, &c.mon, 0.016);
        }
        d.cam.salvar(&format!("{nome}.bgra"));
        if let Gesto::Menu(_, x, y, para) = d.direito(if lado == Lado::Esquerda { 40 } else { 400 }, 250) {
            let l = vec![Linha::nova("Abrir mais uma", Some(Ico::Mais), M::Nova(1)), Linha::nova("Soltar da dock", Some(Ico::Alfinete), M::Soltar(1)), Linha::Risco, Linha::perigo("Fechar tudo", Some(Ico::Fechar), M::Fechar(1))];
            c.menu.abrir(l, (x, y), para, &c.tipos);
            for _ in 0..200 {
                c.menu.quadro(c.est.acento, &c.tipos, &c.mon, 0.016);
            }
            c.menu.cam.salvar(&format!("{nome}_menu.bgra"));
        }
    }
    c.est.cfg.dock_lado = Lado::Baixo;
    let v = |n: usize| -> Vec<(&str, f32, Option<Arc<crate::imagens::Icone>>)> {
        let cores = [0x5865F2, 0x25D366, 0x2AABEE, 0xE2557A, 0xFFB020, 0x9B59B6, 0x2BB673];
        let nomes = ["Conversas | #geral", "Projeto novo — Editor", "Página inicial", "Downloads", "Música da semana", "Calculadora", "Reunião de quinta, ata completa.docx"];
        let props = [1.6, 1.78, 1.5, 1.4, 1.78, 0.62, 1.3];
        (0..n).map(|i| (nomes[i % 7], props[i % 7], icone_falso(cores[i % 7]))).collect()
    };
    for (n, jeito, nome) in [(4, Jeito::Miniaturas, "23_troca"), (11, Jeito::Miniaturas, "24_troca_cheia"), (7, Jeito::Icones, "25_troca_icones")] {
        c.troca.fingir(v(n), jeito, &c.mon);
        c.troca.quadro(c.est.acento, true, &c.tipos, &c.mon, 0.016);
        c.troca.cam.salvar(&format!("{nome}.bgra"));
    }
    // widget de bateria, sobre um papel de parede de mentira
    {
        use crate::baterias::{Carga, De};
        use crate::bluetooth::Tipo;
        let mut v = tiny_skia::Pixmap::new(240, 135).unwrap();
        for (i, p) in v.data_mut().chunks_exact_mut(4).enumerate() {
            let c = crate::grafico::entre(0x2A3FB8, 0x9A7BEA, (i % 240) as f32 / 240.0 * 0.6 + (i / 240) as f32 / 135.0 * 0.4);
            (p[2], p[1], p[0], p[3]) = ((c >> 16) as u8, (c >> 8) as u8, c as u8, 255);
        }
        let v = Some(Arc::new(v));
        let q = |nome: &str, t, nivel, carregando, min: u64| Carga { nome: nome.into(), de: De::Bluetooth(t), nivel, carregando, lida: Some(std::time::SystemTime::now() - Duration::from_secs(min * 60)) };
        let todas = [q("iPhone", Tipo::Celular, 0.83, false, 0), q("Fone", Tipo::Som, 0.55, true, 0), q("Controle PS5", Tipo::Joystick, 0.18, false, 0), q("Mouse", Tipo::Mouse, 0.07, false, 0), q("Notebook", Tipo::Computador, 1.0, false, 25)];
        use crate::widget::{Qual, TODOS};
        for w in &mut c.est.cfg.widgets {
            w.ligado = true;
        }
        c.widgets.vidro = v;
        let desenha = |c: &mut Cais| {
            c.widgets.rever(&c.est.cfg);
            for _ in 0..200 {
                if !c.widgets.quadro(&c.est, &c.tipos, &c.mon, 0.016) {
                    break;
                }
            }
        };
        for (n, medio, escuro, nome) in [(1, false, true, "34_bateria_uma"), (4, false, true, "35_bateria_quatro"), (3, true, true, "36_bateria_fila"), (5, true, false, "37_bateria_fila_clara"), (2, false, false, "38_bateria_duas_clara")] {
            (c.est.cfg.bateria_medio, c.est.escuro) = (medio, escuro);
            c.widgets.chegaram(todas[if n == 2 { 3 } else { 0 }..].iter().take(n).cloned().collect());
            desenha(c);
            c.widgets.salvar(Qual::Bateria, &format!("{nome}.bgra"));
        }
        for (escuro, nome) in [(true, "40"), (false, "41")] {
            c.est.escuro = escuro;
            desenha(c);
            for q in TODOS {
                c.widgets.salvar(q, &format!("{nome}_{q:?}.bgra"));
            }
        }
        let t = Instant::now();
        for _ in 0..100 {
            c.widgets.sujar(Qual::Relogio);
            c.widgets.quadro(&c.est, &c.tipos, &c.mon, 0.016);
        }
        log!("relógio: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 10.0);
        c.est.escuro = true;
    }
    // o farolzinho, em cada situação, e a conversa ao lado dele
    if let Ok(mut f) = crate::mascote::Mascote::novo() {
        use crate::ilha::assistente::Conversa;
        c.est.cfg.faro_tam = 2.0;
        let mut ia = Conversa::default();
        c.est.cfg.faro_abaixa = true;
        for n in 0..17 {
            f.cena(n);
            ia.ocupado = n == 3 || (12..16).contains(&n);
            for _ in 0..45 {
                f.quadro(&c.est, &mut ia, false, &c.tipos, &c.mon, 0.012);
                std::thread::sleep(Duration::from_millis(12));
            }
            if (12..16).contains(&n) {
                f.cena(n);
                std::thread::sleep(Duration::from_millis(40));
                f.quadro(&c.est, &mut ia, false, &c.tipos, &c.mon, 0.001);
            }
            f.salvar(&format!("50_faro_{n:02}"));
        }
        f.coberto = false;
        c.est.cfg.faro_tam = 1.0;
        f.cena(0);
        f.quadro(&c.est, &mut ia, false, &c.tipos, &c.mon, 0.016);
        log!("faro: corpo, rosto e luz: {:.3?} ms", f.medir_custo(&c.mon, &c.tipos, c.est.acento));
        let roda = |f: &mut crate::mascote::Mascote, ia: &mut Conversa, nome: &str| {
            for _ in 0..60 {
                f.quadro(&c.est, ia, false, &c.tipos, &c.mon, 0.016);
                std::thread::sleep(Duration::from_millis(9));
            }
            f.salvar(&format!("{nome}_f"));
            f.salvar_balao(&format!("{nome}_balao"));
        };
        f.avisar("K-Snake X11 está com 12% de bateria. Bom pôr para carregar.", None);
        roda(&mut f, &mut ia, "51_recado");
        c.ilha.fingir_ia(&c.tipos, 2);
        std::mem::swap(&mut ia, &mut c.ilha.ia);
        f.conversar(true);
        roda(&mut f, &mut ia, "52_conversa");
    }
    // o painel dos anéis, dos dois lados e com cada cartão aberto
    if let Ok(mut m) = medidores::Medidores::novo() {
        c.est.cfg.medidores = true;
        for lado in [true, false] {
            c.est.cfg.medidores_direita = lado;
            for n in 0..12 {
                m.fingir(n);
                for _ in 0..400 {
                    if !m.quadro(&c.est.cfg, c.est.acento, c.est.claude_icone.as_ref(), &c.tipos, &c.mon, 1.0 / 60.0) {
                        break;
                    }
                }
                m.cam.salvar(&format!("60_medidores_{}_{n:02}.bgra", if lado { "dir" } else { "esq" }));
            }
        }
    }
    // a barra de música, dos dois lados e em cada tela
    if let Ok(mut m) = musica::Musica::nova(c.avisa.clone(), false, true) {
        for lado in [false, true] {
            c.est.cfg.musica_direita = lado;
            c.est.cfg.musica_noite = false;
            for n in 0..8 {
                m.fingir(n, &mut c.est);
                for _ in 0..400 {
                    if !m.quadro(&c.est, &c.tipos, &c.mon, &c.mon, 1.0 / 60.0) {
                        break;
                    }
                }
                m.batida(&c.est, &c.tipos);
                m.cam.salvar(&format!("70_musica_{}_{n}.bgra", if lado { "dir" } else { "esq" }));
            }
        }
    }
    let t = Instant::now();
    for _ in 0..100 {
        c.troca.quadro(c.est.acento, true, &c.tipos, &c.mon, 0.0);
    }
    log!("troca: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 10.0);
    for (busca, nome) in [("", "16_inicio"), ("mu", "17_busca"), ("12,5% * 80", "18_conta")] {
        c.inicio.fingir(&c.mon, busca);
        for _ in 0..200 {
            if !c.inicio.quadro(c.est.acento, &c.tipos, &c.mon, inicio::Apoio::Chao(980), 1.0 / 60.0) {
                break;
            }
        }
        c.inicio.cam.salvar(&format!("{nome}.bgra"));
    }
    let t = Instant::now();
    for i in 0..100 {
        c.inicio.moveu(100 + i, 300);
        c.inicio.quadro(c.est.acento, &c.tipos, &c.mon, inicio::Apoio::Chao(980), 0.0);
    }
    log!("iniciar: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 10.0);
}
