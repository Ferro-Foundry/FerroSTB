use crate::logger::AppState;
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use tokio::net::UdpSocket;
use tokio::sync::watch;

pub async fn run_dns_server(
    socket: UdpSocket,
    host_ip: Ipv4Addr,
    ntp_active: bool,
    stb_tx: watch::Sender<Option<IpAddr>>,
    app: Arc<AppState>,
) {
    let mut buf = [0u8; 512];
    let mut logged_domains: HashSet<String> = HashSet::new();
    let mut logged_ignored: HashSet<String> = HashSet::new();
    let mut logged_host_domains: HashSet<String> = HashSet::new();
    let mut ipv6_warned = false;

    loop {
        let (len, peer) = match socket.recv_from(&mut buf).await {
            Ok(res) => res,
            Err(_) => continue,
        };
        if len < 12 {
            continue;
        }

        let is_local_host = peer.ip() == IpAddr::V4(host_ip) || peer.ip().is_loopback();

        if !is_local_host {
            let _ = stb_tx.send_if_modified(|curr| {
                if curr.is_none() {
                    *curr = Some(peer.ip());
                    true
                } else {
                    false
                }
            });
            app.note_detected_stb(&peer.ip().to_string());
        }

        let (qname_raw, qtype) = parse_question(&buf[12..len]);
        let qname = qname_raw.to_ascii_lowercase();

        if !is_local_host && (qtype == 28 || qname.contains("-v6.")) && !ipv6_warned {
            ipv6_warned = true;
            app.set_ipv6_leak();
            app.log(
                "DNS",
                "warn",
                format!(
                    "IPv6 DNS query ('{}', type={}) detected from {} -- disable IPv6 on router if ACS Inform stalls.",
                    qname, qtype, peer.ip()
                ),
            );
        }

        if !ntp_active && (qname.contains("ntp") || qname.contains("time.")) {
            continue;
        }

        if should_spoof(&qname) {
            if is_local_host {
                if logged_host_domains.len() < 120 && logged_host_domains.insert(format!("{}:{}", qname, qtype)) {
                    app.log(
                        "DNS",
                        "info",
                        format!("Spoofed '{}' (type={}) -> {} (host {})", qname, qtype, host_ip, peer.ip()),
                    );
                }
            } else {
                if let Ok(mut st) = app.inner.lock() {
                    st.dns_spoof_count += 1;
                }
                app.set_step(2, "STB DNS & Clock Sync Active");
                if logged_domains.len() < 120 && logged_domains.insert(format!("{}:{}", qname, qtype)) {
                    app.log(
                        "DNS",
                        "ok",
                        format!("Spoofed '{}' (type={}) -> {} (STB {})", qname, qtype, host_ip, peer.ip()),
                    );
                }
            }
            if qtype == 1 {
                if let Some(resp) = build_dns_response(&buf[..len], host_ip) {
                    let _ = socket.send_to(&resp, peer).await;
                }
            } else if let Some(resp) = build_nodata_response(&buf[..len]) {
                let _ = socket.send_to(&resp, peer).await;
            }
        } else {
            if !is_local_host
                && !qname.is_empty()
                && logged_ignored.len() < 200
                && logged_ignored.insert(format!("{}:{}", qname, qtype))
            {
                app.log(
                    "DNS",
                    "info",
                    format!("Unspoofed (NXDOMAIN) '{}' (type={}) from STB {}", qname, qtype, peer.ip()),
                );
            }
            if let Some(resp) = build_nxdomain_response(&buf[..len]) {
                let _ = socket.send_to(&resp, peer).await;
            }
        }
    }
}

fn should_spoof(qname: &str) -> bool {
    qname.contains("acs")
        || qname.contains("tr069")
        || qname.contains("jiostb.com")
        || qname.contains("iot.jio.com")
        || qname == "api.jio.com"
        || qname == "jiostb.cdn.jio.com"
        || qname.contains("time.")
        || qname.contains("ntp.")
        || qname.contains("gstatic.com")
        || qname.contains("google.com")
        || qname.contains("googleapis.com")
        || qname.contains("android.com")
}

fn parse_question(mut slice: &[u8]) -> (String, u16) {
    let mut parts = Vec::new();
    while !slice.is_empty() {
        let l = slice[0] as usize;
        if l == 0 {
            slice = &slice[1..];
            break;
        }
        if slice.len() < 1 + l {
            break;
        }
        parts.push(String::from_utf8_lossy(&slice[1..1 + l]).to_string());
        slice = &slice[1 + l..];
    }
    let qtype = if slice.len() >= 2 {
        u16::from_be_bytes([slice[0], slice[1]])
    } else {
        1
    };
    (parts.join("."), qtype)
}

fn build_dns_response(query: &[u8], spoof_ip: Ipv4Addr) -> Option<Vec<u8>> {
    let mut pos = 12;
    while pos < query.len() && query[pos] != 0 {
        pos += (query[pos] as usize) + 1;
    }
    pos += 5;
    if pos > query.len() {
        return None;
    }

    let mut resp = Vec::with_capacity(pos + 16);
    resp.extend_from_slice(&query[0..2]);
    resp.extend_from_slice(&[0x81, 0x80, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]);
    resp.extend_from_slice(&query[12..pos]);
    resp.extend_from_slice(&[0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3c, 0x00, 0x04]);
    resp.extend_from_slice(&spoof_ip.octets());
    Some(resp)
}

fn build_nodata_response(query: &[u8]) -> Option<Vec<u8>> {
    let mut pos = 12;
    while pos < query.len() && query[pos] != 0 {
        pos += (query[pos] as usize) + 1;
    }
    pos += 5;
    if pos > query.len() {
        return None;
    }

    let mut resp = Vec::with_capacity(pos);
    resp.extend_from_slice(&query[0..2]);
    resp.extend_from_slice(&[0x81, 0x80, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    resp.extend_from_slice(&query[12..pos]);
    Some(resp)
}

fn build_nxdomain_response(query: &[u8]) -> Option<Vec<u8>> {
    let mut pos = 12;
    while pos < query.len() && query[pos] != 0 {
        pos += (query[pos] as usize) + 1;
    }
    pos += 5;
    if pos > query.len() {
        return None;
    }

    let mut resp = Vec::with_capacity(pos);
    resp.extend_from_slice(&query[0..2]);
    resp.extend_from_slice(&[0x81, 0x83, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    resp.extend_from_slice(&query[12..pos]);
    Some(resp)
}
