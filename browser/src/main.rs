//! One ephemeral loopback WebTransport session. No application side effects.
use ai_native_protocol::{Profile, LIMIT};
use std::{error::Error, net::SocketAddr, time::Duration};
use tokio::{io::AsyncReadExt, time::timeout};
use wtransport::{Endpoint, Identity, ServerConfig};

fn reply(profile: &Profile, request: &[u8]) -> String {
    if request.len() > LIMIT {
        return "error:too_large".into();
    }
    if request == b"describe" {
        return profile.describe().to_string();
    }
    let Ok(input) = std::str::from_utf8(request) else {
        return "error:encoding".into();
    };
    match profile.unpack("a2a@1.0", input) {
        Ok(data) => data,
        Err(_) => "error:invalid_decision".into(),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let origin = std::env::args().nth(1).ok_or("expected localhost origin")?;
    let port = origin
        .strip_prefix("http://127.0.0.1:")
        .ok_or("loopback only")?
        .parse::<u16>()?;
    if port == 0 || origin != format!("http://127.0.0.1:{port}") {
        return Err("invalid origin".into());
    }
    let identity = Identity::self_signed(["127.0.0.1", "localhost"])?;
    let pin = identity.certificate_chain().as_slice()[0].hash();
    let config = ServerConfig::builder()
        .with_bind_address(SocketAddr::from(([127, 0, 0, 1], 0)))
        .with_identity(identity)
        .build();
    let server = Endpoint::server(config)?;
    let address = server.local_addr()?;
    let profile = std::sync::Arc::new(Profile::aap()?);
    println!(
        "https://{address}/ai-native/0.1 {}",
        pin.fmt(wtransport::tls::Sha256DigestFmt::BytesArray)
    );
    let connection = timeout(Duration::from_secs(30), async {
        loop {
            let Ok(Ok(req)) = timeout(Duration::from_secs(3), server.accept().await).await else {
                continue;
            };
            if req.origin() != Some(origin.as_str()) || req.authority() != address.to_string() {
                req.forbidden().await;
                continue;
            }
            if req.path() != "/ai-native/0.1" {
                req.not_found().await;
                continue;
            }
            break req.accept().await;
        }
    })
    .await??;
    let mut workers = tokio::task::JoinSet::new();
    for _ in 0..16 {
        if workers.len() >= 4 {
            workers.join_next().await.transpose()?;
        }
        let Ok((mut tx, rx)) = timeout(Duration::from_secs(10), connection.accept_bi()).await?
        else {
            break;
        };
        let profile = profile.clone();
        workers.spawn(async move {
            let _ = timeout(Duration::from_secs(3), async {
                let mut request = Vec::new();
                if rx
                    .take((LIMIT + 1) as u64)
                    .read_to_end(&mut request)
                    .await
                    .is_err()
                {
                    return;
                }
                if tx
                    .write_all(reply(&profile, &request).as_bytes())
                    .await
                    .is_ok()
                {
                    let _ = tx.finish().await;
                }
            })
            .await;
        });
    }
    while let Some(done) = workers.join_next().await {
        done?;
    }
    Ok(())
}

#[test]
fn bounded_validation() {
    let p = Profile::aap().unwrap();
    assert_eq!(reply(&p, &vec![0; LIMIT + 1]), "error:too_large");
    assert_eq!(reply(&p, &[255]), "error:encoding");
    assert_eq!(reply(&p, b"{}"), "error:invalid_decision");
}
