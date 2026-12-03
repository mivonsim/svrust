// Tanggung jawab: laporan build dan logging untuk SVRust pipeline.
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Laporan build yang disimpan ke container_gen/reports/build_report.json.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildReport {
    pub waktu_build: String,
    pub backend: String,
    pub target: String,
    pub opt_level: u32,
    pub modul: Vec<ModulReport>,
    pub total_waktu_detik: f64,
    pub sukses: bool,
    pub error: Vec<String>,
}

/// Laporan per modul.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModulReport {
    pub nama_modul: String,
    pub waktu_codegen_detik: f64,
    pub waktu_compilasi_detik: f64,
    pub ukuran_object_byte: u64,
    pub cache_hit: bool,
    pub sukses: bool,
}

/// Statistik performa untuk container_gen/reports/performance.json.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerformanceReport {
    pub waktu_build: String,
    pub total_waktu_detik: f64,
    pub waktu_codegen_total_detik: f64,
    pub waktu_compilasi_total_detik: f64,
    pub jumlah_modul: usize,
    pub cache_hit_codegen: usize,
    pub cache_miss_codegen: usize,
    pub cache_hit_compiler: usize,
    pub cache_miss_compiler: usize,
    pub ukuran_object_total_byte: u64,
}

/// Logger sederhana untuk container_gen/logs/.
pub struct Logger {
    log_dir: std::path::PathBuf,
}

impl Logger {
    pub fn baru(log_dir: &Path) -> Result<Self, std::io::Error> {
        fs::create_dir_all(log_dir)?;
        Ok(Self {
            log_dir: log_dir.to_path_buf(),
        })
    }

    /// Tulis pesan ke berkas log tertentu.
    pub fn tulis(&self, jenis: &str, pesan: &str) -> Result<(), std::io::Error> {
        let path = self.log_dir.join(format!("{}.log", jenis));
        let waktu = waktu_sekarang();
        let entri = format!("[{}] {}\n", waktu, pesan);
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .write(true)
            .open(&path)?
            .write_all(entri.as_bytes())?;
        Ok(())
    }

    /// Log codegen.
    pub fn log_codegen(&self, pesan: &str) -> Result<(), std::io::Error> {
        self.tulis("codegen", pesan)
    }

    /// Log compiler.
    pub fn log_compiler(&self, pesan: &str) -> Result<(), std::io::Error> {
        self.tulis("compiler", pesan)
    }

    /// Log cache.
    pub fn log_cache(&self, pesan: &str) -> Result<(), std::io::Error> {
        self.tulis("cache", pesan)
    }
}

/// Build reporter: kumpulkan statistik dan tulis laporan.
pub struct BuildReporter {
    report_dir: std::path::PathBuf,
    mulai: SystemTime,
    modul_reports: Vec<ModulReport>,
    backend: String,
    target: String,
    opt_level: u32,
    total_codegen_detik: f64,
    total_compilasi_detik: f64,
    cache_hit_codegen: usize,
    cache_miss_codegen: usize,
    cache_hit_compiler: usize,
    cache_miss_compiler: usize,
}

impl BuildReporter {
    pub fn baru(report_dir: &Path, backend: &str, target: &str, opt_level: u32) -> Self {
        Self {
            report_dir: report_dir.to_path_buf(),
            mulai: SystemTime::now(),
            modul_reports: Vec::new(),
            backend: backend.to_string(),
            target: target.to_string(),
            opt_level,
            total_codegen_detik: 0.0,
            total_compilasi_detik: 0.0,
            cache_hit_codegen: 0,
            cache_miss_codegen: 0,
            cache_hit_compiler: 0,
            cache_miss_compiler: 0,
        }
    }

    pub fn tambah_modul(
        &mut self,
        nama_modul: &str,
        waktu_codegen_detik: f64,
        waktu_compilasi_detik: f64,
        ukuran_object_byte: u64,
        cache_hit: bool,
        sukses: bool,
    ) {
        self.modul_reports.push(ModulReport {
            nama_modul: nama_modul.to_string(),
            waktu_codegen_detik,
            waktu_compilasi_detik,
            ukuran_object_byte,
            cache_hit,
            sukses,
        });
        self.total_codegen_detik += waktu_codegen_detik;
        self.total_compilasi_detik += waktu_compilasi_detik;
    }

    pub fn catat_cache_codegen(&mut self, hit: bool) {
        if hit {
            self.cache_hit_codegen += 1;
        } else {
            self.cache_miss_codegen += 1;
        }
    }

    pub fn catat_cache_compiler(&mut self, hit: bool) {
        if hit {
            self.cache_hit_compiler += 1;
        } else {
            self.cache_miss_compiler += 1;
        }
    }

    /// Simpan build report dan performance report ke disk.
    pub fn simpan(&self, sukses: bool, error: Vec<String>) -> Result<(), std::io::Error> {
        fs::create_dir_all(&self.report_dir)?;

        let total_waktu = self.mulai.elapsed().unwrap_or_default().as_secs_f64();
        let waktu_build = waktu_sekarang();

        let ukuran_total: u64 = self
            .modul_reports
            .iter()
            .map(|m| m.ukuran_object_byte)
            .sum();

        let build_report = BuildReport {
            waktu_build: waktu_build.clone(),
            backend: self.backend.clone(),
            target: self.target.clone(),
            opt_level: self.opt_level,
            modul: self.modul_reports.clone(),
            total_waktu_detik: total_waktu,
            sukses,
            error,
        };

        let build_report_path = self.report_dir.join("build_report.json");
        let json = serde_json::to_string_pretty(&build_report)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&build_report_path, json)?;

        let performance_report = PerformanceReport {
            waktu_build,
            total_waktu_detik: total_waktu,
            waktu_codegen_total_detik: self.total_codegen_detik,
            waktu_compilasi_total_detik: self.total_compilasi_detik,
            jumlah_modul: self.modul_reports.len(),
            cache_hit_codegen: self.cache_hit_codegen,
            cache_miss_codegen: self.cache_miss_codegen,
            cache_hit_compiler: self.cache_hit_compiler,
            cache_miss_compiler: self.cache_miss_compiler,
            ukuran_object_total_byte: ukuran_total,
        };

        let perf_report_path = self.report_dir.join("performance.json");
        let json = serde_json::to_string_pretty(&performance_report)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&perf_report_path, json)?;

        Ok(())
    }
}

fn waktu_sekarang() -> String {
    let durasi = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let detik = durasi.as_secs();
    let chrono_detik = chrono_date_time(detik);
    chrono_detik
}

fn chrono_date_time(secs_since_epoch: u64) -> String {
    // Simple ISO-8601 without chrono dependency
    let detik = secs_since_epoch % 60;
    let menit = (secs_since_epoch / 60) % 60;
    let jam = (secs_since_epoch / 3600) % 24;
    let hari_dari_epoch = secs_since_epoch / 86400;
    // Approximate date - good enough for logging
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        1970 + (hari_dari_epoch / 365),
        1 + (hari_dari_epoch % 365) / 30,
        1 + (hari_dari_epoch % 30),
        jam,
        menit,
        detik
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn build_report_buat_dan_simpan() {
        let dir = std::env::temp_dir().join("svrust_test_report");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut reporter = BuildReporter::baru(&dir, "clang", "x86_64", 2);
        reporter.tambah_modul("top", 0.1, 0.5, 1024, false, true);
        reporter.tambah_modul("sub", 0.05, 0.3, 512, true, true);
        reporter.catat_cache_codegen(false);
        reporter.catat_cache_codegen(true);
        reporter.catat_cache_compiler(false);
        reporter.catat_cache_compiler(false);

        let hasil = reporter.simpan(true, vec![]);
        assert!(hasil.is_ok());

        let build_report_path = dir.join("build_report.json");
        assert!(build_report_path.exists());

        let perf_report_path = dir.join("performance.json");
        assert!(perf_report_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn logger_tulis_pesan() {
        let dir = std::env::temp_dir().join("svrust_test_log");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let logger = Logger::baru(&dir).unwrap();
        let hasil = logger.log_codegen("test pesan codegen");
        assert!(hasil.is_ok());

        let log_path = dir.join("codegen.log");
        assert!(log_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn waktu_sekarang_format() {
        let w = waktu_sekarang();
        assert!(w.contains("T"));
        assert!(w.contains("Z"));
    }
}
