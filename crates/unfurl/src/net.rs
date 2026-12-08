//! Which addresses the fetcher may connect to.
//!
//! Only globally routable unicast addresses. Everything else — loopback,
//! private ranges, link-local (cloud metadata lives at 169.254.169.254),
//! carrier-grade NAT, multicast, documentation and reserved blocks — could
//! reach something inside our own network, which is what server-side
//! request forgery is about. IPv6 forms that embed an IPv4 address (mapped,
//! compatible, 6to4, NAT64) are judged by the address they embed.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether `ip` is a public internet address.
#[must_use]
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let blocked = ip.is_unspecified()          // 0.0.0.0
        || a == 0                              // 0.0.0.0/8 "this network"
        || ip.is_loopback()                    // 127.0.0.0/8
        || ip.is_private()                     // 10/8, 172.16/12, 192.168/16
        || ip.is_link_local()                  // 169.254/16 (cloud metadata)
        || (a == 100 && (64..128).contains(&b)) // 100.64/10 carrier-grade NAT
        || (a == 192 && b == 0 && c == 0)      // 192.0.0/24 protocol assignments
        || (a == 192 && b == 0 && c == 2)      // 192.0.2/24 TEST-NET-1
        || (a == 198 && b == 51 && c == 100)   // 198.51.100/24 TEST-NET-2
        || (a == 203 && b == 0 && c == 113)    // 203.0.113/24 TEST-NET-3
        || (a == 198 && (b == 18 || b == 19))  // 198.18/15 benchmarking
        || (a == 192 && b == 88 && c == 99)    // 192.88.99/24 6to4 relay
        || ip.is_multicast()                   // 224/4
        || a >= 240; // 240/4 reserved, and 255.255.255.255 broadcast
    !blocked
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = embedded_v4(ip) {
        return is_public_v4(v4);
    }
    let s = ip.segments();
    // Only global unicast (2000::/3) is routable on the internet...
    let global_unicast = (s[0] & 0xe000) == 0x2000;
    // ...minus its special-purpose blocks.
    let special = (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || (s[0] == 0x2001 && s[1] < 0x0200)         // 2001::/23 IETF (Teredo, ORCHID...)
        || s[0] == 0x3fff; // 3fff::/20 documentation
    global_unicast && !special
}

/// The IPv4 address inside an IPv6 one that carries it.
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = ip.segments();
    let tail = Ipv4Addr::new(
        (s[6] >> 8) as u8,
        (s[6] & 0xff) as u8,
        (s[7] >> 8) as u8,
        (s[7] & 0xff) as u8,
    );
    if let Some(v4) = ip.to_ipv4_mapped() {
        return Some(v4); // ::ffff:a.b.c.d
    }
    if s[..6] == [0; 6] && !ip.is_unspecified() && !ip.is_loopback() {
        return Some(tail); // ::a.b.c.d (deprecated "compatible")
    }
    if s[0] == 0x0064 && s[1] == 0xff9b {
        return Some(tail); // 64:ff9b::/96 NAT64
    }
    if s[0] == 0x2002 {
        // 2002:AABB:CCDD::/48 6to4
        return Some(Ipv4Addr::new(
            (s[1] >> 8) as u8,
            (s[1] & 0xff) as u8,
            (s[2] >> 8) as u8,
            (s[2] & 0xff) as u8,
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn public(s: &str) -> bool {
        is_public(s.parse().expect("ip"))
    }

    #[test]
    fn allows_public_addresses() {
        for ip in [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "2606:4700:4700::1111",
            "2a00:1450:4001::200e",
        ] {
            assert!(public(ip), "{ip} should be public");
        }
    }

    #[test]
    fn blocks_internal_and_special_addresses() {
        for ip in [
            "0.0.0.0",
            "0.1.2.3",
            "127.0.0.1",
            "127.255.255.254",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254", // cloud metadata
            "100.64.0.1",
            "100.127.255.255",
            "192.0.0.8",
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.1",
            "198.18.0.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "2001:db8::1",
            "2001::1", // Teredo
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::127.0.0.1",
            "64:ff9b::10.0.0.1",
            "2002:7f00:1::1",   // 6to4 of 127.0.0.1
            "2002:c0a8:101::1", // 6to4 of 192.168.1.1
        ] {
            assert!(!public(ip), "{ip} should be blocked");
        }
    }

    #[test]
    fn judges_embedded_ipv4_by_the_address_inside() {
        assert!(public("::ffff:8.8.8.8"));
        assert!(public("64:ff9b::8.8.8.8"));
        assert!(public("2002:0808:0808::1"));
    }

    #[test]
    fn edge_of_ranges() {
        assert!(public("172.15.255.255"));
        assert!(public("172.32.0.1"));
        assert!(public("100.63.255.255"));
        assert!(public("100.128.0.1"));
        assert!(public("198.17.255.255"));
        assert!(public("198.20.0.1"));
        assert!(public("223.255.255.254"));
    }
}
