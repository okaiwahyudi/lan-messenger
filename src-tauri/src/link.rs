//! Saluran terenkripsi di atas TCP (Noise XX, X25519 + ChaCha20-Poly1305).
//!
//! ID sebuah PC adalah kunci publiknya. Jabat tangan membuktikan bahwa lawan
//! bicara benar-benar memegang kunci rahasia untuk ID itu.

use crate::store::Quote;
use serde::{Deserialize, Serialize};
use snow::{Builder, StatelessTransportState};
use std::{error::Error, sync::Arc, time::Duration};
use uuid::Uuid;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{
        tcp::{OwnedReadHalf, OwnedWriteHalf},
        TcpStream,
    },
    time::timeout,
};

pub type Res<T> = Result<T, Box<dyn Error + Send + Sync>>;

const PATTERN: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"lan-messenger/1";
const MAX_FRAME: usize = 65535;
const TAG: usize = 16;

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Wire {
    /// `photo`: hash foto profil, kosong jika tidak ada.
    Hello { name: String, pc: String, #[serde(default)] photo: String },
    /// `urgent`: ditandai penting oleh pengirimnya.
    Msg {
        uid: String, text: String, ts: i64, #[serde(default, skip_serializing_if = "Option::is_none")] re: Option<Quote>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] urgent: bool,
    },
    Ack { uid: String },
    Read { uid: String },
    /// Tawaran file. Isinya baru dikirim setelah penerima meminta dengan Get.
    File { uid: String, name: String, size: u64, ts: i64 },
    Get { uid: String, offset: u64 },
    Sum { uid: String, hash: String },
    Got { uid: String },
    Stop { uid: String, reason: String, sender: bool },
    /// Sinyal panggilan. `data` berisi SDP untuk offer/answer.
    Call { call: String, kind: String, data: String },
    /// Sinyal telepon grup. Terpisah dari Call karena versi lama memutus koneksi pada jenis Call yang asing.
    Room { group: String, kind: String, data: String },
    /// Daftar anggota grup, hanya sah dari pengelolanya. Dijawab dengan GroupHave.
    Group { id: String, name: String, owner: String, rev: i64, members: Vec<(String, String)> },
    GroupHave { group: String, rev: i64 },
    GroupLeave { group: String },
    /// Meminta lawan mengirim lagi urusan grup yang masih tertunda.
    GroupSync,
    /// `file`: nama dan ukuran file. `text` lalu hanya keterangan untuk versi lama.
    GroupMsg {
        group: String, uid: String, text: String, ts: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")] re: Option<Quote>,
        #[serde(default, skip_serializing_if = "Option::is_none")] file: Option<(String, u64)>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] urgent: bool,
    },
    /// Pesan `uid` diedit ("edit"), dihapus ("del"), atau diberi reaksi ("react"). `group` kosong untuk chat biasa.
    Change { id: String, group: String, uid: String, kind: String, text: String },
    ChangeGot { id: String },
    /// Hash foto grup dari pengelolanya, dikirim setiap kali tersambung. Kosong berarti tidak ada.
    GroupPhoto { group: String, photo: String },
    GroupGot { group: String, uid: String },
    GroupRead { group: String, uid: String },
    /// Alamat PC lain yang sedang tersambung dengan pengirim: kode identitas dan alamatnya.
    Peers { list: Vec<(String, std::net::SocketAddr)> },
    /// Meminta isi foto profil atau GIF. Dijawab dengan Media, lalu potongan.
    Want { hash: String },
    Media { hash: String, size: u64 },
    /// `group` kosong untuk chat biasa. Tidak disimpan dan tidak diulang.
    Typing { #[serde(default)] group: String, on: bool },
    /// Lagu yang sedang didengar pengirim. Kosong berarti tidak ada.
    Song { text: String },
    Ping,
    /// Jenis pesan dari versi aplikasi yang lebih baru. Diabaikan.
    #[serde(other)]
    Unknown,
}

/// Satu kiriman di kabel: pesan JSON, atau potongan file biner.
pub enum Out {
    Wire(Wire),
    Chunk { uid: Uuid, offset: u64, data: Vec<u8> },
}

/// Pembuka potongan file: penanda (JSON selalu diawali '{'), uid, offset.
const CHUNK_MARK: u8 = 0;
const CHUNK_HEAD: usize = 1 + 16 + 8;

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Membuat pasangan kunci baru: (rahasia, publik).
pub fn new_keys() -> Res<(Vec<u8>, Vec<u8>)> {
    let k = Builder::new(PATTERN.parse()?).generate_keypair()?;
    Ok((k.private, k.public))
}

pub struct Reader {
    io: OwnedReadHalf,
    noise: Arc<StatelessTransportState>,
    nonce: u64,
}

pub struct Writer {
    io: OwnedWriteHalf,
    noise: Arc<StatelessTransportState>,
    nonce: u64,
}

async fn read_frame(io: &mut (impl AsyncReadExt + Unpin)) -> Res<Vec<u8>> {
    let mut b = vec![0; io.read_u16().await? as usize];
    io.read_exact(&mut b).await?;
    Ok(b)
}

async fn write_frame(io: &mut (impl AsyncWriteExt + Unpin), data: &[u8]) -> Res<()> {
    let mut b = Vec::with_capacity(data.len() + 2);
    b.extend_from_slice(&u16::try_from(data.len())?.to_be_bytes());
    b.extend_from_slice(data);
    io.write_all(&b).await?;
    Ok(())
}

/// Jabat tangan. Mengembalikan ID lawan yang sudah terbukti.
pub async fn handshake(stream: TcpStream, key: &[u8], initiator: bool) -> Res<(String, Reader, Writer)> {
    timeout(Duration::from_secs(5), async {
        stream.set_nodelay(true)?;
        let (mut r, mut w) = stream.into_split();
        let b = Builder::new(PATTERN.parse()?).local_private_key(key)?.prologue(PROLOGUE)?;
        let mut hs = if initiator { b.build_initiator()? } else { b.build_responder()? };
        let mut buf = vec![0; MAX_FRAME];
        while !hs.is_handshake_finished() {
            if hs.is_my_turn() {
                let n = hs.write_message(&[], &mut buf)?;
                write_frame(&mut w, &buf[..n]).await?;
            } else {
                hs.read_message(&read_frame(&mut r).await?, &mut buf)?;
            }
        }
        let id = hex(hs.get_remote_static().ok_or("kunci lawan tidak ada")?);
        let noise = Arc::new(hs.into_stateless_transport_mode()?);
        Ok((id, Reader { io: r, noise: noise.clone(), nonce: 0 }, Writer { io: w, noise, nonce: 0 }))
    })
    .await?
}

impl Reader {
    pub async fn recv(&mut self) -> Res<Out> {
        let frame = read_frame(&mut self.io).await?;
        let mut out = vec![0; frame.len()];
        let n = self.noise.read_message(self.nonce, &frame, &mut out)?;
        self.nonce += 1;
        out.truncate(n);
        if out.first() == Some(&CHUNK_MARK) {
            if n < CHUNK_HEAD {
                return Err("potongan file tidak sah".into());
            }
            let data = out.split_off(CHUNK_HEAD);
            let uid = Uuid::from_slice(&out[1..17])?;
            return Ok(Out::Chunk { uid, offset: u64::from_be_bytes(out[17..25].try_into()?), data });
        }
        Ok(Out::Wire(serde_json::from_slice(&out)?))
    }
}

impl Writer {
    pub async fn send(&mut self, m: &Out) -> Res<()> {
        let plain = match m {
            Out::Wire(m) => serde_json::to_vec(m)?,
            Out::Chunk { uid, offset, data } => {
                let mut b = Vec::with_capacity(CHUNK_HEAD + data.len());
                b.push(CHUNK_MARK);
                b.extend_from_slice(uid.as_bytes());
                b.extend_from_slice(&offset.to_be_bytes());
                b.extend_from_slice(data);
                b
            }
        };
        if plain.len() + TAG > MAX_FRAME {
            return Err("pesan terlalu besar".into());
        }
        let mut out = vec![0; plain.len() + TAG];
        let n = self.noise.write_message(self.nonce, &plain, &mut out)?;
        self.nonce += 1;
        write_frame(&mut self.io, &out[..n]).await
    }
}
