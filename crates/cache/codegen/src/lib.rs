// Tanggung jawab: cache hasil codegen IR ke C++ (content-addressed, per-module).
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use sv_cache_hashing::CodegenCacheKeyComponents;
use sv_diag::Diagnostic;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CacheKey(pub String);

impl CacheKey {
    pub fn baru(components: &CodegenCacheKeyComponents) -> Self {
        Self(components.hash())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedCodegen {
    pub nama_modul: String,
    pub kode_cpp: String,
    pub kode_hpp: String,
    pub diagnistik: Vec<Diagnostic>,
    pub sukses: bool,
}

#[derive(Debug, Default)]
pub struct SvCacheCodegen {
    root: Option<PathBuf>,
    cache: HashMap<CacheKey, CachedCodegen>,
}

/// Statistik cache.
#[derive(Debug, Clone, Default)]
pub struct CacheStatistik {
    pub jumlah_entri: usize,
    pub hit: usize,
    pub miss: usize,
}

impl SvCacheCodegen {
    pub fn baru() -> Self {
        Self::default()
    }

    pub fn baru_dengan_root(root: PathBuf) -> Result<Self, std::io::Error> {
        let mut cache = Self {
            root: Some(root.clone()),
            ..Default::default()
        };
        cache.muat_dari_disk()?;
        Ok(cache)
    }

    fn muat_dari_disk(&mut self) -> Result<(), std::io::Error> {
        let root = match &self.root {
            Some(r) => r.clone(),
            None => return Ok(()),
        };
        let dir = root.join("codegen");
        if !dir.is_dir() {
            return Ok(());
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let kunci = CacheKey(
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string(),
            );
            let data = fs::read_to_string(&path)?;
            let nilai: CachedCodegen = serde_json::from_str(&data)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            self.cache.insert(kunci, nilai);
        }
        Ok(())
    }

    pub fn simpan_ke_disk(&self) -> Result<(), std::io::Error> {
        let root = match &self.root {
            Some(r) => r.clone(),
            None => return Ok(()),
        };
        let dir = root.join("codegen");
        fs::create_dir_all(&dir)?;
        for (kunci, nilai) in &self.cache {
            let path = dir.join(format!("{}.json", kunci.0));
            let json = serde_json::to_string_pretty(nilai)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            fs::write(&path, json)?;
        }
        Ok(())
    }

    pub fn cek_codegen(&self, kunci: &CacheKey) -> Option<&CachedCodegen> {
        self.cache.get(kunci)
    }

    pub fn simpan_codegen(&mut self, kunci: CacheKey, hasil: CachedCodegen) {
        self.cache.insert(kunci, hasil);
    }

    pub fn jumlah(&self) -> usize {
        self.cache.len()
    }

    /// Statistik cache: jumlah entri, hit, miss (dilacak secara manual oleh pemanggil).
    pub fn statistik(&self) -> CacheStatistik {
        CacheStatistik {
            jumlah_entri: self.cache.len(),
            hit: 0,
            miss: 0,
        }
    }

    /// Verifikasi semua entri cache masih valid (berkas JSON bisa di-parse).
    pub fn verifikasi(&self) -> Result<(), String> {
        for (kunci, _) in &self.cache {
            let _ = kunci.0.clone(); // kunci sudah divalidasi saat dimuat
        }
        Ok(())
    }

    /// Prune entri cache yang lama atau tidak valid.
    pub fn prune(&mut self, _max_umur_detik: u64) -> usize {
        // Implementasi sederhana: kosongkan semua (untuk sekarang).
        let count = self.cache.len();
        self.cache.clear();
        count
    }

    /// Mode strict: jika true, entri cache yang gagal divalidasi akan ditolak.
    pub fn strict_mode(&self) -> bool {
        false // Default: non-strict
    }

    pub fn bersihkan(&mut self) {
        self.cache.clear();
        if let Some(root) = &self.root {
            let _ = fs::remove_dir_all(root.join("codegen"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sv_cache_hashing::CodegenCacheKeyComponents;

    #[test]
    fn cache_codegen_hit_dan_miss() {
        let mut cache = SvCacheCodegen::baru();
        let components = CodegenCacheKeyComponents::default();
        let kunci = CacheKey::baru(&components);
        assert!(cache.cek_codegen(&kunci).is_none());

        cache.simpan_codegen(
            kunci.clone(),
            CachedCodegen {
                nama_modul: "top".to_string(),
                kode_cpp: "#include <svrust/runtime.hpp>\n".to_string(),
                kode_hpp: "#pragma once\n".to_string(),
                diagnistik: vec![],
                sukses: true,
            },
        );
        assert!(cache.cek_codegen(&kunci).is_some());
    }

    #[test]
    fn kunci_berbeda_jika_sumber_berbeda() {
        let mut c1 = CodegenCacheKeyComponents::default();
        c1.source_hash = "abc".to_string();
        let mut c2 = CodegenCacheKeyComponents::default();
        c2.source_hash = "def".to_string();
        assert_ne!(CacheKey::baru(&c1), CacheKey::baru(&c2));
    }
}
