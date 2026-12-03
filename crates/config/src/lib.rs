// Tanggung jawab: baca dan validasi environment variable SVRUST_* dengan prioritas CLI > env > default.
use std::env;

/// Prioritas konfigurasi: CLI argument > Environment variable > Project config > SVRust default.
#[derive(Debug, Clone)]
pub struct SvConfig {
    /// Global control
    pub backend: Backend,
    pub target: String,
    pub profile: Profile,
    pub verbose: u32,
    pub quiet: u32,
    pub color: ColorMode,
    pub jobs: usize,
    pub keep_temp: bool,

    /// Codegen control
    pub codegen: bool,
    pub codegen_opt: u32,
    pub codegen_cache: bool,
    pub codegen_incremental: bool,
    pub codegen_parallel: bool,
    pub codegen_output: String,
    pub codegen_debug: bool,
    pub codegen_verify: bool,
    pub codegen_deterministic: bool,

    /// Cache control
    pub cache: bool,
    pub cache_dir: String,
    pub cache_read: bool,
    pub cache_write: bool,
    pub cache_verify: bool,
    pub cache_strict: bool,
    pub cache_stats: bool,
    pub cache_prune: bool,
    pub cache_max_size: u64,

    /// Compiler control
    pub clang: String,
    pub gcc: String,
    pub llvm_config: String,
    pub cxxflags: String,
    pub ldflags: String,
    pub include_path: String,
    pub library_path: String,
    pub opt_level: u32,
    pub lto: bool,
    pub pgo: bool,
    pub compiler_verbose: bool,

    /// Runtime & debugging
    pub runtime_debug: bool,
    pub runtime_trace: bool,
    pub runtime_assert: bool,
    pub runtime_stats: bool,
    pub memory_check: bool,
    pub sanitizer: Sanitizer,
    pub stacktrace: bool,
    pub crash_report: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Llvm,
    Clang,
    Gcc,
    Auto,
}

impl Backend {
    pub fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "llvm" => Ok(Backend::Llvm),
            "clang" => Ok(Backend::Clang),
            "gcc" => Ok(Backend::Gcc),
            "auto" => Ok(Backend::Auto),
            other => Err(format!("backend tidak dikenal: {}", other)),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Backend::Llvm => "llvm",
            Backend::Clang => "clang",
            Backend::Gcc => "gcc",
            Backend::Auto => "auto",
        }
    }

    pub fn default() -> Self {
        Backend::Auto
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Debug,
    Release,
}

impl Profile {
    pub fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "debug" => Ok(Profile::Debug),
            "release" => Ok(Profile::Release),
            other => Err(format!("profile tidak dikenal: {}", other)),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Profile::Debug => "debug",
            Profile::Release => "release",
        }
    }

    pub fn default() -> Self {
        Profile::Release
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Auto,
    Always,
    Never,
}

impl ColorMode {
    pub fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "auto" => Ok(ColorMode::Auto),
            "always" => Ok(ColorMode::Always),
            "never" => Ok(ColorMode::Never),
            other => Err(format!("mode warna tidak dikenal: {}", other)),
        }
    }

    pub fn default() -> Self {
        ColorMode::Auto
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sanitizer {
    None,
    Address,
    Undefined,
    Thread,
    Memory,
}

impl Sanitizer {
    pub fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "none" => Ok(Sanitizer::None),
            "address" => Ok(Sanitizer::Address),
            "undefined" => Ok(Sanitizer::Undefined),
            "thread" => Ok(Sanitizer::Thread),
            "memory" => Ok(Sanitizer::Memory),
            other => Err(format!("sanitizer tidak dikenal: {}", other)),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Sanitizer::None => "none",
            Sanitizer::Address => "address",
            Sanitizer::Undefined => "undefined",
            Sanitizer::Thread => "thread",
            Sanitizer::Memory => "memory",
        }
    }

    pub fn default() -> Self {
        Sanitizer::None
    }
}

fn env_u64(name: &str, default: u64) -> u64 {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn env_bool(name: &str, default: bool) -> bool {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn env_u32(name: &str, default: u32) -> u32 {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn env_usize(name: &str, default: usize) -> usize {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn env_string(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_string())
}

impl SvConfig {
    /// Muat konfigurasi dari environment variable dengan default bawaan.
    /// CLI argument memiliki prioritas lebih tinggi dan diterapkan setelahnya.
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            backend: Backend::from_str(&env_string("SVRUST_BACKEND", "auto"))?,
            target: env_string("SVRUST_TARGET", "native"),
            profile: Profile::from_str(&env_string("SVRUST_PROFILE", "release"))?,
            verbose: env_u32("SVRUST_VERBOSE", 0),
            quiet: env_u32("SVRUST_QUIET", 0),
            color: ColorMode::from_str(&env_string("SVRUST_COLOR", "auto"))?,
            jobs: env_usize("SVRUST_JOBS", 0),
            keep_temp: env_bool("SVRUST_KEEP_TEMP", false),

            codegen: env_bool("SVRUST_CODEGEN", true),
            codegen_opt: env_u32("SVRUST_CODEGEN_OPT", 2),
            codegen_cache: env_bool("SVRUST_CODEGEN_CACHE", true),
            codegen_incremental: env_bool("SVRUST_CODEGEN_INCREMENTAL", true),
            codegen_parallel: env_bool("SVRUST_CODEGEN_PARALLEL", true),
            codegen_output: env_string("SVRUST_CODEGEN_OUTPUT", "container_gen/generated"),
            codegen_debug: env_bool("SVRUST_CODEGEN_DEBUG", false),
            codegen_verify: env_bool("SVRUST_CODEGEN_VERIFY", true),
            codegen_deterministic: env_bool("SVRUST_CODEGEN_DETERMINISTIC", true),

            cache: env_bool("SVRUST_CACHE", true),
            cache_dir: env_string("SVRUST_CACHE_DIR", "container_gen/cache"),
            cache_read: env_bool("SVRUST_CACHE_READ", true),
            cache_write: env_bool("SVRUST_CACHE_WRITE", true),
            cache_verify: env_bool("SVRUST_CACHE_VERIFY", true),
            cache_strict: env_bool("SVRUST_CACHE_STRICT", false),
            cache_stats: env_bool("SVRUST_CACHE_STATS", false),
            cache_prune: env_bool("SVRUST_CACHE_PRUNE", false),
            cache_max_size: env_u64("SVRUST_CACHE_MAX_SIZE", 0),

            clang: env_string("SVRUST_CLANG", "clang++"),
            gcc: env_string("SVRUST_GCC", "g++"),
            llvm_config: env_string("SVRUST_LLVM_CONFIG", "llvm-config"),
            cxxflags: env_string("SVRUST_CXXFLAGS", ""),
            ldflags: env_string("SVRUST_LDFLAGS", ""),
            include_path: env_string("SVRUST_INCLUDE_PATH", ""),
            library_path: env_string("SVRUST_LIBRARY_PATH", ""),
            opt_level: env_u32("SVRUST_OPT_LEVEL", 2),
            lto: env_bool("SVRUST_LTO", false),
            pgo: env_bool("SVRUST_PGO", false),
            compiler_verbose: env_bool("SVRUST_COMPILER_VERBOSE", false),

            runtime_debug: env_bool("SVRUST_RUNTIME_DEBUG", false),
            runtime_trace: env_bool("SVRUST_RUNTIME_TRACE", false),
            runtime_assert: env_bool("SVRUST_RUNTIME_ASSERT", true),
            runtime_stats: env_bool("SVRUST_RUNTIME_STATS", false),
            memory_check: env_bool("SVRUST_MEMORY_CHECK", false),
            sanitizer: Sanitizer::from_str(&env_string("SVRUST_SANITIZER", "none"))?,
            stacktrace: env_bool("SVRUST_STACKTRACE", false),
            crash_report: env_bool("SVRUST_CRASH_REPORT", true),
        })
    }

    /// Terapkan override dari CLI argument (prioritas tertinggi).
    pub fn with_backend(mut self, backend: Backend) -> Self {
        self.backend = backend;
        self
    }

    pub fn with_target(mut self, target: String) -> Self {
        self.target = target;
        self
    }

    pub fn with_opt_level(mut self, level: u32) -> Self {
        self.opt_level = level;
        self
    }

    pub fn with_profile(mut self, profile: Profile) -> Self {
        self.profile = profile;
        self
    }
}

impl Default for SvConfig {
    fn default() -> Self {
        Self::from_env().unwrap_or_else(|_| Self {
            backend: Backend::default(),
            target: "native".to_string(),
            profile: Profile::default(),
            verbose: 0,
            quiet: 0,
            color: ColorMode::default(),
            jobs: 0,
            keep_temp: false,
            codegen: true,
            codegen_opt: 2,
            codegen_cache: true,
            codegen_incremental: true,
            codegen_parallel: true,
            codegen_output: "container_gen/generated".to_string(),
            codegen_debug: false,
            codegen_verify: true,
            codegen_deterministic: true,
            cache: true,
            cache_dir: "container_gen/cache".to_string(),
            cache_read: true,
            cache_write: true,
            cache_verify: true,
            cache_strict: false,
            cache_stats: false,
            cache_prune: false,
            cache_max_size: 0,
            clang: "clang++".to_string(),
            gcc: "g++".to_string(),
            llvm_config: "llvm-config".to_string(),
            cxxflags: String::new(),
            ldflags: String::new(),
            include_path: String::new(),
            library_path: String::new(),
            opt_level: 2,
            lto: false,
            pgo: false,
            compiler_verbose: false,
            runtime_debug: false,
            runtime_trace: false,
            runtime_assert: true,
            runtime_stats: false,
            memory_check: false,
            sanitizer: Sanitizer::default(),
            stacktrace: false,
            crash_report: true,
        })
    }
}
