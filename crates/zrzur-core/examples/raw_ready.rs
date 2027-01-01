//! Debug: prints whether the server's first frames parse. `raw_ready <ws> <token>`
use futures_util::{SinkExt, StreamExt};
#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (mut ws, _) = tokio_tungstenite::connect_async(format!(
        "{}?version=1&format=json&resumable=true",
        zrzur_core::gateway::socket_base(&a[1])
    ))
    .await
    .unwrap();
    ws.send(tokio_tungstenite::tungstenite::Message::text(format!(
        r#"{{"type":"Authenticate","token":"{}","resumable":true}}"#,
        a[2]
    )))
    .await
    .unwrap();
    for _ in 0..3 {
        let Some(Ok(m)) = ws.next().await else { break };
        let t = m.into_text().unwrap().to_string();
        match zrzur_types::parse_frame(&t) {
            Ok((e, s)) => println!("ok {:?} seq {s:?}", zrzur_core::store::event_name(&e)),
            Err(e) => {
                println!("ERR {e}");
                std::fs::write(std::env::temp_dir().join("zrzur-frame.json"), &t).unwrap();
            }
        }
    }
}
