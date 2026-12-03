// Tanggung jawab: dispatch build ke backend compiler yang sesuai (llvm/clang/gcc/auto).
// Tidak mengimpor concrete backend untuk menghindari circular dependency.
// Backend dibuat oleh pemanggil (svrust CLI) dan diteruskan ke dispatcher.
use std::path::{Path, PathBuf};

use sv_cache_compiler::{CachedCompiler, SvCacheCompiler};
use sv_cache_hashing::hash_content;
use sv_config::SvConfig;

/// Hasil build dari backend.
#[derive(Debug, Clone)]
pub struct BuildArtifact {
    pub object_path: PathBuf,
    pub executable_path: Option<PathBuf>,
    pub statistik: BuildStatistik,
}

#[derive(Debug, Clone)]
pub struct BuildStatistik {
    pub waktu_compilasi_detik: f64,
    pub ukuran_object_byte: u64,
    pub peringatan: Vec<String>,
    pub error: Vec<String>,
}

/// Error dari backend.
#[derive(Debug)]
pub enum BackendError {
    CompilerTidakDitemukan(String),
    VersiTidakValid(String),
    CompilasiGagal(String),
    LinkingGagal(String),
    CacheGagal(String),
}

/// Kontrak backend: setiap backend harus mengimplementasikan trait ini.
pub trait Backend: Send + Sync {
    fn nama(&self) -> &str;
    fn validasi(&self) -> Result<(), BackendError>;
    fn compile(
        &self,
        source_cpp: &Path,
        output_dir: &Path,
        config: &SvConfig,
    ) -> Result<BuildArtifact, BackendError>;
    fn link(
        &self,
        object_files: &[PathBuf],
        output_executable: &Path,
        config: &SvConfig,
    ) -> Result<(), BackendError>;
    fn build(
        &self,
        source_cpp: &Path,
        output_dir: &Path,
        executable: &Path,
        config: &SvConfig,
        _extra_sources: &[PathBuf],
    ) -> Result<BuildArtifact, BackendError> {
        let artifact = self.compile(source_cpp, output_dir, config)?;
        self.link(&[artifact.object_path.clone()], executable, config)?;
        Ok(BuildArtifact {
            object_path: artifact.object_path,
            executable_path: Some(executable.to_path_buf()),
            statistik: artifact.statistik,
        })
    }
}

/// BackendDispatcher: orkestrasi seluruh backend.
pub struct BackendDispatcher {
    config: SvConfig,
    compiler_cache: SvCacheCompiler,
    backend: Box<dyn Backend>,
}

impl BackendDispatcher {
    pub fn baru(
        config: SvConfig,
        cache_dir: &Path,
        backend: Box<dyn Backend>,
    ) -> Result<Self, std::io::Error> {
        let cache_root = cache_dir.to_path_buf();
        let compiler_cache = SvCacheCompiler::baru_dengan_root(cache_root.join("compiler"))?;
        Ok(Self {
            config,
            compiler_cache,
            backend,
        })
    }

    pub fn build(
        &mut self,
        source_cpp: &Path,
        output_dir: &Path,
        executable: &Path,
        nama_modul: &str,
        extra_sources: &[PathBuf],
    ) -> Result<BuildArtifact, BackendError> {
        // Validasi kompiler.
        self.backend.validasi()?;

        // Buat kunci cache compiler.
        let mut all_sources: Vec<PathBuf> = vec![source_cpp.to_path_buf()];
        all_sources.extend_from_slice(extra_sources);

        let mut source_hashes: Vec<String> = all_sources
            .iter()
            .map(|p| hash_content(&std::fs::read(p).unwrap_or_default()))
            .collect();

        // Hash semua header runtime agar cache invalidasi saat header berubah.
        let include_dir = source_cpp
            .parent()
            .unwrap_or(output_dir)
            .parent()
            .unwrap_or(output_dir)
            .join("include");
        if include_dir.is_dir() {
            let mut header_files: Vec<PathBuf> = Vec::new();
            collect_header_files(&include_dir, &mut header_files);
            header_files.sort();
            for hf in &header_files {
                source_hashes.push(hash_content(&std::fs::read(hf).unwrap_or_default()));
            }
        }

        let combined_hash = source_hashes.join("|");

        let components = sv_cache_hashing::CompilerCacheKeyComponents {
            object_hash: combined_hash,
            compiler_identity: self.backend.nama().to_string(),
            compiler_version: deteksi_versi(self.backend.nama()),
            compiler_flags: self.config.cxxflags.clone(),
            target_architecture: self.config.target.clone(),
        };
        let kunci = sv_cache_compiler::CacheKey::baru(&components);

        // Cek cache compiler.
        if self.config.cache_read {
            if let Some(cached) = self.compiler_cache.cek_compiler(&kunci) {
                if cached.sukses {
                    let object_path = PathBuf::from(&cached.object_path);
                    let executable_path = cached.executable_path.as_ref().map(PathBuf::from);
                    return Ok(BuildArtifact {
                        object_path,
                        executable_path,
                        statistik: BuildStatistik {
                            waktu_compilasi_detik: 0.0,
                            ukuran_object_byte: 0,
                            peringatan: vec![],
                            error: vec![],
                        },
                    });
                }
            }
        }

        // Compile semua source menjadi object files.
        let mut object_files = Vec::new();
        for source in &all_sources {
            let artifact = self.backend.compile(source, output_dir, &self.config)?;
            object_files.push(artifact.object_path);
        }

        // Link semua object file menjadi executable.
        self.backend
            .link(&object_files, executable, &self.config)?;

        let main_object = object_files.first().cloned().unwrap_or_default();
        let ukuran = std::fs::metadata(&main_object)
            .map(|m| m.len())
            .unwrap_or(0);

        let artifact = BuildArtifact {
            object_path: main_object,
            executable_path: Some(executable.to_path_buf()),
            statistik: BuildStatistik {
                waktu_compilasi_detik: 0.0,
                ukuran_object_byte: ukuran,
                peringatan: vec![],
                error: vec![],
            },
        };

        // Simpan ke cache compiler.
        if self.config.cache_write {
            self.compiler_cache.simpan_compiler(
                kunci,
                CachedCompiler {
                    nama_modul: nama_modul.to_string(),
                    object_path: artifact.object_path.display().to_string(),
                    executable_path: artifact
                        .executable_path
                        .as_ref()
                        .map(|p| p.display().to_string()),
                    compiler: self.backend.nama().to_string(),
                    compiler_version: deteksi_versi(self.backend.nama()),
                    diagnistik: vec![],
                    sukses: true,
                },
            );
            let _ = self.compiler_cache.simpan_ke_disk();
        }

        Ok(artifact)
    }

    pub fn simpan_cache(&mut self) -> Result<(), std::io::Error> {
        self.compiler_cache.simpan_ke_disk()
    }
}

fn deteksi_versi(compiler: &str) -> String {
    let output = std::process::Command::new(compiler)
        .arg("--version")
        .output();
    match output {
        Ok(o) => {
            let stdout = String::from_utf8_lossy(&o.stdout);
            stdout
                .lines()
                .next()
                .unwrap_or("tidak diketahui")
                .to_string()
        }
        Err(_) => "tidak diketahui".to_string(),
    }
}

/// Kumpulkan semua berkas .hpp secara rekursif dari direktori.
fn collect_header_files(dir: &Path, result: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_header_files(&path, result);
            } else if path.extension().and_then(|e| e.to_str()) == Some("hpp") {
                result.push(path);
            }
        }
    }
}
