use crate::models::ParentPinRecord;
use argon2::{
    Algorithm, Argon2, Params, Version,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use chrono::{DateTime, Duration, Utc};
use rand_core::OsRng;
use thiserror::Error;

pub const MIN_PIN_LEN: usize = 4;
pub const MAX_PIN_LEN: usize = 12;
pub const MAX_FAILED_ATTEMPTS: u32 = 5;
pub const LOCKOUT_SECONDS: i64 = 30;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PinError {
    #[error("PIN must be between {MIN_PIN_LEN} and {MAX_PIN_LEN} digits")]
    InvalidFormat,
    #[error("Parent PIN is not configured yet")]
    NotConfigured,
    #[error("Too many incorrect PIN attempts; try again in {0}s")]
    LockedOut(i64),
    #[error("Incorrect parent PIN")]
    Incorrect,
    #[error("Failed to hash PIN: {0}")]
    HashFailure(String),
}

fn argon2_instance() -> Argon2<'static> {
    // OWASP-aligned Argon2id parameters (19 MiB memory, 2 iterations, 1 lane).
    let params = Params::new(19_456, 2, 1, Some(32)).expect("valid Argon2id parameters");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

pub fn validate_pin_format(pin: &str) -> Result<(), PinError> {
    let len = pin.len();
    if !(MIN_PIN_LEN..=MAX_PIN_LEN).contains(&len) || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err(PinError::InvalidFormat);
    }
    Ok(())
}

pub fn hash_pin(pin: &str) -> Result<ParentPinRecord, PinError> {
    validate_pin_format(pin)?;
    let salt = SaltString::generate(&mut OsRng);
    let hash = argon2_instance()
        .hash_password(pin.as_bytes(), &salt)
        .map_err(|e| PinError::HashFailure(e.to_string()))?
        .to_string();

    Ok(ParentPinRecord {
        hash,
        failed_attempts: 0,
        lockout_until: None,
    })
}

pub fn verify_pin(
    record: &mut Option<ParentPinRecord>,
    candidate: &str,
    now: DateTime<Utc>,
) -> Result<(), PinError> {
    let rec = record.as_mut().ok_or(PinError::NotConfigured)?;

    if let Some(until) = rec.lockout_until {
        if now < until {
            let remaining = (until - now).num_seconds().max(1);
            return Err(PinError::LockedOut(remaining));
        }
        rec.lockout_until = None;
        rec.failed_attempts = 0;
    }

    let parsed =
        PasswordHash::new(&rec.hash).map_err(|e| PinError::HashFailure(e.to_string()))?;

    if argon2_instance()
        .verify_password(candidate.as_bytes(), &parsed)
        .is_ok()
    {
        rec.failed_attempts = 0;
        rec.lockout_until = None;
        Ok(())
    } else {
        rec.failed_attempts = rec.failed_attempts.saturating_add(1);
        if rec.failed_attempts >= MAX_FAILED_ATTEMPTS {
            rec.lockout_until = Some(now + Duration::seconds(LOCKOUT_SECONDS));
        }
        Err(PinError::Incorrect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify_pin_roundtrip() {
        let mut record = Some(hash_pin("2468").expect("hash pin"));
        assert!(record.as_ref().unwrap().hash.starts_with("$argon2id$"));

        let now = Utc::now();
        assert!(verify_pin(&mut record, "2468", now).is_ok());
        assert_eq!(verify_pin(&mut record, "0000", now), Err(PinError::Incorrect));
    }

    #[test]
    fn rejects_invalid_pin_formats() {
        assert_eq!(validate_pin_format("123"), Err(PinError::InvalidFormat));
        assert_eq!(
            validate_pin_format("1234567890123"),
            Err(PinError::InvalidFormat)
        );
        assert_eq!(validate_pin_format("12ab"), Err(PinError::InvalidFormat));
        assert!(validate_pin_format("0420").is_ok());
    }

    #[test]
    fn lockout_after_max_failed_attempts_and_recovery() {
        let mut record = Some(hash_pin("9876").expect("hash pin"));
        let start = Utc::now();

        for _ in 0..MAX_FAILED_ATTEMPTS {
            assert_eq!(
                verify_pin(&mut record, "1111", start),
                Err(PinError::Incorrect)
            );
        }

        // Next attempt is locked out even with the correct PIN.
        assert!(matches!(
            verify_pin(&mut record, "9876", start + Duration::seconds(5)),
            Err(PinError::LockedOut(_))
        ));

        // After cooldown expires, correct PIN succeeds and resets attempts.
        assert!(
            verify_pin(
                &mut record,
                "9876",
                start + Duration::seconds(LOCKOUT_SECONDS + 1)
            )
            .is_ok()
        );
        assert_eq!(record.as_ref().unwrap().failed_attempts, 0);
    }

    #[test]
    fn unique_salts_produce_distinct_hashes() {
        let a = hash_pin("1234").expect("hash a");
        let b = hash_pin("1234").expect("hash b");
        assert_ne!(a.hash, b.hash);
    }
}
