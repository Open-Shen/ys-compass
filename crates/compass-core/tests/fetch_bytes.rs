use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fischl::utils::downloader::{DownloadingError, fetch_bytes};
use reqwest::Client;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn body() -> Vec<u8> {
    (0..251).cycle().take(64 * 1024).collect()
}

fn client() -> Client {
    Client::builder()
        .no_proxy()
        .build()
        .expect("plain client builds")
}

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback bind");
    let url = format!(
        "http://{}/manifest",
        listener.local_addr().expect("bound address")
    );

    (listener, url)
}

/// Reads one request head and returns it lowercased.
async fn read_request(stream: &mut TcpStream) -> String {
    let mut request = Vec::new();
    let mut buffer = [0; 1024];
    while !request.ends_with(b"\r\n\r\n") {
        let read = stream.read(&mut buffer).await.expect("request read");
        assert!(read > 0, "client hung up mid-request");
        request.extend_from_slice(&buffer[..read]);
    }

    String::from_utf8_lossy(&request).to_ascii_lowercase()
}

#[tokio::test(start_paused = true)]
async fn a_dropped_body_read_resumes_from_the_bytes_received() {
    let (listener, url) = listen().await;
    let manifest = body();
    let half = manifest.len() / 2;

    let server = tokio::spawn(async move {
        let (mut first, _) = listener.accept().await.expect("first connection");
        read_request(&mut first).await;
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n",
            manifest.len()
        );
        first.write_all(head.as_bytes()).await.expect("first head");
        first
            .write_all(&manifest[..half])
            .await
            .expect("first half");
        drop(first);

        let (mut second, _) = listener.accept().await.expect("second connection");
        let request = read_request(&mut second).await;
        let (last, total) = (manifest.len() - 1, manifest.len());
        let head = format!(
            "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes {half}-{last}/{total}\r\n\
             content-length: {}\r\n\r\n",
            total - half
        );
        second
            .write_all(head.as_bytes())
            .await
            .expect("second head");
        second
            .write_all(&manifest[half..])
            .await
            .expect("second half");

        request
    });

    let fetched = fetch_bytes(&client(), &url, None).await;
    let resumed = server.await.expect("server task");

    assert!(
        resumed.contains(&format!("range: bytes={}-", body().len() / 2)),
        "the retry asks for the rest: {resumed}"
    );
    assert!(fetched == Ok(body()), "the halves join into the whole body");
}

#[tokio::test(start_paused = true)]
async fn a_cancel_mid_body_stops_the_read() {
    let (listener, url) = listen().await;
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);

    let _server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("connection");
        read_request(&mut stream).await;
        let manifest = body();
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n",
            manifest.len()
        );
        stream.write_all(head.as_bytes()).await.expect("head");
        stream
            .write_all(&manifest[..1024])
            .await
            .expect("first chunk");
        flag.store(true, Ordering::Relaxed);

        // Hold the body open until the client hangs up.
        let _ = stream.read(&mut [0; 1]).await;
    });

    let fetched = tokio::time::timeout(
        Duration::from_secs(5),
        fetch_bytes(&client(), &url, Some(&cancel)),
    )
    .await;

    assert!(
        matches!(fetched, Ok(Err(DownloadingError::Cancelled))),
        "a stalled body gives up on cancel: {fetched:?}"
    );
}
