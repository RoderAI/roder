const TOKEN_BYTES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteToken {
    token: String,
    preview: String,
}

impl RemoteToken {
    pub fn new(token: String) -> anyhow::Result<Self> {
        if token.trim().is_empty() {
            anyhow::bail!("remote token cannot be empty");
        }
        let preview = token_preview(&token);
        Ok(Self { token, preview })
    }

    pub fn secret(&self) -> &str {
        &self.token
    }

    pub fn preview(&self) -> &str {
        &self.preview
    }
}

pub fn generate_remote_token(mut rng: impl std::io::Read) -> anyhow::Result<RemoteToken> {
    let mut bytes = [0_u8; TOKEN_BYTES];
    rng.read_exact(&mut bytes)?;
    RemoteToken::new(base64_url_no_pad(&bytes))
}

pub fn generate_remote_token_from_os() -> anyhow::Result<RemoteToken> {
    let bytes: [u8; TOKEN_BYTES] = rand::random();
    RemoteToken::new(base64_url_no_pad(&bytes))
}

fn token_preview(token: &str) -> String {
    let prefix = token.chars().take(4).collect::<String>();
    let suffix = token
        .chars()
        .rev()
        .take(4)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>();
    format!("{prefix}...{suffix}")
}

pub(super) fn base64_url_no_pad(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}
