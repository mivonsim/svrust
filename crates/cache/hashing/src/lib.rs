// Tanggung jawab: content-addressed hashing untuk cache kunci (source, dependensi, konfigurasi).
use sha2::{Digest, Sha256};

/// Hash konten berbasis SHA256 hex.
pub fn hash_content(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Hash gabungan dari beberapa input (source + dependensi + konfigurasi + versi).
pub fn hash_combined(inputs: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for input in inputs {
        hasher.update(input);
        hasher.update(b"|");
    }
    format!("{:x}", hasher.finalize())
}

/// Komponen kunci cache codegen (content-addressed).
#[derive(Debug, Clone)]
pub struct CodegenCacheKeyComponents {
    pub source_hash: String,
    pub dependency_graph_hash: String,
    pub semantic_config_hash: String,
    pub codegen_version: String,
    pub runtime_abi_version: String,
    pub target_architecture: String,
}

/// Komponen kunci cache compiler (terpisah per toolchain).
#[derive(Debug, Clone)]
pub struct CompilerCacheKeyComponents {
    pub object_hash: String,
    pub compiler_identity: String,
    pub compiler_version: String,
    pub compiler_flags: String,
    pub target_architecture: String,
}

impl CodegenCacheKeyComponents {
    pub fn hash(&self) -> String {
        hash_combined(&[
            self.source_hash.as_bytes(),
            self.dependency_graph_hash.as_bytes(),
            self.semantic_config_hash.as_bytes(),
            self.codegen_version.as_bytes(),
            self.runtime_abi_version.as_bytes(),
            self.target_architecture.as_bytes(),
        ])
    }
}

impl CompilerCacheKeyComponents {
    pub fn hash(&self) -> String {
        hash_combined(&[
            self.object_hash.as_bytes(),
            self.compiler_identity.as_bytes(),
            self.compiler_version.as_bytes(),
            self.compiler_flags.as_bytes(),
            self.target_architecture.as_bytes(),
        ])
    }
}

const CODEGEN_VERSION: &str = env!("CARGO_PKG_VERSION");
const RUNTIME_ABI_VERSION: &str = "1.0";

impl Default for CodegenCacheKeyComponents {
    fn default() -> Self {
        Self {
            source_hash: String::new(),
            dependency_graph_hash: String::new(),
            semantic_config_hash: String::new(),
            codegen_version: CODEGEN_VERSION.to_string(),
            runtime_abi_version: RUNTIME_ABI_VERSION.to_string(),
            target_architecture: "native".to_string(),
        }
    }
}
