#[cfg(feature = "kimi-code")]
use roder_api::catalog::PROVIDER_KIMI_CODE;
#[cfg(feature = "roder-cloud")]
use roder_api::catalog::PROVIDER_RODER_CLOUD;

#[cfg(feature = "antigravity")]
use crate::antigravity_auth;
#[cfg(any(feature = "kimi-code", feature = "roder-cloud"))]
use crate::bootstrap::env_nonempty;

pub(crate) async fn run_auth(args: &[String]) -> anyhow::Result<()> {
    match args.first().map(String::as_str) {
        Some("login") => {
            let provider = args.get(1).map(String::as_str).unwrap_or("codex");
            let provider_args = args.get(2..).unwrap_or(&[]);
            match auth_provider_kind(provider)? {
                #[cfg(feature = "antigravity")]
                AuthProviderKind::Antigravity => {
                    ensure_no_auth_provider_args(provider_args)?;
                    antigravity_auth::login().await?;
                }
                AuthProviderKind::Codex => {
                    ensure_no_auth_provider_args(provider_args)?;
                    eprintln!("Opening browser for Codex sign-in...");
                    let tokens = roder_codex_auth::login_in_terminal().await?;
                    if tokens.account_id.is_empty() {
                        eprintln!("Signed in with Codex");
                    } else {
                        eprintln!("Signed in with Codex account {}", tokens.account_id);
                    }
                }
                AuthProviderKind::SuperGrok => {
                    ensure_no_auth_provider_args(provider_args)?;
                    let (_tokens, maybe_email) = roder_supergrok_auth::device_flow().await?;
                    if let Some(email) = maybe_email {
                        eprintln!("Signed in with SuperGrok account {email}");
                    } else {
                        eprintln!("Signed in with SuperGrok");
                    }
                }
                #[cfg(feature = "roder-cloud")]
                AuthProviderKind::RoderCloud => {
                    ensure_no_auth_provider_args(provider_args)?;
                    roder_cloud_login().await?;
                }
                #[cfg(feature = "kimi-code")]
                AuthProviderKind::KimiCode => {
                    kimi_code_login(provider_args).await?;
                }
            }
            Ok(())
        }
        Some("status") => {
            let provider = args.get(1).map(String::as_str).unwrap_or("codex");
            match auth_provider_kind(provider)? {
                #[cfg(feature = "antigravity")]
                AuthProviderKind::Antigravity => {
                    ensure_no_auth_provider_args(args.get(2..).unwrap_or(&[]))?;
                    antigravity_auth::status().await?;
                }
                AuthProviderKind::Codex => match roder_codex_auth::status().await? {
                    Some(tokens) if !tokens.account_id.is_empty() => {
                        println!("codex: signed in ({})", tokens.account_id);
                    }
                    Some(_) => println!("codex: signed in"),
                    None => println!("codex: signed out"),
                },
                AuthProviderKind::SuperGrok => match roder_supergrok_auth::status().await? {
                    Some(tokens) if !tokens.email.is_empty() => {
                        println!("supergrok: signed in ({})", tokens.email);
                    }
                    Some(_) => println!("supergrok: signed in"),
                    None => println!("supergrok: signed out"),
                },
                #[cfg(feature = "kimi-code")]
                AuthProviderKind::KimiCode => {
                    if roder_config::provider_api_key(PROVIDER_KIMI_CODE).is_some()
                        || env_nonempty("KIMI_CODE_API_KEY").is_some()
                        || env_nonempty("RODER_KIMI_CODE_API_KEY").is_some()
                    {
                        println!("kimi-code: API key configured");
                    } else {
                        match roder_ext_kimi_code::status().await? {
                            Some(_) => println!("kimi-code: signed in"),
                            None => println!("kimi-code: signed out"),
                        }
                    }
                }
                #[cfg(feature = "roder-cloud")]
                AuthProviderKind::RoderCloud => {
                    let configured = env_nonempty("RODER_CLOUD_API_KEY")
                        .or_else(|| env_nonempty("RODER_CLOUD_TOKEN"))
                        .or_else(|| roder_config::provider_api_key(PROVIDER_RODER_CLOUD))
                        .is_some();
                    if configured {
                        println!("roder-cloud: API key configured");
                    } else {
                        println!("roder-cloud: no API key configured");
                    }
                }
            }
            Ok(())
        }
        Some("logout") => {
            let provider = args.get(1).map(String::as_str).unwrap_or("codex");
            match auth_provider_kind(provider)? {
                #[cfg(feature = "antigravity")]
                AuthProviderKind::Antigravity => {
                    ensure_no_auth_provider_args(args.get(2..).unwrap_or(&[]))?;
                    antigravity_auth::logout().await?;
                }
                AuthProviderKind::Codex => {
                    roder_codex_auth::logout()?;
                    println!("codex: signed out");
                }
                AuthProviderKind::SuperGrok => {
                    roder_supergrok_auth::logout()?;
                    println!("supergrok: signed out");
                }
                #[cfg(feature = "kimi-code")]
                AuthProviderKind::KimiCode => {
                    roder_ext_kimi_code::logout()?;
                    roder_config::delete_provider_api_key(PROVIDER_KIMI_CODE)?;
                    println!("kimi-code: signed out and API key removed from config");
                }
                #[cfg(feature = "roder-cloud")]
                AuthProviderKind::RoderCloud => {
                    roder_config::delete_provider_api_key(PROVIDER_RODER_CLOUD)?;
                    println!("roder-cloud: API key removed from config");
                }
            }
            Ok(())
        }
        _ => anyhow::bail!(
            "usage: roder auth login|status|logout [codex|antigravity|supergrok|kimi-code|roder-cloud]\n\
             Kimi Code API key login: roder auth login kimi-code --api-key [KEY]"
        ),
    }
}

fn ensure_no_auth_provider_args(args: &[String]) -> anyhow::Result<()> {
    if args.is_empty() {
        Ok(())
    } else {
        anyhow::bail!("unexpected auth login arguments: {}", args.join(" "))
    }
}

#[cfg(feature = "kimi-code")]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum KimiCodeLoginMode {
    OAuth,
    ApiKey(Option<String>),
}

#[cfg(feature = "kimi-code")]
async fn kimi_code_login(args: &[String]) -> anyhow::Result<()> {
    match parse_kimi_code_login_mode(args)? {
        KimiCodeLoginMode::OAuth => {
            roder_ext_kimi_code::device_flow().await?;
            eprintln!("Signed in with Kimi Code");
        }
        KimiCodeLoginMode::ApiKey(key) => {
            let key = match key {
                Some(key) => key,
                None => {
                    eprint!("Paste your Kimi Code API key: ");
                    let mut key = String::new();
                    std::io::stdin().read_line(&mut key)?;
                    key
                }
            };
            let key = key.trim().to_string();
            if key.is_empty() {
                anyhow::bail!("no Kimi Code API key entered");
            }
            roder_config::save_provider_api_key(PROVIDER_KIMI_CODE, &key)?;
            eprintln!("Saved Kimi Code API key to user config");
        }
    }
    Ok(())
}

#[cfg(feature = "kimi-code")]
pub(crate) fn parse_kimi_code_login_mode(args: &[String]) -> anyhow::Result<KimiCodeLoginMode> {
    match args {
        [] => Ok(KimiCodeLoginMode::OAuth),
        [flag] if flag == "--oauth" => Ok(KimiCodeLoginMode::OAuth),
        [flag] if flag == "--api-key" => Ok(KimiCodeLoginMode::ApiKey(None)),
        [flag, key] if flag == "--api-key" => Ok(KimiCodeLoginMode::ApiKey(Some(key.clone()))),
        [flag, ..] if flag == "--oauth" => {
            anyhow::bail!("--oauth does not accept additional arguments")
        }
        [flag, ..] if flag == "--api-key" => {
            anyhow::bail!("--api-key accepts at most one key argument")
        }
        _ => {
            anyhow::bail!("unsupported kimi-code login option; use `--oauth` or `--api-key [KEY]`")
        }
    }
}

/**
 * roder.cloud has no device-auth flow today, so login is a dashboard-key
 * paste: point the user at the API-keys page, read the `roder_` key, validate
 * it with one real token exchange, and only then persist it to config.
 */
#[cfg(feature = "roder-cloud")]
async fn roder_cloud_login() -> anyhow::Result<()> {
    let web_url = env_nonempty("RODER_CLOUD_WEB_URL")
        .unwrap_or_else(|| roder_ext_roder_cloud::DEFAULT_WEB_URL.to_string());
    eprintln!("Create an API key in the roder.cloud dashboard:");
    eprintln!("  {web_url}/teams (Team -> API keys)");
    eprint!("Paste your roder_ API key: ");
    let mut key = String::new();
    std::io::stdin().read_line(&mut key)?;
    let key = key.trim().to_string();
    if key.is_empty() {
        anyhow::bail!("no API key entered");
    }
    if !key.starts_with(roder_ext_roder_cloud::API_KEY_PREFIX) {
        anyhow::bail!(
            "that does not look like a roder.cloud API key (expected the {} prefix)",
            roder_ext_roder_cloud::API_KEY_PREFIX
        );
    }
    eprintln!("Validating key against {web_url}...");
    let source = roder_ext_roder_cloud::RoderCloudTokenSource::new(web_url, key.clone());
    source.token().await?;
    roder_config::save_provider_api_key(PROVIDER_RODER_CLOUD, &key)?;
    eprintln!("Saved roder.cloud API key to user config");
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthProviderKind {
    Codex,
    #[cfg(feature = "antigravity")]
    Antigravity,
    SuperGrok,
    #[cfg(feature = "kimi-code")]
    KimiCode,
    #[cfg(feature = "roder-cloud")]
    RoderCloud,
}

pub(crate) fn auth_provider_kind(provider: &str) -> anyhow::Result<AuthProviderKind> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "codex" => Ok(AuthProviderKind::Codex),
        #[cfg(feature = "antigravity")]
        "antigravity" => Ok(AuthProviderKind::Antigravity),
        #[cfg(not(feature = "antigravity"))]
        "antigravity" => {
            anyhow::bail!("antigravity is not built into this Roder distribution")
        }
        "supergrok" | "grok-oauth" | "xai-oauth" | "x-ai-oauth" | "xai-grok-oauth" => {
            Ok(AuthProviderKind::SuperGrok)
        }
        #[cfg(feature = "kimi-code")]
        "kimi-code" | "kimi_code" | "kimi" | "moonshot" => Ok(AuthProviderKind::KimiCode),
        #[cfg(not(feature = "kimi-code"))]
        "kimi-code" | "kimi_code" | "kimi" | "moonshot" => {
            anyhow::bail!("kimi-code is not built into this Roder distribution")
        }
        #[cfg(feature = "roder-cloud")]
        "roder-cloud" | "roder_cloud" | "rodercloud" | "roder.cloud" => {
            Ok(AuthProviderKind::RoderCloud)
        }
        #[cfg(not(feature = "roder-cloud"))]
        "roder-cloud" | "roder_cloud" | "rodercloud" | "roder.cloud" => {
            anyhow::bail!("roder-cloud is not built into this Roder distribution")
        }
        provider => anyhow::bail!("unsupported auth provider {provider:?}"),
    }
}
