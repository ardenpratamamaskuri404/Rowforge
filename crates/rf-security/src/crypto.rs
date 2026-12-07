use std::io::{Read, Write};
use std::path::Path;
use std::str::FromStr;

use age::secrecy::ExposeSecret;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::errors::SecurityError;

const SIG_PREFIX: &str = "rowforge-ed25519-v1:";
const HMAC_PREFIX: &str = "rowforge-hmac-sha256-v1:";

/// Generated Ed25519 signing keypair encoded as hex strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed25519Keypair {
    pub public_hex: String,
    pub secret_hex: String,
}

/// Generated `age` X25519 keypair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgeKeypair {
    pub public_recipient: String,
    pub secret_identity: String,
}

/// Enforces owner-only file permissions (`0o600`) on Unix systems for audit logs, keys, and signatures.
pub fn restrict_file_permissions(path: &Path) -> Result<(), SecurityError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(path, perms)?;
    }
    #[cfg(not(unix))]
    {
        if !path.exists() {
            return Err(SecurityError::CryptoError(format!(
                "cannot restrict permissions on missing file '{}'",
                path.display()
            )));
        }
    }
    Ok(())
}

/// Generates a fresh Ed25519 keypair using OS cryptographic entropy.
#[must_use]
pub fn generate_ed25519_keypair() -> Ed25519Keypair {
    let signing = SigningKey::generate(&mut OsRng);
    let verifying = signing.verifying_key();
    Ed25519Keypair {
        public_hex: hex::encode(verifying.to_bytes()),
        secret_hex: hex::encode(signing.to_bytes()),
    }
}

/// Signs arbitrary bytes using a 32-byte hex-encoded Ed25519 secret key.
pub fn sign_bytes_ed25519(secret_hex: &str, payload: &[u8]) -> Result<String, SecurityError> {
    let secret_bytes = hex::decode(secret_hex.trim())
        .map_err(|e| SecurityError::SignatureInvalid(format!("invalid secret key hex: {e}")))?;
    let key_arr: [u8; 32] = secret_bytes.try_into().map_err(|_| {
        SecurityError::SignatureInvalid("Ed25519 secret key must be 32 bytes".to_owned())
    })?;
    let signing = SigningKey::from_bytes(&key_arr);
    let sig = signing.sign(payload);
    Ok(format!("{SIG_PREFIX}{}", hex::encode(sig.to_bytes())))
}

/// Verifies a `rowforge-ed25519-v1:<hex>` signature against a 32-byte hex public key.
pub fn verify_bytes_ed25519(
    public_hex: &str,
    payload: &[u8],
    signature_str: &str,
) -> Result<(), SecurityError> {
    let pub_bytes = hex::decode(public_hex.trim())
        .map_err(|e| SecurityError::SignatureInvalid(format!("invalid public key hex: {e}")))?;
    let pub_arr: [u8; 32] = pub_bytes.try_into().map_err(|_| {
        SecurityError::SignatureInvalid("Ed25519 public key must be 32 bytes".to_owned())
    })?;
    let verifying = VerifyingKey::from_bytes(&pub_arr)
        .map_err(|e| SecurityError::SignatureInvalid(format!("malformed public key: {e}")))?;

    let sig_hex = signature_str
        .trim()
        .strip_prefix(SIG_PREFIX)
        .ok_or_else(|| {
            SecurityError::SignatureInvalid(
                "signature must start with 'rowforge-ed25519-v1:'".to_owned(),
            )
        })?;
    let sig_bytes = hex::decode(sig_hex.trim())
        .map_err(|e| SecurityError::SignatureInvalid(format!("invalid signature hex: {e}")))?;
    let sig_arr: [u8; 64] = sig_bytes.try_into().map_err(|_| {
        SecurityError::SignatureInvalid("Ed25519 signature must be 64 bytes".to_owned())
    })?;
    let signature = Signature::from_bytes(&sig_arr);

    verifying
        .verify(payload, &signature)
        .map_err(|e| SecurityError::SignatureInvalid(format!("signature verification failed: {e}")))
}

/// Verifies detached `<policy>.sig` alongside `<policy>.pub` (or sibling `policy.pub` / `ROWFORGE_POLICY_PUBKEY`).
pub fn verify_policy_signature_file(
    policy_path: &Path,
    raw_toml: &str,
) -> Result<(), SecurityError> {
    let sig_path = policy_path.with_extension(
        policy_path
            .extension()
            .and_then(|e| e.to_str())
            .map_or_else(|| "sig".to_owned(), |ext| format!("{ext}.sig")),
    );
    if !sig_path.exists() {
        return Err(SecurityError::SignatureInvalid(format!(
            "require_policy_signature = true, but missing signature file '{}'",
            sig_path.display()
        )));
    }
    let sig_text = std::fs::read_to_string(&sig_path)?;

    let pub_hex = if let Ok(env_pub) = std::env::var("ROWFORGE_POLICY_PUBKEY") {
        if !env_pub.trim().is_empty() {
            env_pub
        } else {
            read_sibling_pubkey(policy_path)?
        }
    } else {
        read_sibling_pubkey(policy_path)?
    };

    verify_bytes_ed25519(&pub_hex, raw_toml.as_bytes(), &sig_text)
}

fn read_sibling_pubkey(policy_path: &Path) -> Result<String, SecurityError> {
    let pub_path = policy_path.with_file_name("policy.pub");
    if !pub_path.exists() {
        return Err(SecurityError::SignatureInvalid(format!(
            "missing public verifying key '{}' and ROWFORGE_POLICY_PUBKEY",
            pub_path.display()
        )));
    }
    Ok(std::fs::read_to_string(pub_path)?)
}

/// Generates a fresh `age` X25519 identity/recipient keypair.
#[must_use]
pub fn generate_age_keypair() -> AgeKeypair {
    let identity = age::x25519::Identity::generate();
    let public_recipient = identity.to_public().to_string();
    let secret_identity = identity.to_string().expose_secret().to_owned();
    AgeKeypair {
        public_recipient,
        secret_identity,
    }
}

/// Reads an `age1...` X25519 recipient string from a recipient key file.
pub fn load_age_recipient_from_file(recipient_key_file: &Path) -> Result<String, SecurityError> {
    let raw = std::fs::read_to_string(recipient_key_file).map_err(|e| {
        SecurityError::CryptoError(format!(
            "failed to read age recipient key file '{}': {e}",
            recipient_key_file.display()
        ))
    })?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        return Ok(trimmed.to_owned());
    }
    Err(SecurityError::CryptoError(format!(
        "no age recipient key found in '{}'",
        recipient_key_file.display()
    )))
}

/// Encrypts `plaintext` for a single `age1...` recipient using AEAD X25519 encryption.
pub fn encrypt_bytes_age(plaintext: &[u8], recipient_str: &str) -> Result<Vec<u8>, SecurityError> {
    let recipient = age::x25519::Recipient::from_str(recipient_str.trim())
        .map_err(|e| SecurityError::CryptoError(format!("invalid age recipient: {e}")))?;
    let encryptor =
        age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
            .map_err(|e| SecurityError::CryptoError(format!("age encryptor init failed: {e}")))?;

    let mut out = Vec::new();
    let mut writer = encryptor
        .wrap_output(&mut out)
        .map_err(|e| SecurityError::CryptoError(format!("age stream init failed: {e}")))?;
    writer
        .write_all(plaintext)
        .map_err(|e| SecurityError::CryptoError(format!("age write failed: {e}")))?;
    writer
        .finish()
        .map_err(|e| SecurityError::CryptoError(format!("age finish failed: {e}")))?;
    Ok(out)
}

/// Decrypts an `age`-encrypted byte slice using an `AGE-SECRET-KEY-1...` identity string.
pub fn decrypt_bytes_age(ciphertext: &[u8], identity_str: &str) -> Result<Vec<u8>, SecurityError> {
    let identity = age::x25519::Identity::from_str(identity_str.trim())
        .map_err(|e| SecurityError::CryptoError(format!("invalid age identity: {e}")))?;
    let decryptor = age::Decryptor::new(ciphertext)
        .map_err(|e| SecurityError::CryptoError(format!("age decryptor init failed: {e}")))?;
    let mut reader = decryptor
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|e| SecurityError::CryptoError(format!("age decryption failed: {e}")))?;

    let mut plaintext = Vec::new();
    reader
        .read_to_end(&mut plaintext)
        .map_err(|e| SecurityError::CryptoError(format!("age read failed: {e}")))?;
    Ok(plaintext)
}

/// Atomically encrypts `plaintext_path` into `output_age_path` and secures permissions.
pub fn encrypt_file_age(
    plaintext_path: &Path,
    recipient_key_file: &Path,
    output_age_path: &Path,
) -> Result<(), SecurityError> {
    let recipient_str = load_age_recipient_from_file(recipient_key_file)?;
    let plaintext = std::fs::read(plaintext_path)?;
    let encrypted = encrypt_bytes_age(&plaintext, &recipient_str)?;

    let parent = output_age_path.parent().ok_or_else(|| {
        SecurityError::CryptoError("encrypted output path must have a parent directory".to_owned())
    })?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(&encrypted)?;
    temp.flush()?;
    temp.persist(output_age_path)
        .map_err(|e| SecurityError::Io(e.error))?;
    restrict_file_permissions(output_age_path)?;
    Ok(())
}

/// Computes lowercase hex SHA-256 of arbitrary bytes.
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// Generates a random 32-byte hex HMAC-SHA256 secret key.
#[must_use]
pub fn generate_hmac_key() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn compute_hmac_sha256(key: &[u8], payload: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut padded_key = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let mut h = Sha256::new();
        h.update(key);
        let hashed = h.finalize();
        padded_key[..32].copy_from_slice(&hashed);
    } else {
        padded_key[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= padded_key[i];
        opad[i] ^= padded_key[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(payload);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let digest = outer.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// Signs arbitrary bytes using a local hex-encoded HMAC-SHA256 secret key (minimum 16 bytes).
pub fn sign_bytes_hmac_sha256(secret_hex: &str, payload: &[u8]) -> Result<String, SecurityError> {
    let key = hex::decode(secret_hex.trim())
        .map_err(|e| SecurityError::SignatureInvalid(format!("invalid HMAC key hex: {e}")))?;
    if key.len() < 16 {
        return Err(SecurityError::SignatureInvalid(
            "HMAC secret key must be at least 16 bytes (32 hex chars)".to_owned(),
        ));
    }
    let tag = compute_hmac_sha256(&key, payload);
    Ok(format!("{HMAC_PREFIX}{}", hex::encode(tag)))
}

/// Verifies a `rowforge-hmac-sha256-v1:<hex>` MAC in constant time.
pub fn verify_bytes_hmac_sha256(
    secret_hex: &str,
    payload: &[u8],
    sig_str: &str,
) -> Result<(), SecurityError> {
    let key = hex::decode(secret_hex.trim())
        .map_err(|e| SecurityError::SignatureInvalid(format!("invalid HMAC key hex: {e}")))?;
    if key.len() < 16 {
        return Err(SecurityError::SignatureInvalid(
            "HMAC secret key must be at least 16 bytes (32 hex chars)".to_owned(),
        ));
    }
    let hex_tag = sig_str.trim().strip_prefix(HMAC_PREFIX).ok_or_else(|| {
        SecurityError::SignatureInvalid(
            "signature must start with 'rowforge-hmac-sha256-v1:'".to_owned(),
        )
    })?;
    let provided = hex::decode(hex_tag.trim())
        .map_err(|e| SecurityError::SignatureInvalid(format!("invalid HMAC hex: {e}")))?;
    if provided.len() != 32 {
        return Err(SecurityError::SignatureInvalid(
            "HMAC-SHA256 tag must be 32 bytes".to_owned(),
        ));
    }
    let expected = compute_hmac_sha256(&key, payload);
    let mut diff = 0u8;
    for (a, b) in expected.iter().zip(provided.iter()) {
        diff |= a ^ b;
    }
    if diff != 0 {
        return Err(SecurityError::SignatureInvalid(
            "HMAC-SHA256 verification failed".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn ed25519_sign_and_verify_detects_tampering() {
        let kp = generate_ed25519_keypair();
        let msg = b"active_role = \"operator\"\n";
        let sig = sign_bytes_ed25519(&kp.secret_hex, msg).unwrap();

        verify_bytes_ed25519(&kp.public_hex, msg, &sig).unwrap();

        let err =
            verify_bytes_ed25519(&kp.public_hex, b"active_role = \"admin\"\n", &sig).unwrap_err();
        assert!(matches!(err, SecurityError::SignatureInvalid(_)));
    }

    #[test]
    fn age_encrypt_and_decrypt_roundtrip() {
        let kp = generate_age_keypair();
        let secret_data = b"id,nik\n1,3201********0001\n";
        let ct = encrypt_bytes_age(secret_data, &kp.public_recipient).unwrap();
        assert_ne!(ct.as_slice(), secret_data);

        let pt = decrypt_bytes_age(&ct, &kp.secret_identity).unwrap();
        assert_eq!(pt, secret_data);

        let wrong_kp = generate_age_keypair();
        let err = decrypt_bytes_age(&ct, &wrong_kp.secret_identity).unwrap_err();
        assert!(matches!(err, SecurityError::CryptoError(_)));
    }

    #[test]
    fn encrypt_file_age_writes_valid_age_file() {
        let tmp = tempdir().unwrap();
        let recipient_file = tmp.path().join("recipient.pub");
        let plain_file = tmp.path().join("report.csv");
        let age_file = tmp.path().join("report.csv.age");

        let kp = generate_age_keypair();
        std::fs::write(&recipient_file, format!("{}\n", kp.public_recipient)).unwrap();
        std::fs::write(&plain_file, b"hello,rowforge\n").unwrap();

        encrypt_file_age(&plain_file, &recipient_file, &age_file).unwrap();
        assert!(age_file.exists());

        let ct = std::fs::read(&age_file).unwrap();
        let pt = decrypt_bytes_age(&ct, &kp.secret_identity).unwrap();
        assert_eq!(pt, b"hello,rowforge\n");
    }

    #[test]
    fn hmac_sha256_sign_and_verify_detects_tampering() {
        let key = generate_hmac_key();
        let payload = b"{\"format_version\":1,\"name\":\"clean\"}";
        let sig = sign_bytes_hmac_sha256(&key, payload).unwrap();
        verify_bytes_hmac_sha256(&key, payload, &sig).unwrap();

        let err =
            verify_bytes_hmac_sha256(&key, b"{\"format_version\":1,\"name\":\"tampered\"}", &sig)
                .unwrap_err();
        assert!(matches!(err, SecurityError::SignatureInvalid(_)));
    }
}
