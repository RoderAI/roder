use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use test_credentials::credentials_json;

pub(crate) mod test_credentials {
    use serde_json::json;

    /**
     * Throwaway 2048-bit RSA key generated solely for these tests; it is not
     * a credential for any real system.
     */
    pub(crate) const TEST_PRIVATE_KEY_PEM: &str = "-----BEGIN PRIVATE KEY-----\n\
MIIEvwIBADANBgkqhkiG9w0BAQEFAASCBKkwggSlAgEAAoIBAQDRckx2V5OCi63p\n\
6Rya2ViCt8hbWmKzrdsybLRQHaDRr/1CfAAQJ2lHrpWUMsz2Dzj2icLKqZ5VidJ6\n\
ttxLMpJbhWsHfU98OU4oHNJc9UCfeAZc+ayEflWdFxLTHjV7h/w1hG4gr10PSWqS\n\
Sy4d4IThjm/wnqJ8FLOUyrJgx7KX6KJv3e1Xkqc2KE+z5BFdl8nCTP80+MxZ5K/H\n\
/RIYCFq5k3zPrDeGg5NQFLOP7MMO6bO1bJOrCDaKVhJMVvepwqtKLE3nO0Imyl+D\n\
DYz5uCGvKYh3HBS4E585f7+gwaqOIR8QrSCDbHU2BCfo5ExfiAGGRk9JgiCAH4Ny\n\
BThgzQmfAgMBAAECggEBAJu/8mpCf7ghZMfACPyBydcTEdQVJ7bT/1/FBGVbUv77\n\
b0rkaSuaEykyA5t8F3yXH1X+ZbNNZSfY4INOvgzRY5LZaRjdr6ECAEPGAw0Ld+3e\n\
VGUJaafxRnsV8HK8USs2mW+2tipqHbrDbpOxgm7HSiltQYLehJfe0RhBj1p2xjE9\n\
fjBh8I3m52pKvavY29tIGX9l7QD3tVOHk0AkVrPRLZiZx5pW9xRJMkX0t74gIAT+\n\
fr/bNBxCwiLe3FYTZGXVL3ohPLJClGUijI8QMbXhNxZH9yZyVYRbEJ5SLg3bEIxo\n\
hnmgiKvF/H5ceZpwZ1avtsDAjazMJ3jjpDZ8uvuru0ECgYEA7E8JlKsGZThH0/l2\n\
PHqXD642q5NKTNY/8MniAdfQgBm7pmCInZEfUDR+BBHOaljpYRadYZJLwccQe32H\n\
ZvQr65ExOg/HZff647ViJ6avbQUG8v6cF7FYyle1a1RWyAm1DE8MDq9Jw2SOoqJ/\n\
wE4gL0qpBDZ/KLbloJ+DO60S3z8CgYEA4uY7k6DMzGjovF4Ic8PhMItiMTMKlcpf\n\
1EYJKuybwbdfxrzjtUxvnFfcRFmgmhUnoatb2PPXKj3qoPpRFWAW8bvYWKQ24DE7\n\
fBwvlg9zWwFpZrO1RMsDBbSl41GoxxGCZhEILV40WntPy2LHhf7DQukMOhsF7dua\n\
/D2Khp67naECgYEAzbQLmf+6hHgWhp58Xy8zunGjo32GyxYh+OA0Pfh4xlogMDeO\n\
FONUR8Q6Ah7h+U9GcL5354yrJ5a6cVUXffaFGP19xZYgtFHGc1vcgrmlsZgTsYkT\n\
pcg6i4EIKtLy7BUPJhTVYR8TbeRmCYq8/FDF0YUDVeh+jpmPkF/qpBMH/48CgYBz\n\
UGU42wEaZbraeMO86fEZdc0aigE4LVjUjh98pDFomyRe4YKskkMq5vA4AIEBrfyt\n\
SmRsd0iD3GHRHEZ3IZWnlzsVmaeV+w9rPPvmPMX4m1gQ7QYUB0Tq8mtYgxjOyxRF\n\
gSRxwi3DSmY8TGBwthBQghZHtZIm13QF+9TaI/Pf4QKBgQCnWZhH4Dw9g9FMdis8\n\
fHc51gETWS1S0mSOY0qbtgjQgWJbVIfXCpwDNY7QMBhCYNdRTnG3NTCK996lqamN\n\
DsF8sk+TG9USSbyErC3WZJkWPm8IKpU+JRLe9SocSNhQ24KG7IOfY0XxuzsGLP9e\n\
AZpyPVEz1879HpIhxTgu/ZJfAQ==\n\
-----END PRIVATE KEY-----\n";

    pub(crate) fn credentials_json() -> String {
        json!({
            "type": "service_account",
            "client_email": "vertex-test@example-project.iam.gserviceaccount.com",
            "private_key": TEST_PRIVATE_KEY_PEM,
            "project_id": "example-project",
        })
        .to_string()
    }
}

fn decode_segment(segment: &str) -> Value {
    let bytes = URL_SAFE_NO_PAD.decode(segment).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

/**
 * Minimal one-connection-per-response token endpoint; returns the served
 * URL, a request counter, and a capture of the last form body.
 */
async fn spawn_token_server(
    responses: Vec<(u16, String)>,
) -> (String, Arc<AtomicUsize>, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let server_count = count.clone();
    let server_bodies = bodies.clone();
    tokio::spawn(async move {
        for (status, body) in responses {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            server_count.fetch_add(1, Ordering::SeqCst);
            let mut buf = vec![0_u8; 65536];
            let n = stream.read(&mut buf).await.unwrap();
            let request = String::from_utf8_lossy(&buf[..n]).into_owned();
            let form = request
                .split("\r\n\r\n")
                .nth(1)
                .unwrap_or_default()
                .to_string();
            server_bodies.lock().unwrap().push(form);
            let reason = if status == 200 { "OK" } else { "Error" };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    (format!("http://{addr}/token"), count, bodies)
}

fn token_body(token: &str, expires_in: u64) -> String {
    json!({ "access_token": token, "expires_in": expires_in, "token_type": "Bearer" }).to_string()
}

#[tokio::test]
async fn mints_token_with_signed_jwt_bearer_assertion() {
    let (url, _, bodies) = spawn_token_server(vec![(200, token_body("tok_1", 3600))]).await;
    let source = ServiceAccountTokenSource::new(Some(credentials_json()), None, Some(url));

    let token = source.access_token().await.unwrap();

    assert_eq!(token, "tok_1");
    let form = bodies.lock().unwrap().last().cloned().unwrap();
    let assertion = form
        .split('&')
        .find_map(|pair| pair.strip_prefix("assertion="))
        .map(urlencoded_decode)
        .unwrap();
    assert!(form.contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer"));
    let segments: Vec<&str> = assertion.split('.').collect();
    assert_eq!(segments.len(), 3);
    assert_eq!(
        decode_segment(segments[0]),
        json!({ "alg": "RS256", "typ": "JWT" })
    );
    let claims = decode_segment(segments[1]);
    assert_eq!(
        claims["iss"],
        "vertex-test@example-project.iam.gserviceaccount.com"
    );
    assert_eq!(claims["scope"], CLOUD_PLATFORM_SCOPE);
    assert!(
        claims["aud"]
            .as_str()
            .unwrap()
            .starts_with("http://127.0.0.1:")
    );
    let iat = claims["iat"].as_u64().unwrap();
    let exp = claims["exp"].as_u64().unwrap();
    assert_eq!(exp - iat, TOKEN_LIFETIME.as_secs());
    assert!(!URL_SAFE_NO_PAD.decode(segments[2]).unwrap().is_empty());
}

#[tokio::test]
async fn caches_token_until_expiry_slack() {
    let (url, count, _) = spawn_token_server(vec![
        (200, token_body("tok_1", 3600)),
        (200, token_body("tok_2", 3600)),
    ])
    .await;
    let source = ServiceAccountTokenSource::new(Some(credentials_json()), None, Some(url));

    assert_eq!(source.access_token().await.unwrap(), "tok_1");
    assert_eq!(source.access_token().await.unwrap(), "tok_1");
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_callers_coalesce_onto_one_mint() {
    let (url, count, _) = spawn_token_server(vec![(200, token_body("tok_1", 3600))]).await;
    let source = Arc::new(ServiceAccountTokenSource::new(
        Some(credentials_json()),
        None,
        Some(url),
    ));

    let mut handles = Vec::new();
    for _ in 0..8 {
        let source = source.clone();
        handles.push(tokio::spawn(async move { source.access_token().await }));
    }
    for handle in handles {
        assert_eq!(handle.await.unwrap().unwrap(), "tok_1");
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn refreshes_token_inside_expiry_slack() {
    let (url, count, _) = spawn_token_server(vec![
        (200, token_body("tok_1", 30)),
        (200, token_body("tok_2", 3600)),
    ])
    .await;
    let source = ServiceAccountTokenSource::new(Some(credentials_json()), None, Some(url));

    assert_eq!(source.access_token().await.unwrap(), "tok_1");
    assert_eq!(source.access_token().await.unwrap(), "tok_2");
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn exchange_failure_names_oauth_code_without_echoing_body() {
    let (url, _, _) = spawn_token_server(vec![(
        400,
        json!({ "error": "invalid_grant", "error_description": "Invalid JWT signature: secret-hint" })
            .to_string(),
    )])
    .await;
    let source = ServiceAccountTokenSource::new(Some(credentials_json()), None, Some(url));

    let err = source.access_token().await.unwrap_err().to_string();

    assert_eq!(
        err,
        "Vertex AI token exchange failed with 400 (invalid_grant); check the host clock and \
         that the service-account key is not revoked or deleted"
    );
    assert!(!err.contains("secret-hint"));
}

#[tokio::test]
async fn missing_credentials_error_names_both_env_vars() {
    let source = ServiceAccountTokenSource::new(None, None, None);

    let err = source.access_token().await.unwrap_err().to_string();

    assert!(err.contains(CREDENTIALS_PATH_ENV), "{err}");
    assert!(err.contains(CREDENTIALS_JSON_ENV), "{err}");
}

#[tokio::test]
async fn rejects_non_service_account_credentials() {
    let inline = json!({
        "type": "authorized_user",
        "client_email": "user@example.com",
        "private_key": "irrelevant",
    })
    .to_string();
    let source = ServiceAccountTokenSource::new(Some(inline), None, None);

    let err = source.access_token().await.unwrap_err().to_string();

    assert!(err.contains("service_account"), "{err}");
}

#[tokio::test]
async fn rejects_malformed_credentials_json_without_echoing_it() {
    let source = ServiceAccountTokenSource::new(Some("{not json".to_string()), None, None);

    let err = source.access_token().await.unwrap_err().to_string();

    assert_eq!(
        err,
        format!("{CREDENTIALS_JSON_ENV} is not valid service-account JSON")
    );
}

#[test]
fn debug_redacts_private_key() {
    let credentials = ServiceAccountCredentials::resolve(Some(&credentials_json()), None)
        .unwrap()
        .unwrap();

    let debug = format!("{credentials:?}");

    assert!(debug.contains("<redacted>"), "{debug}");
    assert!(!debug.contains("PRIVATE KEY"), "{debug}");
}

#[test]
fn looks_configured_reflects_credential_presence() {
    assert!(
        ServiceAccountTokenSource::new(Some(credentials_json()), None, None).looks_configured()
    );
    assert!(
        !ServiceAccountTokenSource::new(None, Some("/nonexistent/key.json".to_string()), None)
            .looks_configured()
    );
    assert!(!ServiceAccountTokenSource::new(None, None, None).looks_configured());
}

#[test]
fn resolves_project_id_from_credentials() {
    let source = ServiceAccountTokenSource::new(Some(credentials_json()), None, None);
    assert_eq!(
        source.project_from_credentials().as_deref(),
        Some("example-project")
    );
}

fn urlencoded_decode(value: &str) -> String {
    let mut out = Vec::new();
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap();
                out.push(u8::from_str_radix(hex, 16).unwrap());
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap()
}
