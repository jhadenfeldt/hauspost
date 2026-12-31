//! Signing in on the provider's own page, in the browser (RFC 8252). The app never sees the
//! password. It gets a lasting token, with which it asks for others that work for an hour.

use crate::log::{note, went};
use crate::{Error, Result};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use url::Url;

const GOOGLE_PAGE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKENS: &str = "https://oauth2.googleapis.com/token";
/// What IMAP and SMTP need. There is no smaller one for them.
const GOOGLE_MAIL: &str = "https://mail.google.com/";
/// Tells the lasting token from a password, where the app keeps secrets.
const MARK: &str = "oauth:";
/// A token is not used for the last bit of its time.
const SPARE: Duration = Duration::from_secs(120);

/// A sign-in that goes on in the browser. The app keeps it until the browser comes back.
#[derive(Debug, Clone)]
pub struct Started {
    /// The page to open.
    pub page: String,
    /// Comes back with the answer, so that nobody can slip in another one.
    pub state: String,
    /// Proves that whoever has the answer also asked for it.
    pub verifier: String,
    pub client: String,
    pub redirect: String,
    /// Where tokens come from.
    pub tokens: String,
}

pub struct Granted {
    /// The account that was chosen in the browser, which may not be the one that was typed.
    pub address: String,
    /// To be kept like a password, and used instead of one.
    pub secret: String,
}

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| Error::Protocol("no random numbers".into()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn start_google(client: &str, redirect: &str, address: &str) -> Result<Started> {
    let (state, verifier) = (random()?, random()?);
    let challenge = URL_SAFE_NO_PAD.encode(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, verifier.as_bytes()));
    let mut page = Url::parse(GOOGLE_PAGE).expect("this address is valid");
    page.query_pairs_mut().extend_pairs([
        ("client_id", client),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", &format!("openid email {GOOGLE_MAIL}")),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("state", &state),
        ("login_hint", address),
    ]);
    Ok(Started { page: page.into(), state, verifier, client: client.into(), redirect: redirect.into(), tokens: GOOGLE_TOKENS.into() })
}

/// Turns the address with which the browser came back into something to sign in with.
pub fn finish(started: &Started, answer: &str) -> Result<Granted> {
    let granted = exchange(started, answer);
    note!("oauth: finish: {}", went(&granted));
    granted
}

fn exchange(started: &Started, answer: &str) -> Result<Granted> {
    let answer = Url::parse(answer).map_err(|_| Error::NotAllowed)?;
    let get = |name: &str| answer.query_pairs().find(|(n, _)| n == name).map(|(_, value)| value.into_owned());
    if get("state").as_ref() != Some(&started.state) {
        return Err(Error::Protocol("this answer belongs to another sign-in".into()));
    }
    let Some(code) = get("code") else {
        return Err(match get("error").as_deref() {
            Some("access_denied") | None => Error::NotAllowed,
            Some(other) => Error::Protocol(other.into()),
        });
    };
    let got = ask(&started.tokens, &[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("code_verifier", &started.verifier),
        ("client_id", &started.client),
        ("redirect_uri", &started.redirect),
    ])?;
    // Each permission can be refused on its own there.
    if got["scope"].as_str().is_some_and(|all| !all.split(' ').any(|s| s == GOOGLE_MAIL)) {
        return Err(Error::NotAllowed);
    }
    let missing = |what: &str| Error::Protocol(format!("there is no {what} in the answer"));
    let refresh = got["refresh_token"].as_str().ok_or_else(|| missing("lasting token"))?;
    let address = got["id_token"].as_str().and_then(address_in).ok_or_else(|| missing("address"))?;
    let lasting = Lasting { client: started.client.clone(), tokens: started.tokens.clone(), refresh: refresh.into() };
    let secret = format!("{MARK}{}", serde_json::to_string(&lasting).expect("it is only text"));
    Ok(Granted { address, secret })
}

/// It came straight from the provider over an encrypted connection, so its signature adds nothing.
fn address_in(id_token: &str) -> Option<String> {
    let claims = URL_SAFE_NO_PAD.decode(id_token.split('.').nth(1)?.trim_end_matches('=')).ok()?;
    let claims: Value = serde_json::from_slice(&claims).ok()?;
    claims["email"].as_str().filter(|a| a.contains('@')).map(Into::into)
}

fn ask(server: &str, form: &[(&str, &str)]) -> Result<Value> {
    let url = Url::parse(server).map_err(|e| Error::Protocol(e.to_string()))?;
    let local = url.scheme() == "http" && url.host_str() == Some("127.0.0.1"); // for tests
    if url.scheme() != "https" && !local {
        return Err(Error::Insecure(server.into()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(60)))
        .user_agent("Hauspost")
        .build()
        .into();
    let mut answer = agent.post(server).send_form(form.iter().copied()).map_err(|e| Error::Offline(e.to_string()))?;
    let status = answer.status().as_u16();
    let text = answer.body_mut().read_to_string().map_err(|e| Error::Offline(e.to_string()))?;
    if status >= 500 || status == 429 {
        return Err(Error::Offline(format!("it answered with {status}")));
    }
    let answer: Value = serde_json::from_str(&text).map_err(|_| Error::Protocol(format!("it answered with {status}")))?;
    match answer["error"].as_str() {
        None if status == 200 => Ok(answer),
        // Taken back by the user, too old, or not used for half a year.
        Some("invalid_grant") => Err(Error::AuthFailed),
        other => Err(Error::Protocol(format!("{status} {}", other.unwrap_or_default()))),
    }
}

#[derive(Serialize, Deserialize)]
struct Lasting {
    client: String,
    tokens: String,
    refresh: String,
}

/// What one signs in with.
pub(crate) enum Secret {
    Password(String),
    Tokens(Tokens),
}

pub(crate) struct Tokens {
    lasting: Lasting,
    /// The one that works now, and until when.
    current: Mutex<Option<(String, Instant)>>,
}

/// As it is sent to a mail server.
pub(crate) enum Proof<'a> {
    Password(&'a str),
    Token(&'a str),
}

impl Secret {
    /// Reads what the app has kept.
    pub fn read(kept: &str) -> Self {
        match kept.strip_prefix(MARK).and_then(|json| serde_json::from_str(json).ok()) {
            Some(lasting) => Self::Tokens(Tokens { lasting, current: Mutex::default() }),
            None => Self::Password(kept.into()),
        }
    }

    /// Signs in with it. A token can end early, so when it is refused, this tries once more with a new one.
    pub fn sign_in<T>(&self, go: impl Fn(Proof) -> Result<T>) -> Result<T> {
        let tokens = match self {
            Self::Password(password) => return go(Proof::Password(password)),
            Self::Tokens(tokens) => tokens,
        };
        let (token, is_new) = tokens.get(None)?;
        match go(Proof::Token(&token)) {
            Err(Error::AuthFailed) if !is_new => go(Proof::Token(&tokens.get(Some(&token))?.0)),
            result => result,
        }
    }
}

impl Tokens {
    /// One that works, other than the one that was `refused`, and whether it was made just now. Uses the network about once an hour.
    fn get(&self, refused: Option<&str>) -> Result<(String, bool)> {
        // While one connection asks for a token, the others wait for it.
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((token, until)) = &*current
            && Instant::now() < *until
            && refused != Some(token)
        {
            return Ok((token.clone(), false));
        }
        let form = [("grant_type", "refresh_token"), ("refresh_token", &self.lasting.refresh), ("client_id", &self.lasting.client)];
        let got = ask(&self.lasting.tokens, &form);
        note!("oauth: new token: {}", went(&got));
        let got = got?;
        let token = got["access_token"].as_str().ok_or_else(|| Error::Protocol("there is no token in the answer".into()))?;
        let lasts = Duration::from_secs(got["expires_in"].as_u64().unwrap_or(3600).min(86_400)).saturating_sub(SPARE);
        *current = Some((token.into(), Instant::now() + lasts));
        Ok((token.into(), true))
    }
}

/// The first and only message of XOAUTH2, for IMAP and for SMTP.
pub(crate) fn xoauth2(username: &str, token: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("user={username}\x01auth=Bearer {token}\x01\x01"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_on_googles_page() {
        let started = start_google("id-1.apps.googleusercontent.com", "dev.example:/back", "me+x@gmail.com").unwrap();
        let page = Url::parse(&started.page).unwrap();
        let get = |name: &str| page.query_pairs().find(|(n, _)| n == name).unwrap().1.into_owned();
        assert_eq!((page.scheme(), page.host_str()), ("https", Some("accounts.google.com")));
        assert_eq!((get("redirect_uri"), get("login_hint"), get("state")), ("dev.example:/back".into(), "me+x@gmail.com".into(), started.state.clone()));
        assert_eq!(get("scope"), "openid email https://mail.google.com/");
        // The page gets a fingerprint of the proof, not the proof.
        assert!(started.verifier.len() == 43 && !started.page.contains(&started.verifier) && get("code_challenge").len() == 43);
        assert_ne!(start_google("a", "b", "c").unwrap().state, started.state);
    }

    #[test]
    fn only_takes_the_answer_to_its_own_question() {
        let started = start_google("id", "dev.example:/back", "").unwrap();
        let answer = |query: &str| finish(&started, &format!("dev.example:/back?{query}")).err().unwrap();
        assert!(matches!(answer("code=1&state=other"), Error::Protocol(_)));
        assert!(matches!(answer("code=1"), Error::Protocol(_)));
        assert!(matches!(answer(&format!("error=access_denied&state={}", started.state)), Error::NotAllowed));
        assert!(matches!(answer(&format!("error=server_error&state={}", started.state)), Error::Protocol(_)));
    }

    #[test]
    fn knows_passwords_from_tokens() {
        assert!(matches!(Secret::read("oauth:is my password"), Secret::Password(p) if p == "oauth:is my password"));
        assert!(matches!(Secret::read(r#"oauth:{"client":"a","tokens":"b","refresh":"c"}"#), Secret::Tokens(_)));
        assert!(matches!(ask("http://example.org/token", &[]), Err(Error::Insecure(_))));
        assert_eq!(xoauth2("someuser@example.com", "ya29.vF9dft4qmTc2Nvb3RlckBhdHRhdmlzdGEuY29tCg"),
            "dXNlcj1zb21ldXNlckBleGFtcGxlLmNvbQFhdXRoPUJlYXJlciB5YTI5LnZGOWRmdDRxbVRjMk52YjNSbGNrQmhkSFJoZG1semRHRXVZMjl0Q2cBAQ==");
    }
}
