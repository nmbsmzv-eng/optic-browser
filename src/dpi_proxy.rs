use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

pub static DPI_ENABLED: AtomicBool = AtomicBool::new(false);
pub static DPI_PROFILE_INDEX: AtomicUsize = AtomicUsize::new(1); // Alt 1 по умолчанию

#[derive(Clone, Copy, Debug)]
enum SplitStrategy {
    TlsRecordMidSni,
    TlsRecordPos1AndSni,
    TlsTripleRecordSni,
    TcpPos1,
    TcpMidSni,
    TcpMultiChunkSni,
    TlsRecordChunked,
}

fn strategy_for_profile(idx: usize) -> SplitStrategy {
    match idx % 7 {
        0 => SplitStrategy::TlsRecordMidSni,
        1 => SplitStrategy::TlsRecordPos1AndSni,
        2 => SplitStrategy::TlsTripleRecordSni,
        3 => SplitStrategy::TcpPos1,
        4 => SplitStrategy::TcpMidSni,
        5 => SplitStrategy::TcpMultiChunkSni,
        _ => SplitStrategy::TlsRecordChunked,
    }
}

/// Запускает встроенный локальный HTTP/HTTPS прокси на 127.0.0.1:<free_port>.
/// Подключается только к WebView2 внутри OPTIC Browser — остальной ПК не затрагивается.
pub fn start_local_proxy() -> Option<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let _ = handle_client(stream);
            });
        }
    });

    Some(port)
}

fn handle_client(mut client: TcpStream) -> io::Result<()> {
    let _ = client.set_nodelay(true);
    let _ = client.set_read_timeout(Some(Duration::from_secs(15)));

    let mut req_buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 1024];
    let header_end;
    loop {
        let n = client.read(&mut tmp)?;
        if n == 0 {
            return Ok(());
        }
        req_buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_subslice(&req_buf, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if req_buf.len() > 32 * 1024 {
            return Ok(());
        }
    }

    let header_str = String::from_utf8_lossy(&req_buf[..header_end]);
    let first_line = header_str.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");

    let _ = client.set_read_timeout(None);

    if method.eq_ignore_ascii_case("CONNECT") {
        handle_connect(client, target, &req_buf[header_end..])
    } else {
        handle_plain_http(client, method, target, &header_str, &req_buf[header_end..])
    }
}

fn handle_connect(mut client: TcpStream, target: &str, leftover: &[u8]) -> io::Result<()> {
    let addr = if target.contains(':') {
        target.to_string()
    } else {
        format!("{target}:443")
    };

    let mut server = match TcpStream::connect(&addr) {
        Ok(s) => s,
        Err(_) => {
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n");
            return Ok(());
        }
    };
    let _ = server.set_nodelay(true);

    client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
    client.flush()?;

    let dpi_on = DPI_ENABLED.load(Ordering::Relaxed);
    if dpi_on {
        // Читаем первый пакет (TLS ClientHello)
        let mut hello = Vec::with_capacity(2048);
        if !leftover.is_empty() {
            hello.extend_from_slice(leftover);
        } else {
            let mut buf = [0u8; 4096];
            let _ = client.set_read_timeout(Some(Duration::from_secs(10)));
            match client.read(&mut buf) {
                Ok(0) => return Ok(()),
                Ok(n) => hello.extend_from_slice(&buf[..n]),
                Err(_) => return Ok(()),
            }
            let _ = client.set_read_timeout(None);
        }

        let strat = strategy_for_profile(DPI_PROFILE_INDEX.load(Ordering::Relaxed));
        send_tls_with_dpi_bypass(&mut server, &hello, strat)?;
    } else if !leftover.is_empty() {
        server.write_all(leftover)?;
    }

    tunnel(client, server)
}

fn handle_plain_http(
    mut client: TcpStream,
    method: &str,
    target: &str,
    header_str: &str,
    body_leftover: &[u8],
) -> io::Result<()> {
    let without_scheme = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("HTTP://"))
        .unwrap_or(target);

    let (host_port, path) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, "/"),
    };
    if host_port.is_empty() {
        return Ok(());
    }

    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:80")
    };

    let mut server = match TcpStream::connect(&addr) {
        Ok(s) => s,
        Err(_) => {
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n");
            return Ok(());
        }
    };
    let _ = server.set_nodelay(true);

    let mut rebuilt = String::with_capacity(header_str.len());
    let mut lines = header_str.split("\r\n");
    if let Some(first) = lines.next() {
        let ver = first.split_whitespace().nth(2).unwrap_or("HTTP/1.1");
        rebuilt.push_str(&format!("{method} {path} {ver}\r\n"));
    }
    for line in lines {
        if line.is_empty() {
            break;
        }
        if line.to_ascii_lowercase().starts_with("proxy-connection:") {
            continue;
        }
        rebuilt.push_str(line);
        rebuilt.push_str("\r\n");
    }
    rebuilt.push_str("\r\n");

    let bytes = rebuilt.as_bytes();
    if DPI_ENABLED.load(Ordering::Relaxed) && bytes.len() > 24 {
        // Разрезаем HTTP-запрос, чтобы DPI не собрал Host: в первом пакете
        let split_at = find_subslice(bytes, b"Host:")
            .map(|p| p + 2)
            .unwrap_or(16)
            .min(bytes.len() - 1);
        server.write_all(&bytes[..split_at])?;
        server.flush()?;
        thread::sleep(Duration::from_millis(2));
        server.write_all(&bytes[split_at..])?;
    } else {
        server.write_all(bytes)?;
    }

    if !body_leftover.is_empty() {
        server.write_all(body_leftover)?;
    }
    server.flush()?;

    tunnel(client, server)
}

fn tunnel(mut client: TcpStream, mut server: TcpStream) -> io::Result<()> {
    let mut c_read = client.try_clone()?;
    let mut s_write = server.try_clone()?;

    let t = thread::spawn(move || {
        let _ = io::copy(&mut c_read, &mut s_write);
        let _ = s_write.shutdown(Shutdown::Write);
    });

    let _ = io::copy(&mut server, &mut client);
    let _ = client.shutdown(Shutdown::Write);
    let _ = t.join();
    Ok(())
}

/// Отправляет TLS ClientHello с фрагментацией на уровне TLS Record Layer и/или TCP-сегментов.
/// Полностью соответствует стандарту TLS (RFC 5246/8446) — сервер всегда принимает соединение,
/// а DPI теряет SNI при анализе первого пакета.
fn send_tls_with_dpi_bypass(
    server: &mut TcpStream,
    data: &[u8],
    strat: SplitStrategy,
) -> io::Result<()> {
    // Проверяем, что это TLS Handshake Record (0x16, version 0x03 0x01..0x03)
    let is_tls = data.len() > 9 && data[0] == 0x16 && data[1] == 0x03;
    if !is_tls {
        return write_tcp_split(server, data, 2);
    }

    let rec_len = u16::from_be_bytes([data[3], data[4]]) as usize;
    if 5 + rec_len > data.len() || rec_len < 16 {
        return write_tcp_split(server, data, 2);
    }

    let payload = &data[5..5 + rec_len];
    let tail = &data[5 + rec_len..];
    let ver_hi = data[1];
    let ver_lo = data[2];

    let (sni_start, sni_end) = find_sni_range(payload).unwrap_or((payload.len() / 2, payload.len() / 2 + 4));
    let sni_mid = ((sni_start + sni_end) / 2).clamp(2, payload.len() - 2);

    match strat {
        SplitStrategy::TlsRecordMidSni => {
            write_tls_record(server, ver_hi, ver_lo, &payload[..sni_mid])?;
            thread::sleep(Duration::from_millis(1));
            write_tls_record(server, ver_hi, ver_lo, &payload[sni_mid..])?;
        }
        SplitStrategy::TlsRecordPos1AndSni => {
            write_tls_record(server, ver_hi, ver_lo, &payload[..1])?;
            thread::sleep(Duration::from_millis(1));
            write_tls_record(server, ver_hi, ver_lo, &payload[1..sni_mid])?;
            thread::sleep(Duration::from_millis(1));
            write_tls_record(server, ver_hi, ver_lo, &payload[sni_mid..])?;
        }
        SplitStrategy::TlsTripleRecordSni => {
            let p1 = sni_start.clamp(2, payload.len() - 4);
            let p2 = sni_mid.clamp(p1 + 1, payload.len() - 2);
            write_tls_record(server, ver_hi, ver_lo, &payload[..p1])?;
            thread::sleep(Duration::from_millis(1));
            write_tls_record(server, ver_hi, ver_lo, &payload[p1..p2])?;
            thread::sleep(Duration::from_millis(1));
            write_tls_record(server, ver_hi, ver_lo, &payload[p2..])?;
        }
        SplitStrategy::TcpPos1 => {
            write_tcp_split(server, &data[..5 + rec_len], 1)?;
        }
        SplitStrategy::TcpMidSni => {
            write_tcp_split(server, &data[..5 + rec_len], 5 + sni_mid)?;
        }
        SplitStrategy::TcpMultiChunkSni => {
            let p_start = (5 + sni_start).min(5 + rec_len);
            let p_end = (5 + sni_end).min(5 + rec_len);
            server.write_all(&data[..p_start])?;
            server.flush()?;
            let mut cur = p_start;
            while cur < p_end {
                let next = (cur + 2).min(p_end);
                thread::sleep(Duration::from_millis(1));
                server.write_all(&data[cur..next])?;
                server.flush()?;
                cur = next;
            }
            if p_end < 5 + rec_len {
                thread::sleep(Duration::from_millis(1));
                server.write_all(&data[p_end..5 + rec_len])?;
                server.flush()?;
            }
        }
        SplitStrategy::TlsRecordChunked => {
            let p1 = sni_start.clamp(2, payload.len() - 4);
            let p2 = sni_end.clamp(p1 + 2, payload.len() - 1);
            write_tls_record(server, ver_hi, ver_lo, &payload[..p1])?;
            let mut cur = p1;
            while cur < p2 {
                let next = (cur + 3).min(p2);
                thread::sleep(Duration::from_millis(1));
                write_tls_record(server, ver_hi, ver_lo, &payload[cur..next])?;
                cur = next;
            }
            if p2 < payload.len() {
                write_tls_record(server, ver_hi, ver_lo, &payload[p2..])?;
            }
        }
    }

    if !tail.is_empty() {
        server.write_all(tail)?;
        server.flush()?;
    }
    Ok(())
}

fn write_tls_record(server: &mut TcpStream, ver_hi: u8, ver_lo: u8, part: &[u8]) -> io::Result<()> {
    if part.is_empty() {
        return Ok(());
    }
    let len = part.len() as u16;
    let mut rec = Vec::with_capacity(5 + part.len());
    rec.push(0x16);
    rec.push(ver_hi);
    rec.push(ver_lo);
    rec.extend_from_slice(&len.to_be_bytes());
    rec.extend_from_slice(part);
    server.write_all(&rec)?;
    server.flush()
}

fn write_tcp_split(server: &mut TcpStream, data: &[u8], split_at: usize) -> io::Result<()> {
    if data.len() <= 2 {
        server.write_all(data)?;
        return server.flush();
    }
    let pos = split_at.clamp(1, data.len() - 1);
    server.write_all(&data[..pos])?;
    server.flush()?;
    thread::sleep(Duration::from_millis(1));
    server.write_all(&data[pos..])?;
    server.flush()
}

/// Находит диапазон байт имени хоста SNI внутри TLS ClientHello payload.
fn find_sni_range(payload: &[u8]) -> Option<(usize, usize)> {
    // Handshake type 0x01 (ClientHello)
    if payload.len() < 42 || payload[0] != 0x01 {
        return None;
    }
    let mut i = 4 + 2 + 32; // header(4) + version(2) + random(32)
    if i >= payload.len() {
        return None;
    }
    let sid_len = payload[i] as usize;
    i += 1 + sid_len;
    if i + 2 > payload.len() {
        return None;
    }
    let cs_len = u16::from_be_bytes([payload[i], payload[i + 1]]) as usize;
    i += 2 + cs_len;
    if i >= payload.len() {
        return None;
    }
    let comp_len = payload[i] as usize;
    i += 1 + comp_len;
    if i + 2 > payload.len() {
        return None;
    }
    let ext_total = u16::from_be_bytes([payload[i], payload[i + 1]]) as usize;
    i += 2;
    let ext_end = (i + ext_total).min(payload.len());

    while i + 4 <= ext_end {
        let ext_type = u16::from_be_bytes([payload[i], payload[i + 1]]);
        let ext_len = u16::from_be_bytes([payload[i + 2], payload[i + 3]]) as usize;
        i += 4;
        if ext_type == 0x0000 && i + 5 <= ext_end {
            // SNI list len (2) + name type (1) + name len (2)
            let name_len = u16::from_be_bytes([payload[i + 3], payload[i + 4]]) as usize;
            let start = i + 5;
            let end = (start + name_len).min(ext_end);
            if end > start {
                return Some((start, end));
            }
        }
        i += ext_len;
    }
    None
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
