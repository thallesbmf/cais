//! Cenas de mentira para conferir o desenho sem um computador de verdade por trás.
use super::*;
use crate::trabalho::TipoRede;
use std::sync::Arc;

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
    ilha.bicho.fingir(crate::bicho::Quem::Claude, false);
    ilha.sujo = true;
    assentar(ilha, est, "20_bicho", 400);
    std::thread::sleep(Duration::from_millis(600));
    ilha.sujo = true;
    assentar(ilha, est, "20_bicho", 400);
    let t = Instant::now();
    for _ in 0..500 {
        ilha.retoque = true;
        ilha.quadro(est, tipos, mon, 0.0);
    }
    log!("só o bichinho e as barrinhas: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 2.0);
    let t = Instant::now();
    for _ in 0..500 {
        ilha.bicho.desenho(26, crate::bicho::Especie::Capivara, 0.3, 0.2);
    }
    log!("só a conta do bichinho: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 2.0);
    bichos();
    ilha.bicho.fingir(crate::bicho::Quem::ChatGpt, true);
    ilha.retoque = true;
    assentar(ilha, est, "21_bicho_chamando", 1);
    ilha.coberta = true;
    assentar(ilha, est, "11_linha", 400);
    ilha.coberta = false;
    ilha.aba = crate::ilha::Aba::Dock;
    ilha.abrir(Painel::Ajustes, est, serv);
    assentar(ilha, est, "12_ajustes_dock", 400);
    ilha.aba = crate::ilha::Aba::Janelas;
    assentar(ilha, est, "19_ajustes_janelas", 400);
    ilha.aba = crate::ilha::Aba::Bicho;
    assentar(ilha, est, "22_ajustes_bicho", 400);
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
    for (busca, nome) in [("", "16_inicio"), ("mu", "17_busca"), ("12,5% * 80", "18_conta")] {
        c.inicio.fingir(&c.mon, busca);
        for _ in 0..200 {
            if !c.inicio.quadro(c.est.acento, &c.tipos, &c.mon, 980, 1.0 / 60.0) {
                break;
            }
        }
        c.inicio.cam.salvar(&format!("{nome}.bgra"));
    }
    let t = Instant::now();
    for i in 0..100 {
        c.inicio.moveu(100 + i, 300);
        c.inicio.quadro(c.est.acento, &c.tipos, &c.mon, 980, 0.0);
    }
    log!("iniciar: {:.3} ms por quadro", t.elapsed().as_secs_f64() * 10.0);
}

/// Todos os bichinhos, em todos os humores.
fn bichos() {
    use crate::bicho::{desenhar, Cena, Especie, Humor};
    const L: usize = 156;
    let (w, h) = (6 * L, 4 * L);
    let mut folha = vec![0u8; w * h * 4];
    for (i, (e, _)) in Especie::TODAS.iter().enumerate() {
        for (j, humor) in [Humor::Acordado, Humor::Trabalhando, Humor::Dormindo, Humor::Chamando].into_iter().enumerate() {
            let c = Cena { t: [0.2, 4.0, 1.0, 0.25][j], humor, pulo: 0.0, olhar: 0.5, som: 0.0 };
            if let Some(p) = desenhar(L as u32, *e, &c) {
                for y in 0..L {
                    let de = ((j * L + y) * w + i * L) * 4;
                    folha[de..de + L * 4].copy_from_slice(&p.data()[y * L * 4..(y + 1) * L * 4]);
                }
            }
        }
    }
    let mut v: Vec<u8> = [w as i32, h as i32, 0, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
    v.extend(folha);
    let _ = std::fs::write(crate::registro::pasta().join("23_bichos.bgra"), v);
}
