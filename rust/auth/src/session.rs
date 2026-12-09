use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};

pub const COOKIE_NAME: &str = "__Host-solara_session";
const ATTRIBUTES: &str = "Path=/; HttpOnly; Secure; SameSite=Lax";

pub struct SessionToken(pub(crate) String);

impl SessionToken {
    pub(crate) fn generate() -> Result<Self, rand::Error> {
        let mut bytes = [0u8; 32];
        OsRng.try_fill_bytes(&mut bytes)?;
        Ok(Self(hex::encode(bytes)))
    }

    pub fn set_cookie(&self) -> String {
        format!("{COOKIE_NAME}={}; Max-Age=2592000; {ATTRIBUTES}", self.0)
    }
}

pub fn expired_cookie() -> String {
    format!("{COOKIE_NAME}=; Max-Age=0; {ATTRIBUTES}")
}

pub fn session_digest(token: &str) -> Option<[u8; 32]> {
    if token.len() != 64 {
        return None;
    }
    let mut bytes = [0u8; 32];
    hex::decode_to_slice(token, &mut bytes).ok()?;
    Some(Sha256::digest(bytes).into())
}
