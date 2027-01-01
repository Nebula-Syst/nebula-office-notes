//! Protected sections: PBKDF2-SHA-256 makes an AES-GCM key from the password,
//! as the original does. The keys of the sections that are open are kept here,
//! so that pictures can be read from any thread.

use std::collections::HashMap;
use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};

use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

const ROUNDS: u32 = 310_000;
/// More would only be to hang the app.
const MOST_ROUNDS: u64 = 10_000_000;
const CHECK: &str = "notes-section-check-v1";

pub type Key = [u8; 32];

static KEYS: Mutex<Option<HashMap<String, Key>>> = Mutex::new(None);

fn keys() -> MutexGuard<'static, Option<HashMap<String, Key>>> {
    KEYS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn key(section: &str) -> Option<Key> {
    keys().as_ref()?.get(section).copied()
}

pub fn keep(section: &str, key: Key) {
    keys().get_or_insert_default().insert(section.into(), key);
}

pub fn forget(section: &str) {
    if let Some(all) = keys().as_mut() {
        all.remove(section);
    }
}

pub fn all_keys() -> Vec<Key> {
    keys().iter().flat_map(|k| k.values().copied()).collect()
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|err| io::Error::other(err.to_string()))?;
    Ok(bytes)
}

fn derive(password: &str, salt: &[u8], rounds: u32) -> Key {
    pbkdf2::pbkdf2_hmac_array::<sha2::Sha256, 32>(password.as_bytes(), salt, rounds)
}

pub fn seal(key: &Key, bytes: &[u8]) -> io::Result<Vec<u8>> {
    let iv: [u8; 12] = random()?;
    let sealed = Aes256Gcm::new(key.into()).encrypt(Nonce::from_slice(&iv), bytes).map_err(|_| io::Error::other("could not encrypt"))?;
    Ok([&iv[..], &sealed].concat())
}

pub fn open(key: &Key, sealed: &[u8]) -> Option<Vec<u8>> {
    let (iv, rest) = sealed.split_at_checked(12)?;
    Aes256Gcm::new(key.into()).decrypt(Nonce::from_slice(iv), rest).ok()
}

pub fn seal_json(key: &Key, value: &Value) -> io::Result<Value> {
    Ok(json!(STANDARD.encode(seal(key, &serde_json::to_vec(value)?)?)))
}

pub fn open_json(key: &Key, sealed: &Value) -> Option<Value> {
    serde_json::from_slice(&open(key, &STANDARD.decode(sealed.as_str()?).ok()?)?).ok()
}

/// What a protected section keeps of its password, and its key.
pub fn lock(password: &str) -> io::Result<(Value, Key)> {
    let salt: [u8; 16] = random()?;
    let key = derive(password, &salt, ROUNDS);
    Ok((json!({ "v": 1, "salt": STANDARD.encode(salt), "iterations": ROUNDS, "check": seal_json(&key, &json!(CHECK))? }), key))
}

/// The key, if the password is right.
pub fn unlock(lock: &Value, password: &str) -> Option<Key> {
    let salt = STANDARD.decode(lock["salt"].as_str()?).ok()?;
    let rounds = lock["iterations"].as_u64().filter(|r| (1..=MOST_ROUNDS).contains(r)).unwrap_or(ROUNDS.into());
    let key = derive(password, &salt, rounds as u32);
    (open_json(&key, &lock["check"])? == CHECK).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_what_the_web_app_sealed() {
        let made: Value = serde_json::from_str(include_str!("../tests/crypto.json")).unwrap();
        let key = unlock(&made["lock"], "contraseña").unwrap();
        assert!(unlock(&made["lock"], "otra").is_none());
        assert_eq!(open_json(&key, &made["sealed"]).unwrap(), json!({ "id": "p1", "title": "ñ" }));
        let again = seal_json(&key, &json!([1])).unwrap();
        assert_eq!(open_json(&key, &again), Some(json!([1])));
    }
}
