use crate::write_atomic;
use rcgen::{BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::ServerConfig;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub(crate) struct Identity {
    pub(crate) certificate_path: PathBuf,
    issuer: Issuer<'static, KeyPair>,
}

impl Identity {
    #[cfg(windows)]
    pub(crate) fn open(folder: &Path, installation: Uuid) -> Result<Self, String> {
        use windows_dpapi::{decrypt_data, encrypt_data, Scope};

        let certificate_path = folder.join("Schoolwork-iPhone-Sync-CA.cer");
        let sealed_key_path = folder.join("schoolwork-iphone-sync-key.dpapi");
        let entropy = Some(installation.as_bytes().as_slice());
        match std::fs::read(&certificate_path) {
            Ok(public_certificate) => {
                let sealed = std::fs::read(&sealed_key_path)
                    .map_err(|_| "Could not read the protected Schoolwork signing key.")?;
                let secret = decrypt_data(&sealed, Scope::User, entropy)
                    .map_err(|_| "Windows could not unlock the Schoolwork signing key for this user.")?;
                let pem = std::str::from_utf8(&secret)
                    .map_err(|_| "The stored Schoolwork signing key could not be read.")?;
                let key = KeyPair::from_pem(pem)
                    .map_err(|_| "The stored Schoolwork signing key could not be read.")?;
                let issuer = Issuer::from_ca_cert_der(&CertificateDer::from(public_certificate), key)
                    .map_err(|_| "The stored Schoolwork certificate could not be read.")?;
                Ok(Self { certificate_path, issuer })
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Self::generate(certificate_path, &installation.to_string(), |key| {
                    let sealed = encrypt_data(key.serialize_pem().as_bytes(), Scope::User, entropy)
                        .map_err(|_| "Windows could not protect the Schoolwork signing key for this user.")?;
                    write_atomic(&sealed_key_path, &sealed)
                        .map_err(|_| "Could not save the protected Schoolwork signing key.".into())
                })
            }
            Err(_) => Err("Could not read the Schoolwork certificate.".into()),
        }
    }

    #[cfg(not(windows))]
    pub(crate) fn open(_folder: &Path, _installation: Uuid) -> Result<Self, String> {
        Err("Phase 3 local sync is available on Windows.".into())
    }

    pub(crate) fn generate(
        certificate_path: PathBuf,
        installation: &str,
        save_key: impl FnOnce(&KeyPair) -> Result<(), String>,
    ) -> Result<Self, String> {
        let key = KeyPair::generate().map_err(|_| "Could not create the Schoolwork signing key.")?;
        let now = OffsetDateTime::now_utc();
        let mut root = CertificateParams::default();
        root.distinguished_name.push(DnType::CommonName, format!("Schoolwork iPhone Sync CA {installation}"));
        root.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        root.not_before = now - Duration::days(1);
        root.not_after = now + Duration::days(365 * 5);
        root.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let certificate = root.self_signed(&key).map_err(|_| "Could not create the Schoolwork certificate authority.")?;
        save_key(&key)?;
        write_atomic(&certificate_path, certificate.der().as_ref())
            .map_err(|_| "Could not save the Schoolwork public certificate.")?;
        Ok(Self { certificate_path, issuer: Issuer::new(root, key) })
    }

    pub(crate) fn server_tls(&self, hostname: &str, bind_ip: std::net::Ipv4Addr) -> Result<Arc<ServerConfig>, String> {
        let mut names = vec![hostname.to_owned()];
        if hostname != bind_ip.to_string() {
            names.push(bind_ip.to_string());
        }
        let mut leaf = CertificateParams::new(names).map_err(|_| "The sync hostname is invalid.")?;
        let now = OffsetDateTime::now_utc();
        leaf.not_before = now - Duration::days(1);
        leaf.not_after = now + Duration::days(60);
        leaf.distinguished_name.push(DnType::CommonName, hostname);
        leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        leaf.use_authority_key_identifier_extension = true;
        let key = KeyPair::generate().map_err(|_| "Could not create an HTTPS certificate key.")?;
        let certificate = leaf.signed_by(&key, &self.issuer).map_err(|_| "Could not sign the HTTPS certificate.")?;
        let mut config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| "Could not configure TLS.")?
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone()], PrivatePkcs8KeyDer::from(key.serialize_der()).into())
            .map_err(|_| "Could not configure the Schoolwork HTTPS certificate.")?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    }
}
