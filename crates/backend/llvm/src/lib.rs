// Tanggung jawab: backend LLVM (Clang + LLVM optimization pipeline, bukan sekadar alias clang).
use std::path::{Path, PathBuf};

use std::process::Command;
use std::time::Instant;
use sv_backend_dispatcher::{Backend, BackendError, BuildArtifact, BuildStatistik};
use sv_config::SvConfig;

pub struct LlvmBackend {
    config: SvConfig,
    clang_path: String,
    llvm_config_path: String,
}

impl LlvmBackend {
    pub fn baru(config: &SvConfig) -> Self {
        Self {
            config: config.clone(),
            clang_path: config.clang.clone(),
            llvm_config_path: config.llvm_config.clone(),
        }
    }

    fn deteksi_llvm_config(&self) -> Option<String> {
        let output = Command::new(&self.llvm_config_path)
            .arg("--version")
            .output();
        match output {
            Ok(o) if o.status.success() => Some(self.llvm_config_path.clone()),
            _ => None,
        }
    }

    fn bangun_argumen_kompilasi(&self, source_cpp: &Path, output_dir: &Path) -> Vec<String> {
        let object_path = output_dir.join(format!(
            "{}.o",
            source_cpp.file_stem().unwrap_or_default().to_string_lossy()
        ));
        let mut args = vec![
            "-c".to_string(),
            source_cpp.display().to_string(),
            "-o".to_string(),
            object_path.display().to_string(),
            "-O".to_string(),
            self.config.opt_level.to_string(),
            "-std=c++20".to_string(),
        ];
        if self.config.lto {
            args.push("-flto".to_string());
        }
        if !self.config.cxxflags.is_empty() {
            for flag in self.config.cxxflags.split_whitespace() {
                args.push(flag.to_string());
            }
        }
        if !self.config.include_path.is_empty() {
            for inc in self.config.include_path.split(':') {
                if !inc.is_empty() {
                    args.push(format!("-I{}", inc));
                }
            }
        }
        args.push(object_path.display().to_string()); // for reference
        args
    }
}

impl Backend for LlvmBackend {
    fn nama(&self) -> &str {
        "llvm"
    }

    fn validasi(&self) -> Result<(), BackendError> {
        let output = Command::new(&self.clang_path).arg("--version").output();
        match output {
            Ok(o) if o.status.success() => {
                let versi = String::from_utf8_lossy(&o.stdout);
                if versi.contains("clang") {
                    // Konfirmasi LLVM tersedia melalui llvm-config.
                    if self.deteksi_llvm_config().is_none() {
                        return Err(BackendError::VersiTidakValid(
                            "llvm-config tidak ditemukan; backend llm memerlukan LLVM toolchain"
                                .to_string(),
                        ));
                    }
                    Ok(())
                } else {
                    Err(BackendError::VersiTidakValid(
                        "clang++ tidak ditemukan; backend llm memerlukan Clang sebagai driver LLVM"
                            .to_string(),
                    ))
                }
            }
            _ => Err(BackendError::CompilerTidakDitemukan(format!(
                "tidak dapat menjalankan {}",
                self.clang_path
            ))),
        }
    }

    fn compile(
        &self,
        source_cpp: &Path,
        output_dir: &Path,
        config: &SvConfig,
    ) -> Result<BuildArtifact, BackendError> {
        let mulai = Instant::now();
        let object_path = output_dir.join(format!(
            "{}.o",
            source_cpp.file_stem().unwrap_or_default().to_string_lossy()
        ));

        let mut args = vec![
            "-c".to_string(),
            source_cpp.display().to_string(),
            "-o".to_string(),
            object_path.display().to_string(),
            format!("-O{}", config.opt_level).to_string(),
            "-std=c++20".to_string(),
        ];
        if config.lto {
            args.push("-flto".to_string());
        }
        if !config.cxxflags.is_empty() {
            for flag in config.cxxflags.split_whitespace() {
                args.push(flag.to_string());
            }
        }
        if !config.include_path.is_empty() {
            for inc in config.include_path.split(':') {
                if !inc.is_empty() {
                    args.push(format!("-I{}", inc));
                }
            }
        }

        let output = Command::new(&self.clang_path).args(&args).output();
        match output {
            Ok(o) if o.status.success() => {
                let ukuran = std::fs::metadata(&object_path)
                    .map(|m| m.len())
                    .unwrap_or(0);
                let waktu = mulai.elapsed().as_secs_f64();
                Ok(BuildArtifact {
                    object_path,
                    executable_path: None,
                    statistik: BuildStatistik {
                        waktu_compilasi_detik: waktu,
                        ukuran_object_byte: ukuran,
                        peringatan: vec![],
                        error: vec![],
                    },
                })
            }
            Ok(o) => {
                let stderr = String::from_utf8_lossy(&o.stderr);
                Err(BackendError::CompilasiGagal(stderr.to_string()))
            }
            Err(e) => Err(BackendError::CompilasiGagal(format!(
                "gagal menjalankan clang++: {}",
                e
            ))),
        }
    }

    fn link(
        &self,
        object_files: &[PathBuf],
        output_executable: &Path,
        config: &SvConfig,
    ) -> Result<(), BackendError> {
        let mut args = vec!["-o".to_string(), output_executable.display().to_string()];
        for obj in object_files {
            args.push(obj.display().to_string());
        }
        if config.lto {
            args.push("-flto".to_string());
        }
        if !config.ldflags.is_empty() {
            for flag in config.ldflags.split_whitespace() {
                args.push(flag.to_string());
            }
        }

        let output = Command::new(&self.clang_path).args(&args).output();
        match output {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => {
                let stderr = String::from_utf8_lossy(&o.stderr);
                Err(BackendError::LinkingGagal(stderr.to_string()))
            }
            Err(e) => Err(BackendError::LinkingGagal(format!(
                "gagal menjalankan clang++ (link): {}",
                e
            ))),
        }
    }
}
