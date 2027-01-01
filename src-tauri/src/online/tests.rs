use super::*;
use crate::Active;
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

#[test]
fn only_a_canonical_identifier_can_be_sent() {
    let hash = [0xab; 20];
    let expected = format!(
        "{API}?url=magnet%3A%3Fxt%3Durn%3Abtih%3A{}",
        "ab".repeat(20)
    );
    assert_eq!(API, "https://whatslink.info/api/v1/link");
    for raw in ["AB".repeat(20), BASE32.encode(&hash).to_lowercase()] {
        assert_eq!(query_url(&raw).unwrap().as_str(), expected);
    }
    for raw in [
        format!("{}&tr=private", "ab".repeat(20)),
        format!("magnet:?xt=urn:btih:{}&dn=test", "ab".repeat(20)),
        format!("1220{}", "ab".repeat(32)),
        "https://example.invalid".into(),
        BASE32.encode(&[0; 19]),
        "8".repeat(32),
        "z".repeat(40),
    ] {
        assert!(query_url(&raw).is_err());
    }
}

#[tokio::test]
async fn test_mode_disables_the_external_service() {
    assert_eq!(
        lookup(&"ab".repeat(20)).await.unwrap_err(),
        "本地测试模式不访问在线查询服务。"
    );
}

#[test]
fn no_links_or_invented_files_in_an_unverified_summary() {
    let data = json!({
        "name": " 示例合集 ", "size": 5_000_000_001_u64, "count": 1,
        "type": "magnet", "file_type": "folder", "error": "",
        "screenshots": [{"time": 0, "screenshot": "https://example.invalid"}],
        "files": [{"name": "ignored.mp4"}],
    });
    let summary = decode(&serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(summary).unwrap(),
        json!({
            "name": "示例合集", "count": 1, "size": 5_000_000_001_u64, "fileType": "folder", "screenshotCount": 0, "externalScreenshots": [], "screenshotIssue": "blocked"
        })
    );
    let partial = decode(br#"{"count":42,"file_type":"new","size":0,"error":null}"#).unwrap();
    assert_eq!(partial.name, "");
    assert_eq!(partial.size, None);
    assert_eq!(partial.count, Some(42));
    assert_eq!(partial.file_type, "unknown");
}

#[test]
fn rejects_untrusted_failure_text_empty_results_and_invalid_numbers() {
    for payload in [
        json!({"error":"remote error contains a private link", "name":"ignore me"}),
        json!({"name":"  ", "count":0, "size":0}),
        json!({"screenshots":["https://example.invalid"]}),
    ] {
        assert_eq!(
            decode(&serde_json::to_vec(&payload).unwrap()).unwrap_err(),
            EMPTY
        );
    }
    for payload in [
        json!({"count":-1}),
        json!({"size": 1_u64 << 53}),
        json!({"count":1.5}),
        json!({"name":"a".repeat(513)}),
        json!({"name":"hidden\u{202e}txt"}),
        json!({"name":"line\nbreak"}),
    ] {
        assert_eq!(
            decode(&serde_json::to_vec(&payload).unwrap()).unwrap_err(),
            INVALID
        );
    }
    assert_eq!(decode(b"<html>not JSON</html>").unwrap_err(), INVALID);
}

async fn fixture() -> (TcpListener, Url) {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut url = query_url(&"ab".repeat(20)).unwrap();
    url.set_scheme("http").unwrap();
    url.set_host(Some("127.0.0.1")).unwrap();
    url.set_port(Some(socket.local_addr().unwrap().port()))
        .unwrap();
    (socket, url)
}

async fn accept(listener: &TcpListener) -> TcpStream {
    read_request(
        listener,
        &format!(
            "GET /api/v1/link?url=magnet%3A%3Fxt%3Durn%3Abtih%3A{} HTTP/1.1\r\n",
            "ab".repeat(20)
        ),
    )
    .await
}

async fn read_request(listener: &TcpListener, expected: &str) -> TcpStream {
    let (socket, _) = listener.accept().await.unwrap();
    let mut reader = BufReader::new(socket);
    let mut buf = String::new();
    reader.read_line(&mut buf).await.unwrap();
    assert_eq!(buf, expected);
    loop {
        buf.clear();
        assert_ne!(reader.read_line(&mut buf).await.unwrap(), 0);
        if buf == "\r\n" {
            break;
        }
        let key = buf.split_once(':').unwrap().0.to_ascii_lowercase();
        assert!(!matches!(
            key.as_str(),
            "referer" | "cookie" | "authorization"
        ));
    }
    reader.into_inner()
}

async fn exchange(reply: &str) -> Result<Summary> {
    let (listener, url) = fixture().await;
    let server = async {
        let mut socket = accept(&listener).await;
        socket.write_all(reply.as_bytes()).await.unwrap();
    };
    let (result, ()) = timeout(Duration::from_secs(4), async {
        tokio::join!(request(url), server)
    })
    .await
    .unwrap();
    result
}

#[tokio::test]
async fn query_reads_only_json_and_never_follows_redirects_or_retries() {
    let result = exchange(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nConnection: close\r\n\r\n{\"name\":\"ok\",\"file_type\":\"video\"}",
    )
    .await
    .unwrap();
    assert_eq!(result.name, "ok");
    assert_eq!(result.file_type, "video");
    let redirect =
        exchange("HTTP/1.1 302 Found\r\nLocation: /follow\r\nContent-Length: 0\r\n\r\n").await;
    assert_eq!(redirect.unwrap_err(), "在线服务暂不可用，请稍后重试。");
    let quota =
        exchange("HTTP/1.1 429 Too Many Requests\r\nConnection: close\r\n\r\nprivate text").await;
    assert_eq!(quota.unwrap_err(), "在线服务查询次数已达上限，请稍后重试。");
    assert_eq!(
        exchange("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap_err(),
        EMPTY
    );
}

#[tokio::test]
async fn size_limit_applies_with_and_without_content_length() {
    let header = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\n\r\n", LIMIT + 1);
    assert_eq!(exchange(&header).await.unwrap_err(), TOO_LARGE);
    let body = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nConnection: close\r\n\r\n{}",
        "a".repeat(LIMIT + 1)
    );
    assert_eq!(exchange(&body).await.unwrap_err(), TOO_LARGE);
}

#[tokio::test]
async fn cancellation_stops_an_incomplete_body_and_releases_the_slot() {
    let (listener, url) = fixture().await;
    let active = Active::default();
    let server = async {
        let mut socket = accept(&listener).await;
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: 999\r\n\r\n{")
            .await
            .unwrap();
        active.clear(7);
        let mut byte = [0; 1];
        match socket.read(&mut byte).await {
            Ok(n) => assert_eq!(n, 0),
            Err(err) => assert_eq!(err.kind(), std::io::ErrorKind::ConnectionReset),
        }
    };
    let (result, ()) = timeout(Duration::from_secs(4), async {
        tokio::join!(active.run(7, request(url)), server)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap_err(), "已取消查询");
    assert!(active.0.lock().unwrap().is_none());
}

#[tokio::test]
async fn a_stalled_reply_hits_the_total_timeout() {
    let (listener, url) = fixture().await;
    let server = async {
        let mut socket = accept(&listener).await;
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: 20\r\n\r\n{")
            .await
            .unwrap();
        tokio::time::sleep(TIMEOUT + Duration::from_secs(4)).await;
    };
    tokio::select! {
        result = request(url) => assert_eq!(result.unwrap_err(), "在线查询超时，请稍后重试。"),
        _ = server => panic!("response timeout exceeded"),
    }
}

#[tokio::test]
async fn production_client_blocks_plaintext_before_connecting() {
    let (_listener, url) = fixture().await;
    let err = client().build().unwrap().get(url).send().await.unwrap_err();
    assert!(err.is_builder());
}

#[tokio::test]
async fn html_or_an_unlabelled_body_cannot_become_a_summary() {
    for header in ["", "Content-Type: text/html\r\n"] {
        let reply = format!(
            "HTTP/1.1 200 OK\r\n{header}Connection: close\r\n\r\n{{\"name\":\"not a summary\"}}"
        );
        assert_eq!(exchange(&reply).await.unwrap_err(), INVALID);
    }
}

#[tokio::test]
async fn replacing_a_query_cancels_only_the_previous_slot() {
    let active = Active::default();
    let previous = active.start(3);
    let mut current = active.start(4);
    assert!(previous.await.is_err());
    active.clear(3);
    assert_eq!(
        current.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    );
    active.clear(4);
    assert!(current.await.is_err());
}

#[test]
fn screenshots_stay_on_the_authorized_image_route() {
    let forbidden = [
        "https://whatslink.info.evil.invalid/image",
        "http://whatslink.info/image",
        "//whatslink.info/image",
        "https://whatslink.info@other.invalid/image",
        "https://user@whatslink.info/image",
        "https://whatslink.info:8443/image",
        "https://whatslink.info/api/v1/link",
        "/image/%2e%2e/api/v1/link",
        "/image-file",
        "/image/one#fragment",
        "/image/\nother",
        "data:image/png;base64,xxx",
    ];
    for raw in forbidden {
        assert!(screenshots::urls(&json!([{"screenshot":raw}])).is_empty());
    }
    let mut items = vec![
        json!({"screenshot":"https://whatslink.info/image?key=private","time":0}),
        json!({"screenshot":"/image?key=private"}),
        json!(null),
        json!({"screenshot":100}),
    ];
    items.extend((0..20).map(|i| json!({"screenshot":format!("/image/{i}")})));
    let result = decode(&serde_json::to_vec(&json!({"screenshots":items})).unwrap()).unwrap();
    assert_eq!(result.urls.len(), 12);
    assert_eq!(result.urls[1].as_str(), "https://whatslink.info/image/0");
    let public = serde_json::to_value(&result).unwrap();
    assert_eq!(public["screenshotCount"], 12);
    assert!(!public.to_string().contains("private"));
    assert!(!public.to_string().contains("https:"));
}

#[test]
fn malformed_or_missing_screenshots_do_not_hide_the_summary() {
    for items in [
        json!(null),
        json!("invalid"),
        json!({}),
        json!([{"url":"https://example.invalid/"}]),
    ] {
        let result =
            decode(&serde_json::to_vec(&json!({"name":"ok","screenshots":items})).unwrap())
                .unwrap();
        assert_eq!(result.name, "ok");
        assert_eq!(result.screenshot_count, 0);
    }
}

#[tokio::test]
async fn image_selection_and_cancellation_are_scoped_to_the_current_query() {
    let active = Active::default();
    let fixture =
        br#"{"name":"ok","screenshots":[{"screenshot":"/image/1"},{"screenshot":"/image/2"}]}"#;
    let summary = active.run(7, async { decode(fixture) }).await.unwrap();
    assert_eq!(summary.screenshot_count, 2);
    assert!(summary.urls.is_empty());
    assert!(active.begin_image(8, 0, 1).is_err());
    assert!(active.begin_image(7, 2, 1).is_err());
    let (first, cancel_first) = active.begin_image(7, 0, 1).unwrap();
    assert_eq!(first.path(), "/image/1");
    let (second, mut cancel_second) = active.begin_image(7, 1, 2).unwrap();
    assert_eq!(second.path(), "/image/2");
    assert!(cancel_first.await.is_err());
    active.stop_image(7, 1);
    active.stop_image(6, 2);
    assert_eq!(
        cancel_second.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    );
    active.stop_image(7, 2);
    assert!(cancel_second.await.is_err());
    let (_, pending) = active.begin_image(7, 0, 3).unwrap();
    active.clear(7);
    assert!(pending.await.is_err());
    assert!(active.begin_image(7, 0, 4).is_err());
    active.run(8, async { decode(fixture) }).await.unwrap();
    let (_, pending) = active.begin_image(8, 0, 5).unwrap();
    active
        .run(9, async { decode(br#"{"name":"no previews"}"#) })
        .await
        .unwrap();
    assert!(pending.await.is_err());
    assert!(active.0.lock().unwrap().is_none());
    assert!(screenshot(first, false)
        .await
        .unwrap_err()
        .contains("本地测试"));
}

async fn image_exchange(headers: &str, data: &[u8]) -> Result<String> {
    let (listener, mut url) = fixture().await;
    url.set_path("/image/example");
    url.set_query(None);
    let server = async {
        let mut socket = read_request(&listener, "GET /image/example HTTP/1.1\r\n").await;
        socket
            .write_all(format!("HTTP/1.1 {headers}\r\nConnection: close\r\n\r\n").as_bytes())
            .await
            .unwrap();
        if !data.is_empty() {
            // The client may close early when it rejects a size or MIME type.
            let _ = socket.write_all(data).await;
        }
    };
    timeout(Duration::from_secs(5), async {
        tokio::join!(screenshots::fetch(url), server)
    })
    .await
    .unwrap()
    .0
}

#[tokio::test]
async fn screenshot_headers_and_pixel_limits_are_checked_before_display() {
    use data_encoding::BASE64;
    // Synthetic 2 × 1 PNG.
    let png="iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAD0lEQVR4AWJiYGD4D8IAAAAA//9QayJMAAAABklEQVQDAAYVAgHM1Qc9AAAAAElFTkSuQmCC";
    let mut bytes = BASE64.decode(png.as_bytes()).unwrap();
    let headers = "200 OK\r\nContent-Type: image/png";
    assert_eq!(
        image_exchange(headers, &bytes).await.unwrap(),
        format!("data:image/png;base64,{png}")
    );
    for invalid in [
        "200 OK",
        "200 OK\r\nContent-Type: image/jpeg",
        "200 OK\r\nContent-Type: image/svg+xml",
        "302 Found\r\nLocation: /image/other",
        "404 Not Found",
        "429 Too Many Requests",
    ] {
        assert!(image_exchange(invalid, &bytes).await.is_err());
    }
    assert!(image_exchange(headers, b"<html>not a PNG</html>")
        .await
        .is_err());
    for (width, height) in [(0u32, 10u32), (4097, 1), (3072, 3072)] {
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        assert!(image_exchange(headers, &bytes)
            .await
            .unwrap_err()
            .contains("尺寸"));
    }
}

#[tokio::test]
async fn screenshot_limit_applies_to_both_declared_and_streamed_sizes() {
    let headers = "200 OK\r\nContent-Type: image/webp";
    let size = 2 * 1024 * 1024 + 1;
    let declared = format!("{headers}\r\nContent-Length: {size}");
    for err in [
        image_exchange(&declared, &[]).await,
        image_exchange(headers, &vec![0; size]).await,
    ] {
        assert!(err.unwrap_err().contains("2 MiB"));
    }
}

#[tokio::test]
async fn image_cdn_is_explicitly_scoped_and_needs_consent() {
    let result = decode(
        br#"{"name":"demo","screenshots":[
        {"screenshot":"https://whatslink.link/image/example"},
        {"screenshot":"/image/local"},
        {"screenshot":"https://whatslink.link/image/example"},
        {"screenshot":"https://whatslink.link/image/file.webp"},
        {"screenshot":"https://whatslink.link/image/other?url=confidential"},
        {"screenshot":"https://whatslink.link.invalid/image/other"},
        {"screenshot":"http://whatslink.link/image/other"},
        {"screenshot":"https://whatslink.link@other.invalid/image/other"},
        {"screenshot":"https://whatslink.link/image/%2e%2e"},
        {"screenshot":"https://whatslink.link/other/path"}
    ]}"#,
    )
    .unwrap();
    assert_eq!(result.external_screenshots, [0, 2]);
    assert_eq!(result.screenshot_count, 3);
    assert_eq!(result.screenshot_issue, None);
    let json = serde_json::to_string(&result).unwrap();
    assert!(!json.contains("whatslink.link"));
    let image = result.urls[0].clone();
    assert!(screenshot(image.clone(), false)
        .await
        .unwrap_err()
        .contains("先确认"));
    assert!(screenshot(image, true)
        .await
        .unwrap_err()
        .contains("本地测试"));
}

#[test]
fn absent_blocked_and_malformed_screenshots_have_distinct_hints() {
    for (value, reason) in [
        (json!([]), "none"),
        (json!(null), "none"),
        (json!([{"bad":"field"}]), "invalid"),
        (
            json!([{"screenshot":"https://other.invalid/image/abc"}]),
            "blocked",
        ),
    ] {
        let summary =
            decode(&serde_json::to_vec(&json!({"name":"ok","screenshots":value})).unwrap())
                .unwrap();
        assert_eq!(summary.screenshot_issue, Some(reason));
    }
}
