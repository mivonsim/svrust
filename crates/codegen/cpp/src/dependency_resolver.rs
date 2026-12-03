// Tanggung jawab: dependency resolver untuk codegen — membangun graf dependensi
// antar modul, melakukan topological sort, dan mendeteksi siklus.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::Path;

use crate::CppModuleOutput;

/// Node dalam graf dependensi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyNode {
    pub nama_modul: String,
    /// Modul yang di-instansiasi oleh modul ini (edge keluar).
    pub dependensi: Vec<String>,
    /// Modul yang meng-instansiasi modul ini (edge masuk).
    pub dependensi_invers: Vec<String>,
    /// Level dalam graf (0 = root, tidak di-instansiasi modul lain).
    pub level: usize,
}

/// Graf dependensi lengkap dari semua modul.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DependencyGraph {
    pub nodes: BTreeMap<String, DependencyNode>,
    /// Urutan build dari topological sort (modul tanpa dependensi dulu).
    pub urutan_build: Vec<String>,
    /// Apakah graf mengandung siklus.
    pub has_siklus: bool,
    /// Siklus yang terdeteksi (jika ada).
    pub siklus: Vec<Vec<String>>,
}

impl DependencyGraph {
    pub fn baru() -> Self {
        Self {
            nodes: BTreeMap::new(),
            urutan_build: Vec::new(),
            has_siklus: false,
            siklus: Vec::new(),
        }
    }

    /// Tambahkan node modul dengan dependensinya.
    pub fn tambah_modul(&mut self, nama_modul: &str, dependensi: Vec<String>) {
        self.nodes.insert(
            nama_modul.to_string(),
            DependencyNode {
                nama_modul: nama_modul.to_string(),
                dependensi: dependensi.clone(),
                dependensi_invers: Vec::new(),
                level: 0,
            },
        );
    }

    /// Selesaikan graf: hitung edge invers, deteksi siklus, topological sort.
    pub fn selesaikan(&mut self) {
        // Kumpulkan edge invers terlebih dahulu untuk menghindari borrow conflict.
        let mut invers_edges: Vec<(String, String)> = Vec::new();
        for (nama, node) in &self.nodes {
            for dep in &node.dependensi {
                invers_edges.push((dep.clone(), nama.clone()));
            }
        }

        // Terapkan edge invers.
        for (dep, nama) in &invers_edges {
            if let Some(invers) = self.nodes.get_mut(dep) {
                if !invers.dependensi_invers.contains(nama) {
                    invers.dependensi_invers.push(nama.clone());
                }
            }
        }

        // Deteksi siklus dengan DFS.
        self.siklus = deteksi_siklus(&self.nodes);
        self.has_siklus = !self.siklus.is_empty();

        // Topological sort (Kahn's algorithm).
        self.urutan_build = topological_sort(&self.nodes);

        // Hitung level setiap node.
        hitung_level(&mut self.nodes, &self.urutan_build);
    }

    /// Dapatkan urutan build (modul yang tidak punya dependensi dulu).
    pub fn urutan_build(&self) -> &[String] {
        &self.urutan_build
    }

    /// Simpan graf ke berkas JSON.
    pub fn simpan_ke_disk(&self, path: &Path) -> Result<(), std::io::Error> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(path, json)?;
        Ok(())
    }

    /// Muat graf dari berkas JSON.
    pub fn muat_dari_disk(path: &Path) -> Result<Self, std::io::Error> {
        let json = fs::read_to_string(path)?;
        let graf: Self = serde_json::from_str(&json)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Ok(graf)
    }
}

/// Bangun dependency graph dari daftar CppModuleOutput.
pub fn bangun_graf_dari_outputs(outputs: &[CppModuleOutput]) -> DependencyGraph {
    let mut graf = DependencyGraph::baru();
    for output in outputs {
        graf.tambah_modul(&output.nama_modul, output.dependensi.clone());
    }
    graf.selesaikan();
    graf
}

/// Deteksi siklus dalam graf menggunakan DFS.
fn deteksi_siklus(nodes: &BTreeMap<String, DependencyNode>) -> Vec<Vec<String>> {
    let mut siklus = Vec::new();
    let mut visited = BTreeSet::new();
    let mut rec_stack = BTreeSet::new();
    let mut path = Vec::new();

    for nama in nodes.keys() {
        if !visited.contains(nama) {
            dfs_siklus(
                nama,
                nodes,
                &mut visited,
                &mut rec_stack,
                &mut path,
                &mut siklus,
            );
        }
    }

    siklus
}

fn dfs_siklus(
    nama: &str,
    nodes: &BTreeMap<String, DependencyNode>,
    visited: &mut BTreeSet<String>,
    rec_stack: &mut BTreeSet<String>,
    path: &mut Vec<String>,
    siklus: &mut Vec<Vec<String>>,
) {
    visited.insert(nama.to_string());
    rec_stack.insert(nama.to_string());
    path.push(nama.to_string());

    if let Some(node) = nodes.get(nama) {
        for dep in &node.dependensi {
            if !visited.contains(dep) {
                dfs_siklus(dep, nodes, visited, rec_stack, path, siklus);
            } else if rec_stack.contains(dep) {
                // Ditemukan siklus.
                let mut s = Vec::new();
                let mut found = false;
                for p in path.iter() {
                    if p == dep {
                        found = true;
                    }
                    if found {
                        s.push(p.clone());
                    }
                }
                s.push(dep.to_string());
                siklus.push(s);
            }
        }
    }

    path.pop();
    rec_stack.remove(nama);
}

/// Topological sort menggunakan Kahn's algorithm.
fn topological_sort(nodes: &BTreeMap<String, DependencyNode>) -> Vec<String> {
    let mut in_degree: HashMap<String, usize> = HashMap::new();
    let mut adj: HashMap<String, Vec<String>> = HashMap::new();

    for (nama, _node) in nodes {
        in_degree.insert(nama.clone(), 0);
        adj.insert(nama.clone(), Vec::new());
    }

    for (nama, node) in nodes {
        for dep in &node.dependensi {
            if let Some(list) = adj.get_mut(dep) {
                list.push(nama.clone());
            }
            *in_degree.get_mut(nama).unwrap_or(&mut 0) += 1;
        }
    }

    let mut sorted_queue: Vec<String> = in_degree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(nama, _)| nama.clone())
        .collect();
    sorted_queue.sort();
    let mut queue: VecDeque<String> = sorted_queue.into_iter().collect();

    let mut result = Vec::new();
    while let Some(nama) = queue.pop_front() {
        result.push(nama.clone());
        if let Some(neighbors) = adj.get(&nama) {
            let mut next = Vec::new();
            for neighbor in neighbors {
                let deg = in_degree.get_mut(neighbor).unwrap();
                *deg -= 1;
                if *deg == 0 {
                    next.push(neighbor.clone());
                }
            }
            next.sort();
            for n in next {
                queue.push_back(n);
            }
        }
    }

    result
}

/// Hitung level setiap node (0 = root).
fn hitung_level(nodes: &mut BTreeMap<String, DependencyNode>, urutan_build: &[String]) {
    for nama in urutan_build {
        let level = if let Some(node) = nodes.get(nama) {
            if node.dependensi.is_empty() {
                0
            } else {
                node.dependensi
                    .iter()
                    .filter_map(|dep| nodes.get(dep).map(|d| d.level))
                    .max()
                    .unwrap_or(0)
                    + 1
            }
        } else {
            0
        };
        if let Some(node) = nodes.get_mut(nama) {
            node.level = level;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CppModuleOutput;

    fn output(nama: &str, deps: &[&str]) -> CppModuleOutput {
        CppModuleOutput {
            nama_modul: nama.to_string(),
            kode_cpp: format!("// {}", nama),
            dependensi: deps.iter().map(|d| d.to_string()).collect(),
        }
    }

    #[test]
    fn topological_sort_sederhana() {
        let outputs = vec![output("top", &["sub"]), output("sub", &[])];
        let graf = bangun_graf_dari_outputs(&outputs);

        assert!(!graf.has_siklus);
        let sub_idx = graf.urutan_build.iter().position(|n| n == "sub").unwrap();
        let top_idx = graf.urutan_build.iter().position(|n| n == "top").unwrap();
        assert!(
            sub_idx < top_idx,
            "sub harus sebelum top dalam urutan build"
        );
    }

    #[test]
    fn deteksi_siklus_ditemukan() {
        let outputs = vec![
            output("a", &["b"]),
            output("b", &["c"]),
            output("c", &["a"]),
        ];
        let graf = bangun_graf_dari_outputs(&outputs);

        assert!(graf.has_siklus);
        assert!(!graf.siklus.is_empty());
    }

    #[test]
    fn level_hitung_benar() {
        let outputs = vec![
            output("root", &[]),
            output("mid", &["root"]),
            output("leaf", &["mid"]),
        ];
        let graf = bangun_graf_dari_outputs(&outputs);

        assert_eq!(graf.nodes.get("root").unwrap().level, 0);
        assert_eq!(graf.nodes.get("mid").unwrap().level, 1);
        assert_eq!(graf.nodes.get("leaf").unwrap().level, 2);
    }

    #[test]
    fn graf_dapat_disimpan_dan_muat() {
        let outputs = vec![output("top", &["sub"]), output("sub", &[])];
        let graf = bangun_graf_dari_outputs(&outputs);

        let json = serde_json::to_string(&graf).unwrap();
        assert!(json.contains("top"));
        assert!(json.contains("sub"));
        assert!(!graf.has_siklus);
    }
}
