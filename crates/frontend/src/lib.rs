// Tanggung jawab: baca dan preprocess berkas SV/SVH/Filelist menjadi source siap lex.
use std::path::{Path, PathBuf};

use sv_diag::{Diagnostic, SourceId, SourceMap, Span};
use sv_lexer::lex;
use sv_preprocessor::preprocess_with_dirs;

/// Hasil frontend per berkas: source asli, source preprocessed, dan tokens.
#[derive(Debug, Clone)]
pub struct FrontendResult {
    pub path: PathBuf,
    pub source_asli: String,
    pub source_preprocessed: String,
    pub tokens: Vec<sv_lexer::SpannedToken>,
    pub source_id: SourceId,
    pub diagnostics: Vec<Diagnostic>,
}

/// Kumpulan hasil frontend dari semua berkas input.
#[derive(Debug, Default)]
pub struct FrontendCollection {
    pub results: Vec<FrontendResult>,
    pub sources: SourceMap,
    pub diagnostics: Vec<Diagnostic>,
}

/// Ekspansi input `.f` (file list), direktori, dan berkas `.sv`/`.svh`.
pub fn expand_rtl_inputs(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut result = Vec::new();
    let mut visited = std::collections::HashSet::new();
    for p in paths {
        if p.extension().and_then(|e| e.to_str()) == Some("f") {
            expand_f_file(p, &mut result, &mut visited)?;
        } else if p.is_dir() {
            expand_dir(p, &mut result, &mut visited)?;
        } else {
            result.push(p.clone());
        }
    }
    Ok(result)
}

fn expand_dir(
    dir: &Path,
    result: &mut Vec<PathBuf>,
    visited: &mut std::collections::HashSet<PathBuf>,
) -> Result<(), String> {
    let canonical = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    if !visited.insert(canonical.clone()) {
        return Ok(());
    }
    for entry in fs_read_dir(dir)? {
        let entry = entry.map_err(|e| format!("gagal baca entri direktori: {}", e))?;
        let path = entry.path();
        if path.is_dir() {
            expand_dir(&path, result, visited)?;
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if ext == "sv" || ext == "svh" {
                result.push(path);
            }
        }
    }
    Ok(())
}

fn expand_f_file(
    fpath: &Path,
    result: &mut Vec<PathBuf>,
    visited: &mut std::collections::HashSet<PathBuf>,
) -> Result<(), String> {
    let canonical = fpath.canonicalize().unwrap_or_else(|_| fpath.to_path_buf());
    if !visited.insert(canonical.clone()) {
        return Ok(());
    }
    let content = std::fs::read_to_string(fpath)
        .map_err(|e| format!("gagal baca {}: {}", fpath.display(), e))?;
    let base = fpath
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
            continue;
        }
        let p = if Path::new(line).is_absolute() {
            PathBuf::from(line)
        } else {
            base.join(line)
        };
        if p.extension().and_then(|e| e.to_str()) == Some("f") {
            expand_f_file(&p, result, visited)?;
        } else {
            result.push(p);
        }
    }
    Ok(())
}

fn fs_read_dir(dir: &Path) -> Result<std::fs::ReadDir, String> {
    std::fs::read_dir(dir).map_err(|e| format!("gagal baca direktori {}: {}", dir.display(), e))
}

/// Preprocess satu berkas: baca source, jalankan preprocessor (`include`, `define`, `ifdef`).
/// `include` dicari relatif ke direktori berkas dan direktori pencarian.
pub fn preprocess_file(
    path: &Path,
    incdir: &[PathBuf],
    sources: &mut SourceMap,
) -> Result<FrontendResult, Diagnostic> {
    let source_asli = std::fs::read_to_string(path).map_err(|e| {
        diagnostic_sederhana(
            "E0100",
            format!("gagal baca {}: {}", path.display(), e),
            path,
            1,
            1,
        )
    })?;

    let source_id = sources.add_file(path.display().to_string(), source_asli.clone());

    let mut all_dirs: Vec<&Path> = incdir.iter().map(|p| p.as_path()).collect();
    if let Some(d) = path.parent() {
        all_dirs.push(d);
    }

    let pp = preprocess_with_dirs(&source_asli, &all_dirs, &path.display().to_string()).map_err(
        |error| {
            let (file_name, source_diagnostic, line, col) =
                if error.file == path.display().to_string() {
                    (
                        path.display().to_string(),
                        source_asli.clone(),
                        error.line,
                        error.col,
                    )
                } else {
                    match std::fs::read_to_string(&error.file) {
                        Ok(source_include) => {
                            (error.file.clone(), source_include, error.line, error.col)
                        }
                        Err(_) => (path.display().to_string(), source_asli.clone(), 1, 1),
                    }
                };
            diagnostic_sederhana(
                "E0100",
                format!("preprocessor error: {}", error.message),
                Path::new(&file_name),
                line,
                col,
            )
        },
    )?;

    let tokens = lex(&pp.source).map_err(|e| {
        diagnostic_sederhana("E0001", format!("lexical error: {}", e.message), path, 1, 1)
    })?;

    Ok(FrontendResult {
        path: path.to_path_buf(),
        source_asli,
        source_preprocessed: pp.source,
        tokens,
        source_id,
        diagnostics: vec![],
    })
}

fn diagnostic_sederhana(
    kode: &str,
    pesan: impl Into<String>,
    path: &Path,
    line: usize,
    col: usize,
) -> Diagnostic {
    let mut sources = SourceMap::new();
    let source = std::fs::read_to_string(path).unwrap_or_default();
    let source_id = sources.add_file(path.display().to_string(), source);
    let span = sources
        .span_at(source_id, line, col)
        .unwrap_or_else(|| Span::empty(source_id, 0));
    Diagnostic::error(kode, pesan, span)
}

impl FrontendCollection {
    /// Proses semua berkas RTL secara paralel (preprocess + lex).
    pub fn proses_semua(paths: &[PathBuf], incdir: &[PathBuf]) -> Result<Self, Vec<Diagnostic>> {
        let expanded = expand_rtl_inputs(paths)
            .map_err(|e| vec![diagnostic_sederhana_path("E0100", e, Path::new(""), 1, 1)])?;
        let mut sources = SourceMap::new();
        let mut results = Vec::new();
        let mut diagnostics = Vec::new();

        for path in &expanded {
            match preprocess_file(path, incdir, &mut sources) {
                Ok(result) => results.push(result),
                Err(diag) => diagnostics.push(diag),
            }
        }

        if !diagnostics.is_empty() {
            return Err(diagnostics);
        }

        Ok(Self {
            results,
            sources,
            diagnostics,
        })
    }
}

fn diagnostic_sederhana_path(
    kode: &str,
    pesan: impl Into<String>,
    path: &Path,
    line: usize,
    col: usize,
) -> Diagnostic {
    let mut sources = SourceMap::new();
    let source = String::new();
    let source_id = sources.add_file(path.display().to_string(), source);
    let span = Span::empty(source_id, 0);
    Diagnostic::error(kode, pesan, span)
}
