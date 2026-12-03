// Tanggung jawab: source mapping dari generated C++ ke source SV asli untuk diagnostic.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sv_diag::SourceId;

/// Entri source map: lokasi di generated C++ → lokasi di source SV asli.
#[derive(Debug, Clone)]
pub struct SourceMapEntry {
    pub generated_file: PathBuf,
    pub generated_line: usize,
    pub generated_col: usize,
    pub source_file: PathBuf,
    pub source_line: usize,
    pub source_col: usize,
}

/// Source map untuk seluruh generated output.
#[derive(Debug, Default)]
pub struct SourceMap {
    /// generated line → source location
    entries: Vec<SourceMapEntry>,
    /// source file → SourceId
    source_ids: HashMap<PathBuf, SourceId>,
    next_source_id: usize,
}

impl SourceMap {
    pub fn baru() -> Self {
        Self::default()
    }

    /// Daftarkan source file dan dapatkan SourceId.
    pub fn daftar_source(&mut self, path: &PathBuf) -> SourceId {
        if let Some(&id) = self.source_ids.get(path) {
            return id;
        }
        let id = SourceId(self.next_source_id);
        self.next_source_id += 1;
        self.source_ids.insert(path.clone(), id);
        id
    }

    /// Tambah entri mapping.
    pub fn tambah_entri(&mut self, entri: SourceMapEntry) {
        self.entries.push(entri);
    }

    /// Cari lokasi source SV asli dari lokasi generated C++.
    pub fn cari_sumber(
        &self,
        generated_file: &Path,
        generated_line: usize,
    ) -> Option<&SourceMapEntry> {
        self.entries
            .iter()
            .find(|e| e.generated_file == generated_file && e.generated_line == generated_line)
    }

    /// Daftar semua entri.
    pub fn entri(&self) -> &[SourceMapEntry] {
        &self.entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_map_cari_sumber() {
        let mut sm = SourceMap::baru();
        let sv_path = PathBuf::from("design.sv");
        let cpp_path = PathBuf::from("container_gen/generated/src/top.cpp");
        let id = sm.daftar_source(&sv_path);
        assert_eq!(id.0, 0);

        sm.tambah_entri(SourceMapEntry {
            generated_file: cpp_path.clone(),
            generated_line: 10,
            generated_col: 5,
            source_file: sv_path,
            source_line: 42,
            source_col: 3,
        });

        let hasil = sm.cari_sumber(&cpp_path, 10);
        assert!(hasil.is_some());
        assert_eq!(hasil.unwrap().source_line, 42);
    }
}
