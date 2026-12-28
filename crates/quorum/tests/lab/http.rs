//! What counts as a good answer of the service.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use resurgo_quorum::http::Http;

/// A service that gives this answer to every request, and never closes a connection by itself. It says which of its
/// connections the request came on.
fn service(status: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for (number, stream) in (1..).zip(listener.incoming()) {
            std::thread::spawn(move || answer(stream.unwrap(), status, number));
        }
    });
    address
}

fn answer(mut stream: TcpStream, status: &str, number: u32) {
    let lines = BufReader::new(stream.try_clone().unwrap()).lines();
    // An empty line ends each request.
    for _ in lines.map_while(Result::ok).filter(String::is_empty) {
        let body = format!("connection {number}");
        write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    }
}

/// A connection from before the recovery leads to the dead copy.
#[tokio::test]
async fn every_request_makes_a_new_connection() {
    let service = format!("http://{}/", service("200 OK")).parse().unwrap();
    let http = Http::new();
    for number in 1..=3 {
        let answer = http.get(&service, Duration::from_secs(5)).await.unwrap();
        assert_eq!(answer, format!("connection {number}"));
        // Time enough to put the connection away for later, if it did that.
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn only_200_is_a_good_answer() {
    for status in ["503 Service Unavailable", "404 Not Found", "204 No Content"] {
        let service = format!("http://{}/", service(status)).parse().unwrap();
        let said = format!("{:#}", Http::new().get(&service, Duration::from_secs(5)).await.unwrap_err());
        assert!(said.starts_with("no good answer from http://127.0.0.1:"), "{said}");
        assert!(said.ends_with(&format!(": it answered {status}")), "{said}");
    }
}
