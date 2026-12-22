//! Mencari jaringan rumah atau kantor di atas router sendiri, misalnya router WiFi yang
//! dicolokkan ke router internet. Siaran UDP berhenti di router pertama, jadi PC di sana
//! harus ditanyai satu per satu.

use std::net::Ipv4Addr;
use windows_sys::Win32::NetworkManagement::IpHelper::{
    IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY, IP_OPTION_INFORMATION, IP_TTL_EXPIRED_TRANSIT,
};

/// Alamat router ke-`hop`. Tujuannya tidak pernah dicapai: paketnya habis di router itu.
fn router(hop: u8) -> Option<Ipv4Addr> {
    let opt = IP_OPTION_INFORMATION { Ttl: hop, Tos: 0, Flags: 0, OptionsSize: 0, OptionsData: std::ptr::null_mut() };
    // u64 supaya letaknya di memori cocok untuk ICMP_ECHO_REPLY.
    let mut buf = [0u64; 64];
    let to = u32::from_ne_bytes([1, 1, 1, 1]);
    unsafe {
        let h = IcmpCreateFile();
        if h as isize == -1 {
            return None;
        }
        IcmpSendEcho(h, to, std::ptr::null(), 0, &opt, buf.as_mut_ptr().cast(), std::mem::size_of_val(&buf) as u32, 1000);
        IcmpCloseHandle(h);
        let r = &*buf.as_ptr().cast::<ICMP_ECHO_REPLY>();
        (r.Status == IP_TTL_EXPIRED_TRANSIT).then(|| Ipv4Addr::from(r.Address.to_ne_bytes()))
    }
}

/// Semua alamat di jaringan milik `router`. Hanya 192.168.x.x: alamat pribadi lain (10.x, 100.64.x)
/// sering dipakai penyedia internet, dan jaringan mereka tidak boleh ditanyai.
fn hosts(router: Ipv4Addr, own: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    let [a, b, c, _] = router.octets();
    if (a, b) != (192, 168) || own.iter().any(|ip| ip.octets()[..3] == [a, b, c]) {
        return vec![];
    }
    (1..=254).map(|d| Ipv4Addr::new(a, b, c, d)).filter(|ip| *ip != router).collect()
}

/// Alamat yang perlu ditanyai. Kosong jika hanya ada satu router. Menunggu sampai satu detik.
pub fn find(own: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    router(2).map(|r| hosts(r, own)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jaringan_penyedia_internet_tidak_ditanyai() {
        let own = [Ipv4Addr::new(192, 168, 110, 19)];
        let ask = |a, b, c, d| hosts(Ipv4Addr::new(a, b, c, d), &own).len();
        assert_eq!(ask(192, 168, 18, 1), 253);
        assert_eq!(ask(192, 168, 110, 1), 0);
        for (a, b) in [(10, 106), (100, 64), (172, 16), (103, 28)] {
            assert_eq!(ask(a, b, 0, 1), 0);
        }
    }

    #[test]
    #[ignore = "bergantung pada jaringan PC ini"]
    fn lihat_router_di_atas() {
        println!("router 1 {:?}, router 2 {:?}", router(1), router(2));
    }
}
