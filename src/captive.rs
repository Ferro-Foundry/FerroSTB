use crate::logger::AppState;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub async fn run_captive_portal(listener: TcpListener, app: Arc<AppState>) {
    let logged = Arc::new(AtomicBool::new(false));
    let seen_paths: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    loop {
        if let Ok((mut stream, peer)) = listener.accept().await {
            let app_c = app.clone();
            let log_flag = logged.clone();
            let seen_c = seen_paths.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let resp = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes()).await;

                if n > 0 && !peer.ip().is_loopback() {
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let mut lines = raw.lines();
                    let req_line = lines.next().unwrap_or("").trim().to_string();
                    let host = lines
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.trim().eq_ignore_ascii_case("host") {
                                Some(v.trim().to_string())
                            } else {
                                None
                            }
                        })
                        .unwrap_or_else(|| "-".to_string());

                    let is_gen204 = req_line.contains("generate_204") || req_line.contains("gen_204");
                    if !req_line.is_empty() && !is_gen204 {
                        let key = format!("{}|{}", host, req_line);
                        let should_log = seen_c
                            .lock()
                            .map(|mut s| s.len() < 80 && s.insert(key))
                            .unwrap_or(false);
                        if should_log {
                            app_c.log(
                                "HTTP",
                                "info",
                                format!(":80 {} -> {} (Host: {})", peer.ip(), req_line, host),
                            );
                        }
                    }
                }

                if !log_flag.swap(true, Ordering::Relaxed) {
                    if let Ok(mut st) = app_c.inner.lock() {
                        st.captive_passed = true;
                    }
                    app_c.log(
                        "HTTP",
                        "ok",
                        format!("Served 204 No Content to {} (Captive Portal bypassed)", peer.ip()),
                    );
                }
            });
        }
    }
}
