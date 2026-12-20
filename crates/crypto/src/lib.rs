use aes_gcm::{
    aead::{Aead, OsRng, Payload},
    AeadCore, Aes256Gcm, KeyInit, Nonce,
};
use anyhow::{anyhow, ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::{Read, Write};
use zeroize::Zeroizing;
pub const FRAME: usize = 1024 * 1024;
#[derive(Clone)]
pub struct Key(Zeroizing<[u8; 32]>);
impl Key {
    pub fn generate() -> Self {
        Self(Zeroizing::new(Aes256Gcm::generate_key(&mut OsRng).into()))
    }
    pub fn export(&self) -> String {
        STANDARD.encode(&self.0[..])
    }
    pub fn parse(s: &str) -> Result<Self> {
        let mut key = Zeroizing::new([0; 32]);
        ensure!(
            STANDARD.decode_slice(s.trim(), &mut key[..]).ok() == Some(32),
            "KEY"
        );
        Ok(Self(key))
    }
    pub fn seal(&self, aad: &str, data: &[u8]) -> Result<Vec<u8>> {
        let cipher = Aes256Gcm::new((&*self.0).into());
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let mut out = nonce.to_vec();
        out.extend(
            cipher
                .encrypt(
                    &nonce,
                    Payload {
                        msg: data,
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| anyhow!("ENCRYPT"))?,
        );
        Ok(out)
    }
    pub fn open(&self, aad: &str, data: &[u8]) -> Result<Vec<u8>> {
        ensure!(data.len() >= 28, "INTEGRITY");
        Aes256Gcm::new((&*self.0).into())
            .decrypt(
                Nonce::from_slice(&data[..12]),
                Payload {
                    msg: &data[12..],
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| anyhow!("INTEGRITY"))
    }
    // Authenticated length and absolute offset prevent truncation and part substitution.
    pub fn stream(
        &self,
        mut input: impl Read,
        mut output: impl Write,
        range: Range,
        decrypt: bool,
    ) -> Result<()> {
        let mut pos = range.start;
        while pos < range.end {
            let n = (range.end - pos).min(FRAME as u64) as usize;
            let mut buf = vec![0; n + if decrypt { 28 } else { 0 }];
            input.read_exact(&mut buf)?;
            let context = format!("ld1/data/{}/{}/{pos}", range.id, range.size);
            let bytes = if decrypt {
                self.open(&context, &buf)?
            } else {
                self.seal(&context, &buf)?
            };
            output.write_all(&bytes)?;
            pos += n as u64;
        }
        if decrypt {
            ensure!(input.read(&mut [0])? == 0, "INTEGRITY")
        }
        output.flush()?;
        Ok(())
    }
}
#[derive(Clone, Copy)]
pub struct Range<'a> {
    pub id: &'a str,
    pub size: u64,
    pub start: u64,
    pub end: u64,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_and_tamper() {
        let k = Key::generate();
        let p = vec![42; FRAME + 7];
        let r = Range {
            id: "abc",
            size: p.len() as u64,
            start: 0,
            end: p.len() as u64,
        };
        let mut c = vec![];
        k.stream(&p[..], &mut c, r, false).unwrap();
        let mut out = vec![];
        Key::parse(&k.export())
            .unwrap()
            .stream(&c[..], &mut out, r, true)
            .unwrap();
        assert_eq!(p, out);
        assert!(k
            .stream(&c[..], std::io::sink(), Range { id: "other", ..r }, true)
            .is_err());
        c[13] ^= 1;
        assert!(k.stream(&c[..], std::io::sink(), r, true).is_err());
        assert!(k.open("a", &[1]).is_err());
    }
    #[test]
    #[ignore]
    fn throughput() {
        let k = Key::generate();
        let size = 256 * 1024 * 1024;
        let r = Range {
            id: "bench",
            size,
            start: 0,
            end: size,
        };
        let t = std::time::Instant::now();
        k.stream(std::io::repeat(5), std::io::sink(), r, false)
            .unwrap();
        println!("256 MiB {:.1} MiB/s", 256. / t.elapsed().as_secs_f64());
    }
}
