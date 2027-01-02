#[cfg(feature = "kimi-code")]
use roder_api::catalog::PROVIDER_KIMI_CODE;
use roder_supergrok_auth::AccountSource;

#[cfg(feature = "antigravity")]
use crate::antigravity_auth;
#[cfg(feature = "kimi-code")]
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
                        eprintln!("Signed in to Grok Build as {email}");
                    } else {
                        eprintln!("Signed in to Grok Build");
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
                AuthProviderKind::SuperGrok => print_supergrok_status().await?,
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
                    let configured = roder_ext_roder_cloud::api_key().is_some();
                    if configured {
                        println!("roder-cloud: signed in");
                    } else {
                        println!("roder-cloud: signed out");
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
                    roder_supergrok_auth::logout().await?;
                    print_supergrok_status().await?;
                }
                #[cfg(feature = "kimi-code")]
                AuthProviderKind::KimiCode => {
                    roder_ext_kimi_code::logout()?;
                    roder_config::delete_provider_api_key(PROVIDER_KIMI_CODE)?;
                    println!("kimi-code: signed out and API key removed from config");
                }
                #[cfg(feature = "roder-cloud")]
                AuthProviderKind::RoderCloud => {
                    roder_ext_roder_cloud::logout().await?;
                    println!("roder-cloud: signed out");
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

#[cfg(feature = "roder-cloud")]
async fn roder_cloud_login() -> anyhow::Result<()> {
    let account = roder_ext_roder_cloud::login(&roder_ext_roder_cloud::web_url(), |prompt| {
        match prompt.browser_error {
            None => eprintln!("Continue in your browser. If it did not open, visit:"),
            Some(_) => eprintln!("Open this link in a browser, on any device:"),
        }
        eprintln!("  {}", prompt.url);
        eprintln!("Code: {}", prompt.code);
    })
    .await?;
    let models = roder_ext_roder_cloud::save_account(&account).await?;
    eprintln!(
        "Signed in to Roder Cloud as {}, paying from {}",
        account.account, account.workspace
    );
    if models == 0 {
        eprintln!("No models are on sale there right now");
    } else {
        eprintln!("{models} models are ready; choose one with /model");
    }
    Ok(())
}

async fn print_supergrok_status() -> anyhow::Result<()> {
    let Some(account) = roder_supergrok_auth::status().await? else {
        println!("supergrok: signed out");
        return Ok(());
    };
    let source = match account.source {
        AccountSource::Roder => "",
        AccountSource::GrokBuild => " with the Grok Build CLI's sign-in",
    };
    if account.email.is_empty() {
        println!("supergrok: signed in{source}");
    } else {
        println!("supergrok: signed in{source} ({})", account.email);
    }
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
        "supergrok" | "grok-build" | "grok-oauth" | "xai-oauth" | "x-ai-oauth"
        | "xai-grok-oauth" => Ok(AuthProviderKind::SuperGrok),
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
