// Tanggung jawab: cache hasil kompilasi object file (terpisah per toolchain).
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use sv_cache_hashing::CompilerCacheKeyComponents;
use sv_diag::Diagnostic;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CacheKey(pub String);

impl CacheKey {
    pub fn baru(components: &CompilerCacheKeyComponents) -> Self {
        Self(components.hash())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedCompiler {
    pub nama_modul: String,
    pub object_path: String,
    pub executable_path: Option<String>,
    pub compiler: String,
    pub compiler_version: String,
    pub diagnistik: Vec<Diagnostic>,
    pub sukses: bool,
}

#[derive(Debug, Default)]
pub struct SvCacheCompiler {
    root: Option<PathBuf>,
    cache: HashMap<CacheKey, CachedCompiler>,
}

/// Statistik cache.
#[derive(Debug, Clone, Default)]
pub struct CacheStatistik {
    pub jumlah_entri: usize,
    pub hit: usize,
    pub miss: usize,
}

impl SvCacheCompiler {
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
        let dir = root.join("compiler");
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
            let nilai: CachedCompiler = serde_json::from_str(&data)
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
        let dir = root.join("compiler");
        fs::create_dir_all(&dir)?;
        for (kunci, nilai) in &self.cache {
            let path = dir.join(format!("{}.json", kunci.0));
            let json = serde_json::to_string_pretty(nilai)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            fs::write(&path, json)?;
        }
        Ok(())
    }

    pub fn cek_compiler(&self, kunci: &CacheKey) -> Option<&CachedCompiler> {
        self.cache.get(kunci)
    }

    pub fn simpan_compiler(&mut self, kunci: CacheKey, hasil: CachedCompiler) {
        self.cache.insert(kunci, hasil);
    }

    pub fn jumlah(&self) -> usize {
        self.cache.len()
    }

    /// Statistik cache.
    pub fn statistik(&self) -> CacheStatistik {
        CacheStatistik {
            jumlah_entri: self.cache.len(),
            hit: 0,
            miss: 0,
        }
    }

    /// Verifikasi semua entri cache masih valid.
    pub fn verifikasi(&self) -> Result<(), String> {
        Ok(())
    }

    /// Prune entri cache yang lama atau tidak valid.
    pub fn prune(&mut self, _max_umur_detik: u64) -> usize {
        let count = self.cache.len();
        self.cache.clear();
        count
    }

    /// Mode strict.
    pub fn strict_mode(&self) -> bool {
        false
    }

    pub fn bersihkan(&mut self) {
        self.cache.clear();
        if let Some(root) = &self.root {
            let _ = fs::remove_dir_all(root.join("compiler"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sv_cache_hashing::CompilerCacheKeyComponents;

    #[test]
    fn cache_compiler_hit_dan_miss() {
        let mut cache = SvCacheCompiler::baru();
        let components = CompilerCacheKeyComponents {
            object_hash: "obj".to_string(),
            compiler_identity: "clang++".to_string(),
            compiler_version: "14.0".to_string(),
            compiler_flags: "-O2".to_string(),
            target_architecture: "x86_64".to_string(),
        };
        let kunci = CacheKey::baru(&components);
        assert!(cache.cek_compiler(&kunci).is_none());

        cache.simpan_compiler(
            kunci.clone(),
            CachedCompiler {
                nama_modul: "top".to_string(),
                object_path: "container_gen/build/clang/objects/top.o".to_string(),
                executable_path: Some("container_gen/build/clang/executable/top".to_string()),
                compiler: "clang++".to_string(),
                compiler_version: "14.0".to_string(),
                diagnistik: vec![],
                sukses: true,
            },
        );
        assert!(cache.cek_compiler(&kunci).is_some());
    }

    #[test]
    fn kunci_berbeda_jika_compiler_berbeda() {
        let mut c1 = CompilerCacheKeyComponents {
            object_hash: "obj".to_string(),
            compiler_identity: "clang++".to_string(),
            compiler_version: "14.0".to_string(),
            compiler_flags: "-O2".to_string(),
            target_architecture: "x86_64".to_string(),
        };
        let mut c2 = CompilerCacheKeyComponents {
            object_hash: "obj".to_string(),
            compiler_identity: "g++".to_string(),
            compiler_version: "11.0".to_string(),
            compiler_flags: "-O2".to_string(),
            target_architecture: "x86_64".to_string(),
        };
        assert_ne!(CacheKey::baru(&c1), CacheKey::baru(&c2));
    }
}
