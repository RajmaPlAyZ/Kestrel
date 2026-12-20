use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};
use url::Url;
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

const ISSUER: &str = "https://auth.openai.com";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const RESOURCE: &str = "https://api.openai.com/v1";
const NEW: &str = "dynamic_agent_client";
const PLAN: &str = "chatgpt.tokens.use.direct";
type Result<T> = std::result::Result<T, String>;

pub fn http() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(90))
        .build()
        .map_err(|_| "Could not start HTTPS.".into())
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Could not start secure login.")?;
    Ok(B64.encode(bytes))
}

pub(super) fn protect(data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    let src = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().map_err(|_| "Invalid credentials.")?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // DPAPI owns the returned allocation. The input buffer remains live for the call.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &src,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err("Windows could not access the protected ChatGPT session.".into());
        }
        let copy = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(copy)
    }
}
#[derive(Serialize, Deserialize)]
struct Vault {
    #[serde(default)]
    router: Option<String>,
    host: String,
    accounts: Vec<Account>,
    active: Option<usize>,
}
#[derive(Serialize, Deserialize)]
struct Account {
    client: String,
    subject: String,
    email: String,
    tokens: Option<Tokens>,
}
#[derive(Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    id: String,
    scope: String,
    expires: u64,
}
#[derive(Deserialize)]
struct Grant {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    scope: Option<String>,
    expires_in: u64,
    token_type: String,
}
#[derive(Deserialize, Clone)]
struct Claims {
    sub: String,
    nonce: String,
    email: Option<String>,
}

struct Store {
    _lock: fs::File,
    path: PathBuf,
    v: Vault,
}
impl Store {
    fn open() -> Result<Self> {
        let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing LocalAppData.")?)
            .join("Kestrel")
            .join("ChatGPT");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("oauth.lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|_| "ChatGPT login is busy in another window. Try again.")?;
        let path = dir.join("session.dat");
        let v = match fs::read(&path) {
            Ok(data) => serde_json::from_slice(&protect(&data, false)?)
                .map_err(|_| "Unreadable ChatGPT session.")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vault {
                router: None,
                host: uuid::Uuid::new_v4().urn().to_string(),
                accounts: vec![],
                active: None,
            },
            Err(e) => return Err(e.to_string()),
        };
        Ok(Self {
            _lock: lock,
            path,
            v,
        })
    }
    fn save(&self) -> Result<()> {
        let bytes = serde_json::to_vec(&self.v).map_err(|_| "Cannot save credentials.")?;
        crate::runtime::replace_file(&self.path, &protect(&bytes, true)?).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub history: Option<PathBuf>,
    pub active: Option<String>,
    pub accounts: Vec<String>,
}
pub fn status() -> Result<Status> {
    let s = Store::open()?;
    let accounts: Vec<_> =
        s.v.accounts
            .iter()
            .enumerate()
            .map(|(i, a)| format!("{} ({})", a.email, i + 1))
            .collect();
    Ok(Status {
        history: s
            .v
            .active
            .and_then(|i| s.v.accounts.get(i))
            .map(|a| history_dir(&s, &format!("chatgpt:{}:{}", a.client, a.subject))),
        active: s.v.active.and_then(|i| accounts.get(i).cloned()),
        accounts,
    })
}

fn callback(target: &str, state: &str, previous: Option<&str>) -> Result<Option<(String, String)>> {
    let Some(query) = target.strip_prefix("/auth/callback?") else {
        return Ok(None);
    };
    let mut params = std::collections::HashMap::new();
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        if params.insert(k, v).is_some() {
            return Ok(None);
        }
    }
    let get = |key: &str| params.get(key).map(|s| s.as_ref()).unwrap_or("");
    if get("state") != state {
        return Ok(None);
    }
    if !get("error").is_empty() {
        return Err("Sign-in was declined. Try again to grant access.".into());
    }
    let client = match (previous, get("client_id")) {
        (Some(old), "") => old,
        (Some(old), id) if old == id => id,
        (None, id) if !id.is_empty() && id != NEW => id,
        _ => return Err("Invalid ChatGPT registration. Start again.".into()),
    };
    if get("code").is_empty() {
        return Err("Missing authorization code.".into());
    }
    Ok(Some((get("code").to_owned(), client.to_owned())))
}

async fn listen(
    listener: TcpListener,
    state: &str,
    previous: Option<&str>,
) -> Result<(String, String)> {
    loop {
        let (mut socket, _) = listener
            .accept()
            .await
            .map_err(|_| "Cannot receive browser callback.")?;
        let mut buf = [0; 16384];
        let read = timeout(Duration::from_secs(3), async {
            let mut n = 0;
            while n < buf.len() {
                let count = socket.read(&mut buf[n..]).await.ok()?;
                if count == 0 {
                    break;
                }
                n += count;
                if buf[..n].windows(2).any(|x| x == b"\r\n") {
                    break;
                }
            }
            Some(n)
        })
        .await;
        let Ok(Some(n)) = read else { continue };
        let line = String::from_utf8_lossy(&buf[..n]);
        let Some(target) = line
            .lines()
            .next()
            .and_then(|s| s.strip_prefix("GET "))
            .and_then(|s| s.split_once(' '))
            .map(|v| v.0)
        else {
            continue;
        };
        let result = callback(target, state, previous);
        let response = if matches!(result, Ok(Some(_))) {
            "200 OK"
        } else {
            "400 Bad Request"
        };
        let _=socket.write_all(format!("HTTP/1.1 {response}\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nReturn to Kestrel to check sign-in. You may close this tab.").as_bytes()).await;
        if let Some(pair) = result? {
            return Ok(pair);
        }
    }
}

async fn grant(client: &reqwest::Client, fields: &[(&str, &str)]) -> Result<Grant> {
    let res = client
        .post(TOKEN)
        .form(fields)
        .send()
        .await
        .map_err(|_| "Cannot reach ChatGPT sign-in.")?;
    if !res.status().is_success() {
        return Err(format!(
            "ChatGPT authorization failed ({}). Sign in again.",
            res.status()
        ));
    }
    let g: Grant = res
        .json()
        .await
        .map_err(|_| "Invalid ChatGPT token response.")?;
    if !g.token_type.eq_ignore_ascii_case("Bearer")
        || g.access_token.is_empty()
        || g.expires_in == 0
    {
        return Err("ChatGPT did not issue a valid session.".into());
    }
    Ok(g)
}

async fn validate(client: &reqwest::Client, id: &str, aud: &str, nonce: &str) -> Result<Claims> {
    let invalid = "Unable to verify the ChatGPT account.";
    let header = decode_header(id).map_err(|_| invalid)?;
    let keys: JwkSet = client
        .get(format!("{ISSUER}/.well-known/jwks.json"))
        .send()
        .await
        .map_err(|_| invalid)?
        .json()
        .await
        .map_err(|_| invalid)?;
    let key = DecodingKey::from_jwk(keys.find(&header.kid.ok_or(invalid)?).ok_or(invalid)?)
        .map_err(|_| invalid)?;
    let mut rules = Validation::new(Algorithm::RS256);
    rules.set_issuer(&[ISSUER]);
    rules.set_audience(&[aud]);
    rules.set_required_spec_claims(&["iss", "aud", "exp", "sub"]);
    rules.leeway = 0;
    let claims = decode::<Claims>(id, &key, &rules)
        .map_err(|_| invalid)?
        .claims;
    if claims.nonce != nonce || claims.sub.is_empty() {
        return Err(invalid.into());
    }
    Ok(claims)
}

pub async fn login(index: Option<usize>) -> Result<Status> {
    let mut s = Store::open()?;
    s.save()?;
    let previous = match index {
        Some(i) => Some(s.v.accounts.get(i).ok_or("Unknown account.")?),
        None => None,
    };
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| "Cannot start local sign-in listener.")?;
    let redirect = format!(
        "http://{}/auth/callback",
        listener.local_addr().map_err(|e| e.to_string())?
    );
    let (state, nonce, verifier) = (random()?, random()?, random()?);
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = Url::parse("https://auth.openai.com/api/accounts/authorize").unwrap();
    url.query_pairs_mut().extend_pairs([
        ("client_id", previous.map_or(NEW, |a| a.client.as_str())),
        ("response_type", "code"),
        ("redirect_uri", &redirect),
        ("ext_agent_host_id", &s.v.host),
        ("state", &state),
        ("nonce", &nonce),
        ("code_challenge_method", "S256"),
        ("code_challenge", &challenge),
        ("resource", RESOURCE),
        (
            "scope",
            "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
        ),
    ]);
    if previous.is_none() {
        url.query_pairs_mut()
            .append_pair("agent_name_hint", "Kestrel");
    }
    open::that_detached(url.as_str()).map_err(|_| "Cannot open the system browser.")?;
    let (code, issued) = timeout(
        Duration::from_secs(300),
        listen(listener, &state, previous.map(|a| a.client.as_str())),
    )
    .await
    .map_err(|_| "Sign-in expired. Try again.")??;
    let client = http()?;
    let g = grant(
        &client,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &issued),
            ("code", &code),
            ("code_verifier", &verifier),
            ("redirect_uri", &redirect),
            ("resource", RESOURCE),
        ],
    )
    .await?;
    let id = g.id_token.ok_or("Missing ChatGPT identity.")?;
    let claims = validate(&client, &id, &issued, &nonce).await?;
    let scope = g.scope.unwrap_or_default();
    if !scope.split_whitespace().any(|s| s == PLAN) {
        return Err(
            "ChatGPT plan access was not granted. Check your account eligibility and consent."
                .into(),
        );
    }
    let account = Account {
        client: issued,
        subject: claims.sub,
        email: claims.email.unwrap_or_else(|| "ChatGPT".into()),
        tokens: Some(Tokens {
            access: g.access_token,
            refresh: g.refresh_token.ok_or("Missing refresh permission.")?,
            expires: now().saturating_add(g.expires_in),
            id,
            scope,
        }),
    };
    let i = if let Some(i) = s.v.accounts.iter().position(|a| a.client == account.client) {
        if s.v.accounts[i].subject != account.subject {
            return Err("Account mismatch. Sign in again.".into());
        }
        s.v.accounts[i] = account;
        i
    } else {
        s.v.accounts.push(account);
        s.v.accounts.len() - 1
    };
    s.v.active = Some(i);
    s.save()?;
    drop(s);
    status()
}

pub async fn access(label: &str) -> Result<String> {
    let mut s = Store::open()?;
    if label == ROUTER {
        return s.v.router.ok_or("Reconnect OpenRouter.".into());
    }
    let i = s.v.active.ok_or("Sign in to ChatGPT.")?;
    let a = &mut s.v.accounts[i];
    if format!("{} ({})", a.email, i + 1) != label {
        return Err("Account changed. Reopen Chat.".into());
    }
    let t = a.tokens.as_mut().ok_or("Sign in again.")?;
    if t.expires <= now() + 120 {
        let g = grant(
            &http()?,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &t.refresh),
                ("client_id", &a.client),
                ("resource", RESOURCE),
            ],
        )
        .await?;
        t.access = g.access_token;
        t.expires = now().saturating_add(g.expires_in);
        if let Some(r) = g.refresh_token {
            t.refresh = r;
        }
        if let Some(scope) = g.scope {
            t.scope = scope;
        }
        s.save()?;
    }
    let t = s.v.accounts[i].tokens.as_ref().unwrap();
    if !t.scope.split_whitespace().any(|v| v == PLAN) {
        return Err("Sign in again to grant plan access.".into());
    }
    Ok(t.access.clone())
}

pub async fn logout() -> Result<(Status, bool)> {
    let mut s = Store::open()?;
    let mut ok = true;
    if let Some(i) = s.v.active.take() {
        let a = &mut s.v.accounts[i];
        if let Some(t) = a.tokens.take() {
            ok = false;
            if let Ok(client) = http() {
                for delay in [0, 500] {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    if client
                        .post(format!("{ISSUER}/api/accounts/oauth/revoke"))
                        .timeout(Duration::from_secs(6))
                        .form(&[
                            ("token", t.refresh.as_str()),
                            ("token_type_hint", "refresh_token"),
                            ("client_id", &a.client),
                        ])
                        .send()
                        .await
                        .is_ok_and(|r| r.status() == 200)
                    {
                        ok = true;
                        break;
                    }
                }
            }
        }
        s.save()?;
    }
    drop(s);
    Ok((status()?, ok))
}
pub const ROUTER: &str = "OpenRouter";
fn history_dir(s: &Store, identity: &str) -> PathBuf {
    s.path
        .with_file_name("history")
        .join(B64.encode(Sha256::digest(identity.as_bytes())))
}
pub fn router_status() -> Result<Status> {
    let s = Store::open()?;
    Ok(Status {
        active: s.v.router.as_ref().map(|_| ROUTER.into()),
        history: s.v.router.as_ref().map(|key| history_dir(&s, key)),
        accounts: vec![],
    })
}
pub fn router_logout() -> Result<(Status, bool)> {
    let mut s = Store::open()?;
    s.v.router = None;
    s.save()?;
    Ok((Status::default(), false))
}
pub async fn router_login() -> Result<Status> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (state, verifier) = (random()?, random()?);
    let mut url = Url::parse("https://openrouter.ai/auth").unwrap();
    url.query_pairs_mut().extend_pairs([
        (
            "callback_url",
            format!("http://localhost:{port}/auth/callback"),
        ),
        ("state", state.clone()),
        ("key_label", "Kestrel".into()),
        (
            "code_challenge",
            B64.encode(Sha256::digest(verifier.as_bytes())),
        ),
        ("code_challenge_method", "S256".into()),
    ]);
    open::that_detached(url.as_str()).map_err(|_| "Cannot open the system browser.")?;
    let (code, _) = timeout(
        Duration::from_secs(300),
        listen(listener, &state, Some(ROUTER)),
    )
    .await
    .map_err(|_| "OpenRouter sign-in timed out.")??;
    let res=http()?.post("https://openrouter.ai/api/v1/auth/keys")
        .json(&serde_json::json!({"code":code,"code_verifier":verifier,"code_challenge_method":"S256"}))
        .send().await.map_err(|_|"Cannot reach OpenRouter.")?;
    if !res.status().is_success() {
        return Err(format!(
            "OpenRouter authorization failed ({}).",
            res.status()
        ));
    }
    let data: serde_json::Value = res.json().await.map_err(|_| "Invalid OpenRouter grant.")?;
    let key = data["key"]
        .as_str()
        .filter(|k| !k.is_empty())
        .ok_or("OpenRouter returned no key.")?;
    let mut s = Store::open()?;
    s.v.router = Some(key.into());
    s.save()?;
    drop(s);
    router_status()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_binding() {
        let parse = |target| callback(target, "xyz", None);
        assert!(parse("/auth/callback?state=abc&code=c").unwrap().is_none());
        assert!(parse("/auth/callback?state=xyz&error=access_denied").is_err());
        assert!(parse("/auth/callback?state=xyz&code=c").is_err());
        assert!(parse("/auth/callback?state=xyz&code=c&client_id=dynamic_agent_client").is_err());
        assert!(
            callback(
                "/auth/callback?state=xyz&code=c&client_id=other",
                "xyz",
                Some("saved")
            )
            .is_err()
        );
        assert_eq!(
            callback("/auth/callback?state=xyz&code=c", "xyz", Some("saved"))
                .unwrap()
                .unwrap()
                .1,
            "saved"
        );
    }
    #[test]
    fn router_callback_checks_state_without_client_id() {
        let url = "/auth/callback?state=expected&code=abc";
        assert_eq!(
            callback(url, "expected", Some(ROUTER)).unwrap().unwrap().0,
            "abc"
        );
        assert!(callback(url, "wrong", Some(ROUTER)).unwrap().is_none());
    }
    #[test]
    fn windows_protection_roundtrip() {
        let data = b"synthetic token";
        let encrypted = protect(data, true).unwrap();
        assert_ne!(encrypted, data);
        assert_eq!(protect(&encrypted, false).unwrap(), data);
    }
    #[test]
    fn loopback() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = server.local_addr().unwrap();
                let job = tokio::spawn(async move { listen(server, "xyz", None).await });
                let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
                socket
                    .write_all(
                        b"GET /auth/callback?state=xyz&client_id=issued&code=abc HTTP/1.1\r\n\r\n",
                    )
                    .await
                    .unwrap();
                assert_eq!(
                    timeout(Duration::from_secs(3), job)
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap(),
                    ("abc".into(), "issued".into())
                );
            });
    }
}
