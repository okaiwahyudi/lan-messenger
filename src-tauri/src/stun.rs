//! Memberi tahu alamat balik untuk telepon antar-router (STUN, RFC 8489).
//!
//! PC di balik router lain hanya tahu alamatnya sendiri, yang tidak bisa dicapai dari luar router itu.
//! Lawan bicaranya melihat alamat yang benar, jadi ia yang ditanyai, lewat port penemuan yang sama.
//! Tidak ada server di luar: pertanyaannya hanya ke PC lawan bicara, dan suara tetap mengalir langsung.

use std::net::SocketAddrV4;

const ASK: [u8; 2] = [0x00, 0x01];
const ANSWER: [u8; 2] = [0x01, 0x01];
const MAGIC: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];
const HEAD: usize = 20;

/// Jawaban untuk pertanyaan alamat. Kosong jika isinya bukan pertanyaan itu, atau penanyanya dari internet.
pub fn answer(ask: &[u8], from: SocketAddrV4) -> Option<[u8; HEAD + 12]> {
    let len = usize::from(u16::from_be_bytes([*ask.get(2)?, *ask.get(3)?]));
    if ask.len() != HEAD + len || ask[..2] != ASK || ask[4..8] != MAGIC {
        return None;
    }
    if !(from.ip().is_private() || from.ip().is_loopback() || from.ip().is_link_local()) {
        return None;
    }
    let mut out = [0; HEAD + 12];
    out[..2].copy_from_slice(&ANSWER);
    out[3] = 12;
    out[4..HEAD].copy_from_slice(&ask[4..HEAD]);
    // XOR-MAPPED-ADDRESS, IPv4.
    out[HEAD..HEAD + 6].copy_from_slice(&[0x00, 0x20, 0, 8, 0, 1]);
    let (port, ip) = (from.port().to_be_bytes(), from.ip().octets());
    for (i, b) in port.iter().enumerate() {
        out[HEAD + 6 + i] = b ^ MAGIC[i];
    }
    for (i, b) in ip.iter().enumerate() {
        out[HEAD + 8 + i] = b ^ MAGIC[i];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask() -> Vec<u8> {
        [&ASK[..], &[0, 0], &MAGIC, b"dua belas by"].concat()
    }

    #[test]
    fn alamat_penanya_dikembalikan() {
        // Contoh dari RFC 5769: 192.0.2.1:32853 menjadi a147 e112a643. Di sini dengan alamat LAN.
        let out = answer(&ask(), "192.168.18.7:32853".parse().unwrap()).unwrap();
        assert_eq!(out[..4], [1, 1, 0, 12]);
        assert_eq!(out[8..20], *b"dua belas by");
        assert_eq!(out[20..28], [0, 0x20, 0, 8, 0, 1, 0xa1, 0x47]);
        assert_eq!(out[28..], [192 ^ 0x21, 168 ^ 0x12, 18 ^ 0xa4, 7 ^ 0x42]);
    }

    #[test]
    fn selain_pertanyaan_alamat_dari_lan_tidak_dijawab() {
        let lan = "192.168.18.7:5000".parse().unwrap();
        assert!(answer(&ask(), "8.8.8.8:5000".parse().unwrap()).is_none());
        assert!(answer(b"", lan).is_none());
        assert!(answer(br#"{"app":"lan-messenger"}"#, lan).is_none());
        assert!(answer(&[&ask()[..], &[0]].concat(), lan).is_none());
        let reply = answer(&ask(), lan).unwrap();
        assert!(answer(&reply, lan).is_none(), "jawaban tidak boleh dijawab lagi");
    }
}
