//! Codificação dos pacotes do protocolo rev A (sem I/O, testável).

use crate::{ALTURA, LARGURA};

pub const CMD_RESET: u8 = 101;
pub const CMD_DESLIGAR: u8 = 108;
pub const CMD_LIGAR: u8 = 109;
pub const CMD_BRILHO: u8 = 110;
pub const CMD_ORIENTACAO: u8 = 121;
pub const CMD_ESPELHAR: u8 = 122;
pub const CMD_IMAGEM: u8 = 197;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientacao {
    Retrato = 0,
    RetratoInvertido = 1,
    Paisagem = 2,
    PaisagemInvertida = 3,
}

impl Orientacao {
    pub fn paisagem(self) -> bool {
        matches!(self, Orientacao::Paisagem | Orientacao::PaisagemInvertida)
    }

    /// Largura e altura visíveis nesta orientação.
    pub fn tamanho(self) -> (u16, u16) {
        if self.paisagem() {
            (ALTURA, LARGURA)
        } else {
            (LARGURA, ALTURA)
        }
    }
}

/// Pacote base: x, y, ex, ey em 10 bits cada nos 5 primeiros bytes, comando no 6º.
pub fn pacote(comando: u8, x: u16, y: u16, ex: u16, ey: u16) -> [u8; 6] {
    [
        (x >> 2) as u8,
        (((x & 3) << 6) + (y >> 4)) as u8,
        (((y & 15) << 4) + (ex >> 6)) as u8,
        (((ex & 63) << 2) + (ey >> 8)) as u8,
        (ey & 255) as u8,
        comando,
    ]
}

pub fn ligar() -> [u8; 6] {
    pacote(CMD_LIGAR, 0, 0, 0, 0)
}

pub fn desligar() -> [u8; 6] {
    pacote(CMD_DESLIGAR, 0, 0, 0, 0)
}

/// O nível vai no campo `x`: 0 é o brilho máximo, 255 apaga.
pub fn brilho(porcentagem: u8) -> [u8; 6] {
    let p = porcentagem.min(100) as u16;
    let nivel = 255 - (p * 255 + 50) / 100;
    pacote(CMD_BRILHO, nivel, 0, 0, 0)
}

/// Pacote de 16 bytes: cabeçalho padrão, orientação + 100 e a resolução visível.
pub fn orientacao(o: Orientacao) -> [u8; 16] {
    let mut buf = [0u8; 16];
    buf[..6].copy_from_slice(&pacote(CMD_ORIENTACAO, 0, 0, 0, 0));
    let (l, a) = o.tamanho();
    buf[6] = o as u8 + 100;
    buf[7] = (l >> 8) as u8;
    buf[8] = (l & 255) as u8;
    buf[9] = (a >> 8) as u8;
    buf[10] = (a & 255) as u8;
    buf
}

/// Cabeçalho que antecede os pixels: o retângulo é inclusivo (ex = x + largura − 1).
pub fn cabecalho_imagem(x: u16, y: u16, largura: u16, altura: u16) -> [u8; 6] {
    pacote(CMD_IMAGEM, x, y, x + largura - 1, y + altura - 1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retangulo {
    pub x: u16,
    pub y: u16,
    pub largura: u16,
    pub altura: u16,
}

/// Compara duas telas RGB565 em blocos de `lado` × `lado` e devolve os
/// retângulos a reenviar. Blocos vizinhos alterados na mesma faixa viram um só
/// retângulo, para gastar menos comandos.
pub fn retangulos_alterados(anterior: &[u8], atual: &[u8], largura: u16, altura: u16, lado: u16) -> Vec<Retangulo> {
    let (l, a, lado) = (largura as usize, altura as usize, lado.max(1) as usize);
    let mudou = |bx: usize, by: usize| {
        let (x0, x1) = (bx * lado, ((bx + 1) * lado).min(l));
        (by * lado..((by + 1) * lado).min(a)).any(|y| {
            let (i, f) = ((y * l + x0) * 2, (y * l + x1) * 2);
            anterior[i..f] != atual[i..f]
        })
    };
    let mut saida = Vec::new();
    for by in 0..a.div_ceil(lado) {
        let mut inicio: Option<usize> = None;
        for bx in 0..=l.div_ceil(lado) {
            let alterado = bx < l.div_ceil(lado) && mudou(bx, by);
            match (alterado, inicio) {
                (true, None) => inicio = Some(bx),
                (false, Some(b0)) => {
                    let (x, y) = (b0 * lado, by * lado);
                    saida.push(Retangulo {
                        x: x as u16,
                        y: y as u16,
                        largura: ((bx * lado).min(l) - x) as u16,
                        altura: (((by + 1) * lado).min(a) - y) as u16,
                    });
                    inicio = None;
                }
                _ => {}
            }
        }
    }
    saida
}

/// Copia os pixels de um retângulo de uma tela RGB565 de largura `largura`.
pub fn recortar(tela: &[u8], largura: u16, r: Retangulo) -> Vec<u8> {
    let l = largura as usize;
    let mut saida = Vec::with_capacity(r.largura as usize * r.altura as usize * 2);
    for y in r.y as usize..(r.y + r.altura) as usize {
        let i = (y * l + r.x as usize) * 2;
        saida.extend_from_slice(&tela[i..i + r.largura as usize * 2]);
    }
    saida
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Desempacota para conferir que os 10 bits de cada campo sobrevivem.
    fn abrir(p: [u8; 6]) -> (u16, u16, u16, u16, u8) {
        let b = p.map(u16::from);
        let x = (b[0] << 2) | (b[1] >> 6);
        let y = ((b[1] & 63) << 4) | (b[2] >> 4);
        let ex = ((b[2] & 15) << 6) | (b[3] >> 2);
        let ey = ((b[3] & 3) << 8) | b[4];
        (x, y, ex, ey, p[5])
    }

    #[test]
    fn pacote_preserva_coordenadas() {
        for (x, y, ex, ey) in [(0, 0, 0, 0), (319, 479, 319, 479), (1, 2, 3, 4), (1023, 1023, 1023, 1023), (123, 456, 789, 321)] {
            assert_eq!(abrir(pacote(CMD_IMAGEM, x, y, ex, ey)), (x, y, ex, ey, CMD_IMAGEM));
        }
    }

    #[test]
    fn tela_cheia_em_retrato() {
        assert_eq!(cabecalho_imagem(0, 0, 320, 480), [0, 0, 4, 0xFD, 0xDF, 197]);
    }

    #[test]
    fn brilho_inverte_a_escala() {
        assert_eq!(brilho(100)[0..2], [0, 0]);
        assert_eq!(abrir(brilho(0)).0, 255);
        assert_eq!(abrir(brilho(50)).0, 127);
        assert_eq!(brilho(200), brilho(100));
    }

    #[test]
    fn diferenca_junta_blocos_vizinhos() {
        let anterior = vec![0u8; 320 * 480 * 2];
        assert!(retangulos_alterados(&anterior, &anterior, 320, 480, 40).is_empty());
        let mut atual = anterior.clone();
        let mut pinta = |x: usize, y: usize| atual[(y * 320 + x) * 2] = 0xFF;
        pinta(45, 10); // bloco (1,0)
        pinta(90, 30); // bloco (2,0): vizinho, junta com o anterior
        pinta(300, 470); // bloco (7,11): canto inferior direito
        let r = retangulos_alterados(&anterior, &atual, 320, 480, 40);
        assert_eq!(
            r,
            vec![
                Retangulo { x: 40, y: 0, largura: 80, altura: 40 },
                Retangulo { x: 280, y: 440, largura: 40, altura: 40 },
            ]
        );
        let recorte = recortar(&atual, 320, r[1]);
        assert_eq!(recorte.len(), 40 * 40 * 2);
        assert_eq!(recorte[(30 * 40 + 20) * 2], 0xFF);
    }

    #[test]
    fn orientacao_paisagem() {
        let b = orientacao(Orientacao::Paisagem);
        assert_eq!(b[5], CMD_ORIENTACAO);
        assert_eq!(b[6], 102);
        assert_eq!(&b[7..11], &[1, 0xE0, 1, 0x40]); // 480 × 320
    }
}
